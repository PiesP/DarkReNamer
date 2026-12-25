#![cfg(windows)]
#![allow(
    unsafe_code,
    reason = "this Windows integration target exercises the audited native backend with OS handles"
)]

#[path = "support/windows_capabilities.rs"]
mod windows_capabilities;

use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::fs;
use std::io::Write;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use darknamer_app::rename::{
    BackendError, BackendOperation, CancellationToken, EntryId, EntryIdentity, EntryKind,
    ExecuteErrorKind, ExecutionControl, ExecutionOutcome, ExecutionPhase, ExecutionProgress,
    FileJournal, FileJournalErrorKind, JournalDirection, JournalError, JournalRecord, JournalRoot,
    JournalStep, JournalStore, JournalTerminal, MemoryBackend, MemoryJournal, ModelRevision,
    MoveScope, MutationCertainty, PathKey, PathSnapshot, PlanId, PlanIssueKind, PlanRequest,
    RecoveryOutcome, RenameBackend, RenameExecutor, RenameIntent, RenameOperation, RenamePlanner,
    RenameRecovery, ResolvedSource, WindowsRenameBackend, apply_execution_report,
    build_plan_request, preflight_plan, process_is_elevated,
};
use darknamer_core::{LegacyList, LegacyListItem, LegacyText, validate_windows_leaf_name};
use windows_sys::Win32::Storage::FileSystem::GetShortPathNameW;

fn legacy_path(path: &std::path::Path) -> LegacyText {
    LegacyText::from_units(path.as_os_str().encode_wide().collect::<Vec<_>>())
}

/// Injects an ambiguous return only after the production native primitive succeeds.
struct AmbiguousNativeBackend {
    inner: WindowsRenameBackend,
    fail_after_next_move: bool,
}

#[test]
fn native_parent_chain_conflicts_are_not_applied_and_release_acquired_handles()
-> Result<(), Box<dyn std::error::Error>> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::{
        DELETE, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES,
        FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, SYNCHRONIZE,
    };
    for source_side in [true, false] {
        let directory = tempfile::tempdir()?;
        let source_parent = directory.path().join("source-parent");
        let target_parent = directory.path().join("target-parent");
        fs::create_dir(&source_parent)?;
        fs::create_dir(&target_parent)?;
        let source = source_parent.join("source.bin");
        let destination = target_parent.join("destination.bin");
        fs::write(&source, b"confirmed source")?;
        let mut backend = WindowsRenameBackend;
        let original = backend.observe(&legacy_path(&source))?;
        let vacant = backend.observe(&legacy_path(&destination))?;
        let identity = original
            .entry
            .ok_or_else(|| std::io::Error::other("source identity missing"))?
            .identity;
        let operation = RenameOperation::with_authorization(
            legacy_path(&source),
            legacy_path(&destination),
            identity,
            original.parent,
            vacant.parent,
            EntryKind::File,
            MoveScope::SameVolumeFilesOnly,
        );
        let competing = fs::OpenOptions::new()
            .access_mode(DELETE | FILE_READ_ATTRIBUTES | SYNCHRONIZE)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(if source_side {
                &source_parent
            } else {
                &target_parent
            })?;
        let error = backend.rename_no_replace(&operation).err().ok_or_else(|| {
            std::io::Error::other("existing parent DELETE handle must block chain acquisition")
        })?;
        assert_eq!(error.code, 32);
        assert_eq!(error.certainty, MutationCertainty::NotApplied);
        assert_eq!(fs::read(&source)?, b"confirmed source");
        assert!(!destination.exists());
        drop(competing);
        backend.rename_no_replace(&operation)?;
        assert_eq!(fs::read(&destination)?, b"confirmed source");
        assert!(!source.exists());
        assert_eq!(
            backend
                .observe(&legacy_path(&destination))?
                .entry
                .ok_or_else(|| std::io::Error::other("destination identity missing"))?
                .identity,
            identity
        );
        fs::rename(source_parent, directory.path().join("released-source"))?;
        fs::rename(target_parent, directory.path().join("released-target"))?;
    }
    Ok(())
}

impl RenameBackend for AmbiguousNativeBackend {
    fn validate_path_environment(&self, path: &LegacyText) -> Result<(), BackendError> {
        self.inner.validate_path_environment(path)
    }
    fn path_key(&self, path: &LegacyText) -> PathKey {
        self.inner.path_key(path)
    }
    fn resolve_source(&self, path: &LegacyText) -> Result<ResolvedSource, BackendError> {
        self.inner.resolve_source(path)
    }
    fn planned_entry_key(
        &self,
        parent: EntryIdentity,
        leaf: &LegacyText,
    ) -> Result<PathKey, BackendError> {
        self.inner.planned_entry_key(parent, leaf)
    }
    fn observe(&self, path: &LegacyText) -> Result<PathSnapshot, BackendError> {
        self.inner.observe(path)
    }
    fn is_same_or_descendant(
        &self,
        ancestor: &LegacyText,
        candidate: &LegacyText,
    ) -> Result<bool, BackendError> {
        self.inner.is_same_or_descendant(ancestor, candidate)
    }
    fn next_transaction_nonce(&mut self) -> Result<u128, BackendError> {
        self.inner.next_transaction_nonce()
    }
    fn rename_no_replace(&mut self, operation: &RenameOperation) -> Result<(), BackendError> {
        self.inner.rename_no_replace(operation)?;
        if std::mem::take(&mut self.fail_after_next_move) {
            return Err(BackendError {
                operation: BackendOperation::Rename,
                code: 995,
                certainty: MutationCertainty::MayHaveApplied,
            });
        }
        Ok(())
    }
}

#[test]
fn authentic_native_recovery_preserves_namespace_occupancy_and_ambiguous_journals()
-> Result<(), Box<dyn std::error::Error>> {
    for scenario in 0..3 {
        let directory = tempfile::tempdir()?;
        let source_parent = directory.path().join("source-parent");
        let target_parent = directory.path().join("target-parent");
        let journal_parent = directory.path().join("journal");
        for parent in [&source_parent, &target_parent, &journal_parent] {
            fs::create_dir(parent)?;
        }
        let source = source_parent.join("source.bin");
        let destination = target_parent.join("destination.bin");
        fs::write(&source, b"confirmed native recovery source")?;
        let mut backend = AmbiguousNativeBackend {
            inner: WindowsRenameBackend,
            fail_after_next_move: true,
        };
        let original = backend
            .observe(&legacy_path(&source))?
            .entry
            .ok_or_else(|| std::io::Error::other("source identity missing"))?
            .identity;
        let plan = RenamePlanner::new(&backend).plan(PlanRequest::with_scope(
            ModelRevision::new(1),
            vec![RenameIntent::new(
                EntryId::new(0),
                legacy_path(&source),
                legacy_path(&target_parent),
                "destination.bin",
                EntryKind::File,
            )],
            MoveScope::SameVolumeFilesOnly,
        ))?;
        let id = plan.id();
        let revision = plan.revision();
        let root = JournalRoot::open(&journal_parent)?;
        let mut journal = FileJournal::create_candidate(&root, "candidate.drj", "active.drj")?;
        let report = RenameExecutor::new(&mut backend, &mut journal)
            .execute(plan.confirm_presented(id, revision)?)?;
        assert!(matches!(
            report.outcome(),
            ExecutionOutcome::RecoveryRequired { .. }
        ));
        assert!(!source.exists());
        assert_eq!(fs::read(&destination)?, b"confirmed native recovery source");
        assert!(matches!(
            journal.records().last(),
            Some(JournalRecord::Prepared {
                direction: JournalDirection::Forward,
                ..
            })
        ));
        drop(journal);
        let active = journal_parent.join("active.drj");
        let retained = fs::read(&active)?;
        if scenario == 1 {
            fs::write(&source, b"unconfirmed occupant")?;
        }
        let mut journal = FileJournal::open_existing(&root, "active.drj")?;
        backend.fail_after_next_move = scenario == 2;
        let outcome = RenameRecovery::new(&mut backend, &mut journal).rollback();
        match scenario {
            0 => assert_eq!(
                outcome,
                RecoveryOutcome::Recovered {
                    plan: id,
                    restored_steps: 1
                }
            ),
            1 => {
                assert!(matches!(outcome, RecoveryOutcome::Blocked { .. }));
                drop(journal);
                assert_eq!(fs::read(&active)?, retained);
                assert_eq!(fs::read(&source)?, b"unconfirmed occupant");
                assert_eq!(fs::read(&destination)?, b"confirmed native recovery source");
                fs::rename(source_parent, directory.path().join("released-source"))?;
                fs::rename(target_parent, directory.path().join("released-target"))?;
                continue;
            }
            _ => {
                assert!(matches!(outcome, RecoveryOutcome::RecoveryRequired { .. }));
                assert!(matches!(
                    journal.records().last(),
                    Some(JournalRecord::Prepared {
                        direction: JournalDirection::Rollback,
                        ..
                    })
                ));
                drop(journal);
                let ambiguous = fs::read(&active)?;
                assert!(!ambiguous.is_empty());
                journal = FileJournal::open_existing(&root, "active.drj")?;
                assert_eq!(
                    RenameRecovery::new(&mut backend, &mut journal).rollback(),
                    RecoveryOutcome::Recovered {
                        plan: id,
                        restored_steps: 0
                    }
                );
            }
        }
        assert!(journal.is_terminal());
        assert_eq!(fs::read(&source)?, b"confirmed native recovery source");
        assert!(!destination.exists());
        assert_eq!(
            backend
                .observe(&legacy_path(&source))?
                .entry
                .ok_or_else(|| std::io::Error::other("recovered source identity missing"))?
                .identity,
            original
        );
        fs::rename(source_parent, directory.path().join("released-source"))?;
        fs::rename(target_parent, directory.path().join("released-target"))?;
    }
    Ok(())
}

fn verbatim_legacy_path(path: &std::path::Path) -> LegacyText {
    let mut units = r"\\?\".encode_utf16().collect::<Vec<_>>();
    units.extend(path.as_os_str().encode_wide());
    LegacyText::from_units(units)
}

fn existing_short_path(path: &std::path::Path) -> std::io::Result<Option<PathBuf>> {
    let mut input = path.as_os_str().encode_wide().collect::<Vec<_>>();
    input.push(0);
    let required = query_short_path(&input, &mut []);
    if required == 0 {
        return Err(std::io::Error::last_os_error());
    }
    let capacity = usize::try_from(required)
        .map_err(|_| std::io::Error::from(std::io::ErrorKind::InvalidData))?;
    let mut output = vec![0_u16; capacity];
    let written = query_short_path(&input, &mut output);
    if written == 0 {
        return Err(std::io::Error::last_os_error());
    }
    let written = usize::try_from(written)
        .map_err(|_| std::io::Error::from(std::io::ErrorKind::InvalidData))?;
    if written >= output.len() {
        return Err(std::io::Error::from(std::io::ErrorKind::InvalidData));
    }
    output.truncate(written);
    let short = PathBuf::from(std::ffi::OsString::from_wide(&output));
    let short_leaf = short.file_name().map(OsStrExt::encode_wide);
    let long_leaf = path.file_name().map(OsStrExt::encode_wide);
    if short_leaf
        .zip(long_leaf)
        .is_none_or(|(short, long)| short.eq(long))
    {
        Ok(None)
    } else {
        Ok(Some(short))
    }
}

fn query_short_path(input: &[u16], output: &mut [u16]) -> u32 {
    let output_pointer = if output.is_empty() {
        std::ptr::null_mut()
    } else {
        output.as_mut_ptr()
    };
    let capacity = u32::try_from(output.len()).unwrap_or(0);
    // SAFETY: input is retained NUL-terminated UTF-16; output is either null
    // with zero capacity or writable for the exact checked slice length.
    unsafe { GetShortPathNameW(input.as_ptr(), output_pointer, capacity) }
}

#[derive(Default)]
struct CancelAfterFirstForward {
    token: CancellationToken,
}

impl ExecutionControl for CancelAfterFirstForward {
    fn cancellation_requested(&self) -> bool {
        self.token.is_requested()
    }

    fn begin_transaction(&self) -> bool {
        ExecutionControl::begin_transaction(&self.token)
    }

    fn progress(&self, progress: ExecutionProgress) {
        if progress.phase == ExecutionPhase::Forward && progress.completed > 0 {
            self.token.request();
        }
    }
}

fn assert_cancelled_alias_rollback_preserves_actual_name(
    directory: &std::path::Path,
    alias_source: &std::path::Path,
    actual_leaf: &OsStr,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut backend = WindowsRenameBackend;
    let plan = RenamePlanner::new(&backend).plan(PlanRequest::new(
        ModelRevision::new(1),
        vec![intent(0, alias_source, directory, "renamed.txt")],
    ))?;
    let id = plan.id();
    let revision = plan.revision();
    let mut journal = MemoryJournal::new();
    let control = CancelAfterFirstForward::default();

    let report = RenameExecutor::new(&mut backend, &mut journal)
        .execute_with_control(plan.confirm_presented(id, revision)?, &control)?;

    let Some(JournalRecord::Intent { steps, .. }) = journal.records().first() else {
        return Err(std::io::Error::other("journal Intent missing").into());
    };
    let stored_source = steps
        .first()
        .ok_or_else(|| std::io::Error::other("journal source step missing"))?
        .source();
    let stored_leaf_start = stored_source
        .units()
        .iter()
        .rposition(|unit| *unit == b'\\' as u16 || *unit == b'/' as u16)
        .map_or(0, |separator| separator + 1);
    assert_eq!(
        &stored_source.units()[stored_leaf_start..],
        actual_leaf.encode_wide().collect::<Vec<_>>()
    );
    assert!(matches!(
        report.outcome(),
        ExecutionOutcome::RolledBack { .. }
    ));
    let names = fs::read_dir(directory)?
        .map(|entry| entry.map(|entry| entry.file_name()))
        .collect::<Result<Vec<_>, _>>()?;
    assert_eq!(names, vec![actual_leaf.to_os_string()]);
    assert_eq!(fs::read(directory.join(actual_leaf))?, b"original");
    assert!(!directory.join("renamed.txt").exists());
    assert!(
        names
            .iter()
            .all(|name| !name.to_string_lossy().contains(".__darknamer_"))
    );
    Ok(())
}

fn intent(id: u32, source: &std::path::Path, parent: &std::path::Path, leaf: &str) -> RenameIntent {
    RenameIntent::new(
        EntryId::new(id),
        legacy_path(source),
        legacy_path(parent),
        leaf,
        EntryKind::File,
    )
}

fn directory_intent(
    id: u32,
    source: &std::path::Path,
    parent: &std::path::Path,
    leaf: &str,
) -> RenameIntent {
    RenameIntent::new(
        EntryId::new(id),
        legacy_path(source),
        legacy_path(parent),
        leaf,
        EntryKind::Directory,
    )
}

#[derive(Clone, Copy, Debug, Default)]
struct TimedCallMetric {
    calls: usize,
    elapsed: Duration,
}

impl TimedCallMetric {
    fn record(&mut self, elapsed: Duration) {
        self.calls += 1;
        self.elapsed += elapsed;
    }

