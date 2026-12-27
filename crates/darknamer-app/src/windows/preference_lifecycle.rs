use std::io;
use std::sync::{Arc, Mutex};

use super::{
    AppearancePreferencesWriter, LanguageDiagnosticState, LanguagePreferencesWriter,
    PreferenceWriteEvent, PreferencesWriter,
};
use crate::i18n::LanguagePreference;
use crate::{ColumnState, UiAppearance};

/// Owns independent settings writes, diagnostics and their final close handoff.
#[derive(Default)]
pub(crate) struct PreferencePersistence {
    columns: Option<PreferencesWriter>,
    appearance: Option<AppearancePreferencesWriter>,
    column_status: WriterStatus,
    appearance_status: WriterStatus,
    language: Option<LanguagePreferencesWriter>,
    language_diagnostic: Arc<Mutex<LanguageDiagnosticState>>,
    language_status: WriterStatus,
    language_notify_saved: bool,
    language_saved: Option<LanguagePreference>,
}

#[derive(Default)]
struct WriterStatus {
    requested_generation: Option<u64>,
    saved_generation: Option<u64>,
    failed_generation: Option<u64>,
    submission_failed: bool,
    terminal_observed: bool,
}

#[derive(Clone, Copy)]
enum PreferenceKind {
    Columns,
    Appearance,
}

impl PreferenceKind {
    fn label(self) -> &'static str {
        match self {
            Self::Columns => crate::i18n::common::Text::ColumnPreferences.get(),
            Self::Appearance => crate::i18n::common::Text::AppearancePreferences.get(),
        }
    }
}

impl WriterStatus {
    fn note_submission(&mut self, result: &io::Result<u64>) {
        match result {
            Ok(generation) => {
                self.requested_generation = Some(*generation);
                self.submission_failed = false;
            }
            Err(_) => self.submission_failed = true,
        }
    }

    fn acknowledged(&self) -> bool {
        !self.terminal_observed
            && !self.submission_failed
            && self.failed_generation.is_none()
            && self.requested_generation.is_none_or(|requested| {
                // The exhausted generation stays ineligible for the idle readiness signal.
                requested > 0
                    && requested < u64::MAX
                    && self
                        .saved_generation
                        .is_some_and(|saved| saved >= requested && saved < u64::MAX)
            })
    }

    /// Returns true when this save acknowledges a previously failed generation.
    fn record_event(&mut self, event: &PreferenceWriteEvent) -> bool {
        match *event {
            PreferenceWriteEvent::Saved { generation } => {
                self.saved_generation = Some(
                    self.saved_generation
                        .map_or(generation, |saved| saved.max(generation)),
                );
                self.failed_generation
                    .take_if(|failed| generation >= *failed)
                    .is_some()
            }
            PreferenceWriteEvent::Failed { generation, .. } => {
                self.failed_generation = Some(generation);
                false
            }
            PreferenceWriteEvent::Stopped | PreferenceWriteEvent::Panicked => {
                self.terminal_observed = true;
                false
            }
        }
    }

    fn observe(
        &mut self,
        kind: PreferenceKind,
        events: Vec<PreferenceWriteEvent>,
        closing: bool,
    ) -> Vec<String> {
        let mut messages = Vec::new();
        for event in events {
            let recovered = self.record_event(&event);
            if closing {
                continue;
            }
            let message = match event {
                PreferenceWriteEvent::Saved { .. } if recovered => {
                    Some(crate::i18n::common::preference_saved_again(&(kind.label())))
                }
                PreferenceWriteEvent::Failed { error, .. } => Some(
                    crate::i18n::common::preference_save_failed(&(kind.label()), &(error)),
                ),
                PreferenceWriteEvent::Panicked => Some(
                    crate::i18n::common::preference_writer_stopped(&(kind.label())),
                ),
                PreferenceWriteEvent::Saved { .. } | PreferenceWriteEvent::Stopped => None,
            };
            if let Some(message) = message {
                messages.push(message);
            }
        }
        messages
    }
}

