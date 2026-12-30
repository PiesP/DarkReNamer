use crate::ADD_FILES;
use crate::APPEARANCE_ADVANCED;
use crate::APPLY;
use crate::CLEAR_LIST;
use crate::CLEAR_NAME;
use crate::COPY_NAMES;
use crate::COPY_PATHS;
use crate::CommandOutcome;
use crate::DELETE_DELIMITED;
use crate::DELETE_POSITION;
use crate::DELETE_SELECTED_COMMAND;
use crate::EXIT_COMMAND;
use crate::EXT_ADD;
use crate::EXT_DELETE;
use crate::EXT_REPLACE;
use crate::IMPORT_NAMES;
use crate::IMPORT_PATHS;
use crate::KEEP_DIGITS;
use crate::LegacyShortcutModifiers;
use crate::LegacyVirtualKey;
use crate::MANUAL_CHANGE;
use crate::MOVE_DOWN;
use crate::MOVE_UP;
use crate::PAD_DIGITS;
use crate::PARENT_PREFIX;
use crate::PARENT_SUFFIX;
use crate::PREFIX;
use crate::PREVIEW_DETAILS;
use crate::REDO_PROPOSAL;
use crate::REPLACE;
use crate::RESET;
use crate::RESET_PATH;
use crate::SAVE_NAMES;
use crate::SAVE_PATHS;
use crate::SEQUENCE;
use crate::SHOW_CREATED;
use crate::SHOW_FULL_PATH;
use crate::SHOW_MODIFIED;
use crate::SHOW_SIZE;
use crate::SORT;
use crate::SUFFIX;
use crate::THEME_DARK;
use crate::THEME_LIGHT;
use crate::THEME_SYSTEM;
use crate::UNDO_PROPOSAL;
use crate::UNIFY_PATH;
use crate::UiEffect;
use crate::VERSION;
use crate::admission::MAX_ADMITTED_SOURCES;
use crate::admission::PathBudget;
use crate::admission::PathBudgetReservation;
use crate::admission::bounded_import_lines;
use crate::appearance_after_theme_command;
use crate::appearance_command_allowed;
use crate::changed_move_rows;
use crate::command_effect_fits_policy;
use crate::command_ui_spec;
use crate::focus_after_delete;
use crate::focus_after_move;
use crate::i18n::LanguagePreference;
use crate::i18n::native_ui;
use crate::i18n::native_ui::Text;
use crate::legacy_command_shortcuts;
use crate::preview_item_details;
use crate::prompt_preview::{
    PromptPreviewConfig, PromptPreviewKind, parse_legacy_atoi, sequence_mode,
};
use crate::proposal_history::{
    HistoryApplyError, HistoryStepOutcome, snapshot_destination_parents_for_history,
    snapshot_proposed_names_for_history,
};
use crate::rename::ModelRevision;
use crate::rename::WindowsRenameBackend;
use darknamer_core::LegacyInputError;
use darknamer_core::LegacyList;
use darknamer_core::LegacyListItem;
use darknamer_core::LegacySortMode;
use darknamer_core::LegacyText;
use darknamer_core::ProposalMutationError;
use darknamer_core::SortSemantics;
use std::cell::Cell;
use std::io;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;

#[cfg(test)]
pub(super) mod runtime_sort_profile {
    use std::cell::Cell;

    #[derive(Clone, Copy, Default)]
    pub(in crate::windows) struct Counters {
        pub(in crate::windows) snapshot_ns: u128,
        pub(in crate::windows) sort_inclusive_ns: u128,
        pub(in crate::windows) compare_nested_ns: u128,
        pub(in crate::windows) comparisons: usize,
        pub(in crate::windows) token_remap_ns: u128,
        pub(in crate::windows) native_refresh_ns: u128,
        pub(in crate::windows) selection_restore_ns: u128,
        pub(in crate::windows) post_controls_ns: u128,
    }

    thread_local! {
        static ACTIVE: Cell<Option<Counters>> = const { Cell::new(None) };
    }

    pub(super) fn begin() {
        ACTIVE.with(|active| {
            assert!(active.get().is_none(), "nested runtime sort diagnostic");
            active.set(Some(Counters::default()));
        });
    }

    pub(super) fn record(update: impl FnOnce(&mut Counters)) {
        ACTIVE.with(|active| {
            if let Some(mut counters) = active.get() {
                update(&mut counters);
                active.set(Some(counters));
            }
        });
    }

    pub(super) fn finish() -> Counters {
        ACTIVE.with(|active| {
            let counters = active.take();
            assert!(counters.is_some(), "runtime sort diagnostic is active");
            counters.unwrap_or_default()
        })
    }
}

use super::import_trace::READ_OWNER_ACCEPTED;
use super::list_view::set_list_sort_mode;
use super::{
    AppState, AppearanceDialogPlatform, DISCARD_STAGED_JOURNAL, EXPORT_RECOVERY_JOURNAL,
    GuiAcceptanceClock, ImportFeedbackPhase, ImportKind, PreparedAppearanceAction,
    PreparedDiscardTaskDialog, PreparedFileDialogKind, PreparedFileDialogSelection,
    PreparedRecoveryExport, PreparedTaskDialogSpec, PreparedTextDetails, PromptAppearance,
    PromptChoices, PromptResult, PromptSpec, SHOW_RECOVERY_STATUS, admit_paths, apply_changes,
    apply_native_appearance_nonblocking, arrange, compare_windows, copy_clipboard_or_report,
    destination_parent_mutation_error_message, finalize_admission_start,
    finalize_admission_start_failure, legacy_path, message, prepare_appearance_dialog,
    prepare_discard_staged_journal, prepare_recovery_export, prompt_input_or_report,
    proposal_mutation_error_message, refresh_all_rows, refresh_changed_rows, refresh_proposal_rows,
    report_admission_start_error, request_window_close, run_prepared_appearance_action,
    run_prepared_discard_task_dialog, run_prepared_recovery_export, show_recovery_status,
    start_import_worker, text_details, try_app_state, try_finish_window_close,
    update_column_visibility, update_controls, update_primary_column_widths,
    write_legacy_text_to_target,
};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::Controls::LVIS_FOCUSED;
use windows_sys::Win32::UI::Controls::LVIS_SELECTED;
use windows_sys::Win32::UI::Controls::LVITEMW;
use windows_sys::Win32::UI::Controls::LVM_ENSUREVISIBLE;
use windows_sys::Win32::UI::Controls::LVM_GETNEXTITEM;
use windows_sys::Win32::UI::Controls::LVM_SETITEMSTATE;
use windows_sys::Win32::UI::Controls::LVNI_FOCUSED;
use windows_sys::Win32::UI::Controls::LVNI_SELECTED;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_DELETE;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_DOWN;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_F2;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_OEM_COMMA;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_OEM_PERIOD;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_UP;
use windows_sys::Win32::UI::WindowsAndMessaging::ACCEL;
use windows_sys::Win32::UI::WindowsAndMessaging::CreateAcceleratorTableW;
use windows_sys::Win32::UI::WindowsAndMessaging::DestroyAcceleratorTable;
use windows_sys::Win32::UI::WindowsAndMessaging::FALT;
use windows_sys::Win32::UI::WindowsAndMessaging::FCONTROL;
use windows_sys::Win32::UI::WindowsAndMessaging::FSHIFT;
use windows_sys::Win32::UI::WindowsAndMessaging::FVIRTKEY;
use windows_sys::Win32::UI::WindowsAndMessaging::HACCEL;
use windows_sys::Win32::UI::WindowsAndMessaging::IsWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::MSG;
use windows_sys::Win32::UI::WindowsAndMessaging::SendMessageW;
use windows_sys::Win32::UI::WindowsAndMessaging::TranslateAcceleratorW;

pub(super) struct AcceleratorTable(HACCEL);

impl AcceleratorTable {
    pub(super) fn create() -> io::Result<Self> {
        let entries = native_accelerator_entries();
        let count = i32::try_from(entries.len())
            .map_err(|_| io::Error::other("too many native accelerators"))?;
        // SAFETY: entries is contiguous initialized ACCEL storage retained for
        // the complete synchronous CreateAcceleratorTableW call.
        let handle = unsafe { CreateAcceleratorTableW(entries.as_ptr(), count) };
        if handle.is_null() {
            Err(io::Error::last_os_error())
        } else {
            Ok(Self(handle))
        }
    }

    pub(super) fn translate(&self, window: HWND, message: &MSG) -> bool {
        // TranslateAcceleratorW provides the standard key-down command path;
        // only the catalog's intentional legacy command mappings are retained.
        // SAFETY: self owns a live accelerator table, window is the live main
        // HWND, and message is initialized MSG storage from GetMessageW.
        unsafe { TranslateAcceleratorW(window, self.0, message) != 0 }
    }
}

impl Drop for AcceleratorTable {
    fn drop(&mut self) {
        // SAFETY: this RAII owner destroys its non-null HACCEL exactly once and
        // no TranslateAcceleratorW call can outlive the UI-thread owner.
        unsafe { DestroyAcceleratorTable(self.0) };
    }
}