    fn micros(self) -> u128 {
        self.elapsed.as_micros()
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct BackendMetrics {
    validate: TimedCallMetric,
    path_key: TimedCallMetric,
    observe: TimedCallMetric,
    descendant: TimedCallMetric,
    nonce: TimedCallMetric,
    rename: TimedCallMetric,
}

// Per-call `Instant` reads and metric updates add observer overhead. These values are
// diagnostic only; compare timings only between runs using this same instrumentation.
struct TimedBackend<B> {
    inner: B,
    metrics: RefCell<BackendMetrics>,
}

impl<B> TimedBackend<B> {
    fn new(inner: B) -> Self {
        Self {
            inner,
            metrics: RefCell::new(BackendMetrics::default()),
        }
    }

    fn take_metrics(&mut self) -> BackendMetrics {
        std::mem::take(self.metrics.get_mut())
    }
}

impl<B: RenameBackend> RenameBackend for TimedBackend<B> {
    fn validate_path_environment(&self, path: &LegacyText) -> Result<(), BackendError> {
        let started = Instant::now();
        let result = self.inner.validate_path_environment(path);
        self.metrics.borrow_mut().validate.record(started.elapsed());
        result
    }

    fn path_key(&self, path: &LegacyText) -> PathKey {
        let started = Instant::now();
        let result = self.inner.path_key(path);
        self.metrics.borrow_mut().path_key.record(started.elapsed());
        result
    }

    fn resolve_source(&self, path: &LegacyText) -> Result<ResolvedSource, BackendError> {
        let started = Instant::now();
        let result = self.inner.resolve_source(path);
        self.metrics.borrow_mut().observe.record(started.elapsed());
        result
    }

    fn planned_entry_key(
        &self,
        parent: EntryIdentity,
        leaf: &LegacyText,
    ) -> Result<PathKey, BackendError> {
        self.inner.planned_entry_key(parent, leaf)
    }

    fn observe(&self, path: &LegacyText) -> Result<PathSnapshot, BackendError> {
        let started = Instant::now();
        let result = self.inner.observe(path);
        self.metrics.borrow_mut().observe.record(started.elapsed());
        result
    }

    fn is_same_or_descendant(
        &self,
        ancestor: &LegacyText,
        candidate: &LegacyText,
    ) -> Result<bool, BackendError> {
        let started = Instant::now();
        let result = self.inner.is_same_or_descendant(ancestor, candidate);
        self.metrics
            .borrow_mut()
            .descendant
            .record(started.elapsed());
        result
    }

    fn next_transaction_nonce(&mut self) -> Result<u128, BackendError> {
        let started = Instant::now();
        let result = self.inner.next_transaction_nonce();
        self.metrics.borrow_mut().nonce.record(started.elapsed());
        result
    }

    fn rename_no_replace(&mut self, operation: &RenameOperation) -> Result<(), BackendError> {
        let started = Instant::now();
        let result = self.inner.rename_no_replace(operation);
        self.metrics.borrow_mut().rename.record(started.elapsed());
        result
    }
}

// Benchmark-only directional estimate for a controlled, private, static fixture.
// Concurrent parent mutation invalidates its assumption; this is neither a
// parity-preserving implementation nor a production candidate.
struct ValidationMemoBackend<B> {
    inner: B,
    validated_parents: RefCell<BTreeSet<LegacyText>>,
}

impl<B> ValidationMemoBackend<B> {
    fn new(inner: B) -> Self {
        Self {
            inner,
            validated_parents: RefCell::new(BTreeSet::new()),
        }
    }

    fn into_inner(self) -> B {
        self.inner
    }
}

impl<B: RenameBackend> RenameBackend for ValidationMemoBackend<B> {
    fn validate_path_environment(&self, path: &LegacyText) -> Result<(), BackendError> {
        let Some(parent) = benchmark_validated_parent(path) else {
            return self.inner.validate_path_environment(path);
        };
        if self.validated_parents.borrow().contains(&parent) {
            return Ok(());
        }
        let result = self.inner.validate_path_environment(path);
        if result.is_ok() {
            self.validated_parents.borrow_mut().insert(parent);
        }
        result
    }

    fn path_key(&self, path: &LegacyText) -> PathKey {
        self.inner.path_key(path)
    }

    fn resolve_source(&self, path: &LegacyText) -> Result<ResolvedSource, BackendError> {
        self.inner.resolve_source(path)
    }

    fn planned_entry_key(
        &self,
        parent: EntryIdentity,
        leaf: &LegacyText,
    ) -> Result<PathKey, BackendError> {
        self.inner.planned_entry_key(parent, leaf)
    }

    fn observe(&self, path: &LegacyText) -> Result<PathSnapshot, BackendError> {
        self.inner.observe(path)
    }

    fn is_same_or_descendant(
        &self,
        ancestor: &LegacyText,
        candidate: &LegacyText,
    ) -> Result<bool, BackendError> {
        self.inner.is_same_or_descendant(ancestor, candidate)
    }

    fn next_transaction_nonce(&mut self) -> Result<u128, BackendError> {
        self.inner.next_transaction_nonce()
    }

    fn rename_no_replace(&mut self, operation: &RenameOperation) -> Result<(), BackendError> {
        self.inner.rename_no_replace(operation)
    }
}

fn benchmark_validated_parent(path: &LegacyText) -> Option<LegacyText> {
    let units = path.units();
    let is_separator = |unit| unit == b'\\' as u16 || unit == b'/' as u16;
    let is_drive_absolute = units.len() >= 3
        && ((b'A' as u16..=b'Z' as u16).contains(&units[0])
            || (b'a' as u16..=b'z' as u16).contains(&units[0]))
        && units[1] == b':' as u16
        && is_separator(units[2]);
    let is_unc_absolute = units.len() >= 5 && is_separator(units[0]) && is_separator(units[1]);
    let separator = units.iter().rposition(|unit| is_separator(*unit))?;
    if !(is_drive_absolute || is_unc_absolute) || separator + 1 >= units.len() {
        return None;
    }
    let leaf = LegacyText::from_units(units[separator + 1..].to_vec());
    validate_windows_leaf_name(&leaf).ok()?;
    let parent_end = if separator == 2 && units[1] == b':' as u16 {
        separator + 1
    } else {
        separator
    };
    Some(LegacyText::from_units(units[..parent_end].to_vec()))
}

#[derive(Clone, Copy, Debug, Default)]
struct JournalMetrics {
    begin: TimedCallMetric,
    prepared: TimedCallMetric,
    completed: TimedCallMetric,
    not_applied: TimedCallMetric,
    terminal: TimedCallMetric,
}

struct TimedJournal<J: JournalStore> {
    inner: J,
    metrics: JournalMetrics,
}

impl<J: JournalStore> TimedJournal<J> {
    fn new(inner: J) -> Self {
        Self {
            inner,
            metrics: JournalMetrics::default(),
        }
    }

    fn inner(&self) -> &J {
        &self.inner
    }

    fn inner_mut(&mut self) -> &mut J {
        &mut self.inner
    }

    fn take_metrics(&mut self) -> JournalMetrics {
        std::mem::take(&mut self.metrics)
    }
}

impl<J: JournalStore> JournalStore for TimedJournal<J> {
    fn begin(&mut self, plan: PlanId, steps: &[JournalStep]) -> Result<(), JournalError> {
        let started = Instant::now();
        let result = self.inner.begin(plan, steps);
        self.metrics.begin.record(started.elapsed());
        result
    }

    fn prepared(&mut self, step: usize, direction: JournalDirection) -> Result<(), JournalError> {
        let started = Instant::now();
        let result = self.inner.prepared(step, direction);
        self.metrics.prepared.record(started.elapsed());
        result
    }

    fn completed(&mut self, step: usize, direction: JournalDirection) -> Result<(), JournalError> {
        let started = Instant::now();
        let result = self.inner.completed(step, direction);
        self.metrics.completed.record(started.elapsed());
        result
    }

    fn not_applied(
        &mut self,
        step: usize,
        direction: JournalDirection,
    ) -> Result<(), JournalError> {
        let started = Instant::now();
        let result = self.inner.not_applied(step, direction);
        self.metrics.not_applied.record(started.elapsed());
        result
    }

    fn terminal(&mut self, terminal: JournalTerminal) -> Result<(), JournalError> {
        let started = Instant::now();
        let result = self.inner.terminal(terminal);
        self.metrics.terminal.record(started.elapsed());
        result
    }
}

fn assert_timed_calls(metric: TimedCallMetric, expected: usize) {
    assert_eq!(metric.calls, expected);
}

fn assert_no_backend_calls(metrics: BackendMetrics) {
    assert_timed_calls(metrics.validate, 0);
    assert_timed_calls(metrics.path_key, 0);
    assert_timed_calls(metrics.observe, 0);
    assert_timed_calls(metrics.descendant, 0);
    assert_timed_calls(metrics.nonce, 0);
    assert_timed_calls(metrics.rename, 0);
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum BenchmarkTopology {
    Same,
    Unique,
    Deep,
}

impl BenchmarkTopology {
    fn parse(value: Option<&str>) -> Result<Self, std::io::Error> {
        match value {
            Some("same-parent") | None => Ok(Self::Same),
            Some("unique-parent") => Ok(Self::Unique),
            Some("deep-parent") => Ok(Self::Deep),
            Some(_) => Err(std::io::Error::other(
                "DARKRENAMER_BENCH_TOPOLOGY must be same-parent, unique-parent, or deep-parent",
            )),
        }
    }

    fn from_environment() -> Result<Self, std::io::Error> {
        match std::env::var("DARKRENAMER_BENCH_TOPOLOGY") {
            Ok(value) => Self::parse(Some(&value)),
            Err(std::env::VarError::NotPresent) => Self::parse(None),
            Err(std::env::VarError::NotUnicode(_)) => Err(std::io::Error::other(
                "DARKRENAMER_BENCH_TOPOLOGY must be valid Unicode",
            )),
        }
    }

    const fn as_str(self) -> &'static str {
        match self {
            Self::Same => "same-parent",
            Self::Unique => "unique-parent",
            Self::Deep => "deep-parent",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum EnvironmentInput<'a> {
    Missing,
    Unicode(&'a str),
    NonUnicode,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum BenchmarkVariant {
    Baseline,
    ValidationSkipEstimate,
}

impl BenchmarkVariant {
    fn parse(value: EnvironmentInput<'_>) -> Result<Self, std::io::Error> {
        match value {
            EnvironmentInput::Missing | EnvironmentInput::Unicode("baseline") => Ok(Self::Baseline),
            EnvironmentInput::Unicode("validation-skip-estimate") => {
                Ok(Self::ValidationSkipEstimate)
            }
            EnvironmentInput::Unicode(_) => Err(std::io::Error::other(
                "DARKRENAMER_BENCH_VARIANT must be baseline or validation-skip-estimate",
            )),
            EnvironmentInput::NonUnicode => Err(std::io::Error::other(
                "DARKRENAMER_BENCH_VARIANT must be valid Unicode",
            )),
        }
    }

    fn from_environment() -> Result<Self, std::io::Error> {
        match std::env::var("DARKRENAMER_BENCH_VARIANT") {
            Ok(value) => Self::parse(EnvironmentInput::Unicode(&value)),
            Err(std::env::VarError::NotPresent) => Self::parse(EnvironmentInput::Missing),
            Err(std::env::VarError::NotUnicode(_)) => Self::parse(EnvironmentInput::NonUnicode),
        }
    }

    const fn as_str(self) -> &'static str {
        match self {
            Self::Baseline => "baseline",
            Self::ValidationSkipEstimate => "validation-skip-estimate",
        }
    }
}

enum BenchmarkBackend {
    Baseline(TimedBackend<WindowsRenameBackend>),
    ValidationSkipEstimate(ValidationMemoBackend<TimedBackend<WindowsRenameBackend>>),
}

impl BenchmarkBackend {
    fn new(variant: BenchmarkVariant) -> Self {
        let timed = TimedBackend::new(WindowsRenameBackend);
        match variant {
            BenchmarkVariant::Baseline => Self::Baseline(timed),
            BenchmarkVariant::ValidationSkipEstimate => {
                Self::ValidationSkipEstimate(ValidationMemoBackend::new(timed))
            }
        }
    }

    fn into_timed_inner(self) -> TimedBackend<WindowsRenameBackend> {
        match self {
            Self::Baseline(backend) => backend,
            Self::ValidationSkipEstimate(backend) => backend.into_inner(),
        }
    }
}

impl RenameBackend for BenchmarkBackend {
    fn validate_path_environment(&self, path: &LegacyText) -> Result<(), BackendError> {
        match self {
            Self::Baseline(backend) => backend.validate_path_environment(path),
            Self::ValidationSkipEstimate(backend) => backend.validate_path_environment(path),
        }
    }

    fn path_key(&self, path: &LegacyText) -> PathKey {
        match self {
            Self::Baseline(backend) => backend.path_key(path),
            Self::ValidationSkipEstimate(backend) => backend.path_key(path),
        }
    }

    fn resolve_source(&self, path: &LegacyText) -> Result<ResolvedSource, BackendError> {
        match self {
            Self::Baseline(backend) => backend.resolve_source(path),
            Self::ValidationSkipEstimate(backend) => backend.resolve_source(path),
        }
    }

    fn planned_entry_key(
        &self,
        parent: EntryIdentity,
        leaf: &LegacyText,
    ) -> Result<PathKey, BackendError> {
        match self {
            Self::Baseline(backend) => backend.planned_entry_key(parent, leaf),
            Self::ValidationSkipEstimate(backend) => backend.planned_entry_key(parent, leaf),
        }
    }

    fn observe(&self, path: &LegacyText) -> Result<PathSnapshot, BackendError> {
        match self {
            Self::Baseline(backend) => backend.observe(path),
            Self::ValidationSkipEstimate(backend) => backend.observe(path),
        }
    }

    fn is_same_or_descendant(
        &self,
        ancestor: &LegacyText,
        candidate: &LegacyText,
    ) -> Result<bool, BackendError> {
        match self {
            Self::Baseline(backend) => backend.is_same_or_descendant(ancestor, candidate),
            Self::ValidationSkipEstimate(backend) => {
                backend.is_same_or_descendant(ancestor, candidate)
            }
        }
    }

    fn next_transaction_nonce(&mut self) -> Result<u128, BackendError> {
        match self {
            Self::Baseline(backend) => backend.next_transaction_nonce(),
            Self::ValidationSkipEstimate(backend) => backend.next_transaction_nonce(),
        }
    }

    fn rename_no_replace(&mut self, operation: &RenameOperation) -> Result<(), BackendError> {
        match self {
            Self::Baseline(backend) => backend.rename_no_replace(operation),
            Self::ValidationSkipEstimate(backend) => backend.rename_no_replace(operation),
        }
    }
}

struct ScriptedValidationBackend {
    inner: MemoryBackend,
    validation_calls: Cell<usize>,
    fail_validation: bool,
}

impl ScriptedValidationBackend {
    fn new(fail_validation: bool) -> Self {
        Self {
            inner: MemoryBackend::new(),
            validation_calls: Cell::new(0),
            fail_validation,
        }
    }
}

impl RenameBackend for ScriptedValidationBackend {
    fn validate_path_environment(&self, path: &LegacyText) -> Result<(), BackendError> {
        self.validation_calls.set(self.validation_calls.get() + 1);
        if self.fail_validation {
            Err(BackendError {
                operation: BackendOperation::Observe,
                code: 5,
                certainty: MutationCertainty::NotApplied,
            })
        } else {
            self.inner.validate_path_environment(path)
        }
    }

    fn path_key(&self, path: &LegacyText) -> PathKey {
        self.inner.path_key(path)
    }

    fn resolve_source(&self, path: &LegacyText) -> Result<ResolvedSource, BackendError> {
        self.inner.resolve_source(path)
    }

    fn planned_entry_key(
        &self,
        parent: EntryIdentity,
        leaf: &LegacyText,
    ) -> Result<PathKey, BackendError> {
        self.inner.planned_entry_key(parent, leaf)
    }

    fn observe(&self, path: &LegacyText) -> Result<PathSnapshot, BackendError> {
        self.inner.observe(path)
    }

    fn is_same_or_descendant(
        &self,
        ancestor: &LegacyText,
        candidate: &LegacyText,
    ) -> Result<bool, BackendError> {
        self.inner.is_same_or_descendant(ancestor, candidate)
    }

    fn next_transaction_nonce(&mut self) -> Result<u128, BackendError> {
        self.inner.next_transaction_nonce()
    }

    fn rename_no_replace(&mut self, operation: &RenameOperation) -> Result<(), BackendError> {
        self.inner.rename_no_replace(operation)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum BenchmarkEvidenceClass {
    Physical,
    DirectionalHosted,
    VirtualExecution,
}

impl BenchmarkEvidenceClass {
    fn parse(value: EnvironmentInput<'_>) -> Result<Self, std::io::Error> {
        match value {
            EnvironmentInput::Missing | EnvironmentInput::Unicode("physical") => Ok(Self::Physical),
            EnvironmentInput::Unicode("directional-hosted") => Ok(Self::DirectionalHosted),
            EnvironmentInput::Unicode("virtual-execution") => Ok(Self::VirtualExecution),
            EnvironmentInput::Unicode(_) => Err(std::io::Error::other(
                "DARKRENAMER_BENCH_EVIDENCE_CLASS must be physical, directional-hosted, or virtual-execution",
            )),
            EnvironmentInput::NonUnicode => Err(std::io::Error::other(
                "DARKRENAMER_BENCH_EVIDENCE_CLASS must be valid Unicode",
            )),
        }
    }

    fn from_environment() -> Result<Self, std::io::Error> {
        match std::env::var("DARKRENAMER_BENCH_EVIDENCE_CLASS") {
            Ok(value) => Self::parse(EnvironmentInput::Unicode(&value)),
            Err(std::env::VarError::NotPresent) => Self::parse(EnvironmentInput::Missing),
            Err(std::env::VarError::NotUnicode(_)) => Self::parse(EnvironmentInput::NonUnicode),
        }
    }

    fn validate_media(self, media: &str) -> Result<(), std::io::Error> {
        match (self, media) {
            (Self::Physical, "ssd" | "hdd")
            | (Self::DirectionalHosted | Self::VirtualExecution, "virtual") => Ok(()),
            (Self::Physical, _) => Err(std::io::Error::other(
                "physical evidence requires DARKRENAMER_BENCH_MEDIA=ssd or hdd",
            )),
            (Self::DirectionalHosted, _) => Err(std::io::Error::other(
                "directional-hosted evidence requires DARKRENAMER_BENCH_MEDIA=virtual",
            )),
            (Self::VirtualExecution, _) => Err(std::io::Error::other(
                "virtual-execution evidence requires DARKRENAMER_BENCH_MEDIA=virtual",
            )),
        }
    }

    fn validate_variant(self, variant: BenchmarkVariant) -> Result<(), std::io::Error> {
        if self == Self::VirtualExecution && variant != BenchmarkVariant::Baseline {
            return Err(std::io::Error::other(
                "virtual-execution evidence requires DARKRENAMER_BENCH_VARIANT=baseline",
            ));
        }
        Ok(())
    }

    const fn as_str(self) -> &'static str {
        match self {
            Self::Physical => "physical",
            Self::DirectionalHosted => "directional-hosted",
            Self::VirtualExecution => "virtual-execution",
        }
    }

    const fn runs_execution(self) -> bool {
        matches!(self, Self::Physical | Self::VirtualExecution)
    }

    const fn scope(self) -> &'static str {
        match self {
            Self::Physical => "durable",
            Self::DirectionalHosted => "planning-only",
            Self::VirtualExecution => "vm-durable",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct BenchmarkIteration(u8);

impl BenchmarkIteration {
    fn parse(value: EnvironmentInput<'_>) -> Result<Self, std::io::Error> {
        match value {
            EnvironmentInput::Missing => Ok(Self(1)),
            EnvironmentInput::Unicode(value) => value
                .parse::<u8>()
                .ok()
                .filter(|iteration| *iteration <= 5)
                .map(Self)
                .ok_or_else(|| {
                    std::io::Error::other("DARKRENAMER_BENCH_ITERATION must be from 0 through 5")
                }),
            EnvironmentInput::NonUnicode => Err(std::io::Error::other(
                "DARKRENAMER_BENCH_ITERATION must be valid Unicode",
            )),
        }
    }

    fn from_environment() -> Result<Self, std::io::Error> {
        match std::env::var("DARKRENAMER_BENCH_ITERATION") {
            Ok(value) => Self::parse(EnvironmentInput::Unicode(&value)),
            Err(std::env::VarError::NotPresent) => Self::parse(EnvironmentInput::Missing),
            Err(std::env::VarError::NotUnicode(_)) => Self::parse(EnvironmentInput::NonUnicode),
        }
    }

    const fn value(self) -> u8 {
        self.0
    }

    const fn recorded(self) -> bool {
        self.0 != 0
    }
}

const BENCHMARK_INSTRUMENTATION_REVISION: &str = "parent-validation-v1";
const VIRTUAL_BENCHMARK_INSTRUMENTATION_REVISION: &str = "vm-durable-v1";

#[derive(Clone, Debug, Eq, PartialEq)]
struct BenchmarkSourceSha(String);

impl BenchmarkSourceSha {
    fn parse(value: EnvironmentInput<'_>) -> Result<Self, std::io::Error> {
        match value {
            EnvironmentInput::Unicode(value)
                if value.len() == 40
                    && value
                        .bytes()
                        .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)) =>
            {
                Ok(Self(value.to_owned()))
            }
            EnvironmentInput::Unicode(_) | EnvironmentInput::Missing => Err(std::io::Error::other(
                "DARKRENAMER_BENCH_SOURCE_SHA must be exactly 40 lowercase hexadecimal characters",
            )),
            EnvironmentInput::NonUnicode => Err(std::io::Error::other(
                "DARKRENAMER_BENCH_SOURCE_SHA must be valid Unicode",
            )),
        }
    }

    fn from_environment() -> Result<Self, std::io::Error> {
        match std::env::var("DARKRENAMER_BENCH_SOURCE_SHA") {
            Ok(value) => Self::parse(EnvironmentInput::Unicode(&value)),
            Err(std::env::VarError::NotPresent) => Self::parse(EnvironmentInput::Missing),
            Err(std::env::VarError::NotUnicode(_)) => Self::parse(EnvironmentInput::NonUnicode),
        }
    }

    fn as_str(&self) -> &str {
        &self.0
    }
}

const DEEP_PARENT_EXTRA_DEPTH: usize = 8;

fn parse_private_root_acknowledgment(value: Option<&str>) -> Result<(), std::io::Error> {
    match value {
        Some("1") => Ok(()),
        Some(_) | None => Err(std::io::Error::other(
            "DARKRENAMER_BENCH_ROOT_PRIVATE must be set to 1",
        )),
    }
}

fn private_root_acknowledged_from_environment() -> Result<(), std::io::Error> {
    match std::env::var("DARKRENAMER_BENCH_ROOT_PRIVATE") {
        Ok(value) => parse_private_root_acknowledgment(Some(&value)),
        Err(std::env::VarError::NotPresent) => parse_private_root_acknowledgment(None),
        Err(std::env::VarError::NotUnicode(_)) => Err(std::io::Error::other(
            "DARKRENAMER_BENCH_ROOT_PRIVATE must be valid Unicode",
        )),
    }
}

fn prepare_benchmark_parents(
    root: &std::path::Path,
    topology: BenchmarkTopology,
    count: usize,
) -> Result<Vec<PathBuf>, std::io::Error> {
    match topology {
        BenchmarkTopology::Same => Ok(vec![root.to_path_buf(); count]),
        BenchmarkTopology::Unique => {
            let mut parents = Vec::with_capacity(count);
            for index in 0..count {
                let parent = root.join(format!("parent-{index:05}"));
                fs::create_dir(&parent).map_err(|_| {
                    std::io::Error::other("failed to create a unique benchmark parent")
                })?;
                parents.push(parent);
            }
            Ok(parents)
        }
        BenchmarkTopology::Deep => {
            let mut parent = root.to_path_buf();
            for depth in 0..DEEP_PARENT_EXTRA_DEPTH {
                parent = parent.join(format!("level-{depth:02}"));
                fs::create_dir(&parent).map_err(|_| {
                    std::io::Error::other("failed to create the deep benchmark parent")
                })?;
            }
            Ok(vec![parent; count])
        }
    }
}

fn create_benchmark_source(path: &std::path::Path) -> Result<(), std::io::Error> {
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|_| std::io::Error::other("failed to create a benchmark source fixture"))?;
    file.write_all(b"benchmark")
        .map_err(|_| std::io::Error::other("failed to write a benchmark source fixture"))
}

#[derive(Clone, Copy)]
struct BenchmarkMetadata<'a> {
    media: &'a str,
    count: usize,
    topology: BenchmarkTopology,
    variant: BenchmarkVariant,
    evidence_class: BenchmarkEvidenceClass,
    iteration: BenchmarkIteration,
    source_sha: &'a str,
    instrumentation_revision: &'static str,
}

fn print_backend_metrics(metadata: BenchmarkMetadata<'_>, phase: &str, metrics: BackendMetrics) {
    let BenchmarkMetadata {
        media,
        count,
        topology,
        variant,
        evidence_class,
        iteration,
        source_sha,
        instrumentation_revision,
    } = metadata;
    println!(
        "darkrenamer_benchmark_backend,media={media},count={count},topology={},variant={},evidence_class={},\
         iteration={},recorded={},scope={},source_sha={source_sha},instrumentation_revision={instrumentation_revision},\
         phase={phase},validate_calls={},validate_us={},\
         path_key_calls={},path_key_us={},observe_calls={},observe_us={},descendant_calls={},\
         descendant_us={},nonce_calls={},nonce_us={},rename_calls={},rename_us={}",
        topology.as_str(),
        variant.as_str(),
        evidence_class.as_str(),
        iteration.value(),
        iteration.recorded(),
        evidence_class.scope(),
        metrics.validate.calls,
        metrics.validate.micros(),
        metrics.path_key.calls,
        metrics.path_key.micros(),
        metrics.observe.calls,
        metrics.observe.micros(),
        metrics.descendant.calls,
        metrics.descendant.micros(),
        metrics.nonce.calls,
        metrics.nonce.micros(),
        metrics.rename.calls,
        metrics.rename.micros(),
    );
}

fn print_journal_metrics(metadata: BenchmarkMetadata<'_>, metrics: JournalMetrics) {
    let BenchmarkMetadata {
        media,
        count,
        topology,
        variant,
        evidence_class,
        iteration,
        source_sha,
        instrumentation_revision,
    } = metadata;
    println!(
        "darkrenamer_benchmark_journal,media={media},count={count},topology={},variant={},evidence_class={},\
         iteration={},recorded={},scope={},source_sha={source_sha},instrumentation_revision={instrumentation_revision},\
         phase=execution,begin_calls={},begin_us={},\
         prepared_calls={},prepared_us={},completed_calls={},completed_us={},not_applied_calls={},\
         not_applied_us={},terminal_calls={},terminal_us={}",
        topology.as_str(),
        variant.as_str(),
        evidence_class.as_str(),
        iteration.value(),
        iteration.recorded(),
        evidence_class.scope(),
        metrics.begin.calls,
        metrics.begin.micros(),
        metrics.prepared.calls,
        metrics.prepared.micros(),
        metrics.completed.calls,
        metrics.completed.micros(),
        metrics.not_applied.calls,
        metrics.not_applied.micros(),
        metrics.terminal.calls,
        metrics.terminal.micros(),
    );
}

struct DurableBenchmarkMetrics {
    execution: Duration,
    backend: BackendMetrics,
    journal: JournalMetrics,
}

// This line is emitted only after the fixture and journal have been verified and
// removed. The independent VM reader must require exactly one completed v1 line
// and reject a started-only attempt or an older planning-only summary.
fn virtual_execution_receipt(
    metadata: BenchmarkMetadata<'_>,
    setup: Duration,
    planning: Duration,
    preflight: Duration,
    execution: &DurableBenchmarkMetrics,
    verification: Duration,
    cleanup: Duration,
) -> String {
    format!(
        "darkrenamer_benchmark_virtual_v1,schema_version=1,status=completed,media={},\
         evidence_class={},scope={},source_sha={},instrumentation_revision={},\
         count={},topology={},variant={},iteration={},recorded={},\
         setup_us={},planning_us={},preflight_us={},execution_us={},verification_us={},cleanup_us={},\
         attempted_files={},successful_files={},failed_files=0,verified_files={},\
         backend_rename_calls={},backend_rename_us={},\
         journal_begin_calls={},journal_begin_us={},journal_prepared_calls={},journal_prepared_us={},\
         journal_completed_calls={},journal_completed_us={},journal_not_applied_calls={},\
         journal_not_applied_us={},journal_terminal_calls={},journal_terminal_us={},\
         journal_removed=true,fixture_removed=true",
        metadata.media,
        metadata.evidence_class.as_str(),
        metadata.evidence_class.scope(),
        metadata.source_sha,
        metadata.instrumentation_revision,
        metadata.count,
        metadata.topology.as_str(),
        metadata.variant.as_str(),
        metadata.iteration.value(),
        metadata.iteration.recorded(),
        setup.as_micros(),
        planning.as_micros(),
        preflight.as_micros(),
        execution.execution.as_micros(),
        verification.as_micros(),
        cleanup.as_micros(),
        metadata.count,
        metadata.count,
        metadata.count,
        execution.backend.rename.calls,
        execution.backend.rename.micros(),
        execution.journal.begin.calls,
        execution.journal.begin.micros(),
        execution.journal.prepared.calls,
        execution.journal.prepared.micros(),
        execution.journal.completed.calls,
        execution.journal.completed.micros(),
        execution.journal.not_applied.calls,
        execution.journal.not_applied.micros(),
        execution.journal.terminal.calls,
        execution.journal.terminal.micros(),
    )
}

fn print_benchmark_summary(
    metadata: BenchmarkMetadata<'_>,
    planning: Duration,
    preflight: Duration,
    durable: Option<&DurableBenchmarkMetrics>,
) {
    let BenchmarkMetadata {
        media,
        count,
        topology,
        variant,
        evidence_class,
        iteration,
        source_sha,
        instrumentation_revision,
    } = metadata;
    match durable {
        Some(durable) => println!(
            "darkrenamer_benchmark,media={media},count={count},topology={},variant={},evidence_class={},\
             iteration={},recorded={},scope={},source_sha={source_sha},instrumentation_revision={instrumentation_revision},\
             planning_ms={},execution_ms={},planning_us={},\
             preflight_us={},execution_us={}",
            topology.as_str(),
            variant.as_str(),
            evidence_class.as_str(),
            iteration.value(),
            iteration.recorded(),
            evidence_class.scope(),
            planning.as_millis(),
            durable.execution.as_millis(),
            planning.as_micros(),
            preflight.as_micros(),
            durable.execution.as_micros(),
        ),
        None => println!(
            "darkrenamer_benchmark,media={media},count={count},topology={},variant={},evidence_class={},\
             iteration={},recorded={},scope={},source_sha={source_sha},instrumentation_revision={instrumentation_revision},\
             planning_ms={},planning_us={},preflight_us={}",
            topology.as_str(),
            variant.as_str(),
            evidence_class.as_str(),
            iteration.value(),
            iteration.recorded(),
            evidence_class.scope(),
            planning.as_millis(),
            planning.as_micros(),
            preflight.as_micros(),
        ),
    }
}

fn case_query_supported(parent: &std::path::Path) -> Result<bool, Box<dyn std::error::Error>> {
    let backend = WindowsRenameBackend;
    match backend.validate_path_environment(&legacy_path(&parent.join("case-query-probe"))) {
        Ok(()) => Ok(true),
        Err(error) if matches!(error.code, 87 | 120) => {
            windows_capabilities::unavailable(
                "case-sensitive-query",
                Some(error.code as i32),
                "unsupported",
            )?;
            Ok(false)
        }
        Err(error) => Err(error.into()),
    }
}

#[test]
fn journal_root_rejects_unc_before_filesystem_access() {
    let error = JournalRoot::open("\\\\server\\share\\journal-root")
        .err()
        .and_then(|error| error.os_code);
    assert_eq!(error, Some(53));
}

#[test]
fn exact_destination_parent_validation_accepts_nested_directory_and_volume_root()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let nested = directory.path().join("nested");
    fs::create_dir(&nested)?;
    let volume_root = directory
        .path()
        .ancestors()
        .last()
        .ok_or_else(|| std::io::Error::other("temporary path has no volume root"))?;
    let backend = WindowsRenameBackend;

    let nested_identity = backend.validate_destination_parent(&legacy_path(&nested))?;
    let root_identity = backend.validate_destination_parent(&legacy_path(volume_root))?;

    assert_ne!(nested_identity.file_id(), 0);
    assert_ne!(root_identity.file_id(), 0);
    let missing = directory.path().join("missing");
    assert!(
        backend
            .validate_destination_parent(&legacy_path(&missing))
            .is_err()
    );
    Ok(())
}

#[test]
fn occupied_destination_and_relative_path_are_rejected() -> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let source = directory.path().join("a.txt");
    let occupied = directory.path().join("b.txt");
    fs::write(&source, b"a")?;
    fs::write(&occupied, b"b")?;
    if !case_query_supported(directory.path())? {
        return Ok(());
    }
    let backend = WindowsRenameBackend;
    let request = PlanRequest::new(
        ModelRevision::new(1),
        vec![intent(0, &source, directory.path(), "b.txt")],
    );
    let error = RenamePlanner::new(&backend)
        .plan(request)
        .err()
        .ok_or_else(|| std::io::Error::other("occupied destination was accepted"))?;
    assert_eq!(error.issues()[0].kind, PlanIssueKind::DestinationOccupied);
    assert!(backend.observe(&LegacyText::from("relative.txt")).is_err());
    Ok(())
}

#[test]
fn case_only_and_swap_execute_through_handle_relative_moves()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let source = directory.path().join("A.TXT");
    fs::write(&source, b"case")?;
    if !case_query_supported(directory.path())? {
        return Ok(());
    }
    let mut backend = WindowsRenameBackend;
    let plan = RenamePlanner::new(&backend).plan(PlanRequest::new(
        ModelRevision::new(1),
        vec![intent(0, &source, directory.path(), "a.txt")],
    ))?;
    let id = plan.id();
    let revision = plan.revision();
    let mut journal = MemoryJournal::new();
    let report = RenameExecutor::new(&mut backend, &mut journal)
        .execute(plan.confirm_presented(id, revision)?)?;
    assert_eq!(report.outcome(), &ExecutionOutcome::Completed);
    let names = fs::read_dir(directory.path())?
        .filter_map(Result::ok)
        .map(|entry| entry.file_name())
        .collect::<Vec<_>>();
    assert!(names.iter().any(|name| name == "a.txt"));

    let left = directory.path().join("left.txt");
    let right = directory.path().join("right.txt");
    fs::write(&left, b"left")?;
    fs::write(&right, b"right")?;
    let plan = RenamePlanner::new(&backend).plan(PlanRequest::new(
        ModelRevision::new(2),
        vec![
            intent(1, &left, directory.path(), "right.txt"),
            intent(2, &right, directory.path(), "left.txt"),
        ],
    ))?;
    let id = plan.id();
    let revision = plan.revision();
    let mut journal = MemoryJournal::new();
    let report = RenameExecutor::new(&mut backend, &mut journal)
        .execute(plan.confirm_presented(id, revision)?)?;
    assert_eq!(report.outcome(), &ExecutionOutcome::Completed);
    assert_eq!(fs::read(&left)?, b"right");
    assert_eq!(fs::read(&right)?, b"left");
    Ok(())
}

#[test]
fn same_volume_cross_parent_file_move_executes_through_destination_parent_handle()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let source_parent = directory.path().join("source");
    let destination_parent = directory.path().join("destination");
    fs::create_dir(&source_parent)?;
    fs::create_dir(&destination_parent)?;
    let source = source_parent.join("a.txt");
    fs::write(&source, b"move")?;
    if !case_query_supported(&source_parent)? || !case_query_supported(&destination_parent)? {
        return Ok(());
    }
    let mut backend = WindowsRenameBackend;
    let plan = RenamePlanner::new(&backend).plan(PlanRequest::with_scope(
        ModelRevision::new(1),
        vec![intent(0, &source, &destination_parent, "renamed.txt")],
        MoveScope::SameVolumeFilesOnly,
    ))?;
    let id = plan.id();
    let revision = plan.revision();
    let mut journal = MemoryJournal::new();