impl PreferencePersistence {
    pub(crate) fn take_saved_language(&mut self) -> Option<LanguagePreference> {
        self.language_saved.take()
    }
    pub(crate) fn install_language_writer(&mut self, writer: LanguagePreferencesWriter) {
        self.language_diagnostic = writer.diagnostic();
        self.language = Some(writer);
    }

    /// Read-only bounded snapshot; independent of event draining and writer retirement.
    pub(crate) fn language_diagnostic(&self) -> LanguageDiagnosticState {
        *self
            .language_diagnostic
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    #[cfg(any(windows, test))]
    pub(crate) fn language_diagnostic_selector(&self, selector: usize) -> Option<isize> {
        let state = self.language_diagnostic();
        if state.revision == u64::MAX {
            return None;
        }
        let failure = state.first_failure;
        let pair = |number: u64, high: bool| -> isize {
            if high {
                ((number >> 32) as u32) as isize
            } else {
                (number as u32) as isize
            }
        };
        Some(match selector {
            90 => 1,
            91 => pair(state.revision, false),
            92 => pair(state.revision, true),
            93 => pair(state.requested_generation.unwrap_or(0), false),
            94 => pair(state.requested_generation.unwrap_or(0), true),
            95 => pair(state.saved_generation.unwrap_or(0), false),
            96 => pair(state.saved_generation.unwrap_or(0), true),
            97 => pair(failure.map_or(0, |record| record.generation), false),
            98 => pair(failure.map_or(0, |record| record.generation), true),
            99 => failure.map_or(0, |record| record.preference as isize),
            100 => failure.map_or(0, |record| record.stage as isize),
            101 => failure.map_or(0, |record| record.error_kind as isize),
            102 => isize::from(failure.is_some_and(|record| record.raw_os_error.is_some())),
            103 => failure
                .and_then(|record| record.raw_os_error)
                .map_or(0, |code| (code as u32) as isize),
            104 => isize::from(failure.is_some()),
            105 => isize::from(state.submission_failed),
            106 => isize::from(state.terminal_observed),
            107 => isize::from(state.writer_present),
            _ => return None,
        })
    }

    pub(crate) fn submit_language(&mut self, preference: LanguagePreference) -> io::Result<()> {
        let result = self
            .language
            .as_mut()
            .ok_or_else(|| io::Error::other("language preference writer is unavailable"))
            .and_then(|writer| writer.submit(preference));
        self.language_status.note_submission(&result);
        self.language_diagnostic
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .note_requested(&result);
        result?;
        self.language_notify_saved = true;
        Ok(())
    }

    /// Either writer may be absent after its independent startup failure.
    pub(crate) fn new(
        columns: Option<PreferencesWriter>,
        appearance: Option<AppearancePreferencesWriter>,
    ) -> Self {
        Self {
            columns,
            appearance,
            ..Self::default()
        }
    }

    pub(crate) fn submit_columns(&mut self, columns: [ColumnState; 7]) -> io::Result<()> {
        let result = self
            .columns
            .as_mut()
            .ok_or_else(|| io::Error::other("column preference writer is unavailable"))?
            .submit(columns);
        self.column_status.note_submission(&result);
        result.map(|_| ())
    }

    pub(crate) fn submit_appearance(&mut self, appearance: UiAppearance) -> io::Result<()> {
        let result = self
            .appearance
            .as_mut()
            .ok_or_else(|| io::Error::other("appearance preference writer is unavailable"))?
            .submit(appearance);
        self.appearance_status.note_submission(&result);
        result.map(|_| ())
    }

    /// UI-thread shadow state only: this does not drain results or request a flush.
    pub(crate) fn required_acknowledgments_complete(&self) -> bool {
        self.columns
            .as_ref()
            .is_some_and(|writer| !writer.is_finished() && self.column_status.acknowledged())
            && self.appearance.as_ref().is_some_and(|writer| {
                !writer.is_finished() && self.appearance_status.acknowledged()
            })
            && self
                .language
                .as_ref()
                .is_some_and(|writer| !writer.is_finished() && self.language_status.acknowledged())
    }

    fn record_language_event(&mut self, event: &PreferenceWriteEvent) {
        self.language_status.record_event(event);
        match *event {
            PreferenceWriteEvent::Saved { generation } => self
                .language_diagnostic
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .note_saved(generation),
            PreferenceWriteEvent::Stopped | PreferenceWriteEvent::Panicked => self
                .language_diagnostic
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .note_terminal(),
            PreferenceWriteEvent::Failed { .. } => {}
        }
    }

    /// Interprets each file's generations independently, suppressing notices while closing.
    pub(crate) fn drain(&mut self, closing: bool) -> Vec<String> {
        let columns = self
            .columns
            .as_ref()
            .map(PreferencesWriter::drain_events)
            .unwrap_or_default();
        let mut messages = self
            .column_status
            .observe(PreferenceKind::Columns, columns, closing);
        let appearance = self
            .appearance
            .as_ref()
            .map(AppearancePreferencesWriter::drain_events)
            .unwrap_or_default();
        messages.extend(self.appearance_status.observe(
            PreferenceKind::Appearance,
            appearance,
            closing,
        ));
        if let Some(writer) = &self.language {
            let events = writer.drain_events();
            if let Some(preference) = writer.take_saved() {
                self.language_saved = Some(preference);
            }
            for event in events {
                self.record_language_event(&event);
                match event {
                    PreferenceWriteEvent::Saved { generation }
                        if !closing
                            && self.language_notify_saved
                            && self
                                .language_status
                                .requested_generation
                                .is_some_and(|requested| generation >= requested) =>
                    {
                        messages.push(crate::i18n::common::Text::LanguageSaved.get().to_owned());
                        self.language_notify_saved = false;
                    }
                    PreferenceWriteEvent::Failed { error, .. } if !closing => {
                        messages.push(crate::i18n::common::language_save_failed(&(error)))
                    }
                    PreferenceWriteEvent::Panicked if !closing => {
                        messages.push(
                            crate::i18n::common::Text::LanguageWriterStopped
                                .get()
                                .to_owned(),
                        );
                    }
                    _ => {}
                }
            }
        }
        messages
    }

    /// Requests both final snapshots even if one file cannot accept its request.
    pub(crate) fn shutdown(
        &mut self,
        columns: [ColumnState; 7],
        appearance: UiAppearance,
    ) -> Vec<String> {
        let mut messages = Vec::new();
        if let Some(writer) = self.language.as_mut() {
            writer.request_shutdown();
        }
        if let Some(writer) = self.columns.as_mut()
            && let Err(error) = writer.shutdown_with(columns)
        {
            messages.push(crate::i18n::common::column_close_failed(&(error)));
        }
        if let Some(writer) = self.appearance.as_mut()
            && let Err(error) = writer.shutdown_with(appearance)
        {
            messages.push(crate::i18n::common::appearance_close_failed(&(error)));
        }
        messages
    }

    /// Terminal events may precede thread exit; join still completes before readiness.
    pub(crate) fn finish_if_ready(&mut self) -> bool {
        let _messages = self.drain(true);
        if self
            .columns
            .as_ref()
            .is_some_and(|writer| !self.column_status.terminal_observed && !writer.is_finished())
            || self.appearance.as_ref().is_some_and(|writer| {
                !self.appearance_status.terminal_observed && !writer.is_finished()
            })
            || self.language.as_ref().is_some_and(|writer| {
                !self.language_status.terminal_observed && !writer.is_finished()
            })
        {
            return false;
        }
        self.join();
        true
    }

    /// Message-loop failure requires a blocking final flush rather than another wake.
    pub(crate) fn shutdown_and_join(
        &mut self,
        columns: [ColumnState; 7],
        appearance: UiAppearance,
    ) {
        let _messages = self.shutdown(columns, appearance);
        self.join();
    }

    pub(crate) fn is_joined(&self) -> bool {
        self.columns.is_none() && self.appearance.is_none() && self.language.is_none()
    }

    fn join(&mut self) {
        if let Some(mut writer) = self.language.take() {
            let _joined = writer.join();
            if let Some(preference) = writer.take_saved() {
                self.language_saved = Some(preference);
            }
            // A final language failure can arrive after the closing pre-drain.
            let events = writer.drain_events();
            for event in events {
                self.record_language_event(&event);
            }
        }
        if let Some(mut writer) = self.columns.take() {
            let _joined = writer.join();
            let _messages =
                self.column_status
                    .observe(PreferenceKind::Columns, writer.drain_events(), true);
        }
        if let Some(mut writer) = self.appearance.take() {
            let _joined = writer.join();
            let _messages = self.appearance_status.observe(
                PreferenceKind::Appearance,
                writer.drain_events(),
                true,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc::{self, Receiver, Sender, SyncSender};
    use std::sync::{Arc, Condvar, Mutex};
    use std::thread;
    use std::time::{Duration, Instant};

    use super::*;
    use crate::default_column_states;
    use crate::preferences::{load_appearance_or_default, load_or_default};

    struct WriterControl {
        started: Receiver<()>,
        events: Sender<PreferenceWriteEvent>,
        release: SyncSender<()>,
    }

    fn controlled_writer<T>() -> (super::super::CoalescingWriter<T>, WriterControl) {
        let (sender, events) = mpsc::channel();
        let (entered, started) = mpsc::channel();
        let (release, wait) = mpsc::sync_channel(1);
        let handle = thread::spawn(move || {
            let _sent = entered.send(());
            let _released = wait.recv();
        });
        let writer = super::super::CoalescingWriter {
            queue: Arc::new((
                Mutex::new(super::super::PreferenceQueue::default()),
                Condvar::new(),
            )),
            events,
            handle: Some(handle),
            next_generation: 0,
        };
        (
            writer,
            WriterControl {
                started,
                events: sender,
                release,
            },
        )
    }

    // Fields drop in declaration order. Disconnect both gates before the
    // persistence destructor joins workers on an early return or panic.
    struct ControlledPersistence {
        column: WriterControl,
        appearance: WriterControl,
        persistence: PreferencePersistence,
    }

    fn controlled_persistence() -> ControlledPersistence {
        let (column_writer, column) = controlled_writer();
        let (appearance_writer, appearance) = controlled_writer();
        ControlledPersistence {
            column,
            appearance,
            persistence: PreferencePersistence::new(
                Some(PreferencesWriter {
                    writer: column_writer,
                }),
                Some(AppearancePreferencesWriter {
                    writer: appearance_writer,
                }),
            ),
        }
    }

    fn live_language() -> io::Result<(LanguagePreferencesWriter, Receiver<()>, tempfile::TempDir)> {
        let directory = tempfile::tempdir()?;
        let (wake, awakened) = mpsc::channel();
        let writer =
            LanguagePreferencesWriter::spawn(directory.path().join("language"), move || {
                let _sent = wake.send(());
            })?;
        Ok((writer, awakened, directory))
    }

    #[test]
    fn controlled_writers_stay_blocked_across_observation_deadlines()
    -> Result<(), Box<dyn std::error::Error>> {
        let fixture = controlled_persistence();
        fixture
            .column
            .started
            .recv_timeout(Duration::from_secs(5))?;
        fixture
            .appearance
            .started
            .recv_timeout(Duration::from_secs(5))?;
        // Two successive observations can each take up to five seconds.
        // This is a minimum hold, never a deadline for scheduling the test.
        thread::sleep(Duration::from_millis(5_250));
        fixture.column.release.send(())?;
        fixture.appearance.release.send(())?;
        Ok(())
    }

    #[test]
    fn idle_acknowledgments_follow_drained_generations_for_each_writer()
    -> Result<(), Box<dyn std::error::Error>> {
        let (language, language_wakes, _directory) = live_language()?;
        let mut fixture = controlled_persistence();
        let persistence = &mut fixture.persistence;
        persistence.install_language_writer(language);
        assert!(persistence.required_acknowledgments_complete());

        persistence.submit_columns(default_column_states())?;
        persistence.submit_appearance(UiAppearance::default())?;
        assert!(!persistence.required_acknowledgments_complete());
        fixture
            .column
            .events
            .send(PreferenceWriteEvent::Saved { generation: 1 })?;
        // The column write completed, but its acknowledgment has not yet
        // passed through the UI-thread drain.
        assert!(!persistence.required_acknowledgments_complete());
        persistence.drain(false);
        assert!(!persistence.required_acknowledgments_complete());
        fixture
            .appearance
            .events
            .send(PreferenceWriteEvent::Saved { generation: 1 })?;
        assert!(!persistence.required_acknowledgments_complete());
        persistence.drain(false);
        assert!(persistence.required_acknowledgments_complete());

        persistence.submit_language(LanguagePreference::English)?;
        assert!(!persistence.required_acknowledgments_complete());
        language_wakes.recv_timeout(Duration::from_secs(5))?;
        assert!(!persistence.required_acknowledgments_complete());
        persistence.drain(false);
        assert!(persistence.required_acknowledgments_complete());

        persistence.submit_columns(default_column_states())?;
        persistence.submit_columns(default_column_states())?;
        assert!(!persistence.required_acknowledgments_complete());
        fixture
            .column
            .events
            .send(PreferenceWriteEvent::Saved { generation: 2 })?;
        persistence.drain(false);
        assert!(!persistence.required_acknowledgments_complete());
        fixture
            .column
            .events
            .send(PreferenceWriteEvent::Saved { generation: 3 })?;
        persistence.drain(false);
        assert!(persistence.required_acknowledgments_complete());

        persistence.submit_language(LanguagePreference::Japanese)?;
        assert!(!persistence.required_acknowledgments_complete());
        language_wakes.recv_timeout(Duration::from_secs(5))?;
        assert!(!persistence.required_acknowledgments_complete());
        persistence.drain(false);
        assert!(persistence.required_acknowledgments_complete());
        fixture.column.release.send(())?;
        fixture.appearance.release.send(())?;
        persistence.shutdown_and_join(default_column_states(), UiAppearance::default());
        Ok(())
    }

    #[test]
    fn idle_acknowledgments_fail_closed_on_failure_terminal_and_unavailable_writers()
    -> Result<(), Box<dyn std::error::Error>> {
        let (language, _language_wakes, _directory) = live_language()?;
        let mut fixture = controlled_persistence();
        let persistence = &mut fixture.persistence;
        persistence.install_language_writer(language);
        persistence.submit_columns(default_column_states())?;
        fixture.column.events.send(PreferenceWriteEvent::Failed {
            generation: 1,
            error: "blocked".to_owned(),
        })?;
        persistence.drain(false);
        assert!(!persistence.required_acknowledgments_complete());
        fixture
            .column
            .events
            .send(PreferenceWriteEvent::Saved { generation: 1 })?;
        persistence.drain(false);
        assert!(persistence.required_acknowledgments_complete());

        fixture.column.events.send(PreferenceWriteEvent::Stopped)?;
        persistence.drain(false);
        assert!(!persistence.required_acknowledgments_complete());
        fixture
            .appearance
            .events
            .send(PreferenceWriteEvent::Panicked)?;
        persistence.drain(false);
        assert!(persistence.appearance_status.terminal_observed);
        assert!(!persistence.required_acknowledgments_complete());
        fixture.column.release.send(())?;
        fixture.appearance.release.send(())?;
        persistence.shutdown_and_join(default_column_states(), UiAppearance::default());

        let (language, _wakes, _directory) = live_language()?;
        let (writer, control) = controlled_writer();
        let mut persistence =
            PreferencePersistence::new(None, Some(AppearancePreferencesWriter { writer }));
        let appearance = control;
        persistence.install_language_writer(language);
        assert!(!persistence.required_acknowledgments_complete());
        assert!(persistence.submit_columns(default_column_states()).is_err());
        assert!(!persistence.required_acknowledgments_complete());
        appearance.release.send(())?;
        persistence.shutdown_and_join(default_column_states(), UiAppearance::default());

        let (language, _wakes, _directory) = live_language()?;
        let mut fixture = controlled_persistence();
        let persistence = &mut fixture.persistence;
        persistence.install_language_writer(language);
        fixture.column.release.send(())?;
        let deadline = Instant::now() + Duration::from_secs(5);
        while !persistence
            .columns
            .as_ref()
            .is_some_and(PreferencesWriter::is_finished)
        {
            assert!(Instant::now() < deadline, "column writer did not stop");
            thread::sleep(Duration::from_millis(1));
        }
        assert!(!persistence.required_acknowledgments_complete());
        fixture.appearance.release.send(())?;
        persistence.shutdown_and_join(default_column_states(), UiAppearance::default());
        Ok(())
    }

    #[test]
    fn idle_language_failure_needs_a_later_drained_success()
    -> Result<(), Box<dyn std::error::Error>> {
        let (language, language_wakes, directory) = live_language()?;
        let mut fixture = controlled_persistence();
        let persistence = &mut fixture.persistence;
        let path = directory.path().join("language");
        std::fs::create_dir(&path)?;
        persistence.install_language_writer(language);
        persistence.submit_language(LanguagePreference::English)?;
        language_wakes.recv_timeout(Duration::from_secs(5))?;
        persistence.drain(false);
        assert!(!persistence.required_acknowledgments_complete());

        std::fs::remove_dir(&path)?;
        persistence.submit_language(LanguagePreference::Japanese)?;
        language_wakes.recv_timeout(Duration::from_secs(5))?;
        assert!(!persistence.required_acknowledgments_complete());
        persistence.drain(false);
        assert!(persistence.required_acknowledgments_complete());
        fixture.column.release.send(())?;
        fixture.appearance.release.send(())?;
        persistence.shutdown_and_join(default_column_states(), UiAppearance::default());
        Ok(())
    }

    #[test]
    fn idle_acknowledgments_reject_failed_submission_and_saturated_generation()
    -> Result<(), Box<dyn std::error::Error>> {
        let (language, _language_wakes, _directory) = live_language()?;
        let mut fixture = controlled_persistence();
        let persistence = &mut fixture.persistence;
        persistence.install_language_writer(language);
        assert!(persistence.required_acknowledgments_complete());
        persistence
            .columns
            .as_mut()
            .ok_or_else(|| std::io::Error::other("controlled column writer is missing"))?
            .shutdown_with(default_column_states())?;
        assert!(persistence.submit_columns(default_column_states()).is_err());
        assert!(!persistence.required_acknowledgments_complete());
        fixture.column.release.send(())?;
        fixture.appearance.release.send(())?;
        persistence.shutdown_and_join(default_column_states(), UiAppearance::default());

        let (language, _language_wakes, _directory) = live_language()?;
        let mut fixture = controlled_persistence();
        let persistence = &mut fixture.persistence;
        persistence
            .columns
            .as_mut()
            .ok_or_else(|| io::Error::other("missing column writer"))?
            .writer
            .next_generation = u64::MAX - 1;
        persistence.install_language_writer(language);
        persistence.submit_columns(default_column_states())?;
        fixture.column.events.send(PreferenceWriteEvent::Saved {
            generation: u64::MAX,
        })?;
        persistence.drain(false);
        assert!(!persistence.required_acknowledgments_complete());
        fixture.column.release.send(())?;
        fixture.appearance.release.send(())?;
        persistence.shutdown_and_join(default_column_states(), UiAppearance::default());
        Ok(())
    }

    #[test]
    fn interleaved_failures_and_stale_successes_remain_independent()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut fixture = controlled_persistence();
        let persistence = &mut fixture.persistence;
        fixture.column.events.send(PreferenceWriteEvent::Failed {
            generation: 2,
            error: "column failure".to_owned(),
        })?;
        fixture
            .appearance
            .events
            .send(PreferenceWriteEvent::Failed {
                generation: 5,
                error: "appearance failure".to_owned(),
            })?;
        assert_eq!(
            persistence.drain(false),
            [
                "열 표시 설정을 저장하지 못했습니다. 현재 작업에는 영향이 없습니다: column failure",
                "모양 설정을 저장하지 못했습니다. 현재 작업에는 영향이 없습니다: appearance failure",
            ]
        );
        fixture
            .column
            .events
            .send(PreferenceWriteEvent::Saved { generation: 1 })?;
        fixture
            .appearance
            .events
            .send(PreferenceWriteEvent::Saved { generation: 4 })?;
        assert!(persistence.drain(false).is_empty());
        fixture
            .column
            .events
            .send(PreferenceWriteEvent::Saved { generation: 2 })?;
        assert_eq!(
            persistence.drain(false),
            ["열 표시 설정을 다시 저장했습니다."]
        );
        fixture
            .appearance
            .events
            .send(PreferenceWriteEvent::Saved { generation: 6 })?;
        assert_eq!(persistence.drain(false), ["모양 설정을 다시 저장했습니다."]);
        fixture
            .column
            .events
            .send(PreferenceWriteEvent::Saved { generation: 3 })?;
        assert!(persistence.drain(false).is_empty());
        fixture.column.release.send(())?;
        fixture.appearance.release.send(())?;
        Ok(())
    }

    #[test]
    fn close_suppresses_notices_and_waits_for_both_terminal_handoffs()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut fixture = controlled_persistence();
        let persistence = &mut fixture.persistence;
        assert!(!persistence.is_joined());
        assert!(!persistence.finish_if_ready());
        fixture.column.events.send(PreferenceWriteEvent::Failed {
            generation: 2,
            error: "suppressed".to_owned(),
        })?;
        assert!(persistence.drain(true).is_empty());
        fixture
            .column
            .events
            .send(PreferenceWriteEvent::Saved { generation: 2 })?;
        assert_eq!(
            persistence.drain(false),
            ["열 표시 설정을 다시 저장했습니다."]
        );
        fixture.column.events.send(PreferenceWriteEvent::Stopped)?;
        assert!(!persistence.finish_if_ready());
        assert!(!persistence.is_joined());
        fixture
            .appearance
            .events
            .send(PreferenceWriteEvent::Panicked)?;
        assert!(persistence.drain(true).is_empty());
        fixture.column.release.send(())?;
        fixture.appearance.release.send(())?;
        assert!(persistence.finish_if_ready());
        assert!(persistence.is_joined());
        assert!(persistence.finish_if_ready());
        Ok(())
    }

    #[test]
    fn absent_or_failed_column_writer_does_not_skip_final_appearance_flush()
    -> Result<(), Box<dyn std::error::Error>> {
        for absent in [true, false] {
            let directory = tempfile::tempdir()?;
            let column_path = directory.path().join("ui-columns-v1");
            let appearance_path = directory.path().join("ui-appearance-v1");
            let columns = if absent {
                None
            } else {
                Some(PreferencesWriter::spawn_with(
                    column_path,
                    || {},
                    Arc::new(|_, _| {
                        Err(io::Error::new(
                            io::ErrorKind::PermissionDenied,
                            "blocked columns",
                        ))
                    }),
                )?)
            };
            let appearance = AppearancePreferencesWriter::spawn(appearance_path.clone(), || {})?;
            let mut persistence = PreferencePersistence::new(columns, Some(appearance));
            assert_eq!(
                persistence.submit_columns(default_column_states()).is_err(),
                absent
            );
            persistence.submit_appearance(UiAppearance::default())?;
            let final_appearance = UiAppearance {
                theme: crate::AppThemeMode::Dark,
                ..UiAppearance::default()
            };
            assert!(
                persistence
                    .shutdown(default_column_states(), final_appearance)
                    .is_empty()
            );
            persistence.shutdown_and_join(default_column_states(), final_appearance);
            assert!(persistence.is_joined());
            assert_eq!(
                load_appearance_or_default(&appearance_path).appearance,
                final_appearance
            );
        }
        Ok(())
    }

    #[test]
    fn polling_without_wakes_drains_and_joins_final_snapshots()
    -> Result<(), Box<dyn std::error::Error>> {
        let directory = tempfile::tempdir()?;
        let column_path = directory.path().join("ui-columns-v1");
        let appearance_path = directory.path().join("ui-appearance-v1");
        let columns = PreferencesWriter::spawn(column_path.clone(), || {})?;
        let appearance = AppearancePreferencesWriter::spawn(appearance_path.clone(), || {})?;
        let mut persistence = PreferencePersistence::new(Some(columns), Some(appearance));
        persistence.submit_columns(default_column_states())?;
        let mut final_columns = default_column_states();
        final_columns[5].set_visible(true);
        let final_appearance = UiAppearance {
            theme: crate::AppThemeMode::Dark,
            ..UiAppearance::default()
        };
        assert!(
            persistence
                .shutdown(final_columns, final_appearance)
                .is_empty()
        );
        let deadline = Instant::now() + Duration::from_secs(5);
        while !persistence.finish_if_ready() {
            assert!(
                Instant::now() < deadline,
                "poll-only close did not become ready"
            );
            thread::sleep(Duration::from_millis(1));
        }
        assert!(persistence.is_joined());
        assert_eq!(
            load_or_default(&column_path, default_column_states()).columns,
            final_columns
        );
        assert_eq!(
            load_appearance_or_default(&appearance_path).appearance,
            final_appearance
        );
        Ok(())
    }

    #[test]
    fn shutdown_request_failure_does_not_skip_the_other_final_snapshot()
    -> Result<(), Box<dyn std::error::Error>> {
        let directory = tempfile::tempdir()?;
        let mut columns = PreferencesWriter::spawn(directory.path().join("ui-columns-v1"), || {})?;
        columns
            .join()
            .map_err(|_| io::Error::other("column writer panicked"))?;
        let appearance_path = directory.path().join("ui-appearance-v1");
        let appearance = AppearancePreferencesWriter::spawn(appearance_path.clone(), || {})?;
        let mut persistence = PreferencePersistence::new(Some(columns), Some(appearance));
        let final_appearance = UiAppearance {
            theme: crate::AppThemeMode::Dark,
            ..UiAppearance::default()
        };
        assert_eq!(
            persistence.shutdown(default_column_states(), final_appearance),
            [
                "종료 전 열 표시 설정을 저장하도록 요청하지 못했습니다: column preference writer has stopped",
            ]
        );
        persistence.shutdown_and_join(default_column_states(), final_appearance);
        assert!(persistence.is_joined());
        assert_eq!(
            load_appearance_or_default(&appearance_path).appearance,
            final_appearance
        );
        Ok(())
    }

    #[test]
    fn terminal_before_thread_exit_is_ready_to_join_but_never_joined_early()
    -> Result<(), Box<dyn std::error::Error>> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("ui-columns-v1");
        let wakes = Arc::new(AtomicUsize::new(0));
        let worker_wakes = Arc::clone(&wakes);
        let (terminal, observed_terminal) = mpsc::channel();
        let (gate, wait) = super::super::writer_gate();
        let columns = PreferencesWriter::spawn(path, move || {
            if worker_wakes.fetch_add(1, Ordering::AcqRel) == 1 {
                let _sent = terminal.send(());
                let _released = wait();
            }
        })?;
        let mut persistence = PreferencePersistence::new(Some(columns), None);
        thread::scope(|scope| -> Result<(), Box<dyn std::error::Error>> {
            // Release before scope exit joins the finisher, even on early return.
            let release = gate;
            assert!(
                persistence
                    .shutdown(default_column_states(), UiAppearance::default())
                    .is_empty()
            );
            observed_terminal.recv_timeout(Duration::from_secs(5))?;
            let (done, completed) = mpsc::channel();
            let (started, started_finishing) = mpsc::channel();
            let persistence = &mut persistence;
            let finisher = scope.spawn(move || {
                let _sent = started.send(());
                let ready = persistence.finish_if_ready();
                let _sent = done.send(ready);
                ready
            });
            started_finishing.recv_timeout(Duration::from_secs(5))?;
            assert!(matches!(
                completed.recv_timeout(Duration::from_millis(20)),
                Err(mpsc::RecvTimeoutError::Timeout)
            ));
            release.send(())?;
            let ready = finisher
                .join()
                .map_err(|_| io::Error::other("finisher panicked"))?;
            assert!(ready);
            Ok(())
        })?;
        assert!(persistence.is_joined());
        Ok(())
    }
}