fn native_accelerator_entries() -> Vec<ACCEL> {
    let mut entries = legacy_command_shortcuts()
        .map(|spec| ACCEL {
            fVirt: FVIRTKEY
                | match spec.shortcut.modifiers {
                    LegacyShortcutModifiers::None => 0,
                    LegacyShortcutModifiers::Alt => FALT,
                    LegacyShortcutModifiers::Control => FCONTROL,
                    LegacyShortcutModifiers::ControlShift => FCONTROL | FSHIFT,
                },
            key: match spec.shortcut.virtual_key {
                LegacyVirtualKey::Character(key) => key,
                LegacyVirtualKey::Delete => VK_DELETE,
                LegacyVirtualKey::Escape => VK_ESCAPE,
                LegacyVirtualKey::F2 => VK_F2,
                LegacyVirtualKey::Up => VK_UP,
                LegacyVirtualKey::Down => VK_DOWN,
                LegacyVirtualKey::OemComma => VK_OEM_COMMA,
                LegacyVirtualKey::OemPeriod => VK_OEM_PERIOD,
            },
            cmd: spec.command,
        })
        .collect::<Vec<_>>();
    entries.push(ACCEL {
        fVirt: FVIRTKEY | FCONTROL,
        key: u16::from(b'Z'),
        cmd: UNDO_PROPOSAL,
    });
    entries.push(ACCEL {
        fVirt: FVIRTKEY | FCONTROL,
        key: u16::from(b'Y'),
        cmd: REDO_PROPOSAL,
    });
    entries
}

#[cfg(test)]
mod accelerator_tests {
    use super::*;

    #[test]
    fn native_accelerators_keep_only_the_explicit_remaining_bindings() {
        let entries = native_accelerator_entries();
        assert_eq!(entries.len(), legacy_command_shortcuts().count() + 2);
        let exact = |command| entries.iter().find(|entry| entry.cmd == command).copied();
        assert!(exact(SORT).is_none());
        assert!(exact(COPY_NAMES).is_none());
        assert!(exact(SAVE_NAMES).is_none());
        assert!(exact(IMPORT_NAMES).is_none());
        assert!(exact(RESET).is_none());
        assert!(exact(EXIT_COMMAND).is_none());
        assert_eq!(
            exact(UNDO_PROPOSAL).map(|entry| (entry.fVirt, entry.key)),
            Some((FVIRTKEY | FCONTROL, u16::from(b'Z')))
        );
        assert_eq!(
            exact(REDO_PROPOSAL).map(|entry| (entry.fVirt, entry.key)),
            Some((FVIRTKEY | FCONTROL, u16::from(b'Y')))
        );
        assert_eq!(
            exact(DELETE_SELECTED_COMMAND).map(|entry| (entry.fVirt, entry.key)),
            Some((FVIRTKEY, VK_DELETE))
        );
        assert_eq!(
            exact(MANUAL_CHANGE).map(|entry| (entry.fVirt, entry.key)),
            Some((FVIRTKEY, VK_F2))
        );
        assert_eq!(
            exact(MOVE_UP).map(|entry| (entry.fVirt, entry.key)),
            Some((FVIRTKEY | FALT, VK_UP))
        );
        assert_eq!(
            exact(MOVE_DOWN).map(|entry| (entry.fVirt, entry.key)),
            Some((FVIRTKEY | FALT, VK_DOWN))
        );
        let mut bindings = entries
            .iter()
            .map(|entry| (entry.fVirt, entry.key))
            .collect::<Vec<_>>();
        bindings.sort_unstable();
        bindings.dedup();
        assert_eq!(bindings.len(), entries.len());
    }

    #[test]
    fn programmatic_list_update_deferral_is_scoped_and_nestable() {
        assert!(!programmatic_list_update_active());
        let outer = ProgrammaticListUpdateGuard::begin();
        assert!(programmatic_list_update_active());
        {
            let _inner = ProgrammaticListUpdateGuard::begin();
            assert!(programmatic_list_update_active());
        }
        assert!(programmatic_list_update_active());
        drop(outer);
        assert!(!programmatic_list_update_active());
    }

    #[test]
    fn deferred_completion_requires_the_same_session_revision_and_unlocked_state() {
        let revision = ModelRevision::new(7);
        assert!(deferred_result_can_apply(
            Some(3),
            3,
            PromptCompletionLocks::default(),
            revision,
            revision,
        ));
        for blocked in [
            deferred_result_can_apply(
                Some(4),
                3,
                PromptCompletionLocks::default(),
                revision,
                revision,
            ),
            deferred_result_can_apply(
                None,
                3,
                PromptCompletionLocks::default(),
                revision,
                revision,
            ),
            deferred_result_can_apply(
                Some(3),
                3,
                PromptCompletionLocks {
                    close_pending: true,
                    ..PromptCompletionLocks::default()
                },
                revision,
                revision,
            ),
            deferred_result_can_apply(
                Some(3),
                3,
                PromptCompletionLocks {
                    read_only_locked: true,
                    ..PromptCompletionLocks::default()
                },
                revision,
                revision,
            ),
            deferred_result_can_apply(
                Some(3),
                3,
                PromptCompletionLocks {
                    mutation_locked: true,
                    ..PromptCompletionLocks::default()
                },
                revision,
                revision,
            ),
            deferred_result_can_apply(
                Some(3),
                3,
                PromptCompletionLocks {
                    worker_active: true,
                    ..PromptCompletionLocks::default()
                },
                revision,
                revision,
            ),
            deferred_result_can_apply(
                Some(3),
                3,
                PromptCompletionLocks::default(),
                ModelRevision::new(8),
                revision,
            ),
        ] {
            assert!(!blocked);
        }
    }

    #[test]
    fn file_dialog_completion_cleans_matching_sessions_and_rejects_stale_state() {
        let revision = ModelRevision::new(7);
        let mut active = Some(3);
        assert_eq!(
            take_file_dialog_session(
                &mut active,
                3,
                FileDialogCompletion::Accept,
                PromptCompletionLocks::default(),
                revision,
                revision,
            ),
            FileDialogSessionDisposition::Accepted,
        );
        assert_eq!(active, None);

        for locks in [
            PromptCompletionLocks {
                close_pending: true,
                ..PromptCompletionLocks::default()
            },
            PromptCompletionLocks {
                read_only_locked: true,
                ..PromptCompletionLocks::default()
            },
            PromptCompletionLocks {
                mutation_locked: true,
                ..PromptCompletionLocks::default()
            },
            PromptCompletionLocks {
                worker_active: true,
                ..PromptCompletionLocks::default()
            },
        ] {
            let mut active = Some(3);
            assert_eq!(
                take_file_dialog_session(
                    &mut active,
                    3,
                    FileDialogCompletion::Accept,
                    locks,
                    revision,
                    revision,
                ),
                FileDialogSessionDisposition::Rejected,
            );
            assert_eq!(active, None);
        }

        let mut stale_revision = Some(3);
        assert_eq!(
            take_file_dialog_session(
                &mut stale_revision,
                3,
                FileDialogCompletion::Accept,
                PromptCompletionLocks::default(),
                ModelRevision::new(8),
                revision,
            ),
            FileDialogSessionDisposition::Rejected,
        );
        assert_eq!(stale_revision, None);

        let mut cancelled = Some(3);
        assert_eq!(
            take_file_dialog_session(
                &mut cancelled,
                3,
                FileDialogCompletion::Cancel,
                PromptCompletionLocks {
                    close_pending: true,
                    read_only_locked: true,
                    mutation_locked: true,
                    worker_active: true,
                },
                ModelRevision::new(8),
                revision,
            ),
            FileDialogSessionDisposition::Cancelled,
        );
        assert_eq!(cancelled, None);

        for mut active in [None, Some(4)] {
            let before = active;
            assert_eq!(
                take_file_dialog_session(
                    &mut active,
                    3,
                    FileDialogCompletion::Accept,
                    PromptCompletionLocks::default(),
                    revision,
                    revision,
                ),
                FileDialogSessionDisposition::Missing,
            );
            assert_eq!(active, before);
        }
    }
}

fn next_list_index(list: HWND, after: i32, state: u32) -> Option<i32> {
    if list.is_null() {
        return None;
    }
    // SAFETY: LVM_GETNEXTITEM carries only an index and a state mask, no pointers.
    // A failed message can return zero. Never enumerate the same row twice.
    let index =
        unsafe { SendMessageW(list, LVM_GETNEXTITEM, after as usize, state as isize) } as i32;
    (index > after).then_some(index)
}

pub(super) fn selected_indices(list: HWND) -> Vec<usize> {
    let mut indices = Vec::new();
    let mut after = -1;
    while let Some(index) = next_list_index(list, after, LVNI_SELECTED) {
        indices.push(index as usize);
        after = index;
    }
    indices
}

thread_local! {
    static PROGRAMMATIC_LIST_UPDATE_DEPTH: Cell<u32> = const { Cell::new(0) };
}

pub(super) struct ProgrammaticListUpdateGuard;

impl ProgrammaticListUpdateGuard {
    pub(super) fn begin() -> Self {
        PROGRAMMATIC_LIST_UPDATE_DEPTH.with(|depth| depth.set(depth.get().saturating_add(1)));
        Self
    }
}

impl Drop for ProgrammaticListUpdateGuard {
    fn drop(&mut self) {
        PROGRAMMATIC_LIST_UPDATE_DEPTH.with(|depth| depth.set(depth.get().saturating_sub(1)));
    }
}

pub(super) fn programmatic_list_update_active() -> bool {
    PROGRAMMATIC_LIST_UPDATE_DEPTH.with(|depth| depth.get() != 0)
}

pub(super) fn select_rows(list: HWND, rows: &[usize]) {
    select_rows_with_focus(list, rows, rows.first().copied());
}

pub(super) fn focused_index(list: HWND) -> Option<usize> {
    next_list_index(list, -1, LVNI_FOCUSED).map(|row| row as usize)
}