    let report = RenameExecutor::new(&mut backend, &mut journal)
        .execute(plan.confirm_presented(id, revision)?)?;

    assert_eq!(report.outcome(), &ExecutionOutcome::Completed);
    assert!(!source.exists());
    assert_eq!(fs::read(destination_parent.join("renamed.txt"))?, b"move");
    Ok(())
}

#[test]
fn replaced_cross_parent_destination_is_rejected_before_mutation()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let source_parent = directory.path().join("source");
    let destination_parent = directory.path().join("destination");
    fs::create_dir(&source_parent)?;
    fs::create_dir(&destination_parent)?;
    let source = source_parent.join("a.txt");
    fs::write(&source, b"keep")?;
    if !case_query_supported(&source_parent)? || !case_query_supported(&destination_parent)? {
        return Ok(());
    }
    let mut backend = WindowsRenameBackend;
    let plan = RenamePlanner::new(&backend).plan(PlanRequest::with_scope(
        ModelRevision::new(1),
        vec![intent(0, &source, &destination_parent, "a.txt")],
        MoveScope::SameVolumeFilesOnly,
    ))?;
    let displaced = directory.path().join("old-destination");
    fs::rename(&destination_parent, &displaced)?;
    fs::create_dir(&destination_parent)?;
    let id = plan.id();
    let revision = plan.revision();
    let mut journal = MemoryJournal::new();

    let error = RenameExecutor::new(&mut backend, &mut journal)
        .execute(plan.confirm_presented(id, revision)?)
        .err()
        .ok_or_else(|| std::io::Error::other("replaced destination parent was executed"))?;

    assert_eq!(error.kind, ExecuteErrorKind::StaleParent);
    assert_eq!(fs::read(&source)?, b"keep");
    assert!(!destination_parent.join("a.txt").exists());
    assert!(journal.records().is_empty());
    Ok(())
}