pub(super) fn select_rows_with_focus(list: HWND, rows: &[usize], focused: Option<usize>) {
    let _selection_guard = ProgrammaticListUpdateGuard::begin();
    for row in rows {
        let mut item = LVITEMW {
            stateMask: LVIS_SELECTED,
            state: LVIS_SELECTED,
            ..LVITEMW::default()
        };
        // SAFETY: list is live and item is writable LVITEMW storage retained until
        // synchronous LVM_SETITEMSTATE returns.
        unsafe {
            SendMessageW(
                list,
                LVM_SETITEMSTATE,
                *row,
                (&mut item as *mut LVITEMW) as isize,
            );
        }
    }
    super::list_view::restore_item_focus(list, focused);
    if let Some(row) = rows.first() {
        // SAFETY: list is live and LVM_ENSUREVISIBLE carries only the validated
        // row index, with no pointer payload.
        unsafe { SendMessageW(list, LVM_ENSUREVISIBLE, *row, 0) };
    }
}

pub(super) struct PreparedPrompt {
    session_id: u64,
    expected_revision: ModelRevision,
    appearance: PromptAppearance,
    spec: PromptSpec,
    continuation: PromptContinuation,
}

pub(super) enum PreparedCommandAction {
    Prompt(PreparedPrompt),
    FileDialog(PreparedFileDialog),
    TaskDialog(PreparedDiscardTaskDialog),
    RecoveryExport(PreparedRecoveryExport),
    Appearance(PreparedAppearanceAction),
    PreviewDetails(PreparedPreviewDetails),
}

pub(super) struct PreparedPreviewDetails {
    pub(super) session: PreparedTaskDialogSession,
    pub(super) details: PreparedTextDetails,
}