#[test]
fn windows_primitive_rejects_default_cross_parent_and_mislabeled_directory()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let source_parent = directory.path().join("source");
    let destination_parent = directory.path().join("destination");
    fs::create_dir(&source_parent)?;
    fs::create_dir(&destination_parent)?;
    if !case_query_supported(&source_parent)? || !case_query_supported(&destination_parent)? {
        return Ok(());
    }
    let source_file = source_parent.join("a.txt");
    let destination_file = destination_parent.join("a.txt");
    fs::write(&source_file, b"keep")?;
    let mut backend = WindowsRenameBackend;
    let source_snapshot = backend.observe(&legacy_path(&source_file))?;
    let destination_snapshot = backend.observe(&legacy_path(&destination_file))?;
    let default_operation = RenameOperation::new(
        legacy_path(&source_file),
        legacy_path(&destination_file),
        source_snapshot
            .entry
            .ok_or_else(|| std::io::Error::other("test file missing"))?
            .identity,
        source_snapshot.parent,
        destination_snapshot.parent,
    );

    let error = backend
        .rename_no_replace(&default_operation)
        .err()
        .ok_or_else(|| std::io::Error::other("default primitive moved across parents"))?;
    assert_eq!(error.certainty, MutationCertainty::NotApplied);
    assert_eq!(fs::read(&source_file)?, b"keep");
    assert!(!destination_file.exists());

    let source_directory = source_parent.join("folder");
    let destination_directory = destination_parent.join("folder");
    fs::create_dir(&source_directory)?;
    let source_snapshot = backend.observe(&legacy_path(&source_directory))?;
    let destination_snapshot = backend.observe(&legacy_path(&destination_directory))?;
    let mislabeled_operation = RenameOperation::with_authorization(
        legacy_path(&source_directory),
        legacy_path(&destination_directory),
        source_snapshot
            .entry
            .ok_or_else(|| std::io::Error::other("test directory missing"))?
            .identity,
        source_snapshot.parent,
        destination_snapshot.parent,
        EntryKind::File,
        MoveScope::SameVolumeFilesOnly,
    );

    let error = backend
        .rename_no_replace(&mislabeled_operation)
        .err()
        .ok_or_else(|| std::io::Error::other("mislabeled directory primitive succeeded"))?;
    assert_eq!(error.certainty, MutationCertainty::NotApplied);
    assert!(source_directory.is_dir());
    assert!(!destination_directory.exists());
    Ok(())
}

#[test]
fn stale_source_and_replaced_parent_fail_before_mutation() -> Result<(), Box<dyn std::error::Error>>
{
    let directory = tempfile::tempdir()?;
    let parent = directory.path().join("work");
    fs::create_dir(&parent)?;
    let source = parent.join("a.txt");
    fs::write(&source, b"old")?;
    if !case_query_supported(&parent)? {
        return Ok(());
    }
    let mut backend = WindowsRenameBackend;
    let plan = RenamePlanner::new(&backend).plan(PlanRequest::new(
        ModelRevision::new(1),
        vec![intent(0, &source, &parent, "b.txt")],
    ))?;
    fs::rename(&source, parent.join("displaced.txt"))?;
    fs::write(&source, b"replacement")?;
    let id = plan.id();
    let revision = plan.revision();
    let mut journal = MemoryJournal::new();
    let error = RenameExecutor::new(&mut backend, &mut journal)
        .execute(plan.confirm_presented(id, revision)?)
        .err()
        .ok_or_else(|| std::io::Error::other("stale source was executed"))?;
    assert_eq!(error.kind, ExecuteErrorKind::StaleSource);
    assert!(!parent.join("b.txt").exists());

    let plan = RenamePlanner::new(&backend).plan(PlanRequest::new(
        ModelRevision::new(2),
        vec![intent(1, &source, &parent, "c.txt")],
    ))?;
    let moved_parent = directory.path().join("old-work");
    fs::rename(&parent, &moved_parent)?;
    fs::create_dir(&parent)?;
    fs::write(parent.join("a.txt"), b"new-parent")?;
    let id = plan.id();
    let revision = plan.revision();
    let mut journal = MemoryJournal::new();
    let error = RenameExecutor::new(&mut backend, &mut journal)
        .execute(plan.confirm_presented(id, revision)?)
        .err()
        .ok_or_else(|| std::io::Error::other("replaced parent was executed"))?;
    assert_eq!(error.kind, ExecuteErrorKind::StaleParent);
    assert!(!parent.join("c.txt").exists());
    Ok(())
}

#[test]
fn source_case_drift_after_planning_fails_before_journal_or_mutation()
-> Result<(), Box<dyn std::error::Error>> {
    const ACTUAL: &str = "Source-Mixed-Case.txt";
    const DRIFTED: &str = "SOURCE-MIXED-CASE.TXT";

    let directory = tempfile::tempdir()?;
    let source = directory.path().join(ACTUAL);
    let drifted = directory.path().join(DRIFTED);
    let destination = directory.path().join("renamed.txt");
    fs::write(&source, b"source")?;
    if !case_query_supported(directory.path())? {
        return Ok(());
    }
    let mut backend = WindowsRenameBackend;
    let plan = RenamePlanner::new(&backend).plan(PlanRequest::new(
        ModelRevision::new(1),
        vec![intent(0, &source, directory.path(), "renamed.txt")],
    ))?;
    fs::rename(&source, &drifted)?;
    let names = fs::read_dir(directory.path())?
        .map(|entry| entry.map(|entry| entry.file_name()))
        .collect::<Result<Vec<_>, _>>()?;
    assert_eq!(names, vec![OsStr::new(DRIFTED).to_os_string()]);
    let id = plan.id();
    let revision = plan.revision();
    let mut journal = MemoryJournal::new();

    let Err(error) = RenameExecutor::new(&mut backend, &mut journal)
        .execute(plan.confirm_presented(id, revision)?)
    else {
        return Err(std::io::Error::other("source case drift was executed").into());
    };

    assert_eq!(error.kind, ExecuteErrorKind::StaleSource);
    assert!(journal.records().is_empty());
    assert_eq!(fs::read(&drifted)?, b"source");
    assert!(!destination.exists());
    let names = fs::read_dir(directory.path())?
        .map(|entry| entry.map(|entry| entry.file_name()))
        .collect::<Result<Vec<_>, _>>()?;
    assert_eq!(names, vec![OsStr::new(DRIFTED).to_os_string()]);
    Ok(())
}

#[test]
fn directory_normal_and_case_only_renames_use_the_same_safe_executor()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let source = directory.path().join("Folder");
    fs::create_dir(&source)?;
    if !case_query_supported(directory.path())? {
        return Ok(());
    }
    let mut backend = WindowsRenameBackend;
    let plan = RenamePlanner::new(&backend).plan(PlanRequest::new(
        ModelRevision::new(1),
        vec![directory_intent(0, &source, directory.path(), "Renamed")],
    ))?;
    let id = plan.id();
    let revision = plan.revision();
    let mut journal = MemoryJournal::new();
    let report = RenameExecutor::new(&mut backend, &mut journal)
        .execute(plan.confirm_presented(id, revision)?)?;
    assert_eq!(report.outcome(), &ExecutionOutcome::Completed);

    let renamed = directory.path().join("Renamed");
    let plan = RenamePlanner::new(&backend).plan(PlanRequest::new(
        ModelRevision::new(2),
        vec![directory_intent(1, &renamed, directory.path(), "RENAMED")],
    ))?;
    let id = plan.id();
    let revision = plan.revision();
    let mut journal = MemoryJournal::new();
    let report = RenameExecutor::new(&mut backend, &mut journal)
        .execute(plan.confirm_presented(id, revision)?)?;
    assert_eq!(report.outcome(), &ExecutionOutcome::Completed);
    assert!(
        fs::read_dir(directory.path())?
            .filter_map(Result::ok)
            .any(|entry| entry.file_name() == "RENAMED")
    );
    Ok(())
}