#[derive(Clone, Copy)]
pub(super) struct PreparedTaskDialogSession {
    pub(super) session_id: u64,
    pub(super) expected_revision: ModelRevision,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum PreparedTaskDialogPolicy {
    Mutable,
    RecoveryLocked,
    RecoveryAllowed,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum PreparedTaskDialogDisposition {
    Accepted,
    Closed,
    Rejected,
    Missing,
}

pub(super) fn begin_prepared_task_dialog(
    state: &mut AppState,
) -> Option<PreparedTaskDialogSession> {
    if state.active_prompt.is_some() || state.confirmation_pending {
        return None;
    }
    state.next_prompt_id = state.next_prompt_id.wrapping_add(1).max(1);
    let session = PreparedTaskDialogSession {
        session_id: state.next_prompt_id,
        expected_revision: state.revision(),
    };
    state.active_prompt = Some(session.session_id);
    state.mutation_locked = true;
    state.confirmation_pending = true;
    Some(session)
}

pub(super) fn take_prepared_task_dialog(
    state: &mut AppState,
    session: PreparedTaskDialogSession,
    policy: PreparedTaskDialogPolicy,
) -> PreparedTaskDialogDisposition {
    if state.active_prompt != Some(session.session_id) {
        return PreparedTaskDialogDisposition::Missing;
    }
    let activity = state.worker_activity();
    let policy_matches = match policy {
        PreparedTaskDialogPolicy::Mutable => !state.read_only_locked(),
        PreparedTaskDialogPolicy::RecoveryLocked => state.read_only_locked(),
        PreparedTaskDialogPolicy::RecoveryAllowed => true,
    };
    let current = state.confirmation_pending
        && state.mutation_locked
        && !activity.admission
        && !activity.import
        && !activity.plan
        && !activity.apply
        && state.revision() == session.expected_revision
        && policy_matches;
    let closing = state.close_pending;
    let worker_active = activity.admission || activity.import || activity.plan || activity.apply;
    state.active_prompt = None;
    state.confirmation_pending = false;
    state.mutation_locked = closing || worker_active;
    if closing {
        PreparedTaskDialogDisposition::Closed
    } else if current {
        PreparedTaskDialogDisposition::Accepted
    } else {
        PreparedTaskDialogDisposition::Rejected
    }
}

#[derive(Clone, Copy)]
struct PreparedFileDialogSession {
    owner: HWND,
    session_id: u64,
    expected_revision: ModelRevision,
}

pub(super) struct PreparedFileDialog {
    session: PreparedFileDialogSession,
    kind: PreparedFileDialogKind,
}

impl PreparedFileDialog {
    pub(super) fn new(
        owner: HWND,
        session_id: u64,
        expected_revision: ModelRevision,
        kind: PreparedFileDialogKind,
    ) -> Self {
        Self {
            session: PreparedFileDialogSession {
                owner,
                session_id,
                expected_revision,
            },
            kind,
        }
    }
}

enum PromptContinuation {
    ManualChange { row: usize },
    Replace,
    Prefix,
    Suffix,
    ExtensionAdd,
    ExtensionReplace,
    PadDigits,
    Sequence,
    DeletePosition,
    DeleteDelimited,
    Sort,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
struct PromptCompletionLocks {
    close_pending: bool,
    read_only_locked: bool,
    mutation_locked: bool,
    worker_active: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum FileDialogCompletion {
    Accept,
    Cancel,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum FileDialogSessionDisposition {
    Accepted,
    Cancelled,
    Rejected,
    Missing,
}

pub(super) fn dispatch_command(
    window: HWND,
    state: &mut AppState,
    command: u16,
) -> Option<PreparedCommandAction> {
    if state.active_prompt.is_some() {
        if command == EXIT_COMMAND && state.import_worker.is_some() {
            request_window_close(window, state);
        }
        return None;
    }
    if state.appearance_dialog.is_some() {
        return prepare_appearance_dialog(window, state).map(PreparedCommandAction::Appearance);
    }
    if let Some(preference) = LanguagePreference::from_command(command) {
        state.select_language_preference(preference);
        update_controls(state);
        return None;
    }
    if state.read_only_locked() && !recovery_command_allowed(command) {
        message(
            window,
            Text::DispatchReadOnlyGuidance.get(),
            Text::DispatchReadOnlyTitle.get(),
        );
        return None;
    }
    let activity = state.worker_activity();
    let worker_active = activity.admission || activity.import || activity.plan || activity.apply;
    if state.mutation_locked
        && !matches!(command, VERSION | EXIT_COMMAND)
        && !appearance_command_allowed(command, worker_active)
    {
        message(
            window,
            Text::DispatchMutationGuidance.get(),
            Text::DispatchMutationTitle.get(),
        );
        return None;
    }
    if let Some(prompt) = prepare_prompt_command(state, command) {
        return Some(PreparedCommandAction::Prompt(prompt));
    }
    if let Some(dialog) = prepare_file_dialog_command(window, state, command) {
        return Some(PreparedCommandAction::FileDialog(dialog));
    }
    if command == DISCARD_STAGED_JOURNAL {
        return prepare_discard_staged_journal(window, state)
            .map(PreparedCommandAction::TaskDialog);
    }
    if command == EXPORT_RECOVERY_JOURNAL {
        return prepare_recovery_export(window, state).map(PreparedCommandAction::RecoveryExport);
    }
    if command == APPEARANCE_ADVANCED {
        return prepare_appearance_dialog(window, state).map(PreparedCommandAction::Appearance);
    }
    if command == PREVIEW_DETAILS {
        let selected = selected_indices(state.list_window);
        if !state.preview_details_available(selected.len()) {
            return None;
        }
        let row = selected[0];
        let item = state.model.items().get(row)?;
        let issue = state.preview_issue_cache.issue(row);
        let text = preview_item_details(item, issue);
        let details = PreparedTextDetails {
            caption: Text::DispatchPreviewTitle.get().to_owned(),
            text,
            appearance: state.prompt_appearance(),
        };
        let session = begin_prepared_task_dialog(state)?;
        update_controls(state);
        return Some(PreparedCommandAction::PreviewDetails(
            PreparedPreviewDetails { session, details },
        ));
    }
    let mut selection_restore = None;
    let outcome = match command {
        APPLY => {
            apply_changes(window, state);
            CommandOutcome::ui(UiEffect::None)
        }
        UNDO_PROPOSAL => apply_proposal_history_step(state, false),
        REDO_PROPOSAL => apply_proposal_history_step(state, true),
        RESET => proposal_mutation(state, LegacyList::reset_proposals_changed),
        RESET_PATH => {
            let before = snapshot_destination_parents_for_history(&state.model);
            match state.model.reset_destination_parents() {
                Ok(changed) => {
                    if !changed.is_empty() {
                        state.proposal_history.record_changed_destinations(
                            before,
                            &state.model,
                            &changed,
                        );
                    }
                    model_outcome(state, !changed.is_empty(), UiEffect::AllRowsChanged)
                }
                Err(error) => {
                    state.set_transient_status(destination_parent_mutation_error_message(error));
                    CommandOutcome::ui(UiEffect::None)
                }
            }
        }
        CLEAR_LIST => {
            let changed = state.model.clear();
            if changed {
                state.proposal_history.clear();
            }
            set_list_sort_mode(state, None);
            model_outcome(state, changed, UiEffect::AllRowsChanged)
        }
        DELETE_SELECTED_COMMAND => {
            let mut selection = SelectionRestore::capture(state);
            let changed = state.model.remove_rows(&selection.rows) != 0;
            if changed {
                state.proposal_history.clear();
            }
            if state.model.is_empty() {
                set_list_sort_mode(state, None);
            }
            selection.focused = selection
                .focused
                .and_then(|row| focus_after_delete(row, &selection.rows));
            selection.rows = Box::default();
            selection_restore = Some(selection);
            model_outcome(state, changed, UiEffect::AllRowsChanged)
        }
        MOVE_UP | MOVE_DOWN => {
            let mut selection = SelectionRestore::capture(state);
            let movement = if command == MOVE_UP {
                state.model.move_rows_earlier_changed(&selection.rows)
            } else {
                state.model.move_rows_later_changed(&selection.rows)
            };
            if movement.changed() {
                state.proposal_history.clear();
                set_list_sort_mode(state, None);
                let moved = movement.into_rows();
                let effect = UiEffect::RowsChanged(changed_move_rows(&selection.rows, &moved));
                selection.focused = selection
                    .focused
                    .map(|row| focus_after_move(row, &selection.rows, &moved));
                selection.rows = moved;
                selection_restore = Some(selection);
                model_outcome(state, true, effect)
            } else {
                model_outcome(state, false, UiEffect::None)
            }
        }
        CLEAR_NAME => proposal_mutation(state, |model| Ok(model.clear_name_changed())),
        KEEP_DIGITS => proposal_mutation(state, |model| Ok(model.keep_ascii_digits_changed())),
        EXT_DELETE => proposal_mutation(state, |model| Ok(model.delete_extension_changed())),
        PARENT_PREFIX => proposal_mutation(state, LegacyList::prefix_parent_folder_changed),
        PARENT_SUFFIX => proposal_mutation(state, LegacyList::suffix_parent_folder_changed),
        UNIFY_PATH => {
            message(
                window,
                Text::DispatchTargetFilesOnly.get(),
                Text::DispatchTargetTitle.get(),
            );
            CommandOutcome::ui(UiEffect::None)
        }
        COPY_NAMES => {
            copy_clipboard_or_report(window, &state.model.export_names());
            CommandOutcome::ui(UiEffect::None)
        }
        COPY_PATHS => {
            copy_clipboard_or_report(window, &state.model.export_paths());
            CommandOutcome::ui(UiEffect::None)
        }
        SHOW_FULL_PATH | SHOW_SIZE | SHOW_MODIFIED | SHOW_CREATED => {
            let index = usize::from(command - SHOW_FULL_PATH);
            state.shown_columns[index] = !state.shown_columns[index];
            CommandOutcome::ui(UiEffect::ColumnsChanged(index))
        }
        VERSION => {
            message(window, &super::about_text(), Text::DispatchAboutTitle.get());
            CommandOutcome::ui(UiEffect::None)
        }
        SHOW_RECOVERY_STATUS => {
            show_recovery_status(window, state);
            CommandOutcome::ui(UiEffect::None)
        }
        THEME_SYSTEM | THEME_LIGHT | THEME_DARK => {
            let appearance = appearance_after_theme_command(state.appearance, command)?;
            if appearance == state.appearance {
                CommandOutcome::ui(UiEffect::None)
            } else {
                state.appearance = appearance;
                CommandOutcome::ui(UiEffect::AppearanceChanged)
            }
        }
        EXIT_COMMAND => CommandOutcome::ui(UiEffect::CloseRequested),
        _ => CommandOutcome::ui(UiEffect::None),
    };
    debug_assert!(command_effect_fits_policy(command, &outcome));
    apply_command_outcome(window, state, outcome, selection_restore);
    None
}

struct SelectionRestore {
    rows: Box<[usize]>,
    focused: Option<usize>,
    preview_remapped: bool,
}

impl SelectionRestore {
    fn capture(state: &AppState) -> Self {
        let mut selected = selected_indices(state.list_window);
        selected.retain(|&row| row < state.model.len());
        Self {
            rows: selected.into_boxed_slice(),
            focused: focused_index(state.list_window).filter(|&row| row < state.model.len()),
            preview_remapped: false,
        }
    }

    fn remap_sort(&mut self, order: &[usize]) {
        if self.rows.is_empty() && self.focused.is_none() {
            return;
        }
        // Keep selection order: the first selected item is scrolled into view.
        let mut destinations = vec![0; order.len()];
        for (destination, &original) in order.iter().enumerate() {
            destinations[original] = destination;
        }
        for row in &mut self.rows {
            *row = destinations[*row];
        }
        self.focused = self.focused.map(|row| destinations[row]);
    }
}

fn model_outcome(state: &mut AppState, changed: bool, effect: UiEffect) -> CommandOutcome {
    state.commit_known_model_change(changed);
    if changed {
        state.set_transient_status(Text::DispatchPreviewOnly.get());
    }
    CommandOutcome::model(changed, effect)
}

fn proposal_outcome(state: &mut AppState, changed: Box<[usize]>) -> CommandOutcome {
    let did_change = !changed.is_empty();
    model_outcome(state, did_change, UiEffect::ProposalRowsChanged(changed))
}

fn proposal_mutation(
    state: &mut AppState,
    mutation: impl FnOnce(&mut LegacyList) -> Result<Box<[usize]>, ProposalMutationError>,
) -> CommandOutcome {
    let before = snapshot_proposed_names_for_history(&state.model);
    match mutation(&mut state.model) {
        Ok(changed) => {
            if !changed.is_empty() {
                state
                    .proposal_history
                    .record_changed_names(before, &state.model, &changed);
            }
            proposal_outcome(state, changed)
        }
        Err(error) => {
            state.set_transient_status(proposal_mutation_error_message(error));
            CommandOutcome::ui(UiEffect::None)
        }
    }
}

fn apply_proposal_history_step(state: &mut AppState, redo: bool) -> CommandOutcome {
    let outcome = if redo {
        state.proposal_history.redo(&mut state.model)
    } else {
        state.proposal_history.undo(&mut state.model)
    };
    let status = if redo {
        Text::DispatchProposalRedone.get()
    } else {
        Text::DispatchProposalUndone.get()
    };
    match outcome {
        HistoryStepOutcome::Empty => CommandOutcome::ui(UiEffect::None),
        HistoryStepOutcome::AppliedNames(changed) => {
            let did_change = !changed.is_empty();
            state.commit_known_model_change(did_change);
            if did_change {
                state.set_transient_status(status);
            }
            CommandOutcome::model(did_change, UiEffect::ProposalRowsChanged(changed))
        }
        HistoryStepOutcome::AppliedDestinations(changed) => {
            let did_change = !changed.is_empty();
            state.commit_known_model_change(did_change);
            if did_change {
                state.set_transient_status(status);
            }
            CommandOutcome::model(did_change, UiEffect::AllRowsChanged)
        }
        HistoryStepOutcome::Rejected(HistoryApplyError::Proposal(error)) => {
            state.set_transient_status(proposal_mutation_error_message(error));
            CommandOutcome::ui(UiEffect::None)
        }
        HistoryStepOutcome::Rejected(HistoryApplyError::Destination(error)) => {
            state.set_transient_status(destination_parent_mutation_error_message(error));
            CommandOutcome::ui(UiEffect::None)
        }
        HistoryStepOutcome::Rejected(HistoryApplyError::Stale) => {
            update_controls(state);
            CommandOutcome::ui(UiEffect::None)
        }
    }
}

fn apply_command_outcome(
    window: HWND,
    state: &mut AppState,
    outcome: CommandOutcome,
    selection: Option<SelectionRestore>,
) {
    match outcome.into_effect() {
        UiEffect::None => {}
        UiEffect::RowsChanged(rows) => {
            refresh_changed_rows(state, &rows);
            restore_selection(state, selection);
            update_controls(state);
        }
        UiEffect::ProposalRowsChanged(rows) => {
            refresh_proposal_rows(state, &rows);
            update_controls(state);
        }
        UiEffect::AllRowsChanged => {
            #[cfg(test)]
            let started = std::time::Instant::now();
            if selection.is_some() {
                clear_selection(state.list_window);
            }
            if selection.as_ref().is_some_and(|s| s.preview_remapped) {
                super::list_view::refresh_all_rows_after_sort(state);
            } else {
                refresh_all_rows(state);
            }
            #[cfg(test)]
            runtime_sort_profile::record(|counters| {
                counters.native_refresh_ns = started.elapsed().as_nanos()
            });
            #[cfg(test)]
            let started = std::time::Instant::now();
            restore_selection(state, selection);
            #[cfg(test)]
            runtime_sort_profile::record(|counters| {
                counters.selection_restore_ns = started.elapsed().as_nanos()
            });
            #[cfg(test)]
            let started = std::time::Instant::now();
            update_controls(state);
            state.set_status_item_count();
            #[cfg(test)]
            runtime_sort_profile::record(|counters| {
                counters.post_controls_ns = started.elapsed().as_nanos()
            });
        }
        UiEffect::ColumnsChanged(index) => {
            update_column_visibility(state, index);
            update_primary_column_widths(state);
            state.persist_column_preferences();
            update_controls(state);
        }
        UiEffect::AppearanceChanged => {
            state.persist_appearance_preferences();
            apply_native_appearance_nonblocking(window, state);
            update_controls(state);
            arrange(window, state);
        }
        UiEffect::CloseRequested => request_window_close(window, state),
    }
}

fn restore_selection(state: &mut AppState, selection: Option<SelectionRestore>) {
    if !state.preview_synchronization.is_synchronized() {
        return;
    }
    let Some(selection) = selection else {
        return;
    };
    clear_selection(state.list_window);
    select_rows_with_focus(state.list_window, &selection.rows, selection.focused);
}

pub(super) const fn recovery_command_allowed(command: u16) -> bool {
    appearance_command_allowed(command, false)
        || matches!(
            command,
            VERSION
                | EXPORT_RECOVERY_JOURNAL
                | DISCARD_STAGED_JOURNAL
                | SHOW_RECOVERY_STATUS
                | EXIT_COMMAND
        )
}

pub(super) fn prompt_spec(
    caption: impl Into<String>,
    title: impl Into<String>,
    label_one: &str,
    label_two: &str,
    value_one: LegacyText,
    value_two: LegacyText,
    choices: Option<PromptChoices>,
) -> PromptSpec {
    PromptSpec {
        caption: caption.into(),
        title: title.into(),
        label_one: label_one.to_owned(),
        label_two: label_two.to_owned(),
        value_one,
        value_two,
        choices,
        preview: None,
    }
}

fn sample_preview_row(state: &AppState) -> Option<usize> {
    let len = state.model.len();
    if len == 0 {
        return None;
    }
    focused_index(state.list_window)
        .filter(|&row| row < len)
        .or_else(|| {
            next_list_index(state.list_window, -1, LVNI_SELECTED)
                .map(|row| row as usize)
                .filter(|&row| row < len)
        })
        .or(Some(0))
}

fn sample_preview(state: &AppState, kind: PromptPreviewKind) -> Option<PromptPreviewConfig> {
    let row = sample_preview_row(state)?;
    let sample = state.model.items().get(row)?.clone();
    Some(PromptPreviewConfig { kind, sample })
}

fn sample_sequence_preview(state: &AppState) -> Option<PromptPreviewConfig> {
    let row = sample_preview_row(state)?;
    let position = state.model.sequence_position_by(row, compare_windows)?;
    Some(PromptPreviewConfig {
        kind: PromptPreviewKind::Sequence(position),
        sample: state.model.items()[row].clone(),
    })
}

fn prompt_caption(command: u16) -> Option<String> {
    let menu_label = command_ui_spec(command)?.localized_menu_label();
    Some(
        menu_label
            .strip_suffix("...")
            .unwrap_or(menu_label)
            .to_owned(),
    )
}

pub(super) fn legacy_atoi(text: &LegacyText) -> i32 {
    parse_legacy_atoi(text)
}

fn prepare_prompt_command(state: &mut AppState, command: u16) -> Option<PreparedPrompt> {
    let caption = prompt_caption(command)?;
    let (spec, continuation) = match command {
        MANUAL_CHANGE => {
            let row = selected_indices(state.list_window).first().copied()?;
            let sample = state.model.items().get(row)?.clone();
            let current = sample.proposed_name().clone();
            (
                prompt_spec(
                    caption,
                    native_ui::prompt_manual_current(&current.to_string_lossy()),
                    Text::PromptNewName.get(),
                    "",
                    current,
                    LegacyText::default(),
                    None,
                )
                .with_preview(Some(PromptPreviewConfig {
                    kind: PromptPreviewKind::ManualChange,
                    sample,
                })),
                PromptContinuation::ManualChange { row },
            )
        }
        REPLACE => (
            prompt_spec(
                caption,
                Text::PromptReplaceExplanation.get(),
                Text::PromptFrom.get(),
                Text::PromptTo.get(),
                LegacyText::default(),
                LegacyText::default(),
                None,
            )
            .with_preview(sample_preview(state, PromptPreviewKind::Replace)),
            PromptContinuation::Replace,
        ),
        PREFIX => (
            prompt_spec(
                caption,
                Text::PromptPrefixExplanation.get(),
                Text::PromptTextToAdd.get(),
                "",
                LegacyText::default(),
                LegacyText::default(),
                None,
            )
            .with_preview(sample_preview(state, PromptPreviewKind::Prefix)),
            PromptContinuation::Prefix,
        ),
        SUFFIX => (
            prompt_spec(
                caption,
                Text::PromptSuffixExplanation.get(),
                Text::PromptTextToAdd.get(),
                "",
                LegacyText::default(),
                LegacyText::default(),
                None,
            )
            .with_preview(sample_preview(state, PromptPreviewKind::Suffix)),
            PromptContinuation::Suffix,
        ),
        EXT_ADD => (
            prompt_spec(
                caption,
                Text::PromptExtensionAddExplanation.get(),
                Text::PromptExtensionToAdd.get(),
                "",
                LegacyText::default(),
                LegacyText::default(),
                None,
            )
            .with_preview(sample_preview(state, PromptPreviewKind::ExtensionAdd)),
            PromptContinuation::ExtensionAdd,
        ),
        EXT_REPLACE => (
            prompt_spec(
                caption,
                Text::PromptExtensionReplaceExplanation.get(),
                Text::PromptReplacementExtension.get(),
                "",
                LegacyText::default(),
                LegacyText::default(),
                None,
            )
            .with_preview(sample_preview(state, PromptPreviewKind::ExtensionReplace)),
            PromptContinuation::ExtensionReplace,
        ),
        PAD_DIGITS => (
            prompt_spec(
                caption,
                Text::PromptPadDigitsExplanation.get(),
                Text::PromptDigits.get(),
                "",
                LegacyText::default(),
                LegacyText::default(),
                Some(PromptChoices {
                    label: Text::PromptPadTarget.get(),
                    items: vec![Text::PromptPadLast.get(), Text::PromptPadFirst.get()],
                }),
            )
            .with_preview(sample_preview(state, PromptPreviewKind::PadDigits)),
            PromptContinuation::PadDigits,
        ),
        SEQUENCE => (
            prompt_spec(
                caption,
                Text::PromptSequenceExplanation.get(),
                Text::PromptDigits.get(),
                Text::PromptStartValue.get(),
                LegacyText::default(),
                LegacyText::default(),
                Some(PromptChoices {
                    label: Text::PromptSequenceMode.get(),
                    items: vec![
                        Text::PromptSequenceSuffix.get(),
                        Text::PromptSequencePrefix.get(),
                        Text::PromptSequenceFolderSuffix.get(),
                        Text::PromptSequenceFolderPrefix.get(),
                    ],
                }),
            )
            .with_preview(sample_sequence_preview(state)),
            PromptContinuation::Sequence,
        ),
        DELETE_POSITION => (
            prompt_spec(
                caption,
                Text::PromptDeletePositionExplanation.get(),
                Text::PromptFromPosition.get(),
                Text::PromptToPosition.get(),
                LegacyText::default(),
                LegacyText::default(),
                Some(PromptChoices {
                    label: Text::PromptDeleteDirection.get(),
                    items: vec![
                        Text::PromptDeleteFromStart.get(),
                        Text::PromptDeleteFromEnd.get(),
                    ],
                }),
            )
            .with_preview(sample_preview(state, PromptPreviewKind::DeletePosition)),
            PromptContinuation::DeletePosition,
        ),
        DELETE_DELIMITED => (
            prompt_spec(
                caption,
                Text::PromptDeleteDelimitedExplanation.get(),
                Text::PromptStartDelimiter.get(),
                Text::PromptEndDelimiter.get(),
                LegacyText::default(),
                LegacyText::default(),
                None,
            )
            .with_preview(sample_preview(state, PromptPreviewKind::DeleteDelimited)),
            PromptContinuation::DeleteDelimited,
        ),
        SORT => (
            prompt_spec(
                caption,
                Text::PromptSortExplanation.get(),
                "",
                "",
                LegacyText::default(),
                LegacyText::default(),
                Some(PromptChoices {
                    label: Text::PromptSortOrder.get(),
                    items: vec![
                        Text::PromptSortNameAsc.get(),
                        Text::PromptSortNameDesc.get(),
                        Text::PromptSortPathAsc.get(),
                        Text::PromptSortPathDesc.get(),
                        Text::PromptSortSizeAsc.get(),
                        Text::PromptSortSizeDesc.get(),
                        Text::PromptSortModifiedAsc.get(),
                        Text::PromptSortModifiedDesc.get(),
                        Text::PromptSortCreatedAsc.get(),
                        Text::PromptSortCreatedDesc.get(),
                    ],
                }),
            ),
            PromptContinuation::Sort,
        ),
        _ => return None,
    };
    state.next_prompt_id = state.next_prompt_id.wrapping_add(1).max(1);
    let session_id = state.next_prompt_id;
    state.active_prompt = Some(session_id);
    Some(PreparedPrompt {
        session_id,
        expected_revision: state.revision(),
        appearance: state.prompt_appearance(),
        spec,
        continuation,
    })
}

fn prepare_file_dialog_command(
    owner: HWND,
    state: &mut AppState,
    command: u16,
) -> Option<PreparedFileDialog> {
    let kind = match command {
        ADD_FILES => {
            let mut path_budget = PathBudget::new();
            for item in state.model.items() {
                if path_budget.reserve_utf16_units(item.source_path().units().len())
                    == PathBudgetReservation::Exhausted
                {
                    break;
                }
            }
            PreparedFileDialogKind::AddFiles {
                remaining_count: MAX_ADMITTED_SOURCES.saturating_sub(state.model.len()),
                remaining_path_bytes: path_budget.remaining_bytes(),
            }
        }
        SAVE_NAMES => PreparedFileDialogKind::SaveText {
            text: state.model.export_names(),
            names: true,
        },
        SAVE_PATHS => PreparedFileDialogKind::SaveText {
            text: state.model.export_paths(),
            names: false,
        },
        IMPORT_NAMES => PreparedFileDialogKind::ImportNames,
        IMPORT_PATHS => PreparedFileDialogKind::ImportPaths,
        UNIFY_PATH
            if !state.model.is_empty()
                && !state.model.items().iter().any(LegacyListItem::is_directory) =>
        {
            PreparedFileDialogKind::UnifyDestinationParent
        }
        _ => return None,
    };
    state.next_prompt_id = state.next_prompt_id.wrapping_add(1).max(1);
    let session_id = state.next_prompt_id;
    state.active_prompt = Some(session_id);
    Some(PreparedFileDialog::new(
        owner,
        session_id,
        state.revision(),
        kind,
    ))
}

pub(super) fn run_prepared_command_action(
    window: HWND,
    action: PreparedCommandAction,
    select_file_dialog: impl FnOnce(HWND, PreparedFileDialogKind) -> PreparedFileDialogSelection,
    select_task_dialog: impl FnOnce(HWND, &PreparedTaskDialogSpec) -> io::Result<i32>,
    appearance_platform: impl AppearanceDialogPlatform,
) {
    match action {
        PreparedCommandAction::Prompt(prompt) => run_prepared_prompt(window, prompt),
        PreparedCommandAction::FileDialog(dialog) => {
            run_prepared_file_dialog(window, dialog, select_file_dialog);
        }
        PreparedCommandAction::TaskDialog(dialog) => {
            run_prepared_discard_task_dialog(window, dialog, select_task_dialog);
        }
        PreparedCommandAction::RecoveryExport(prepared) => {
            run_prepared_recovery_export(window, prepared, select_file_dialog);
        }
        PreparedCommandAction::Appearance(prepared) => {
            run_prepared_appearance_action(window, prepared, appearance_platform);
        }
        PreparedCommandAction::PreviewDetails(prepared) => {
            run_prepared_preview_details(window, prepared, |owner, details| {
                text_details(owner, details.appearance, &details.caption, &details.text)
            });
        }
    }
}

pub(super) fn run_prepared_preview_details(
    owner: HWND,
    prepared: PreparedPreviewDetails,
    show: impl FnOnce(HWND, &PreparedTextDetails) -> io::Result<()>,
) {
    let result = show(owner, &prepared.details);
    let Some(mut lease) = try_app_state(owner) else {
        return;
    };
    let state = lease.state_mut();
    let disposition =
        take_prepared_task_dialog(state, prepared.session, PreparedTaskDialogPolicy::Mutable);
    update_controls(state);
    if disposition == PreparedTaskDialogDisposition::Closed {
        try_finish_window_close(owner, state);
    } else if let Err(error) = result {
        message(
            owner,
            &native_ui::dispatch_details_failure(&error),
            "DarkReNamer",
        );
    }
}

fn run_prepared_file_dialog(
    window: HWND,
    dialog: PreparedFileDialog,
    select_file_dialog: impl FnOnce(HWND, PreparedFileDialogKind) -> PreparedFileDialogSelection,
) {
    run_prepared_file_dialog_with_destination_validation(
        window,
        dialog,
        select_file_dialog,
        |destination_parent| {
            WindowsRenameBackend
                .validate_destination_parent(destination_parent)
                .map(|_| ())
        },
        message,
    );
}

pub(super) fn run_prepared_file_dialog_with_destination_validation(
    window: HWND,
    dialog: PreparedFileDialog,
    select_file_dialog: impl FnOnce(HWND, PreparedFileDialogKind) -> PreparedFileDialogSelection,
    validate_destination_parent: impl FnOnce(&LegacyText) -> Result<(), crate::rename::BackendError>,
    mut report_error: impl FnMut(HWND, &str, &str),
) {
    let session = dialog.session;
    if !file_dialog_session_is_current(window, session) {
        let _ = finish_file_dialog_session(window, session, FileDialogCompletion::Accept, |_| ());
        return;
    }
    let selection = select_file_dialog(window, dialog.kind);
    match selection {
        PreparedFileDialogSelection::Cancelled => {
            let _ =
                finish_file_dialog_session(window, session, FileDialogCompletion::Cancel, |_| ());
        }
        PreparedFileDialogSelection::AddFiles(paths) => {
            let result = finish_file_dialog_session(
                window,
                session,
                FileDialogCompletion::Accept,
                |state| {
                    let result = admit_paths(window, state, paths);
                    if result.is_ok() {
                        finalize_admission_start(state);
                    } else {
                        finalize_admission_start_failure(state);
                    }
                    result
                },
            );
            if let Some(Err(error)) = result {
                report_admission_start_error(window, &error);
            }
        }
        PreparedFileDialogSelection::UnifyDestinationParent(path) => {
            if !file_dialog_session_is_current(window, session) {
                let _ = finish_file_dialog_session(
                    window,
                    session,
                    FileDialogCompletion::Accept,
                    |_| (),
                );
                return;
            }
            let destination_parent = legacy_path(&path);
            let validation_error = validate_destination_parent(&destination_parent)
                .err()
                .map(|error| native_ui::dispatch_target_validation_failure(&error));
            if let Some(error) = validation_error {
                if finish_file_dialog_session(window, session, FileDialogCompletion::Accept, |_| ())
                    .is_some()
                {
                    report_error(window, &error, Text::DispatchTargetTitle.get());
                }
                return;
            }
            let result = finish_file_dialog_session(
                window,
                session,
                FileDialogCompletion::Accept,
                |state| {
                    let before = snapshot_destination_parents_for_history(&state.model);
                    state
                        .model
                        .unify_destination_parent_changed(&destination_parent)
                        .map(|changed| {
                            if !changed.is_empty() {
                                state.proposal_history.record_changed_destinations(
                                    before,
                                    &state.model,
                                    &changed,
                                );
                            }
                            let outcome =
                                model_outcome(state, !changed.is_empty(), UiEffect::AllRowsChanged);
                            apply_command_outcome(window, state, outcome, None);
                        })
                },
            );
            if let Some(Err(error)) = result {
                report_error(
                    window,
                    destination_parent_mutation_error_message(error),
                    Text::DispatchTargetTitle.get(),
                );
            }
        }
        PreparedFileDialogSelection::SaveText { target, text } => {
            if finish_file_dialog_session(window, session, FileDialogCompletion::Accept, |_| ())
                .is_some()
            {
                match write_legacy_text_to_target(target, &text) {
                    Ok(()) => {}
                    Err(error) => message(
                        window,
                        &native_ui::dispatch_save_failure(&error),
                        Text::DialogSaveFailureTitle.get(),
                    ),
                }
            }
        }
        PreparedFileDialogSelection::ImportNames(path) => {
            start_selected_import(window, session, path, ImportKind::Names);
        }
        PreparedFileDialogSelection::ImportPaths(path) => {
            start_selected_import(window, session, path, ImportKind::Paths);
        }
        PreparedFileDialogSelection::RecoveryExportDirectory(_) => {
            let _ =
                finish_file_dialog_session(window, session, FileDialogCompletion::Cancel, |_| ());
        }
    }
}

fn file_dialog_session_is_current(window: HWND, session: PreparedFileDialogSession) -> bool {
    inspect_file_dialog_session(window, session, |_| ()).is_some()
}

fn start_selected_import(
    window: HWND,
    session: PreparedFileDialogSession,
    path: PathBuf,
    kind: ImportKind,
) {
    let Some(mut lease) = try_app_state(window) else {
        return;
    };
    let state = lease.state_mut();
    if !file_dialog_window_is_current(window, session.owner)
        || !deferred_result_can_apply(
            state.active_prompt,
            session.session_id,
            completion_locks(state),
            state.revision(),
            session.expected_revision,
        )
    {
        if state.active_prompt == Some(session.session_id) {
            state.active_prompt = None;
        }
        try_finish_window_close(window, state);
        return;
    }
    if matches!(kind, ImportKind::Paths) {
        // The selected picker result has returned to the owning UI thread and
        // passed its exact live-session and model-revision gates.
        state.import_trace.begin(
            session.session_id,
            state.model_revision,
            GuiAcceptanceClock::read_tick(),
        );
    }
    if let Err(error) = start_import_worker(
        window,
        state,
        session.session_id,
        session.expected_revision,
        path,
        kind,
    ) {
        if matches!(kind, ImportKind::Paths) {
            state.import_trace.invalidate();
        }
        state.active_prompt = None;
        update_controls(state);
        message(
            window,
            &native_ui::dispatch_import_start_failure(&error),
            Text::DialogImportFailureTitle.get(),
        );
        try_finish_window_close(window, state);
    }
}

pub(super) fn finish_import_worker_result(
    window: HWND,
    state: &mut AppState,
    session_id: u64,
    revision: ModelRevision,
    kind: ImportKind,
    cancelled: bool,
    result: io::Result<LegacyText>,
) {
    let pending_feedback = matches!(
        state.import_feedback_phase,
        Some(ImportFeedbackPhase::Reading {
            session_id: pending_session,
            revision: pending_revision,
        }) if matches!(kind, ImportKind::Paths)
            && pending_session == session_id
            && pending_revision == revision
    );
    // Reading has retired. Only its accepted Paths result may transfer this
    // diagnostic context to the admission worker started below.
    state.import_feedback_phase = None;
    let locks = completion_locks(state);
    let current_revision = state.revision();
    let disposition = take_file_dialog_session(
        &mut state.active_prompt,
        session_id,
        if cancelled {
            FileDialogCompletion::Cancel
        } else {
            FileDialogCompletion::Accept
        },
        locks,
        current_revision,
        revision,
    );
    if disposition != FileDialogSessionDisposition::Accepted {
        if disposition == FileDialogSessionDisposition::Rejected && !state.close_pending {
            state.set_transient_status(Text::DispatchImportStale.get());
        }
        return;
    }
    let text = match result {
        Ok(text) => text,
        Err(error) => {
            message(
                window,
                &native_ui::dispatch_import_read_failure(&error),
                Text::DialogImportFailureTitle.get(),
            );
            return;
        }
    };
    if matches!(kind, ImportKind::Paths) {
        state.import_trace.record(
            session_id,
            state.model_revision,
            READ_OWNER_ACCEPTED,
            GuiAcceptanceClock::read_tick(),
        );
    }
    match kind {
        ImportKind::Names => {
            let before = snapshot_proposed_names_for_history(&state.model);
            match state.model.import_names_changed(&text) {
                Ok(changed) => {
                    if !changed.is_empty() {
                        state
                            .proposal_history
                            .record_changed_names(before, &state.model, &changed);
                    }
                    let outcome = proposal_outcome(state, changed);
                    apply_command_outcome(window, state, outcome, None);
                }
                Err(error) => message(
                    window,
                    proposal_mutation_error_message(error),
                    Text::DispatchImportNamesTitle.get(),
                ),
            }
        }
        ImportKind::Paths => {
            let remaining = MAX_ADMITTED_SOURCES.saturating_sub(state.model.len());
            let (lines, truncated) = bounded_import_lines(&text, remaining.saturating_add(1));
            let over_limit = truncated || lines.len() > remaining;
            let paths = lines
                .into_iter()
                .take(remaining)
                .map(|line| PathBuf::from(std::ffi::OsString::from_wide(line.units())))
                .collect();
            if over_limit {
                message(
                    window,
                    Text::DispatchImportExceedsList.get(),
                    Text::DispatchImportLimitTitle.get(),
                );
            }
            match admit_paths(window, state, paths) {
                Ok(()) => {
                    if pending_feedback {
                        state.import_feedback_phase =
                            state.admission_worker.as_ref().map(|worker| {
                                ImportFeedbackPhase::Admitting {
                                    revision,
                                    worker_id: worker.handle.thread().id(),
                                }
                            });
                    }
                    finalize_admission_start(state);
                }
                Err(error) => {
                    finalize_admission_start_failure(state);
                    report_admission_start_error(window, &error);
                }
            }
        }
    }
}

fn inspect_file_dialog_session<R>(
    window: HWND,
    session: PreparedFileDialogSession,
    inspect: impl FnOnce(&AppState) -> R,
) -> Option<R> {
    if !file_dialog_window_is_current(window, session.owner) {
        return None;
    }
    let state_lease = try_app_state(window)?;
    let state = state_lease.state();
    let current = deferred_result_can_apply(
        state.active_prompt,
        session.session_id,
        completion_locks(state),
        state.revision(),
        session.expected_revision,
    );
    let result = current.then(|| inspect(state));
    drop(state_lease);
    result
}

fn finish_file_dialog_session<R>(
    window: HWND,
    session: PreparedFileDialogSession,
    completion: FileDialogCompletion,
    finish: impl FnOnce(&mut AppState) -> R,
) -> Option<R> {
    if !file_dialog_window_is_current(window, session.owner) {
        return None;
    }
    let mut state_lease = try_app_state(window)?;
    let state = state_lease.state_mut();
    let locks = completion_locks(state);
    let revision = state.revision();
    let disposition = take_file_dialog_session(
        &mut state.active_prompt,
        session.session_id,
        completion,
        locks,
        revision,
        session.expected_revision,
    );
    let result = match disposition {
        FileDialogSessionDisposition::Accepted => Some(finish(state)),
        FileDialogSessionDisposition::Cancelled | FileDialogSessionDisposition::Missing => None,
        FileDialogSessionDisposition::Rejected => {
            if !state.close_pending {
                state.set_transient_status(Text::DispatchDialogStale.get());
                update_controls(state);
            }
            None
        }
    };
    if state.close_pending {
        try_finish_window_close(window, state);
    }
    drop(state_lease);
    result
}

fn file_dialog_window_is_current(window: HWND, owner: HWND) -> bool {
    // SAFETY: the pointer is only queried for live-window identity; IsWindow
    // dereferences no caller-owned storage and null is rejected first.
    window == owner && !window.is_null() && unsafe { IsWindow(window) } != 0
}

fn completion_locks(state: &AppState) -> PromptCompletionLocks {
    let worker_activity = state.worker_activity();
    PromptCompletionLocks {
        close_pending: state.close_pending,
        read_only_locked: state.read_only_locked(),
        mutation_locked: state.mutation_locked,
        worker_active: worker_activity.admission
            || worker_activity.import
            || worker_activity.plan
            || worker_activity.apply,
    }
}

pub(super) fn run_prepared_prompt(window: HWND, prompt: PreparedPrompt) {
    let result = prompt_input_or_report(window, prompt.appearance, prompt.spec);
    let Some(mut state_lease) = try_app_state(window) else {
        return;
    };
    let state = state_lease.state_mut();
    let completion_current = deferred_result_can_apply(
        state.active_prompt,
        prompt.session_id,
        completion_locks(state),
        state.revision(),
        prompt.expected_revision,
    );
    if state.active_prompt != Some(prompt.session_id) {
        return;
    }
    state.active_prompt = None;
    let Some(result) = result else {
        if state.close_pending {
            try_finish_window_close(window, state);
        }
        return;
    };
    if !completion_current {
        state.set_transient_status(Text::DispatchPromptStale.get());
        update_controls(state);
        if state.close_pending {
            try_finish_window_close(window, state);
        }
        return;
    }
    let (outcome, selection_restore) =
        finish_prompt_command(window, state, prompt.continuation, result);
    apply_command_outcome(window, state, outcome, selection_restore);
}

fn deferred_result_can_apply(
    active_session: Option<u64>,
    session_id: u64,
    locks: PromptCompletionLocks,
    current_revision: ModelRevision,
    expected_revision: ModelRevision,
) -> bool {
    active_session == Some(session_id)
        && !locks.close_pending
        && !locks.read_only_locked
        && !locks.mutation_locked
        && !locks.worker_active
        && current_revision == expected_revision
}

fn take_file_dialog_session(
    active_session: &mut Option<u64>,
    session_id: u64,
    completion: FileDialogCompletion,
    locks: PromptCompletionLocks,
    current_revision: ModelRevision,
    expected_revision: ModelRevision,
) -> FileDialogSessionDisposition {
    if *active_session != Some(session_id) {
        return FileDialogSessionDisposition::Missing;
    }
    let current = deferred_result_can_apply(
        *active_session,
        session_id,
        locks,
        current_revision,
        expected_revision,
    );
    *active_session = None;
    match completion {
        FileDialogCompletion::Cancel => FileDialogSessionDisposition::Cancelled,
        FileDialogCompletion::Accept if current => FileDialogSessionDisposition::Accepted,
        FileDialogCompletion::Accept => FileDialogSessionDisposition::Rejected,
    }
}

fn finish_prompt_command(
    window: HWND,
    state: &mut AppState,
    continuation: PromptContinuation,
    result: PromptResult,
) -> (CommandOutcome, Option<SelectionRestore>) {
    let outcome = match continuation {
        PromptContinuation::ManualChange { row } => {
            let previous = state
                .model
                .items()
                .get(row)
                .map(|item| item.proposed_name().clone());
            match state.model.manual_change_changed(row, result.value_one) {
                Ok(changed) => {
                    if changed
                        && let Some(before) = previous
                        && let Some(after) = state
                            .model
                            .items()
                            .get(row)
                            .map(|item| item.proposed_name().clone())
                    {
                        state
                            .proposal_history
                            .record_single_name_change(row, before, after);
                    }
                    model_outcome(
                        state,
                        changed,
                        UiEffect::ProposalRowsChanged(vec![row].into_boxed_slice()),
                    )
                }
                Err(error) => {
                    state.set_transient_status(proposal_mutation_error_message(error));
                    CommandOutcome::ui(UiEffect::None)
                }
            }
        }
        PromptContinuation::Replace => proposal_mutation(state, |model| {
            model.replace_complete_changed(&result.value_one, &result.value_two)
        }),
        PromptContinuation::Prefix => proposal_mutation(state, |model| {
            model.prefix_complete_changed(&result.value_one)
        }),
        PromptContinuation::Suffix => proposal_mutation(state, |model| {
            model.suffix_before_extension_changed(&result.value_one)
        }),
        PromptContinuation::ExtensionAdd => proposal_mutation(state, |model| {
            model.add_extension_changed(&result.value_one)
        }),
        PromptContinuation::ExtensionReplace => proposal_mutation(state, |model| {
            model.replace_extension_changed(&result.value_one)
        }),
        PromptContinuation::PadDigits => finish_pad_digits_command(window, state, &result),
        PromptContinuation::Sequence => finish_sequence_command(window, state, &result),
        PromptContinuation::DeletePosition => {
            finish_delete_position_command(window, state, &result)
        }
        PromptContinuation::DeleteDelimited => {
            finish_delete_delimited_command(window, state, &result)
        }
        PromptContinuation::Sort => return finish_sort_command(state, result.choice),
    };
    (outcome, None)
}

fn finish_pad_digits_command(
    _window: HWND,
    state: &mut AppState,
    result: &PromptResult,
) -> CommandOutcome {
    let width = legacy_atoi(&result.value_one);
    if width <= 0 {
        state.set_transient_status(Text::DispatchInvalidDigits.get());
        return CommandOutcome::ui(UiEffect::None);
    }
    proposal_mutation(state, |model| {
        if result.choice == 0 {
            model.pad_last_digit_run_changed(width as usize)
        } else {
            model.pad_first_digit_run_changed(width as usize)
        }
    })
}

fn finish_sequence_command(
    _window: HWND,
    state: &mut AppState,
    result: &PromptResult,
) -> CommandOutcome {
    let width = legacy_atoi(&result.value_one);
    if width <= 0 {
        state.set_transient_status(Text::DispatchInvalidDigits.get());
        return CommandOutcome::ui(UiEffect::None);
    }
    proposal_mutation(state, |model| {
        model.add_sequence_by_changed(
            width as usize,
            legacy_atoi(&result.value_two),
            sequence_mode(result.choice),
            compare_windows,
        )
    })
}

fn finish_delete_position_command(
    _window: HWND,
    state: &mut AppState,
    result: &PromptResult,
) -> CommandOutcome {
    let start = legacy_atoi(&result.value_one);
    let end = legacy_atoi(&result.value_two);
    if start < 0 || end < 0 {
        state.set_transient_status(Text::DispatchInvalidNumber.get());
        return CommandOutcome::ui(UiEffect::None);
    }
    if result.choice == 0 && end > 0 && start > end {
        state.set_transient_status(Text::DispatchInvalidRange.get());
        return CommandOutcome::ui(UiEffect::None);
    }
    if result.choice == 1 && start != 0 {
        state.set_transient_status(Text::DispatchDeleteFromEnd.get());
        return CommandOutcome::ui(UiEffect::None);
    }
    let before = snapshot_proposed_names_for_history(&state.model);
    let changed = {
        if result.choice == 0 {
            state
                .model
                .delete_front_range_changed(start as usize, end as usize)
                .unwrap_or_default()
        } else {
            state.model.delete_last_changed(end as usize)
        }
    };
    if !changed.is_empty() {
        state
            .proposal_history
            .record_changed_names(before, &state.model, &changed);
    }
    proposal_outcome(state, changed)
}

fn finish_delete_delimited_command(
    _window: HWND,
    state: &mut AppState,
    result: &PromptResult,
) -> CommandOutcome {
    let before = snapshot_proposed_names_for_history(&state.model);
    let changed = match state
        .model
        .delete_first_delimited_changed(&result.value_one, &result.value_two)
    {
        Ok(changed) => changed,
        Err(LegacyInputError::EmptyDelimiter) => {
            state.set_transient_status(Text::DispatchInvalidDelimiters.get());
            Box::default()
        }
        Err(_) => Box::default(),
    };
    if !changed.is_empty() {
        state
            .proposal_history
            .record_changed_names(before, &state.model, &changed);
    }
    proposal_outcome(state, changed)
}

fn finish_sort_command(
    state: &mut AppState,
    choice: usize,
) -> (CommandOutcome, Option<SelectionRestore>) {
    let Some(mode) = crate::sort_mode_for_choice(choice) else {
        return (CommandOutcome::ui(UiEffect::None), None);
    };
    sort_rows(state, mode)
}

fn sort_rows(
    state: &mut AppState,
    mode: LegacySortMode,
) -> (CommandOutcome, Option<SelectionRestore>) {
    #[cfg(test)]
    let started = std::time::Instant::now();
    let mut selection = SelectionRestore::capture(state);
    #[cfg(test)]
    runtime_sort_profile::record(|counters| counters.snapshot_ns = started.elapsed().as_nanos());
    #[cfg(test)]
    let started = std::time::Instant::now();
    #[cfg(test)]
    let compare = |left: &LegacyText, right: &LegacyText| {
        let compare_started = std::time::Instant::now();
        let order = compare_windows(left, right);
        let elapsed_ns = compare_started.elapsed().as_nanos();
        runtime_sort_profile::record(|counters| {
            counters.compare_nested_ns += elapsed_ns;
            counters.comparisons += 1;
        });
        order
    };
    #[cfg(not(test))]
    let compare = compare_windows;
    let changed = state.model.sort_by_with_permutation(
        mode,
        SortSemantics::SafeActualSize,
        compare,
        |order| {
            #[cfg(test)]
            let remap_started = std::time::Instant::now();
            selection.remap_sort(order);
            selection.preview_remapped = state.preview_issue_cache.remap_sort(order);
            #[cfg(test)]
            runtime_sort_profile::record(|counters| {
                counters.token_remap_ns = remap_started.elapsed().as_nanos()
            });
        },
    );
    #[cfg(test)]
    runtime_sort_profile::record(|counters| {
        // Remapping now runs inside the sort. Keep the two measured phases disjoint.
        counters.sort_inclusive_ns = started.elapsed().as_nanos() - counters.token_remap_ns;
    });
    if !state.model.is_empty() {
        set_list_sort_mode(state, Some(mode));
    }
    if changed {
        state.proposal_history.clear();
        (
            model_outcome(state, true, UiEffect::AllRowsChanged),
            Some(selection),
        )
    } else {
        (CommandOutcome::ui(UiEffect::None), None)
    }
}

pub(super) fn handle_column_click_sort(window: HWND, state: &mut AppState, column: usize) {
    let activity = state.worker_activity();
    if state.read_only_locked()
        || state.mutation_locked
        || state.close_pending
        || state.active_prompt.is_some()
        || state.confirmation_pending
        || state.appearance_dialog.is_some()
        || activity.admission
        || activity.import
        || activity.plan
        || activity.apply
        || state.model.is_empty()
    {
        return;
    }
    let Some(mode) = crate::sort_mode_for_column(state.sort_mode, column) else {
        return;
    };
    let (outcome, selection) = sort_rows(state, mode);
    debug_assert!(command_effect_fits_policy(SORT, &outcome));
    apply_command_outcome(window, state, outcome, selection);
}

#[cfg(test)]
pub(super) fn profile_runtime_sort_command(
    window: HWND,
    state: &mut AppState,
    choice: usize,
) -> runtime_sort_profile::Counters {
    runtime_sort_profile::begin();
    let (outcome, selection) = finish_sort_command(state, choice);
    apply_command_outcome(window, state, outcome, selection);
    runtime_sort_profile::finish()
}

pub(super) fn clear_selection(list: HWND) {
    let _selection_guard = ProgrammaticListUpdateGuard::begin();
    let mut item = LVITEMW {
        stateMask: LVIS_SELECTED | LVIS_FOCUSED,
        state: 0,
        ..LVITEMW::default()
    };
    // SAFETY: list is live and item remains writable LVITEMW storage through the
    // synchronous all-items LVM_SETITEMSTATE call.
    unsafe {
        SendMessageW(
            list,
            LVM_SETITEMSTATE,
            usize::MAX,
            (&mut item as *mut LVITEMW) as isize,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_uninitialized_list_has_no_focus_or_selection() {
        let list = std::ptr::null_mut();
        assert_eq!(focused_index(list), None);
        assert!(selected_indices(list).is_empty());
    }

    #[test]
    fn choice_prompts_keep_a_distinct_localized_label_and_default() -> io::Result<()> {
        use crate::i18n::{Language, with_language};
        let directory = tempfile::tempdir()?;
        let mut state = AppState::new(crate::windows::initialize_safe_runtime_at(
            directory.path(),
        )?);
        assert!(sample_preview_row(&state).is_none());
        assert!(sample_sequence_preview(&state).is_none());
        for language in [Language::Korean, Language::English, Language::Japanese] {
            with_language(language, || -> io::Result<()> {
                for (command, label, first, count) in [
                    (PAD_DIGITS, Text::PromptPadTarget, Text::PromptPadLast, 2),
                    (
                        SEQUENCE,
                        Text::PromptSequenceMode,
                        Text::PromptSequenceSuffix,
                        4,
                    ),
                    (
                        DELETE_POSITION,
                        Text::PromptDeleteDirection,
                        Text::PromptDeleteFromStart,
                        2,
                    ),
                    (SORT, Text::PromptSortOrder, Text::PromptSortNameAsc, 10),
                ] {
                    let spec = prepare_prompt_command(&mut state, command)
                        .ok_or_else(|| io::Error::other("missing command prompt"))?
                        .spec;
                    state.active_prompt = None;
                    let choices = spec
                        .choices
                        .ok_or_else(|| io::Error::other("missing prompt choices"))?;
                    assert_eq!(choices.label, label.in_language(language));
                    assert!(!choices.label.is_empty());
                    assert_ne!(choices.label, spec.label_one);
                    assert_ne!(choices.label, spec.label_two);
                    assert_ne!(choices.label, spec.title);
                    assert_eq!(choices.items.len(), count);
                    assert_eq!(choices.items.first(), Some(&first.in_language(language)));
                }
                Ok(())
            })?;
        }
        Ok(())
    }

    #[test]
    fn prompt_captions_use_recognizable_command_names_without_menu_ellipsis() {
        let prefix = prompt_caption(PREFIX);
        let manual_change = prompt_caption(MANUAL_CHANGE);

        assert_eq!(prefix.as_deref(), Some("이름 앞에 문자열 붙이기"));
        assert_eq!(manual_change.as_deref(), Some("선택 항목 이름 직접 변경"));
        assert_ne!(prefix, manual_change);
    }

    #[test]
    fn ten_thousand_selected_rows_follow_the_sort_permutation() {
        let mut model = LegacyList::new();
        let rows = (0..10_000)
            .map(|row| {
                LegacyListItem::new_with_actual_size(
                    format!(r"C:\root\duplicate-{:03}.txt", row % 100),
                    false,
                    row,
                    u64::from(row),
                    0,
                    0,
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(model.append_batch(rows), Ok(10_000));
        let mut selection = SelectionRestore {
            rows: (0..10_000).collect(),
            focused: Some(4_321),
            preview_remapped: false,
        };
        let expected = model
            .items()
            .iter()
            .map(|item| item.actual_size() as usize)
            .collect::<Vec<_>>();
        assert!(model.sort_by_with_permutation(
            LegacySortMode::SizeAscending,
            SortSemantics::SafeActualSize,
            |left, right| left.units().cmp(right.units()),
            |order| selection.remap_sort(order),
        ));
        assert_eq!(&*selection.rows, expected.as_slice());
        assert_eq!(selection.focused, Some(expected[4_321]));
        assert!(model.sort_by_with_permutation(
            LegacySortMode::SizeDescending,
            SortSemantics::SafeActualSize,
            |left, right| left.units().cmp(right.units()),
            |order| selection.remap_sort(order),
        ));
        assert!(
            selection
                .rows
                .iter()
                .zip(&expected)
                .all(|(&row, &size)| row == 9_999 - size)
        );
        assert_eq!(selection.focused, Some(9_999 - expected[4_321]));
    }
}