#[test]
fn directory_rename_rejects_an_unchanged_verbatim_descendant_before_mutation()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let source = directory.path().join("Folder");
    let child = source.join("child.txt");
    fs::create_dir(&source)?;
    fs::write(&child, b"child")?;
    if !case_query_supported(directory.path())? {
        return Ok(());
    }
    let backend = WindowsRenameBackend;
    let request = PlanRequest::new(
        ModelRevision::new(1),
        vec![
            directory_intent(0, &source, directory.path(), "Renamed"),
            RenameIntent::new(
                EntryId::new(1),
                verbatim_legacy_path(&child),
                verbatim_legacy_path(&source),
                "child.txt",
                EntryKind::File,
            ),
        ],
    );

    let Err(error) = RenamePlanner::new(&backend).plan(request) else {
        return Err(std::io::Error::other("verbatim descendant source was accepted").into());
    };
    assert!(
        error
            .issues()
            .iter()
            .all(|issue| issue.kind == PlanIssueKind::SourceOverlap)
    );
    assert_eq!(error.issues().len(), 2);
    assert!(source.is_dir());
    assert_eq!(fs::read(&child)?, b"child");
    assert!(!directory.path().join("Renamed").exists());
    Ok(())
}

#[test]
fn directory_rename_rejects_a_verbatim_nested_destination_before_mutation()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let source = directory.path().join("Folder");
    let moving = directory.path().join("moving.txt");
    fs::create_dir(&source)?;
    fs::write(&moving, b"moving")?;
    if !case_query_supported(directory.path())? {
        return Ok(());
    }
    let backend = WindowsRenameBackend;
    let request = PlanRequest::with_scope(
        ModelRevision::new(1),
        vec![
            directory_intent(0, &source, directory.path(), "Renamed"),
            RenameIntent::new(
                EntryId::new(1),
                legacy_path(&moving),
                verbatim_legacy_path(&source),
                "moved.txt",
                EntryKind::File,
            ),
        ],
        MoveScope::SameVolumeFilesOnly,
    );

    let Err(error) = RenamePlanner::new(&backend).plan(request) else {
        return Err(std::io::Error::other("verbatim nested destination was accepted").into());
    };
    assert!(
        error
            .issues()
            .iter()
            .all(|issue| issue.kind == PlanIssueKind::SourceOverlap)
    );
    assert_eq!(error.issues().len(), 2);
    assert!(source.is_dir());
    assert_eq!(fs::read(&moving)?, b"moving");
    assert!(!source.join("moved.txt").exists());
    assert!(!directory.path().join("Renamed").exists());
    Ok(())
}

#[test]
fn directory_rename_allows_an_unrelated_verbatim_sibling_source()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let source = directory.path().join("Folder");
    let sibling = directory.path().join("Sibling");
    let child = sibling.join("child.txt");
    fs::create_dir(&source)?;
    fs::create_dir(&sibling)?;
    fs::write(&child, b"child")?;
    if !case_query_supported(directory.path())? {
        return Ok(());
    }
    let backend = WindowsRenameBackend;
    let request = PlanRequest::new(
        ModelRevision::new(1),
        vec![
            directory_intent(0, &source, directory.path(), "Renamed"),
            RenameIntent::new(
                EntryId::new(1),
                verbatim_legacy_path(&child),
                verbatim_legacy_path(&sibling),
                "child.txt",
                EntryKind::File,
            ),
        ],
    );

    let plan = RenamePlanner::new(&backend).plan(request)?;
    assert_eq!(plan.changed_count(), 1);
    assert_eq!(plan.rows()[0].entry(), EntryId::new(0));
    assert!(source.is_dir());
    assert_eq!(fs::read(&child)?, b"child");
    assert!(!directory.path().join("Renamed").exists());
    Ok(())
}

#[test]
fn resolved_source_unifies_verbatim_aliases_and_distinguishes_hardlink_names()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let source = directory.path().join("original-long-file-name.txt");
    let hardlink = directory.path().join("separate-hard-link.txt");
    fs::write(&source, b"source")?;
    fs::hard_link(&source, &hardlink)?;
    if !case_query_supported(directory.path())? {
        return Ok(());
    }
    let backend = WindowsRenameBackend;

    let ordinary = backend.resolve_source(&legacy_path(&source))?;
    let verbatim = backend.resolve_source(&verbatim_legacy_path(&source))?;
    let distinct_hardlink = backend.resolve_source(&legacy_path(&hardlink))?;
    let ordinary_key = ordinary
        .entry_key()
        .ok_or_else(|| std::io::Error::other("ordinary source key missing"))?;
    let verbatim_key = verbatim
        .entry_key()
        .ok_or_else(|| std::io::Error::other("verbatim source key missing"))?;
    let hardlink_key = distinct_hardlink
        .entry_key()
        .ok_or_else(|| std::io::Error::other("hardlink source key missing"))?;

    assert_eq!(ordinary_key, verbatim_key);
    assert_ne!(ordinary_key, hardlink_key);
    assert_eq!(ordinary.path(), &legacy_path(&source));
    assert_eq!(verbatim.path(), &verbatim_legacy_path(&source));
    Ok(())
}

#[test]
fn planner_rejects_duplicate_destinations_through_parent_spelling_aliases()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let source_parent = directory.path().join("source");
    let destination_parent = directory.path().join("destination-parent-long-name");
    fs::create_dir(&source_parent)?;
    fs::create_dir(&destination_parent)?;
    let source_a = source_parent.join("a.txt");
    let source_b = source_parent.join("b.txt");
    fs::write(&source_a, b"a")?;
    fs::write(&source_b, b"b")?;
    if !case_query_supported(directory.path())? {
        return Ok(());
    }
    let backend = WindowsRenameBackend;
    let request = PlanRequest::with_scope(
        ModelRevision::new(1),
        vec![
            intent(0, &source_a, &destination_parent, "same.txt"),
            RenameIntent::new(
                EntryId::new(1),
                legacy_path(&source_b),
                verbatim_legacy_path(&destination_parent),
                "same.txt",
                EntryKind::File,
            ),
        ],
        MoveScope::SameVolumeFilesOnly,
    );

    let Err(error) = RenamePlanner::new(&backend).plan(request) else {
        return Err(std::io::Error::other("aliased duplicate destination was accepted").into());
    };
    assert_eq!(error.issues().len(), 2);
    assert!(
        error
            .issues()
            .iter()
            .all(|issue| issue.kind == PlanIssueKind::DuplicateDestination)
    );
    assert_eq!(fs::read(&source_a)?, b"a");
    assert_eq!(fs::read(&source_b)?, b"b");
    assert!(!destination_parent.join("same.txt").exists());
    Ok(())
}

#[test]
fn cancelled_rollback_restores_the_actual_mixed_case_source_name()
-> Result<(), Box<dyn std::error::Error>> {
    const ACTUAL_LEAF: &str = "Original-Mixed-Case-Long-Name.txt";

    let directory = tempfile::tempdir()?;
    let source = directory.path().join(ACTUAL_LEAF);
    fs::write(&source, b"original")?;
    if !case_query_supported(directory.path())? {
        return Ok(());
    }
    let uppercase_alias = directory.path().join(ACTUAL_LEAF.to_ascii_uppercase());

    assert_cancelled_alias_rollback_preserves_actual_name(
        directory.path(),
        &uppercase_alias,
        OsStr::new(ACTUAL_LEAF),
    )
}

#[test]
fn cancelled_rollback_restores_the_actual_long_name_from_a_short_alias_when_available()
-> Result<(), Box<dyn std::error::Error>> {
    const ACTUAL_LEAF: &str = "Original-Long-Source-Name-For-Short-Alias.txt";

    let directory = tempfile::tempdir()?;
    let source = directory.path().join(ACTUAL_LEAF);
    fs::write(&source, b"original")?;
    if !case_query_supported(directory.path())? {
        return Ok(());
    }
    let Some(short_alias) = existing_short_path(&source)? else {
        eprintln!("DARKRENAMER_OPTIONAL_SKIP capability=short-name reason=unavailable");
        return Ok(());
    };

    assert_cancelled_alias_rollback_preserves_actual_name(
        directory.path(),
        &short_alias,
        OsStr::new(ACTUAL_LEAF),
    )
}

#[test]
fn planner_rejects_source_aliases_and_executes_distinct_hardlink_names()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let source = directory.path().join("original-long-file-name.txt");
    let hardlink = directory.path().join("separate-hard-link.txt");
    fs::write(&source, b"source")?;
    fs::hard_link(&source, &hardlink)?;
    if !case_query_supported(directory.path())? {
        return Ok(());
    }
    let mut backend = WindowsRenameBackend;

    for (revision, alias_name) in [(1, "original-long-file-name.txt"), (2, "renamed-alias.txt")] {
        let request = PlanRequest::new(
            ModelRevision::new(revision),
            vec![
                intent(0, &source, directory.path(), "renamed-source.txt"),
                RenameIntent::new(
                    EntryId::new(1),
                    verbatim_legacy_path(&source),
                    verbatim_legacy_path(directory.path()),
                    alias_name,
                    EntryKind::File,
                ),
            ],
        );
        let Err(error) = RenamePlanner::new(&backend).plan(request) else {
            return Err(
                std::io::Error::other("ordinary/verbatim source aliases were accepted").into(),
            );
        };
        assert_eq!(error.issues().len(), 2);
        assert!(
            error
                .issues()
                .iter()
                .all(|issue| issue.kind == PlanIssueKind::DuplicateSource)
        );
    }

    let plan = RenamePlanner::new(&backend).plan(PlanRequest::new(
        ModelRevision::new(3),
        vec![
            intent(0, &source, directory.path(), "renamed-source.txt"),
            intent(1, &hardlink, directory.path(), "separate-hard-link.txt"),
        ],
    ))?;
    let id = plan.id();
    let revision = plan.revision();
    let mut journal = MemoryJournal::new();
    let report = RenameExecutor::new(&mut backend, &mut journal)
        .execute(plan.confirm_presented(id, revision)?)?;
    let renamed_source = directory.path().join("renamed-source.txt");
    assert_eq!(report.outcome(), &ExecutionOutcome::Completed);
    assert!(!source.exists());
    assert_eq!(fs::read(&renamed_source)?, b"source");
    assert_eq!(fs::read(&hardlink)?, b"source");

    let plan = RenamePlanner::new(&backend).plan(PlanRequest::new(
        ModelRevision::new(4),
        vec![
            intent(0, &renamed_source, directory.path(), "renamed-source-2.txt"),
            intent(1, &hardlink, directory.path(), "hard-link-2.txt"),
        ],
    ))?;
    let id = plan.id();
    let revision = plan.revision();
    let mut journal = MemoryJournal::new();
    let report = RenameExecutor::new(&mut backend, &mut journal)
        .execute(plan.confirm_presented(id, revision)?)?;
    assert_eq!(report.outcome(), &ExecutionOutcome::Completed);
    assert_eq!(
        fs::read(directory.path().join("renamed-source-2.txt"))?,
        b"source"
    );
    assert_eq!(
        fs::read(directory.path().join("hard-link-2.txt"))?,
        b"source"
    );
    Ok(())
}

#[test]
fn planner_rejects_an_existing_short_name_source_alias_when_available()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let source = directory
        .path()
        .join("source-name-long-enough-for-short-alias.txt");
    fs::write(&source, b"source")?;
    if !case_query_supported(directory.path())? {
        return Ok(());
    }
    let Some(short_source) = existing_short_path(&source)? else {
        eprintln!("DARKRENAMER_OPTIONAL_SKIP capability=short-name reason=unavailable");
        return Ok(());
    };
    let short_parent = short_source
        .parent()
        .ok_or_else(|| std::io::Error::other("short source parent missing"))?;
    let short_leaf = short_source
        .file_name()
        .ok_or_else(|| std::io::Error::other("short source leaf missing"))?
        .encode_wide()
        .collect::<Vec<_>>();
    let backend = WindowsRenameBackend;
    let request = PlanRequest::new(
        ModelRevision::new(1),
        vec![
            intent(0, &source, directory.path(), "renamed.txt"),
            RenameIntent::new(
                EntryId::new(1),
                legacy_path(&short_source),
                legacy_path(short_parent),
                LegacyText::from_units(short_leaf),
                EntryKind::File,
            ),
        ],
    );

    let Err(error) = RenamePlanner::new(&backend).plan(request) else {
        return Err(std::io::Error::other("long/short source aliases were accepted").into());
    };
    assert_eq!(error.issues().len(), 2);
    assert!(
        error
            .issues()
            .iter()
            .all(|issue| issue.kind == PlanIssueKind::DuplicateSource)
    );
    assert!(source.is_file());
    assert!(!directory.path().join("renamed.txt").exists());
    Ok(())
}

#[test]
fn occupied_distinct_destination_is_never_replaced() -> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let source = directory.path().join("source.txt");
    let destination = directory.path().join("occupied.txt");
    fs::write(&source, b"source sentinel\n")?;
    fs::write(&destination, b"distinct destination sentinel\n")?;
    if !case_query_supported(directory.path())? {
        return Ok(());
    }

    let inventory = || -> std::io::Result<BTreeSet<std::ffi::OsString>> {
        fs::read_dir(directory.path())?
            .map(|entry| entry.map(|entry| entry.file_name()))
            .collect()
    };
    let initial_inventory = inventory()?;
    let source_contents = fs::read(&source)?;
    let destination_contents = fs::read(&destination)?;
    let source_size = fs::metadata(&source)?.len();
    let destination_size = fs::metadata(&destination)?.len();
    let mut backend = WindowsRenameBackend;
    let source_snapshot = backend.observe(&legacy_path(&source))?;
    let destination_snapshot = backend.observe(&legacy_path(&destination))?;
    let source_identity = source_snapshot
        .entry
        .ok_or_else(|| std::io::Error::other("source identity missing"))?
        .identity;
    let destination_identity = destination_snapshot
        .entry
        .ok_or_else(|| std::io::Error::other("destination identity missing"))?
        .identity;
    assert_ne!(source_identity, destination_identity);
    let operation = RenameOperation::new(
        legacy_path(&source),
        legacy_path(&destination),
        source_identity,
        source_snapshot.parent,
        destination_snapshot.parent,
    );

    let error = backend
        .rename_no_replace(&operation)
        .err()
        .ok_or_else(|| std::io::Error::other("occupied destination was replaced"))?;

    assert_eq!(error.certainty, MutationCertainty::NotApplied);
    assert_eq!(backend.observe(&legacy_path(&source))?, source_snapshot);
    assert_eq!(
        backend.observe(&legacy_path(&destination))?,
        destination_snapshot
    );
    assert_eq!(fs::read(&source)?, source_contents);
    assert_eq!(fs::read(&destination)?, destination_contents);
    assert_eq!(fs::metadata(&source)?.len(), source_size);
    assert_eq!(fs::metadata(&destination)?.len(), destination_size);
    assert_eq!(inventory()?, initial_inventory);
    Ok(())
}

#[test]
fn hard_link_destination_is_never_replaced() -> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let source = directory.path().join("source.txt");
    let hard_link = directory.path().join("hard-link.txt");
    fs::write(&source, b"source")?;
    fs::hard_link(&source, &hard_link)?;
    if !case_query_supported(directory.path())? {
        return Ok(());
    }
    let mut backend = WindowsRenameBackend;
    let source_snapshot = backend.observe(&legacy_path(&source))?;
    let destination_snapshot = backend.observe(&legacy_path(&hard_link))?;
    let source_entry = source_snapshot
        .entry
        .ok_or_else(|| std::io::Error::other("source identity missing"))?;
    let operation = RenameOperation::new(
        legacy_path(&source),
        legacy_path(&hard_link),
        source_entry.identity,
        source_snapshot.parent,
        destination_snapshot.parent,
    );
    let error = backend
        .rename_no_replace(&operation)
        .err()
        .ok_or_else(|| std::io::Error::other("hard-link destination was replaced"))?;
    assert_eq!(error.certainty, MutationCertainty::NotApplied);
    assert_eq!(fs::read(&source)?, b"source");
    assert_eq!(fs::read(&hard_link)?, b"source");
    Ok(())
}

#[test]
fn native_rename_refuses_a_source_leaf_spelling_mismatch_without_mutation()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let source = directory.path().join("Source-Mixed-Case.txt");
    let source_alias = directory.path().join("SOURCE-MIXED-CASE.TXT");
    let destination = directory.path().join("renamed.txt");
    fs::write(&source, b"source")?;
    if !case_query_supported(directory.path())? {
        return Ok(());
    }
    let mut backend = WindowsRenameBackend;
    let source_snapshot = backend.observe(&legacy_path(&source))?;
    let destination_snapshot = backend.observe(&legacy_path(&destination))?;
    let operation = RenameOperation::with_authorization(
        legacy_path(&source_alias),
        legacy_path(&destination),
        source_snapshot
            .entry
            .ok_or_else(|| std::io::Error::other("source identity missing"))?
            .identity,
        source_snapshot.parent,
        destination_snapshot.parent,
        EntryKind::File,
        MoveScope::SameParent,
    );

    let error = backend
        .rename_no_replace(&operation)
        .err()
        .ok_or_else(|| std::io::Error::other("source spelling mismatch was renamed"))?;

    assert_eq!(error.code, 1168);
    assert_eq!(error.certainty, MutationCertainty::NotApplied);
    assert_eq!(fs::read(&source)?, b"source");
    assert!(!destination.exists());
    assert_eq!(
        fs::read_dir(directory.path())?
            .map(|entry| entry.map(|entry| entry.file_name()))
            .collect::<Result<Vec<_>, _>>()?,
        vec![OsStr::new("Source-Mixed-Case.txt").to_os_string()]
    );
    Ok(())
}

#[test]
fn native_rename_refuses_an_existing_delete_handle_but_allows_an_ordinary_reader()
-> Result<(), Box<dyn std::error::Error>> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::{
        DELETE, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE,
        FILE_SHARE_READ, FILE_SHARE_WRITE, SYNCHRONIZE,
    };

    let directory = tempfile::tempdir()?;
    let source = directory.path().join("source.txt");
    let destination = directory.path().join("destination.txt");
    fs::write(&source, b"source")?;
    if !case_query_supported(directory.path())? {
        return Ok(());
    }
    let mut backend = WindowsRenameBackend;
    let source_snapshot = backend.observe(&legacy_path(&source))?;
    let destination_snapshot = backend.observe(&legacy_path(&destination))?;
    let operation = RenameOperation::with_authorization(
        legacy_path(&source),
        legacy_path(&destination),
        source_snapshot
            .entry
            .ok_or_else(|| std::io::Error::other("source identity missing"))?
            .identity,
        source_snapshot.parent,
        destination_snapshot.parent,
        EntryKind::File,
        MoveScope::SameParent,
    );
    let competing_delete = fs::OpenOptions::new()
        .access_mode(DELETE | FILE_READ_ATTRIBUTES | SYNCHRONIZE)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(&source)?;

    let error = backend
        .rename_no_replace(&operation)
        .err()
        .ok_or_else(|| std::io::Error::other("existing delete handle did not block rename"))?;
    assert_eq!(error.code, 32);
    assert_eq!(error.certainty, MutationCertainty::NotApplied);
    assert_eq!(fs::read(&source)?, b"source");
    assert!(!destination.exists());
    drop(competing_delete);

    let reader = fs::File::open(&source)?;
    backend.rename_no_replace(&operation)?;
    assert_eq!(fs::read(&destination)?, b"source");
    assert!(!source.exists());
    drop(reader);
    Ok(())
}

#[test]
fn intermediate_reparse_and_unsupported_prefix_are_rejected_when_available()
-> Result<(), Box<dyn std::error::Error>> {
    use std::os::windows::fs::symlink_dir;

    let directory = tempfile::tempdir()?;
    let target = directory.path().join("target-parent");
    fs::create_dir(&target)?;
    fs::write(target.join("a.txt"), b"a")?;
    if !case_query_supported(directory.path())? {
        return Ok(());
    }
    let link = directory.path().join("junction");
    if let Err(error) = symlink_dir(&target, &link) {
        if windows_capabilities::is_symlink_creation_capability_error(&error) {
            windows_capabilities::unavailable(
                "symlink-creation",
                error.raw_os_error(),
                "permission-denied-or-privilege-not-held",
            )?;
            return Ok(());
        }
        return Err(error.into());
    }
    let backend = WindowsRenameBackend;
    assert!(backend.observe(&legacy_path(&link.join("a.txt"))).is_err());
    assert!(JournalRoot::open(&link).is_err());
    let unc_error = backend
        .validate_path_environment(&LegacyText::from("\\\\server\\share\\folder\\child.txt"))
        .err()
        .ok_or_else(|| std::io::Error::other("UNC path was accepted"))?;
    assert_eq!(unc_error.code, 53);
    assert!(
        backend
            .observe(&LegacyText::from("\\\\.\\C:\\unsupported.txt"))
            .is_err()
    );
    Ok(())
}

fn set_directory_case_sensitive(path: &std::path::Path, enabled: bool) -> std::io::Result<()> {
    use std::mem::size_of;
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_CASE_SENSITIVE_INFO, FILE_FLAG_BACKUP_SEMANTICS, FILE_READ_ATTRIBUTES,
        FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, FILE_WRITE_ATTRIBUTES,
        FileCaseSensitiveInfo, SetFileInformationByHandle,
    };
    use windows_sys::Win32::System::SystemServices::FILE_CS_FLAG_CASE_SENSITIVE_DIR;

    let file = fs::OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES | FILE_WRITE_ATTRIBUTES)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)?;
    let info = FILE_CASE_SENSITIVE_INFO {
        Flags: if enabled {
            FILE_CS_FLAG_CASE_SENSITIVE_DIR
        } else {
            0
        },
    };
    let size = u32::try_from(size_of::<FILE_CASE_SENSITIVE_INFO>())
        .map_err(|_| std::io::Error::from(std::io::ErrorKind::InvalidInput))?;
    // SAFETY: file is a live directory handle and info is a correctly aligned,
    // fully initialized buffer of the exact checked size for this synchronous call.
    let success = unsafe {
        SetFileInformationByHandle(
            file.as_raw_handle(),
            FileCaseSensitiveInfo,
            std::ptr::from_ref(&info).cast(),
            size,
        )
    };
    if success == 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(())
    }
}

struct CaseSensitiveFixtureGuard {
    path: Option<std::path::PathBuf>,
    remove_directory: bool,
}

impl CaseSensitiveFixtureGuard {
    fn new(path: &std::path::Path, remove_directory: bool) -> Self {
        Self {
            path: Some(path.to_path_buf()),
            remove_directory,
        }
    }

    fn cleanup(&mut self) -> std::io::Result<()> {
        let Some(path) = self.path.as_deref() else {
            return Ok(());
        };
        empty_directory(path)?;
        if self.remove_directory {
            fs::remove_dir(path)?;
        }
        self.path = None;
        Ok(())
    }
}

impl Drop for CaseSensitiveFixtureGuard {
    fn drop(&mut self) {
        if let Some(path) = self.path.as_deref() {
            let _ = empty_directory(path);
            if self.remove_directory {
                let _ = fs::remove_dir(path);
            }
        }
    }
}

fn empty_directory(path: &std::path::Path) -> std::io::Result<()> {
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        let metadata = fs::symlink_metadata(entry.path())?;
        if metadata.is_dir() && !metadata.file_type().is_symlink() {
            fs::remove_dir_all(entry.path())?;
        } else {
            fs::remove_file(entry.path())?;
        }
    }
    Ok(())
}

#[test]
fn case_sensitive_parent_is_explicitly_unsupported_when_platform_allows_fixture()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let configured_fixture = std::env::var_os("DARKRENAMER_CASE_SENSITIVE_FIXTURE_ROOT");
    let (parent, remove_fixture_directory) = if let Some(configured_fixture) = configured_fixture {
        let parent = PathBuf::from(configured_fixture);
        let temporary = std::env::var_os("TEMP")
            .map(PathBuf::from)
            .ok_or_else(|| std::io::Error::other("isolated TEMP is unavailable"))?;
        if parent.parent() != Some(temporary.as_path())
            || parent.file_name() != Some(OsStr::new("case-sensitive-fixture"))
        {
            return Err(std::io::Error::other(
                "case-sensitive fixture is outside the isolated temporary root",
            )
            .into());
        }
        let metadata = fs::symlink_metadata(&parent)?;
        if !metadata.is_dir() || metadata.file_type().is_symlink() {
            return Err(std::io::Error::other(
                "configured case-sensitive fixture is not an ordinary directory",
            )
            .into());
        }
        if fs::read_dir(&parent)?.next().is_some() {
            return Err(
                std::io::Error::other("configured case-sensitive fixture is not empty").into(),
            );
        }
        (parent, false)
    } else {
        let parent = directory.path().join("case-sensitive");
        fs::create_dir(&parent)?;
        if let Err(error) = set_directory_case_sensitive(&parent, true) {
            if matches!(error.raw_os_error(), Some(5 | 50 | 87)) {
                windows_capabilities::unavailable(
                    "case-sensitive-directory-fixture",
                    error.raw_os_error(),
                    "fixture-setup-failed",
                )?;
                return Ok(());
            }
            return Err(error.into());
        }
        (parent, true)
    };
    let mut fixture = CaseSensitiveFixtureGuard::new(&parent, remove_fixture_directory);
    let unrelated = directory.path().join("unrelated.txt");
    fs::write(&unrelated, b"keep")?;
    let source = parent.join("a.txt");
    fs::write(&source, b"a")?;

    let backend = WindowsRenameBackend;
    let mut model = LegacyList::new();
    assert_eq!(
        model.append(LegacyListItem::new(legacy_path(&source), false, 1, 2, 3,)),
        Ok(true)
    );
    let model_before = model.clone();
    let revision = ModelRevision::new(11);
    let destination_parent_error = backend
        .validate_destination_parent(&legacy_path(&parent))
        .err();
    let environment_error = backend
        .validate_path_environment(&legacy_path(&source))
        .err();
    let request = PlanRequest::new(
        ModelRevision::new(1),
        vec![intent(0, &source, &parent, "b.txt")],
    );
    let plan_error = RenamePlanner::new(&backend).plan(request).err();
    let root_error = JournalRoot::open(&parent).err();
    fixture.cleanup()?;

    if remove_fixture_directory {
        assert!(!parent.exists());
    } else {
        assert!(parent.is_dir());
        assert!(fs::read_dir(&parent)?.next().is_none());
    }
    assert_eq!(fs::read(&unrelated)?, b"keep");
    assert!(directory.path().is_dir());

    assert_eq!(environment_error.map(|error| error.code), Some(50));
    assert_eq!(destination_parent_error.map(|error| error.code), Some(50));
    assert_eq!(model, model_before);
    assert_eq!(revision, ModelRevision::new(11));
    assert!(plan_error.is_some_and(|error| {
        error
            .issues()
            .iter()
            .any(|issue| issue.kind == PlanIssueKind::UnsupportedCaseSensitiveParent)
    }));
    assert!(root_error.is_some_and(|error| {
        error.kind == FileJournalErrorKind::Io && error.os_code == Some(50)
    }));
    Ok(())
}

#[test]
fn final_reparse_and_journal_root_reparse_are_rejected_when_fixture_is_available()
-> Result<(), Box<dyn std::error::Error>> {
    use std::os::windows::fs::{symlink_dir, symlink_file};

    let directory = tempfile::tempdir()?;
    let target = directory.path().join("target.txt");
    let link = directory.path().join("link.txt");
    fs::write(&target, b"target")?;
    if !case_query_supported(directory.path())? {
        return Ok(());
    }
    if let Err(error) = symlink_file(&target, &link) {
        if windows_capabilities::is_symlink_creation_capability_error(&error) {
            windows_capabilities::unavailable(
                "symlink-creation",
                error.raw_os_error(),
                "permission-denied-or-privilege-not-held",
            )?;
            return Ok(());
        }
        return Err(error.into());
    }
    let backend = WindowsRenameBackend;
    let request = PlanRequest::new(
        ModelRevision::new(1),
        vec![intent(0, &link, directory.path(), "renamed.txt")],
    );
    let error = RenamePlanner::new(&backend)
        .plan(request)
        .err()
        .ok_or_else(|| std::io::Error::other("final reparse was accepted"))?;
    assert!(matches!(
        error.issues()[0].kind,
        PlanIssueKind::ReparseSource | PlanIssueKind::MissingSource
    ));

    let root_target = directory.path().join("journal-root");
    let root_link = directory.path().join("journal-link");
    fs::create_dir(&root_target)?;
    if let Err(error) = symlink_dir(&root_target, &root_link) {
        if windows_capabilities::is_symlink_creation_capability_error(&error) {
            windows_capabilities::unavailable(
                "symlink-creation",
                error.raw_os_error(),
                "permission-denied-or-privilege-not-held",
            )?;
            return Ok(());
        }
        return Err(error.into());
    }
    assert!(JournalRoot::open(root_link).is_err());
    Ok(())
}

#[test]
fn journal_child_handle_is_exclusive_and_relative_to_retained_root()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    if !case_query_supported(directory.path())? {
        return Ok(());
    }
    let root = JournalRoot::open(directory.path())?;
    let mut journal = FileJournal::create_new(&root, "exclusive.drj")?;
    let competing = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(directory.path().join("exclusive.drj"));
    assert!(competing.is_err());
    assert!(
        fs::rename(
            directory.path().join("exclusive.drj"),
            directory.path().join("substituted.drj"),
        )
        .is_err()
    );
    journal.mark_delete_if_safe()?;
    assert!(fs::write(directory.path().join("exclusive.drj"), b"replacement").is_err());
    drop(journal);
    assert!(!directory.path().join("exclusive.drj").exists());
    fs::write(directory.path().join("exclusive.drj"), b"replacement")?;
    assert_eq!(
        fs::read(directory.path().join("exclusive.drj"))?,
        b"replacement"
    );
    Ok(())
}

#[test]
fn planner_file_journal_backend_and_model_complete_one_production_path()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    if !case_query_supported(directory.path())? {
        return Ok(());
    }
    let source = directory.path().join("before.txt");
    fs::write(&source, b"content")?;
    let mut model = LegacyList::new();
    assert_eq!(
        model.append(LegacyListItem::new(legacy_path(&source), false, 7, 8, 9,)),
        Ok(true)
    );
    assert_eq!(model.manual_change(0, "after.txt"), Ok(true));
    let mut backend = WindowsRenameBackend;
    let root = JournalRoot::open(directory.path())?;
    let substituted_root = directory.path().with_extension("substituted-root");
    if fs::rename(directory.path(), &substituted_root).is_ok() {
        let _ = fs::rename(&substituted_root, directory.path());
        return Err(std::io::Error::other("retained journal root was substituted").into());
    }
    let candidate_path = directory.path().join("candidate.drj");
    let active_path = directory.path().join("active.drj");
    let mut journal = FileJournal::create_candidate(&root, "candidate.drj", "active.drj")?;
    assert!(
        fs::rename(&candidate_path, directory.path().join("substituted.drj")).is_err(),
        "exclusive candidate journal was substituted"
    );
    let plan =
        RenamePlanner::new(&backend).plan(build_plan_request(&model, ModelRevision::new(1)))?;
    let id = plan.id();
    let revision = plan.revision();

    let report = RenameExecutor::new(&mut backend, &mut journal)
        .execute(plan.confirm_presented(id, revision)?)?;

    assert_eq!(report.outcome(), &ExecutionOutcome::Completed);
    assert!(!candidate_path.exists());
    assert!(active_path.exists());
    assert_eq!(journal.path(), active_path);
    assert!(apply_execution_report(&mut model, &report));
    assert_eq!(
        model.items()[0].source_path(),
        &legacy_path(&directory.path().join("after.txt"))
    );
    assert!(journal.is_terminal());
    Ok(())
}

#[test]
fn benchmark_topology_parser_accepts_documented_values_and_rejects_unknown_values() {
    assert_eq!(
        BenchmarkTopology::parse(None).ok(),
        Some(BenchmarkTopology::Same)
    );
    assert_eq!(
        BenchmarkTopology::parse(Some("same-parent")).ok(),
        Some(BenchmarkTopology::Same)
    );
    assert_eq!(
        BenchmarkTopology::parse(Some("unique-parent")).ok(),
        Some(BenchmarkTopology::Unique)
    );
    assert_eq!(
        BenchmarkTopology::parse(Some("deep-parent")).ok(),
        Some(BenchmarkTopology::Deep)
    );
    assert!(BenchmarkTopology::parse(Some("shared-deep")).is_err());
    assert!(BenchmarkTopology::parse(Some("unknown")).is_err());
}

#[test]
fn benchmark_variant_parser_defaults_to_baseline_and_rejects_unknown_values() {
    assert_eq!(
        BenchmarkVariant::parse(EnvironmentInput::Missing).ok(),
        Some(BenchmarkVariant::Baseline)
    );
    assert_eq!(
        BenchmarkVariant::parse(EnvironmentInput::Unicode("baseline")).ok(),
        Some(BenchmarkVariant::Baseline)
    );
    assert_eq!(
        BenchmarkVariant::parse(EnvironmentInput::Unicode("validation-skip-estimate")).ok(),
        Some(BenchmarkVariant::ValidationSkipEstimate)
    );
    assert!(BenchmarkVariant::parse(EnvironmentInput::Unicode("memo")).is_err());
    assert!(BenchmarkVariant::parse(EnvironmentInput::Unicode("validation-memo")).is_err());
    assert!(BenchmarkVariant::parse(EnvironmentInput::Unicode("unknown")).is_err());
    assert!(BenchmarkVariant::parse(EnvironmentInput::NonUnicode).is_err());
}

#[test]
fn benchmark_source_sha_parser_and_output_metadata_are_strict()
-> Result<(), Box<dyn std::error::Error>> {
    const SHA: &str = "0123456789abcdef0123456789abcdef01234567";
    let source_sha = BenchmarkSourceSha::parse(EnvironmentInput::Unicode(SHA))?;
    assert_eq!(source_sha.as_str(), SHA);
    assert!(BenchmarkSourceSha::parse(EnvironmentInput::Missing).is_err());
    assert!(BenchmarkSourceSha::parse(EnvironmentInput::NonUnicode).is_err());
    assert!(
        BenchmarkSourceSha::parse(EnvironmentInput::Unicode(
            "0123456789abcdef0123456789abcdef0123456"
        ))
        .is_err()
    );
    assert!(
        BenchmarkSourceSha::parse(EnvironmentInput::Unicode(
            "0123456789abcdef0123456789abcdef0123456G"
        ))
        .is_err()
    );
    assert!(
        BenchmarkSourceSha::parse(EnvironmentInput::Unicode(
            "0123456789abcdef0123456789abcdef0123456A"
        ))
        .is_err()
    );

    let metadata = BenchmarkMetadata {
        media: "virtual",
        count: 100,
        topology: BenchmarkTopology::Same,
        variant: BenchmarkVariant::ValidationSkipEstimate,
        evidence_class: BenchmarkEvidenceClass::DirectionalHosted,
        iteration: BenchmarkIteration(1),
        source_sha: source_sha.as_str(),
        instrumentation_revision: BENCHMARK_INSTRUMENTATION_REVISION,
    };
    assert_eq!(metadata.source_sha, SHA);
    assert_eq!(metadata.instrumentation_revision, "parent-validation-v1");
    assert_eq!(metadata.variant.as_str(), "validation-skip-estimate");
    Ok(())
}

#[test]
fn virtual_execution_receipt_has_a_distinct_complete_schema()
-> Result<(), Box<dyn std::error::Error>> {
    let metadata = BenchmarkMetadata {
        media: "virtual",
        count: 100,
        topology: BenchmarkTopology::Same,
        variant: BenchmarkVariant::Baseline,
        evidence_class: BenchmarkEvidenceClass::VirtualExecution,
        iteration: BenchmarkIteration(0),
        source_sha: "0123456789abcdef0123456789abcdef01234567",
        instrumentation_revision: VIRTUAL_BENCHMARK_INSTRUMENTATION_REVISION,
    };
    let mut backend = BackendMetrics::default();
    backend.rename.calls = 100;
    backend.rename.elapsed = Duration::from_micros(500);
    let mut journal = JournalMetrics::default();
    journal.begin.calls = 1;
    journal.prepared.calls = 100;
    journal.completed.calls = 100;
    journal.terminal.calls = 1;
    let durable = DurableBenchmarkMetrics {
        execution: Duration::from_millis(25),
        backend,
        journal,
    };
    let line = virtual_execution_receipt(
        metadata,
        Duration::from_millis(10),
        Duration::from_millis(11),
        Duration::from_millis(12),
        &durable,
        Duration::from_millis(13),
        Duration::from_millis(14),
    );
    let mut fields = std::collections::BTreeMap::new();
    let mut parts = line.split(',');
    assert_eq!(parts.next(), Some("darkrenamer_benchmark_virtual_v1"));
    for pair in parts {
        let (key, value) = pair
            .split_once('=')
            .ok_or_else(|| std::io::Error::other("receipt field lacks key or value"))?;
        assert!(
            fields.insert(key, value).is_none(),
            "duplicate receipt field"
        );
    }
    for (key, expected) in [
        ("schema_version", "1"),
        ("status", "completed"),
        ("evidence_class", "virtual-execution"),
        ("scope", "vm-durable"),
        ("instrumentation_revision", "vm-durable-v1"),
        ("recorded", "false"),
        ("setup_us", "10000"),
        ("planning_us", "11000"),
        ("preflight_us", "12000"),
        ("execution_us", "25000"),
        ("verification_us", "13000"),
        ("cleanup_us", "14000"),
        ("attempted_files", "100"),
        ("successful_files", "100"),
        ("failed_files", "0"),
        ("verified_files", "100"),
        ("backend_rename_calls", "100"),
        ("backend_rename_us", "500"),
        ("journal_begin_calls", "1"),
        ("journal_prepared_calls", "100"),
        ("journal_completed_calls", "100"),
        ("journal_terminal_calls", "1"),
        ("journal_removed", "true"),
        ("fixture_removed", "true"),
    ] {
        assert_eq!(fields.get(key).copied(), Some(expected), "{key}");
    }
    Ok(())
}

#[test]
fn validation_skip_estimate_never_caches_failed_or_structurally_invalid_paths() {
    let failed = ValidationMemoBackend::new(ScriptedValidationBackend::new(true));
    let valid_path = LegacyText::from("C:\\work\\file.txt");
    assert!(failed.validate_path_environment(&valid_path).is_err());
    assert!(failed.validate_path_environment(&valid_path).is_err());
    assert_eq!(failed.inner.validation_calls.get(), 2);
    assert!(failed.validated_parents.borrow().is_empty());

    let invalid = ValidationMemoBackend::new(ScriptedValidationBackend::new(false));
    for path in [
        LegacyText::from("relative.txt"),
        LegacyText::from("C:\\work\\bad?.txt"),
    ] {
        assert!(invalid.validate_path_environment(&path).is_ok());
        assert!(invalid.validate_path_environment(&path).is_ok());
    }
    assert_eq!(invalid.inner.validation_calls.get(), 4);
    assert!(invalid.validated_parents.borrow().is_empty());
}

#[test]
fn validation_skip_estimate_matches_static_topology_fixtures_and_reduces_validation_calls()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    if !case_query_supported(directory.path())? {
        return Ok(());
    }
    for (topology, expected_estimate_validations) in [
        (BenchmarkTopology::Same, 1),
        (BenchmarkTopology::Unique, 2),
        (BenchmarkTopology::Deep, 1),
    ] {
        let topology_root = directory.path().join(topology.as_str());
        fs::create_dir(&topology_root)?;
        let parents = prepare_benchmark_parents(&topology_root, topology, 2)?;
        let fixtures = parents
            .into_iter()
            .enumerate()
            .map(|(index, parent)| {
                let source = parent.join(format!("source-{index}.txt"));
                let destination = parent.join(format!("renamed-{index}.txt"));
                fs::write(&source, format!("source-{index}"))?;
                Ok((parent, source, destination))
            })
            .collect::<Result<Vec<_>, std::io::Error>>()?;
        let make_intents = || {
            fixtures
                .iter()
                .enumerate()
                .map(|(index, (parent, source, _destination))| {
                    Ok(intent(
                        u32::try_from(index)?,
                        source,
                        parent,
                        &format!("renamed-{index}.txt"),
                    ))
                })
                .collect::<Result<Vec<_>, std::num::TryFromIntError>>()
        };

        let baseline_backend = BenchmarkBackend::new(BenchmarkVariant::Baseline);
        let baseline_plan = RenamePlanner::new(&baseline_backend)
            .plan(PlanRequest::new(ModelRevision::new(1), make_intents()?))?;
        let mut baseline_backend = baseline_backend.into_timed_inner();
        let baseline_metrics = baseline_backend.take_metrics();
        assert_timed_calls(baseline_metrics.validate, expected_estimate_validations);
        assert_timed_calls(baseline_metrics.observe, 4);

        let estimate_backend = BenchmarkBackend::new(BenchmarkVariant::ValidationSkipEstimate);
        let estimate_plan = RenamePlanner::new(&estimate_backend)
            .plan(PlanRequest::new(ModelRevision::new(1), make_intents()?))?;
        let mut estimate_backend = estimate_backend.into_timed_inner();
        let estimate_metrics = estimate_backend.take_metrics();
        assert_timed_calls(estimate_metrics.validate, expected_estimate_validations);
        assert_timed_calls(estimate_metrics.observe, 4);
        assert_eq!(baseline_plan.rows(), estimate_plan.rows());
        assert_eq!(baseline_plan.fingerprint(), estimate_plan.fingerprint());

        for (_parent, source, destination) in &fixtures {
            estimate_backend.validate_path_environment(&legacy_path(source))?;
            estimate_backend.validate_path_environment(&legacy_path(destination))?;
        }
        let fresh_validation_metrics = estimate_backend.take_metrics();
        assert_timed_calls(fresh_validation_metrics.validate, 4);
        assert_timed_calls(fresh_validation_metrics.observe, 0);
        assert_no_backend_calls(estimate_backend.take_metrics());

        for (_parent, source, destination) in &fixtures {
            assert!(source.is_file());
            assert!(!destination.exists());
        }
    }
    Ok(())
}

#[test]
fn validation_skip_estimate_is_removed_before_preflight_and_execution()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    if !case_query_supported(directory.path())? {
        return Ok(());
    }
    let source = directory.path().join("source.txt");
    let destination = directory.path().join("renamed.txt");
    fs::write(&source, b"content")?;
    let estimate_backend = BenchmarkBackend::new(BenchmarkVariant::ValidationSkipEstimate);
    let plan = RenamePlanner::new(&estimate_backend).plan(PlanRequest::new(
        ModelRevision::new(1),
        vec![intent(0, &source, directory.path(), "renamed.txt")],
    ))?;
    let mut execution_backend: TimedBackend<WindowsRenameBackend> =
        estimate_backend.into_timed_inner();
    let planning_metrics = execution_backend.take_metrics();
    assert_timed_calls(planning_metrics.validate, 1);

    execution_backend.validate_path_environment(&legacy_path(&source))?;
    execution_backend.validate_path_environment(&legacy_path(&destination))?;
    assert_timed_calls(execution_backend.take_metrics().validate, 2);
    let _requirements = preflight_plan(&plan, &mut execution_backend)?;
    let id = plan.id();
    let revision = plan.revision();
    let mut journal = MemoryJournal::new();
    let report = RenameExecutor::new(&mut execution_backend, &mut journal)
        .execute(plan.confirm_presented(id, revision)?)?;
    assert_eq!(report.outcome(), &ExecutionOutcome::Completed);
    assert!(!source.exists());
    assert_eq!(fs::read(destination)?, b"content");
    Ok(())
}

#[test]
fn benchmark_evidence_class_parser_and_media_pairings_are_strict() {
    assert_eq!(
        BenchmarkEvidenceClass::parse(EnvironmentInput::Missing).ok(),
        Some(BenchmarkEvidenceClass::Physical)
    );
    assert_eq!(
        BenchmarkEvidenceClass::parse(EnvironmentInput::Unicode("physical")).ok(),
        Some(BenchmarkEvidenceClass::Physical)
    );
    assert_eq!(
        BenchmarkEvidenceClass::parse(EnvironmentInput::Unicode("directional-hosted")).ok(),
        Some(BenchmarkEvidenceClass::DirectionalHosted)
    );
    assert_eq!(
        BenchmarkEvidenceClass::parse(EnvironmentInput::Unicode("virtual-execution")).ok(),
        Some(BenchmarkEvidenceClass::VirtualExecution)
    );
    assert!(BenchmarkEvidenceClass::parse(EnvironmentInput::Unicode("directional")).is_err());
    assert!(BenchmarkEvidenceClass::parse(EnvironmentInput::NonUnicode).is_err());

    assert!(
        BenchmarkEvidenceClass::Physical
            .validate_media("ssd")
            .is_ok()
    );
    assert!(
        BenchmarkEvidenceClass::Physical
            .validate_media("hdd")
            .is_ok()
    );
    assert!(
        BenchmarkEvidenceClass::Physical
            .validate_media("virtual")
            .is_err()
    );
    assert!(
        BenchmarkEvidenceClass::DirectionalHosted
            .validate_media("virtual")
            .is_ok()
    );
    assert!(
        BenchmarkEvidenceClass::DirectionalHosted
            .validate_media("ssd")
            .is_err()
    );
    assert!(
        BenchmarkEvidenceClass::DirectionalHosted
            .validate_media("hdd")
            .is_err()
    );
    assert!(
        BenchmarkEvidenceClass::VirtualExecution
            .validate_media("virtual")
            .is_ok()
    );
    for unsupported_media in ["ssd", "hdd", "hosted", ""] {
        assert!(
            BenchmarkEvidenceClass::VirtualExecution
                .validate_media(unsupported_media)
                .is_err()
        );
    }
    assert!(
        BenchmarkEvidenceClass::VirtualExecution
            .validate_variant(BenchmarkVariant::Baseline)
            .is_ok()
    );
    assert!(
        BenchmarkEvidenceClass::VirtualExecution
            .validate_variant(BenchmarkVariant::ValidationSkipEstimate)
            .is_err()
    );
    assert!(
        BenchmarkEvidenceClass::DirectionalHosted
            .validate_variant(BenchmarkVariant::ValidationSkipEstimate)
            .is_ok()
    );
    assert!(BenchmarkEvidenceClass::Physical.runs_execution());
    assert!(!BenchmarkEvidenceClass::DirectionalHosted.runs_execution());
    assert!(BenchmarkEvidenceClass::VirtualExecution.runs_execution());
    assert_eq!(BenchmarkEvidenceClass::Physical.scope(), "durable");
    assert_eq!(
        BenchmarkEvidenceClass::DirectionalHosted.scope(),
        "planning-only"
    );
    assert_eq!(
        BenchmarkEvidenceClass::VirtualExecution.scope(),
        "vm-durable"
    );
}

#[test]
fn benchmark_iteration_parser_distinguishes_warmup_and_recorded_runs()
-> Result<(), Box<dyn std::error::Error>> {
    let default = BenchmarkIteration::parse(EnvironmentInput::Missing)?;
    assert_eq!(default.value(), 1);
    assert!(default.recorded());

    let warmup = BenchmarkIteration::parse(EnvironmentInput::Unicode("0"))?;
    assert_eq!(warmup.value(), 0);
    assert!(!warmup.recorded());

    for value in ["1", "2", "3", "4", "5"] {
        let iteration = BenchmarkIteration::parse(EnvironmentInput::Unicode(value))?;
        assert!(iteration.recorded());
    }
    assert!(BenchmarkIteration::parse(EnvironmentInput::Unicode("6")).is_err());
    assert!(BenchmarkIteration::parse(EnvironmentInput::Unicode("-1")).is_err());
    assert!(BenchmarkIteration::parse(EnvironmentInput::Unicode("invalid")).is_err());
    assert!(BenchmarkIteration::parse(EnvironmentInput::NonUnicode).is_err());
    Ok(())
}

#[test]
fn private_root_acknowledgment_requires_exact_opt_in() {
    assert!(parse_private_root_acknowledgment(Some("1")).is_ok());
    assert!(parse_private_root_acknowledgment(None).is_err());
    assert!(parse_private_root_acknowledgment(Some("0")).is_err());
    assert!(parse_private_root_acknowledgment(Some("true")).is_err());
}

#[test]
fn benchmark_parent_preparation_preserves_each_topology() -> Result<(), Box<dyn std::error::Error>>
{
    let directory = tempfile::tempdir()?;
    let same_root = directory.path().join("same");
    let unique_root = directory.path().join("unique");
    let deep_root = directory.path().join("deep");
    fs::create_dir(&same_root)?;
    fs::create_dir(&unique_root)?;
    fs::create_dir(&deep_root)?;

    let same = prepare_benchmark_parents(&same_root, BenchmarkTopology::Same, 2)?;
    assert_eq!(same[0], same[1]);
    assert_eq!(same[0], same_root);

    let unique = prepare_benchmark_parents(&unique_root, BenchmarkTopology::Unique, 2)?;
    assert_ne!(unique[0], unique[1]);
    assert!(unique.iter().all(|parent| parent.starts_with(&unique_root)));

    let deep = prepare_benchmark_parents(&deep_root, BenchmarkTopology::Deep, 2)?;
    assert_eq!(deep[0], deep[1]);
    assert_eq!(
        deep[0].strip_prefix(&deep_root)?.components().count(),
        DEEP_PARENT_EXTRA_DEPTH
    );
    Ok(())
}

#[test]
fn direct_plan_reports_phase_separated_backend_and_journal_counts()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    if !case_query_supported(directory.path())? {
        return Ok(());
    }
    let first_source = directory.path().join("first-source.txt");
    let second_source = directory.path().join("second-source.txt");
    let first_destination = directory.path().join("first-renamed.txt");
    let second_destination = directory.path().join("second-renamed.txt");
    fs::write(&first_source, b"first")?;
    fs::write(&second_source, b"second")?;

    let mut backend = TimedBackend::new(WindowsRenameBackend);
    let plan = RenamePlanner::new(&backend).plan(PlanRequest::new(
        ModelRevision::new(1),
        vec![
            intent(0, &first_source, directory.path(), "first-renamed.txt"),
            intent(1, &second_source, directory.path(), "second-renamed.txt"),
        ],
    ))?;
    let planning = backend.take_metrics();
    assert_timed_calls(planning.validate, 1);
    assert_timed_calls(planning.observe, 4);
    assert_timed_calls(planning.rename, 0);

    let _requirements = preflight_plan(&plan, &mut backend)?;
    let preflight = backend.take_metrics();
    assert_timed_calls(preflight.validate, 0);
    // Direct schedules reuse the entry keys frozen by planning.
    assert_timed_calls(preflight.path_key, 0);
    assert_timed_calls(preflight.observe, 0);
    assert_timed_calls(preflight.descendant, 0);
    assert_timed_calls(preflight.nonce, 0);
    assert_timed_calls(preflight.rename, 0);

    let id = plan.id();
    let revision = plan.revision();
    let mut journal = TimedJournal::new(MemoryJournal::new());
    let report = RenameExecutor::new(&mut backend, &mut journal)
        .execute(plan.confirm_presented(id, revision)?)?;
    let execution = backend.take_metrics();
    let journal_metrics = journal.take_metrics();
    assert_timed_calls(execution.validate, 0);
    assert_timed_calls(execution.path_key, 0);
    assert_timed_calls(execution.observe, 4);
    assert_timed_calls(execution.descendant, 0);
    assert_timed_calls(execution.nonce, 0);
    assert_timed_calls(execution.rename, 2);
    assert_timed_calls(journal_metrics.begin, 1);
    assert_timed_calls(journal_metrics.prepared, 2);
    assert_timed_calls(journal_metrics.completed, 2);
    assert_timed_calls(journal_metrics.not_applied, 0);
    assert_timed_calls(journal_metrics.terminal, 1);

    let reset_backend = backend.take_metrics();
    assert_timed_calls(reset_backend.validate, 0);
    assert_timed_calls(reset_backend.path_key, 0);
    assert_timed_calls(reset_backend.observe, 0);
    assert_timed_calls(reset_backend.descendant, 0);
    assert_timed_calls(reset_backend.nonce, 0);
    assert_timed_calls(reset_backend.rename, 0);
    let reset_journal = journal.take_metrics();
    assert_timed_calls(reset_journal.begin, 0);
    assert_timed_calls(reset_journal.prepared, 0);
    assert_timed_calls(reset_journal.completed, 0);
    assert_timed_calls(reset_journal.not_applied, 0);
    assert_timed_calls(reset_journal.terminal, 0);

    assert_eq!(report.outcome(), &ExecutionOutcome::Completed);
    assert!(!first_source.exists());
    assert!(!second_source.exists());
    assert_eq!(fs::read(first_destination)?, b"first");
    assert_eq!(fs::read(second_destination)?, b"second");
    Ok(())
}

#[test]
#[ignore = "manual benchmark; set DARKRENAMER_BENCH_ROOT and DARKRENAMER_BENCH_COUNT"]
fn benchmark_durable_production_path() -> Result<(), Box<dyn std::error::Error>> {
    let benchmark_root = std::env::var_os("DARKRENAMER_BENCH_ROOT")
        .map(PathBuf::from)
        .ok_or_else(|| std::io::Error::other("DARKRENAMER_BENCH_ROOT is required"))?;
    let count = std::env::var("DARKRENAMER_BENCH_COUNT")
        .map_err(|_| std::io::Error::other("DARKRENAMER_BENCH_COUNT is required"))?
        .parse::<usize>()?;
    if !matches!(count, 100 | 1_000 | 10_000) {
        return Err(
            std::io::Error::other("DARKRENAMER_BENCH_COUNT must be 100, 1000, or 10000").into(),
        );
    }
    let media = std::env::var("DARKRENAMER_BENCH_MEDIA")
        .map_err(|_| std::io::Error::other("DARKRENAMER_BENCH_MEDIA is required"))?;
    let evidence_class = BenchmarkEvidenceClass::from_environment()?;
    evidence_class.validate_media(&media)?;
    let iteration = BenchmarkIteration::from_environment()?;
    let topology = BenchmarkTopology::from_environment()?;
    let variant = BenchmarkVariant::from_environment()?;
    evidence_class.validate_variant(variant)?;
    let source_sha = BenchmarkSourceSha::from_environment()?;
    // This explicit operator acknowledgment is a defensive fixture precondition,
    // not proof that the selected root's ACL excludes other users or processes.
    private_root_acknowledged_from_environment()?;
    if evidence_class.runs_execution()
        && process_is_elevated()
            .map_err(|_| std::io::Error::other("failed to query benchmark process elevation"))?
    {
        return Err(
            std::io::Error::other("the durable benchmark must run without elevation").into(),
        );
    }
    // Directional hosted evidence may be elevated only because the workflow supplies
    // an ephemeral runner-owned root; the explicit private-root acknowledgment and
    // retained-root confinement remain mandatory.
    if !benchmark_root.is_absolute() || !benchmark_root.is_dir() {
        return Err(std::io::Error::other(
            "DARKRENAMER_BENCH_ROOT must be an existing absolute directory",
        )
        .into());
    }
    let benchmark_root_handle = JournalRoot::open(&benchmark_root)?;
    let setup_started = Instant::now();
    let fixture = tempfile::Builder::new()
        .prefix("darkrenamer-benchmark-")
        .tempdir_in(&benchmark_root)?;
    if !case_query_supported(fixture.path())? {
        return Err(std::io::Error::other(
            "the selected volume does not support the required Windows path capability",
        )
        .into());
    }

    let parents = prepare_benchmark_parents(fixture.path(), topology, count)?;
    let mut intents = Vec::with_capacity(count);
    let mut fixture_paths = Vec::with_capacity(count);
    let verifier_backend = WindowsRenameBackend;
    for (index, parent) in parents.into_iter().enumerate() {
        let source = parent.join(format!("source-{index:05}.txt"));
        let destination = parent.join(format!("renamed-{index:05}.txt"));
        create_benchmark_source(&source)?;
        intents.push(intent(
            u32::try_from(index)?,
            &source,
            &parent,
            &format!("renamed-{index:05}.txt"),
        ));
        let identity = if evidence_class.runs_execution() {
            let initial = verifier_backend.observe(&legacy_path(&source))?;
            let identity = initial
                .entry
                .ok_or_else(|| std::io::Error::other("benchmark source identity missing"))?
                .identity;
            let vacant = verifier_backend.observe(&legacy_path(&destination))?;
            assert!(vacant.entry.is_none(), "benchmark destination is occupied");
            assert_eq!(initial.parent, vacant.parent);
            Some(identity)
        } else {
            None
        };
        fixture_paths.push((source, destination, identity));
    }
    let setup = setup_started.elapsed();

    let backend = BenchmarkBackend::new(variant);
    let planning_started = Instant::now();
    let plan =
        RenamePlanner::new(&backend).plan(PlanRequest::new(ModelRevision::new(1), intents))?;
    let planning = planning_started.elapsed();
    let mut backend = backend.into_timed_inner();
    let planning_backend = backend.take_metrics();

    let preflight_started = Instant::now();
    let _requirements = preflight_plan(&plan, &mut backend)?;
    let preflight = preflight_started.elapsed();
    let preflight_backend = backend.take_metrics();

    if evidence_class == BenchmarkEvidenceClass::VirtualExecution {
        println!(
            "darkrenamer_benchmark_virtual_v1,schema_version=1,status=started,media=virtual,\
             evidence_class=virtual-execution,scope=vm-durable,source_sha={},count={},topology={},\
             variant=baseline,iteration={},recorded={}",
            source_sha.as_str(),
            count,
            topology.as_str(),
            iteration.value(),
            iteration.recorded(),
        );
    }
    let mut verification = Duration::ZERO;
    let mut journal_cleanup = Duration::ZERO;
    let durable = if evidence_class.runs_execution() {
        let id = plan.id();
        let revision = plan.revision();
        let fixture_root = JournalRoot::open(fixture.path())?;
        let journal = FileJournal::create_candidate(&fixture_root, "candidate.drj", "active.drj")?;
        let mut journal = TimedJournal::new(journal);

        let execution_started = Instant::now();
        let report = RenameExecutor::new(&mut backend, &mut journal)
            .execute(plan.confirm_presented(id, revision)?)?;
        let execution = execution_started.elapsed();
        let execution_backend = backend.take_metrics();
        let execution_journal = journal.take_metrics();
        let verification_started = Instant::now();
        assert_eq!(report.outcome(), &ExecutionOutcome::Completed);
        assert!(journal.inner().is_terminal());
        assert_eq!(execution_backend.rename.calls, count);
        assert_eq!(execution_journal.begin.calls, 1);
        assert_eq!(execution_journal.prepared.calls, count);
        assert_eq!(execution_journal.completed.calls, count);
        assert_eq!(execution_journal.not_applied.calls, 0);
        assert_eq!(execution_journal.terminal.calls, 1);
        for (source, destination, original_identity) in &fixture_paths {
            assert!(!source.exists());
            assert_eq!(fs::read(destination)?, b"benchmark");
            let observed = verifier_backend.observe(&legacy_path(destination))?;
            assert_eq!(
                observed
                    .entry
                    .ok_or_else(|| std::io::Error::other("benchmark destination identity missing"))?
                    .identity,
                original_identity.ok_or_else(|| {
                    std::io::Error::other("initial benchmark source identity missing")
                })?
            );
        }
        verification = verification_started.elapsed();
        let journal_cleanup_started = Instant::now();
        journal.inner_mut().mark_delete_if_safe()?;
        drop(journal);
        drop(fixture_root);
        assert!(!fixture.path().join("candidate.drj").exists());
        assert!(!fixture.path().join("active.drj").exists());
        journal_cleanup = journal_cleanup_started.elapsed();
        Some(DurableBenchmarkMetrics {
            execution,
            backend: execution_backend,
            journal: execution_journal,
        })
    } else {
        for (source, destination, _) in &fixture_paths {
            assert!(source.is_file());
            assert!(!destination.exists());
        }
        None
    };
    let cleanup_started = Instant::now();
    drop(benchmark_root_handle);
    let fixture_path = fixture.path().to_path_buf();
    fixture
        .close()
        .map_err(|_| std::io::Error::other("failed to clean up the benchmark fixture"))?;
    assert!(
        !fixture_path.exists(),
        "benchmark fixture remains after cleanup"
    );
    let cleanup = journal_cleanup + cleanup_started.elapsed();

    let metadata = BenchmarkMetadata {
        media: media.as_str(),
        count,
        topology,
        variant,
        evidence_class,
        iteration,
        source_sha: source_sha.as_str(),
        instrumentation_revision: if evidence_class == BenchmarkEvidenceClass::VirtualExecution {
            VIRTUAL_BENCHMARK_INSTRUMENTATION_REVISION
        } else {
            BENCHMARK_INSTRUMENTATION_REVISION
        },
    };
    print_benchmark_summary(metadata, planning, preflight, durable.as_ref());
    print_backend_metrics(metadata, "planning", planning_backend);
    print_backend_metrics(metadata, "preflight", preflight_backend);
    if let Some(durable) = durable {
        print_backend_metrics(metadata, "execution", durable.backend);
        print_journal_metrics(metadata, durable.journal);
        if evidence_class == BenchmarkEvidenceClass::VirtualExecution {
            println!(
                "{}",
                virtual_execution_receipt(
                    metadata,
                    setup,
                    planning,
                    preflight,
                    &durable,
                    verification,
                    cleanup,
                )
            );
        }
    }
    Ok(())
}
