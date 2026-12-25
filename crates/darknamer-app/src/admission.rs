//! Bounded iterative source admission without UI concerns.

use std::cmp::Ordering;
use std::collections::{BTreeSet, VecDeque};
use std::fmt;
use std::io::{self, Read};
use std::mem::size_of;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use darknamer_core::{LegacyListItem, LegacyText};

use crate::i18n::runtime::{
    admission_added, admission_added_skipped, admission_codes, admission_summary,
};
use crate::rename::EntryIdentity;

/// Hard limit applied before inspecting further candidate metadata.
pub const MAX_ADMITTED_SOURCES: usize = 10_000;
/// Maximum directory nesting inspected or enumerated by admission.
pub const MAX_ADMISSION_DEPTH: usize = 256;
/// Maximum imported text bytes read into memory.
pub const MAX_IMPORT_BYTES: usize = 2 * 1024 * 1024;
/// Aggregate UTF-16 bytes retained for all admitted source paths.
///
/// Four MiB keeps 10,000 ordinary paths practical while leaving substantial
/// headroom below the separate 16 MiB journal Intent-frame rejection boundary.
pub const MAX_ADMITTED_PATH_BYTES: usize = 4 * 1024 * 1024;

/// Outcome of reserving one encoded source path.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PathBudgetReservation {
    /// The complete path fits and its bytes are now reserved.
    Reserved,
    /// The complete path would exceed the remaining aggregate budget.
    Exhausted,
}

/// Remaining aggregate UTF-16 source-path budget.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PathBudget {
    remaining_bytes: usize,
}

impl PathBudget {
    /// Creates the full application source-path budget.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            remaining_bytes: MAX_ADMITTED_PATH_BYTES,
        }
    }

    /// Creates a budget from an already-derived remaining byte count.
    #[must_use]
    pub const fn from_remaining_bytes(remaining_bytes: usize) -> Self {
        Self {
            remaining_bytes: if remaining_bytes < MAX_ADMITTED_PATH_BYTES {
                remaining_bytes
            } else {
                MAX_ADMITTED_PATH_BYTES
            },
        }
    }

    /// Returns the bytes still available for complete encoded paths.
    #[must_use]
    pub const fn remaining_bytes(self) -> usize {
        self.remaining_bytes
    }

    /// Reserves one complete path measured in UTF-16 code units.
    pub fn reserve_utf16_units(&mut self, units: usize) -> PathBudgetReservation {
        let Some(bytes) = units.checked_mul(size_of::<u16>()) else {
            self.remaining_bytes = 0;
            return PathBudgetReservation::Exhausted;
        };
        if bytes > self.remaining_bytes {
            self.remaining_bytes = 0;
            PathBudgetReservation::Exhausted
        } else {
            self.remaining_bytes -= bytes;
            PathBudgetReservation::Reserved
        }
    }
}

impl Default for PathBudget {
    fn default() -> Self {
        Self::new()
    }
}

/// Bounded count selected from an external picker/drop report.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BoundedSelection {
    /// Number of entries to extract, including at most one overflow witness.
    pub take: usize,
    /// Whether the reported count exceeded remaining capacity.
    pub truncated: bool,
}

/// Bounds external selection extraction before per-path allocation.
#[must_use]
pub fn bounded_selection(reported: usize, remaining: usize) -> BoundedSelection {
    let witness_bound = remaining.saturating_add(1);
    BoundedSelection {
        take: reported.min(witness_bound),
        truncated: reported > remaining,
    }
}

/// Reads at most [`MAX_IMPORT_BYTES`] and rejects an oversized stream.
pub fn read_bounded_import(mut reader: impl Read) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    reader
        .by_ref()
        .take((MAX_IMPORT_BYTES as u64).saturating_add(1))
        .read_to_end(&mut bytes)?;
    if bytes.len() > MAX_IMPORT_BYTES {
        Err(io::Error::new(
            io::ErrorKind::InvalidData,
            crate::i18n::runtime::Text::ImportTextLimit.get(),
        ))
    } else {
        Ok(bytes)
    }
}

/// Parses at most `limit` nonblank trimmed LF-delimited lines plus one witness.
#[must_use]
pub fn bounded_import_lines(text: &LegacyText, limit: usize) -> (Vec<LegacyText>, bool) {
    let mut lines = Vec::with_capacity(limit.min(1024));
    for units in text.units().split(|unit| *unit == b'\n' as u16) {
        let first = units
            .iter()
            .position(|unit| !is_trim_unit(*unit))
            .unwrap_or(units.len());
        let last = units
            .iter()
            .rposition(|unit| !is_trim_unit(*unit))
            .map_or(first, |index| index + 1);
        if first == last {
            continue;
        }
        lines.push(LegacyText::from_units(units[first..last].to_vec()));
        if lines.len() > limit {
            lines.truncate(limit);
            return (lines, true);
        }
    }
    (lines, false)
}

fn is_trim_unit(unit: u16) -> bool {
    char::from_u32(u32::from(unit)).is_some_and(char::is_whitespace)
}

/// Whether selected directories are rows or traversal roots.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AdmissionMode {
    /// Admit the selected directory itself.
    Direct,
    /// Admit bounded descendants and not the traversal root.
    Recurse,
}

/// Structured reason one candidate was not admitted.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AdmissionIssueKind {
    /// Input was not an absolute path.
    RelativePath,
    /// Metadata or stable-identity inspection failed.
    Metadata,
    /// Directory enumeration failed wholly or partially.
    ReadDirectory,
    /// Final entry is a reparse point and was not followed.
    ReparsePoint,
    /// The hard admission bound stopped further inspection.
    LimitReached,
    /// The same stable directory identity was encountered again.
    RepeatedDirectory,
    /// Directory nesting exceeded the bounded admission depth.
    DepthExceeded,
    /// Retaining the encoded source path would exceed the aggregate byte budget.
    PathBudgetExceeded,
}

/// One path-scoped admission issue.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AdmissionIssue {
    /// Candidate associated with the issue.
    pub path: PathBuf,
    /// Structured issue kind.
    pub kind: AdmissionIssueKind,
    /// Adapter operation that failed, when applicable.
    pub operation: Option<AdmissionOperation>,
    /// Native error code retained without a path, when available.
    pub code: Option<u32>,
}

/// Metadata needed to construct one legacy-compatible row.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AdmissionMetadata {
    /// Whether the candidate is a directory.
    pub is_directory: bool,
    /// Whether the final entry is a reparse point.
    pub is_reparse_point: bool,
    /// Stable identity for directory-loop detection, when available.
    pub directory_identity: Option<EntryIdentity>,
    /// Exact 64-bit file size observed by the platform.
    pub actual_size: u64,
    /// Original creation time.
    pub created: u64,
    /// Original modification time.
    pub modified: u64,
}

/// Bounded directory read result.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AdmissionChildren {
    /// Bounded children; the collector sorts the returned subset.
    pub paths: Vec<PathBuf>,
    /// At least one directory-entry read failed.
    pub had_errors: bool,
    /// More children existed than the supplied bound.
    pub truncated: bool,
    /// At least one additional complete child path exceeded the supplied
    /// temporary frontier byte budget.
    pub path_budget_exhausted: bool,
}

/// Bounds one directory read before complete child paths are materialized.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AdmissionReadBudget {
    path_limit: usize,
    remaining_path_bytes: usize,
}

impl AdmissionReadBudget {
    /// Creates a child-read budget from the remaining count and temporary
    /// complete-path frontier bytes.
    #[must_use]
    pub const fn new(path_limit: usize, remaining_path_bytes: usize) -> Self {
        Self {
            path_limit,
            remaining_path_bytes,
        }
    }

    /// Returns the maximum number of complete child paths to materialize.
    #[must_use]
    pub const fn path_limit(self) -> usize {
        self.path_limit
    }

    /// Returns the aggregate UTF-16 bytes available for complete child paths.
    #[must_use]
    pub const fn remaining_path_bytes(self) -> usize {
        self.remaining_path_bytes
    }
}

/// Adapter operation failure without leaking native paths or error strings.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum AdmissionOperation {
    /// Safe path and parent policy validation.
    Validation,
    /// Entry metadata or identity observation.
    Metadata,
    /// Retained-handle directory enumeration.
    ReadDirectory,
}

/// Structured adapter failure preserving operation and native code.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AdmissionAdapterError {
    /// Failed operation.
    pub operation: AdmissionOperation,
    /// Native OS error code, when available.
    pub code: Option<u32>,
}

/// Cooperative cancellation observed while collecting admission sources.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AdmissionCancelled;

/// One directory-read outcome kept separate from filesystem failures.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AdmissionReadError {
    /// The caller requested cooperative cancellation.
    Cancelled,
    /// The platform adapter could not enumerate the directory.
    Adapter(AdmissionAdapterError),
}

impl fmt::Display for AdmissionCancelled {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(crate::i18n::runtime::Text::AdmissionCancelled.get())
    }
}

impl std::error::Error for AdmissionCancelled {}

impl fmt::Display for AdmissionReadError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cancelled => {
                formatter.write_str(crate::i18n::runtime::Text::DirectoryAdmissionCancelled.get())
            }
            Self::Adapter(error) => write!(
                formatter,
                "directory admission {:?} failed with code {:?}",
                error.operation, error.code
            ),
        }
    }
}

impl std::error::Error for AdmissionReadError {}

impl From<AdmissionAdapterError> for AdmissionReadError {
    fn from(error: AdmissionAdapterError) -> Self {
        Self::Adapter(error)
    }
}

impl AdmissionAdapterError {
    /// Creates an adapter error without a native code.
    #[must_use]
    pub const fn new(operation: AdmissionOperation) -> Self {
        Self {
            operation,
            code: None,
        }
    }

    #[cfg(windows)]
    fn from_io(operation: AdmissionOperation, error: &io::Error) -> Self {
        Self {
            operation,
            code: error
                .raw_os_error()
                .and_then(|code| u32::try_from(code).ok()),
        }
    }
}

/// Local filesystem seam used by iterative admission and focused tests.
pub trait AdmissionAdapter {
    /// Validates path policy and retains any parent authority needed later.
    fn validate_path(&self, path: &Path) -> Result<(), AdmissionAdapterError>;

    /// Inspects one candidate without following its final component.
    fn metadata(&self, path: &Path) -> Result<AdmissionMetadata, AdmissionAdapterError>;

    /// Reads deterministic children within both supplied bounds.
    ///
    /// Implementations must apply the aggregate complete-path byte bound
    /// before retaining each returned [`PathBuf`].
    fn read_children(
        &self,
        path: &Path,
        budget: AdmissionReadBudget,
    ) -> Result<AdmissionChildren, AdmissionAdapterError>;

    /// Reads children while polling cancellation between platform entries.
    ///
    /// The default keeps the non-cancellable implementation as the single
    /// required enumeration method; incremental adapters should override it.
    fn read_children_cancellable(
        &self,
        path: &Path,
        budget: AdmissionReadBudget,
        cancellation_requested: &dyn Fn() -> bool,
    ) -> Result<AdmissionChildren, AdmissionReadError> {
        if cancellation_requested() {
            return Err(AdmissionReadError::Cancelled);
        }
        let children = self.read_children(path, budget)?;
        if cancellation_requested() {
            Err(AdmissionReadError::Cancelled)
        } else {
            Ok(children)
        }
    }

    /// Converts a platform path into exact legacy text.
    fn legacy_path(&self, path: &Path) -> LegacyText;

    /// Measures a complete platform path in UTF-16 units without retaining a
    /// second encoded copy when the platform supports that directly.
    fn path_utf16_units(&self, path: &Path) -> usize {
        self.legacy_path(path).units().len()
    }
}

/// Complete accepted rows plus visible issues.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct AdmissionReport {
    /// Accepted legacy-compatible rows.
    pub items: Vec<LegacyListItem>,
    /// Rejected/skipped candidates and reasons.
    pub issues: Vec<AdmissionIssue>,
}

impl AdmissionReport {
    /// Returns the compact outcome kept visible in the native status strip.
    #[must_use]
    pub fn status_summary_korean(&self, appended: usize) -> String {
        if self.issues.is_empty() {
            admission_added(appended)
        } else {
            admission_added_skipped(appended, self.issues.len())
        }
    }

    /// Returns the detailed summary used by the exclusion dialog.
    #[must_use]
    pub fn summary_korean(&self, appended: usize) -> String {
        let count = |kind| {
            self.issues
                .iter()
                .filter(|issue| issue.kind == kind)
                .count()
        };
        let mut summary = admission_summary(
            appended,
            self.issues.len(),
            count(AdmissionIssueKind::RelativePath),
            count(AdmissionIssueKind::Metadata),
            count(AdmissionIssueKind::ReadDirectory),
            count(AdmissionIssueKind::ReparsePoint),
            count(AdmissionIssueKind::LimitReached),
            count(AdmissionIssueKind::RepeatedDirectory),
            count(AdmissionIssueKind::DepthExceeded),
            count(AdmissionIssueKind::PathBudgetExceeded),
        );
        let codes = self
            .issues
            .iter()
            .filter_map(|issue| Some((issue.operation?, issue.code?)))
            .collect::<BTreeSet<_>>();
        if !codes.is_empty() {
            let codes = codes
                .into_iter()
                .map(|(operation, code)| format!("{operation:?}:{code}"))
                .collect::<Vec<_>>()
                .join(", ");
            summary.push_str(&admission_codes(&codes));
        }
        summary
    }
}

fn issue(
    path: PathBuf,
    kind: AdmissionIssueKind,
    error: Option<AdmissionAdapterError>,
) -> AdmissionIssue {
    AdmissionIssue {
        path,
        kind,
        operation: error.map(|error| error.operation),
        code: error.and_then(|error| error.code),
    }
}

pub(crate) fn sort_path_indices(
    len: usize,
    compare: impl Fn(usize, usize) -> Ordering,
    cancellation_requested: &dyn Fn() -> bool,
) -> Result<Vec<usize>, AdmissionCancelled> {
    let mut order = (0..len).collect::<Vec<_>>();
    let mut merged = vec![0_usize; len];
    let mut width = 1_usize;
    while width < len {
        let mut start = 0_usize;
        while start < len {
            let middle = start.saturating_add(width).min(len);
            let end = middle.saturating_add(width).min(len);
            let (mut left, mut right, mut output) = (start, middle, start);
            while left < middle && right < end {
                if cancellation_requested() {
                    return Err(AdmissionCancelled);
                }
                let take_left = compare(order[left], order[right]) != Ordering::Greater;
                merged[output] = if take_left {
                    let index = order[left];
                    left += 1;
                    index
                } else {
                    let index = order[right];
                    right += 1;
                    index
                };
                output += 1;
            }
            while left < middle {
                if cancellation_requested() {
                    return Err(AdmissionCancelled);
                }
                merged[output] = order[left];
                left += 1;
                output += 1;
            }
            while right < end {
                if cancellation_requested() {
                    return Err(AdmissionCancelled);
                }
                merged[output] = order[right];
                right += 1;
                output += 1;
            }
            start = end;
        }
        std::mem::swap(&mut order, &mut merged);
        width = width.saturating_mul(2);
    }
    if cancellation_requested() {
        return Err(AdmissionCancelled);
    }
    Ok(order)
}

pub(crate) fn apply_path_order(paths: &mut Vec<PathBuf>, order: Vec<usize>) {
    let len = paths.len();
    let mut slots = std::mem::take(paths)
        .into_iter()
        .map(Some)
        .collect::<Vec<_>>();
    paths.extend(
        order
            .into_iter()
            .filter_map(|index| slots.get_mut(index).and_then(Option::take)),
    );
    debug_assert_eq!(paths.len(), len);
}

fn sort_paths_cancellable(
    paths: &mut Vec<PathBuf>,
    compare_paths: impl Fn(&Path, &Path) -> Ordering,
    cancel: &dyn Fn() -> bool,
) -> Result<(), AdmissionCancelled> {
    if paths.len() < 2 {
        return if cancel() {
            Err(AdmissionCancelled)
        } else {
            Ok(())
        };
    }
    let order = sort_path_indices(
        paths.len(),
        |i, j| compare_paths(&paths[i], &paths[j]),
        cancel,
    )?;
    apply_path_order(paths, order);
    Ok(())
}

/// Collects sources iteratively in bounded depth-first order, sorting each
/// bounded root/child subset without claiming a global lexical capped subset.
pub fn collect_admission(
    adapter: &dyn AdmissionAdapter,
    roots: Vec<PathBuf>,
    mode: AdmissionMode,
    capacity: usize,
    compare_paths: impl Fn(&Path, &Path) -> Ordering + Copy,
) -> AdmissionReport {
    match collect_admission_cancellable(adapter, roots, mode, capacity, compare_paths, || false) {
        Ok(report) => report,
        Err(AdmissionCancelled) => {
            unreachable!("the non-cancellable admission wrapper cannot be cancelled")
        }
    }
}

/// Collects sources while polling cooperative cancellation throughout traversal.
///
/// # Errors
///
/// Returns [`AdmissionCancelled`] without manufacturing a path-scoped issue
/// when the caller requests cancellation.
pub fn collect_admission_cancellable(
    adapter: &dyn AdmissionAdapter,
    roots: Vec<PathBuf>,
    mode: AdmissionMode,
    capacity: usize,
    compare_paths: impl Fn(&Path, &Path) -> Ordering + Copy,
    cancellation_requested: impl Fn() -> bool,
) -> Result<AdmissionReport, AdmissionCancelled> {
    collect_admission_cancellable_with_budget(
        adapter,
        roots,
        mode,
        capacity,
        PathBudget::new(),
        compare_paths,
        cancellation_requested,
    )
}

/// Collects sources with an aggregate budget already reduced by retained rows.
///
/// # Errors
///
/// Returns [`AdmissionCancelled`] without manufacturing a path-scoped issue
/// when the caller requests cancellation.
pub fn collect_admission_cancellable_with_budget(
    adapter: &dyn AdmissionAdapter,
    roots: Vec<PathBuf>,
    mode: AdmissionMode,
    capacity: usize,
    path_budget: PathBudget,
    compare_paths: impl Fn(&Path, &Path) -> Ordering + Copy,
    cancellation_requested: impl Fn() -> bool,
) -> Result<AdmissionReport, AdmissionCancelled> {
    collect_admission_cancellable_with_budget_and_progress(
        adapter,
        roots,
        mode,
        capacity,
        path_budget,
        |paths, cancel| sort_paths_cancellable(paths, compare_paths, cancel),
        (cancellation_requested, |_| {}),
    )
}

/// Collects sources with cooperative cancellation and inspection progress.
///
/// The callback pair contains the cancellation probe followed by an observer
/// that receives the number of candidates whose inspection has started. The
/// observed count does not indicate that any candidate was admitted or
/// committed to a caller-owned model.
///
/// # Errors
///
/// Returns [`AdmissionCancelled`] without exposing a partial report when the
/// caller requests cancellation.
pub(crate) fn collect_admission_cancellable_with_budget_and_progress<C, P>(
    adapter: &dyn AdmissionAdapter,
    mut roots: Vec<PathBuf>,
    mode: AdmissionMode,
    capacity: usize,
    mut path_budget: PathBudget,
    sort_paths: impl Fn(&mut Vec<PathBuf>, &dyn Fn() -> bool) -> Result<(), AdmissionCancelled>,
    callbacks: (C, P),
) -> Result<AdmissionReport, AdmissionCancelled>
where
    C: Fn() -> bool,
    P: FnMut(usize),
{
    let (cancellation_requested, mut inspection_started) = callbacks;
    let capacity = capacity.min(MAX_ADMITTED_SOURCES);
    let mut report = AdmissionReport::default();
    if cancellation_requested() {
        return Err(AdmissionCancelled);
    }
    if roots.len() > capacity {
        report.issues.push(issue(
            roots[capacity].clone(),
            AdmissionIssueKind::LimitReached,
            None,
        ));
        roots.truncate(capacity);
    }
    sort_paths(&mut roots, &cancellation_requested)?;
    let mut stack = VecDeque::new();
    let mut stack_path_bytes = 0_usize;
    for root in roots.into_iter().rev() {
        if cancellation_requested() {
            return Err(AdmissionCancelled);
        }
        let path_bytes = adapter
            .path_utf16_units(&root)
            .saturating_mul(size_of::<u16>());
        stack_path_bytes = stack_path_bytes.saturating_add(path_bytes);
        stack.push_back((root, 0_usize, path_bytes));
    }
    let mut seen_directories = BTreeSet::new();
    let mut last_parent: Option<Arc<LegacyText>> = None;
    let mut inspected = 0_usize;

    while let Some((path, depth, path_bytes)) = stack.pop_back() {
        stack_path_bytes = stack_path_bytes.saturating_sub(path_bytes);
        if cancellation_requested() {
            return Err(AdmissionCancelled);
        }
        if inspected >= capacity {
            report
                .issues
                .push(issue(path, AdmissionIssueKind::LimitReached, None));
            break;
        }
        inspected += 1;
        inspection_started(inspected);
        if !path.is_absolute() {
            report
                .issues
                .push(issue(path, AdmissionIssueKind::RelativePath, None));
            continue;
        }
        if let Err(error) = adapter.validate_path(&path) {
            report
                .issues
                .push(issue(path, AdmissionIssueKind::Metadata, Some(error)));
            continue;
        }
        if cancellation_requested() {
            return Err(AdmissionCancelled);
        }
        let metadata = match adapter.metadata(&path) {
            Ok(metadata) => metadata,
            Err(error) => {
                report
                    .issues
                    .push(issue(path, AdmissionIssueKind::Metadata, Some(error)));
                continue;
            }
        };
        if cancellation_requested() {
            return Err(AdmissionCancelled);
        }
        if metadata.is_reparse_point {
            report
                .issues
                .push(issue(path, AdmissionIssueKind::ReparsePoint, None));
            continue;
        }
        if metadata.is_directory {
            if let Some(identity) = metadata.directory_identity
                && !seen_directories.insert(identity)
            {
                report
                    .issues
                    .push(issue(path, AdmissionIssueKind::RepeatedDirectory, None));
                continue;
            }
            if mode == AdmissionMode::Recurse {
                if depth >= MAX_ADMISSION_DEPTH {
                    report
                        .issues
                        .push(issue(path, AdmissionIssueKind::DepthExceeded, None));
                    continue;
                }
                let remaining = capacity
                    .saturating_sub(inspected)
                    .saturating_sub(stack.len());
                if remaining == 0 {
                    report
                        .issues
                        .push(issue(path, AdmissionIssueKind::LimitReached, None));
                    break;
                }
                let read_budget = AdmissionReadBudget::new(
                    remaining,
                    path_budget
                        .remaining_bytes()
                        .saturating_sub(stack_path_bytes),
                );
                match adapter.read_children_cancellable(&path, read_budget, &cancellation_requested)
                {
                    Ok(mut children) => {
                        if children.paths.len() > read_budget.path_limit() {
                            children.paths.truncate(read_budget.path_limit());
                            children.truncated = true;
                        }
                        let mut verified_path_bytes = 0_usize;
                        let mut verified_len = 0_usize;
                        for child in &children.paths {
                            if cancellation_requested() {
                                return Err(AdmissionCancelled);
                            }
                            let Some(child_bytes) = adapter
                                .path_utf16_units(child)
                                .checked_mul(size_of::<u16>())
                            else {
                                children.path_budget_exhausted = true;
                                break;
                            };
                            let Some(next_bytes) = verified_path_bytes.checked_add(child_bytes)
                            else {
                                children.path_budget_exhausted = true;
                                break;
                            };
                            if next_bytes > read_budget.remaining_path_bytes() {
                                children.path_budget_exhausted = true;
                                break;
                            }
                            verified_path_bytes = next_bytes;
                            verified_len += 1;
                        }
                        children.paths.truncate(verified_len);
                        sort_paths(&mut children.paths, &cancellation_requested)?;
                        for child in children.paths.into_iter().rev() {
                            if cancellation_requested() {
                                return Err(AdmissionCancelled);
                            }
                            let child_bytes = adapter
                                .path_utf16_units(&child)
                                .saturating_mul(size_of::<u16>());
                            stack_path_bytes = stack_path_bytes.saturating_add(child_bytes);
                            stack.push_back((child, depth + 1, child_bytes));
                        }
                        if children.had_errors {
                            report.issues.push(issue(
                                path.clone(),
                                AdmissionIssueKind::ReadDirectory,
                                None,
                            ));
                        }
                        if children.truncated {
                            report.issues.push(issue(
                                path.clone(),
                                AdmissionIssueKind::LimitReached,
                                None,
                            ));
                        }
                        if children.path_budget_exhausted {
                            report.issues.push(issue(
                                path,
                                AdmissionIssueKind::PathBudgetExceeded,
                                None,
                            ));
                        }
                    }
                    Err(AdmissionReadError::Cancelled) => return Err(AdmissionCancelled),
                    Err(AdmissionReadError::Adapter(error)) => report.issues.push(issue(
                        path,
                        AdmissionIssueKind::ReadDirectory,
                        Some(error),
                    )),
                }
                continue;
            }
        }
        let legacy_path = adapter.legacy_path(&path);
        if path_budget.reserve_utf16_units(legacy_path.units().len())
            == PathBudgetReservation::Exhausted
        {
            report
                .issues
                .push(issue(path, AdmissionIssueKind::PathBudgetExceeded, None));
            break;
        }
        let item = match last_parent.as_ref() {
            Some(parent) => LegacyListItem::new_with_actual_size_and_shared_parent(
                legacy_path,
                metadata.is_directory,
                metadata.actual_size as u32,
                metadata.actual_size,
                metadata.created,
                metadata.modified,
                Arc::clone(parent),
            ),
            None => LegacyListItem::new_with_actual_size(
                legacy_path,
                metadata.is_directory,
                metadata.actual_size as u32,
                metadata.actual_size,
                metadata.created,
                metadata.modified,
            ),
        };
        let parent = item.shared_destination_parent();
        if last_parent
            .as_ref()
            .is_none_or(|previous| !Arc::ptr_eq(previous, &parent))
        {
            last_parent = Some(parent);
        }
        report.items.push(item);
    }
    Ok(report)
}

#[cfg(any(windows, test))]
fn is_normalized_disk_path_units(units: impl IntoIterator<Item = u16>) -> bool {
    let mut units = units.into_iter();
    let Some(drive) = units.next() else {
        return false;
    };
    if !u8::try_from(drive).is_ok_and(|byte| byte.is_ascii_alphabetic()) {
        return false;
    }
    if units.next() != Some(b':' as u16) || units.next() != Some(b'\\' as u16) {
        return false;
    }
    let mut seen_after_root = false;
    let mut prev_was_backslash = true;
    let mut segment_len = 0_usize;
    let mut segment_all_dots = true;
    for unit in units {
        seen_after_root = true;
        if unit == b'/' as u16 {
            return false;
        }
        if unit == b'\\' as u16 {
            if prev_was_backslash {
                return false;
            }
            if segment_all_dots && (segment_len == 1 || segment_len == 2) {
                return false;
            }
            prev_was_backslash = true;
            segment_len = 0;
            segment_all_dots = true;
        } else {
            prev_was_backslash = false;
            segment_len += 1;
            if unit != b'.' as u16 {
                segment_all_dots = false;
            }
        }
    }
    if !seen_after_root {
        return true;
    }
    if prev_was_backslash {
        return false;
    }
    !(segment_all_dots && (segment_len == 1 || segment_len == 2))
}

#[cfg(test)]
mod progress_tests {
    use std::cell::{Cell, RefCell};

    use super::*;

    struct TestAdapter;

    impl AdmissionAdapter for TestAdapter {
        fn validate_path(&self, _path: &Path) -> Result<(), AdmissionAdapterError> {
            Ok(())
        }

        fn metadata(&self, path: &Path) -> Result<AdmissionMetadata, AdmissionAdapterError> {
            Ok(AdmissionMetadata {
                is_directory: path == root(),
                is_reparse_point: false,
                directory_identity: (path == root()).then(|| EntryIdentity::new(1, 1)),
                actual_size: 1,
                created: 2,
                modified: 3,
            })
        }

        fn read_children(
            &self,
            path: &Path,
            budget: AdmissionReadBudget,
        ) -> Result<AdmissionChildren, AdmissionAdapterError> {
            if path != root() {
                return Err(AdmissionAdapterError::new(
                    AdmissionOperation::ReadDirectory,
                ));
            }
            let mut paths = vec![path.join("a.txt"), path.join("b.txt")];
            let truncated = paths.len() > budget.path_limit();
            paths.truncate(budget.path_limit());
            Ok(AdmissionChildren {
                paths,
                had_errors: false,
                truncated,
                path_budget_exhausted: false,
            })
        }

        fn legacy_path(&self, path: &Path) -> LegacyText {
            LegacyText::from(path.to_string_lossy().as_ref())
        }
    }

    fn root() -> PathBuf {
        if cfg!(windows) {
            PathBuf::from(r"C:\admission-progress")
        } else {
            PathBuf::from("/admission-progress")
        }
    }

    fn compare(left: &Path, right: &Path) -> Ordering {
        left.cmp(right)
    }

    #[test]
    fn direct_progress_is_monotonic_and_finishes_at_the_inspected_count() {
        let root = root();
        let paths = (0..3)
            .map(|index| root.join(format!("direct-{index}.txt")))
            .collect::<Vec<_>>();
        let observed = RefCell::new(Vec::new());

        let report = collect_admission_cancellable_with_budget_and_progress(
            &TestAdapter,
            paths,
            AdmissionMode::Direct,
            MAX_ADMITTED_SOURCES,
            PathBudget::new(),
            |paths, cancel| sort_paths_cancellable(paths, compare, cancel),
            (|| false, |inspected| observed.borrow_mut().push(inspected)),
        )
        .unwrap_or_default();

        assert_eq!(report.items.len(), 3);
        assert_eq!(*observed.borrow(), vec![1, 2, 3]);
    }

    #[test]
    fn recursive_progress_counts_every_started_inspection() {
        let root = root();
        let children = [root.join("a.txt"), root.join("b.txt")];
        let observed = RefCell::new(Vec::new());

        let report = collect_admission_cancellable_with_budget_and_progress(
            &TestAdapter,
            vec![root],
            AdmissionMode::Recurse,
            MAX_ADMITTED_SOURCES,
            PathBudget::new(),
            |paths, cancel| sort_paths_cancellable(paths, compare, cancel),
            (|| false, |inspected| observed.borrow_mut().push(inspected)),
        )
        .unwrap_or_default();

        assert_eq!(report.items.len(), children.len());
        assert_eq!(*observed.borrow(), vec![1, 2, 3]);
    }

    #[test]
    fn cancellation_after_progress_returns_no_partial_report() {
        let root = root();
        let paths = (0..4)
            .map(|index| root.join(format!("cancel-{index}.txt")))
            .collect::<Vec<_>>();
        let cancel = Cell::new(false);
        let observed = RefCell::new(Vec::new());

        let result = collect_admission_cancellable_with_budget_and_progress(
            &TestAdapter,
            paths,
            AdmissionMode::Direct,
            MAX_ADMITTED_SOURCES,
            PathBudget::new(),
            |paths, cancel| sort_paths_cancellable(paths, compare, cancel),
            (
                || cancel.get(),
                |inspected| {
                    observed.borrow_mut().push(inspected);
                    cancel.set(inspected == 2);
                },
            ),
        );

        assert_eq!(result, Err(AdmissionCancelled));
        assert_eq!(*observed.borrow(), vec![1, 2]);
    }
    #[test]
    fn recursive_truncates_by_byte_budget_before_sorting_children() {
        struct UnboundedOrderAdapter;

        impl AdmissionAdapter for UnboundedOrderAdapter {
            fn validate_path(&self, _path: &Path) -> Result<(), AdmissionAdapterError> {
                Ok(())
            }

            fn metadata(&self, path: &Path) -> Result<AdmissionMetadata, AdmissionAdapterError> {
                Ok(AdmissionMetadata {
                    is_directory: path == root(),
                    is_reparse_point: false,
                    directory_identity: (path == root()).then(|| EntryIdentity::new(1, 1)),
                    actual_size: 1,
                    created: 2,
                    modified: 3,
                })
            }

            fn read_children(
                &self,
                path: &Path,
                _budget: AdmissionReadBudget,
            ) -> Result<AdmissionChildren, AdmissionAdapterError> {
                if path != root() {
                    return Err(AdmissionAdapterError::new(
                        AdmissionOperation::ReadDirectory,
                    ));
                }
                Ok(AdmissionChildren {
                    paths: vec![path.join("z.txt"), path.join("a.txt")],
                    had_errors: false,
                    truncated: false,
                    path_budget_exhausted: false,
                })
            }

            fn legacy_path(&self, path: &Path) -> LegacyText {
                LegacyText::from(path.to_string_lossy().as_ref())
            }
        }

        let root = root();
        let root_bytes = root.to_string_lossy().encode_utf16().count() * size_of::<u16>();
        let child_bytes =
            root.join("z.txt").to_string_lossy().encode_utf16().count() * size_of::<u16>();
        let report = collect_admission_cancellable_with_budget_and_progress(
            &UnboundedOrderAdapter,
            vec![root.clone()],
            AdmissionMode::Recurse,
            MAX_ADMITTED_SOURCES,
            PathBudget::from_remaining_bytes(root_bytes + child_bytes),
            |paths, cancel| sort_paths_cancellable(paths, compare, cancel),
            (|| false, |_| {}),
        )
        .unwrap_or_default();

        assert_eq!(report.items.len(), 1);
        assert_eq!(
            report.items[0].source_path().to_string_lossy(),
            root.join("z.txt").to_string_lossy()
        );
        assert!(
            report
                .issues
                .iter()
                .any(|issue| issue.kind == AdmissionIssueKind::PathBudgetExceeded)
        );
    }

    #[test]
    fn normalized_disk_path_detection_handles_separators_dots_and_verbatim() {
        for normalized in [
            r"C:\",
            r"c:\file.txt",
            r"C:\dir\sub\file.txt",
            r"C:\dir\.hidden",
            r"C:\dir\a..b",
            r"C:\dir\...",
        ] {
            assert!(
                is_normalized_disk_path_units(normalized.encode_utf16()),
                "{normalized}"
            );
        }
        assert!(is_normalized_disk_path_units([
            b'C' as u16,
            b':' as u16,
            b'\\' as u16,
            0xd800,
            b'.' as u16,
            b't' as u16
        ]));
        for needs_rebuild in [
            "",
            r"C:",
            r"C:/file.txt",
            r"C:\dir/file.txt",
            r"C:\dir\",
            r"C:\\dir\file.txt",
            r"C:\dir\\file.txt",
            r"C:\.\file.txt",
            r"C:\dir\.",
            r"C:\dir\..\file.txt",
            r"C:\dir\..",
            r"\\?\C:\dir\file.txt",
            r"\\server\share\file.txt",
        ] {
            assert!(
                !is_normalized_disk_path_units(needs_rebuild.encode_utf16()),
                "{needs_rebuild}"
            );
        }
    }
}

#[cfg(windows)]
mod windows {
    use std::borrow::Cow;
    use std::cell::RefCell;
    use std::collections::BTreeMap;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use std::os::windows::fs::MetadataExt;
    use std::path::{Component, Prefix};

    use darknamer_core::validate_windows_leaf_name;

    use crate::rename::windows_native::{
        DirectoryEntry, DirectoryQueryError, NativeParent, SynchronousDirectory, file_identity,
        open_directory_entry, open_entry, query_directory_entries,
        query_directory_entries_cancellable,
    };

    use super::*;

    const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;

    /// Safe Windows adapter used by picker, drop, and path import.
    #[derive(Debug, Default)]
    pub struct WindowsAdmissionAdapter {
        parents: RefCell<BTreeMap<PathBuf, NativeParent>>,
        directories: RefCell<BTreeMap<PathBuf, SynchronousDirectory>>,
        metadata_cache: RefCell<BTreeMap<PathBuf, AdmissionMetadata>>,
    }

    impl WindowsAdmissionAdapter {
        /// Creates an empty retained-handle admission session.
        #[must_use]
        pub fn new() -> Self {
            Self::default()
        }

        fn parent_and_leaf(path: &Path) -> Result<(&Path, LegacyText), AdmissionAdapterError> {
            let parent = path
                .parent()
                .ok_or(AdmissionAdapterError::new(AdmissionOperation::Validation))?;
            let leaf = path
                .file_name()
                .ok_or(AdmissionAdapterError::new(AdmissionOperation::Validation))?
                .encode_wide()
                .collect::<Vec<_>>();
            let leaf = LegacyText::from_units(leaf);
            if validate_windows_leaf_name(&leaf).is_err() {
                return Err(AdmissionAdapterError::new(AdmissionOperation::Validation));
            }
            Ok((parent, leaf))
        }

        fn ensure_directory_open(&self, path: &Path) -> Result<(), AdmissionAdapterError> {
            if self.directories.borrow().contains_key(path) {
                return Ok(());
            }
            let (parent_path, leaf) = Self::parent_and_leaf(path)?;
            let parents = self.parents.borrow();
            let parent = parents.get(parent_path).ok_or(AdmissionAdapterError::new(
                AdmissionOperation::ReadDirectory,
            ))?;
            let directory = open_directory_entry(parent, leaf.units()).map_err(|error| {
                AdmissionAdapterError::from_io(AdmissionOperation::ReadDirectory, &error)
            })?;
            if let Some(expected_identity) = self
                .metadata_cache
                .borrow()
                .get(path)
                .and_then(|metadata| metadata.directory_identity)
            {
                let observed = directory.identity().map_err(|error| {
                    AdmissionAdapterError::from_io(AdmissionOperation::ReadDirectory, &error)
                })?;
                if EntryIdentity::new(observed.volume, observed.file_id) != expected_identity {
                    return Err(AdmissionAdapterError::new(
                        AdmissionOperation::ReadDirectory,
                    ));
                }
            }
            self.directories
                .borrow_mut()
                .insert(path.to_path_buf(), directory);
            Ok(())
        }

        fn process_directory_entries(
            &self,
            path: &Path,
            entries: Vec<DirectoryEntry>,
            cancellation_requested: Option<&dyn Fn() -> bool>,
        ) -> Result<(Vec<PathBuf>, bool), AdmissionReadError> {
            let mut paths = Vec::new();
            paths.try_reserve(entries.len()).map_err(|_| {
                AdmissionReadError::Adapter(AdmissionAdapterError::new(
                    AdmissionOperation::ReadDirectory,
                ))
            })?;
            let mut had_errors = false;
            let mut metadata_cache = self.metadata_cache.borrow_mut();
            for entry in entries {
                if cancellation_requested.is_some_and(|cancel| cancel()) {
                    return Err(AdmissionReadError::Cancelled);
                }
                let text = LegacyText::from_units(entry.name);
                if validate_windows_leaf_name(&text).is_err() {
                    had_errors = true;
                    continue;
                }
                let child_path = path.join(std::ffi::OsString::from_wide(text.units()));
                let is_directory = entry.file_attributes & FILE_ATTRIBUTE_DIRECTORY != 0;
                let is_reparse_point = entry.file_attributes & FILE_ATTRIBUTE_REPARSE_POINT != 0;
                if !is_directory
                    && !is_reparse_point
                    && let Ok(actual_size) = u64::try_from(entry.end_of_file)
                {
                    metadata_cache.insert(
                        child_path.clone(),
                        AdmissionMetadata {
                            is_directory: false,
                            is_reparse_point: false,
                            directory_identity: None,
                            actual_size,
                            created: entry.creation_time.cast_unsigned(),
                            modified: entry.last_write_time.cast_unsigned(),
                        },
                    );
                }
                paths.push(child_path);
            }
            Ok((paths, had_errors))
        }

        fn child_path_prefix_units(path: &Path) -> Result<usize, AdmissionAdapterError> {
            let mut parent_units = 0_usize;
            let mut final_unit = None;
            for unit in path.as_os_str().encode_wide() {
                parent_units = parent_units
                    .checked_add(1)
                    .ok_or_else(|| AdmissionAdapterError::new(AdmissionOperation::ReadDirectory))?;
                final_unit = Some(unit);
            }
            let separator_units = usize::from(
                final_unit.is_none_or(|unit| unit != b'\\' as u16 && unit != b'/' as u16),
            );
            parent_units
                .checked_add(separator_units)
                .ok_or_else(|| AdmissionAdapterError::new(AdmissionOperation::ReadDirectory))
        }

        fn legacy_projection(path: &Path) -> Cow<'_, Path> {
            let prefix = path.components().next();
            match prefix {
                Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::Disk(_)) => {
                    if is_normalized_disk_path_units(path.as_os_str().encode_wide()) {
                        return Cow::Borrowed(path);
                    }
                    // The legacy model parses only backslashes. Rebuilding the same
                    // lexical components accepted by native validation also removes
                    // redundant separators without resolving filesystem identities.
                    Cow::Owned(path.components().collect::<PathBuf>())
                }
                Some(Component::Prefix(prefix))
                    if matches!(prefix.kind(), Prefix::VerbatimDisk(_))
                        && path.file_name().is_some()
                        && path.as_os_str().encode_wide().last() == Some(b'\\' as u16) =>
                {
                    // A terminal verbatim backslash is entry syntax, so removing
                    // it avoids an empty legacy leaf while preserving every
                    // literal component code unit, including forward slashes.
                    let mut units = path.as_os_str().encode_wide().collect::<Vec<_>>();
                    while units.last() == Some(&(b'\\' as u16)) {
                        units.pop();
                    }
                    Cow::Owned(PathBuf::from(std::ffi::OsString::from_wide(&units)))
                }
                _ => {
                    // Other verbatim spelling stays exact because ordinary
                    // separator and dot normalization can change semantics.
                    Cow::Borrowed(path)
                }
            }
        }
    }

    impl AdmissionAdapter for WindowsAdmissionAdapter {
        fn validate_path(&self, path: &Path) -> Result<(), AdmissionAdapterError> {
            let (parent, _leaf) = Self::parent_and_leaf(path)?;
            if !self.parents.borrow().contains_key(parent) {
                let handle = NativeParent::open_path(parent).map_err(|error| {
                    AdmissionAdapterError::from_io(AdmissionOperation::Validation, &error)
                })?;
                self.parents
                    .borrow_mut()
                    .insert(parent.to_path_buf(), handle);
            }
            Ok(())
        }

        fn metadata(&self, path: &Path) -> Result<AdmissionMetadata, AdmissionAdapterError> {
            if let Some(metadata) = self.metadata_cache.borrow().get(path).copied() {
                return Ok(metadata);
            }
            let (parent_path, leaf) = Self::parent_and_leaf(path)?;
            let parents = self.parents.borrow();
            let parent = parents
                .get(parent_path)
                .ok_or(AdmissionAdapterError::new(AdmissionOperation::Metadata))?;
            let file = open_entry(parent, leaf.units(), false).map_err(|error| {
                AdmissionAdapterError::from_io(AdmissionOperation::Metadata, &error)
            })?;
            let metadata = file.metadata().map_err(|error| {
                AdmissionAdapterError::from_io(AdmissionOperation::Metadata, &error)
            })?;
            let attributes = metadata.file_attributes();
            let is_directory = attributes & FILE_ATTRIBUTE_DIRECTORY != 0;
            let is_reparse_point = attributes & FILE_ATTRIBUTE_REPARSE_POINT != 0;
            let directory_identity = if is_directory && !is_reparse_point {
                let identity = file_identity(&file).map_err(|error| {
                    AdmissionAdapterError::from_io(AdmissionOperation::Metadata, &error)
                })?;
                Some(EntryIdentity::new(identity.volume, identity.file_id))
            } else {
                None
            };
            let admitted = AdmissionMetadata {
                is_directory,
                is_reparse_point,
                directory_identity,
                actual_size: metadata.file_size(),
                created: metadata.creation_time(),
                modified: metadata.last_write_time(),
            };
            self.metadata_cache
                .borrow_mut()
                .insert(path.to_path_buf(), admitted);
            Ok(admitted)
        }

        fn read_children(
            &self,
            path: &Path,
            budget: AdmissionReadBudget,
        ) -> Result<AdmissionChildren, AdmissionAdapterError> {
            self.ensure_directory_open(path)?;
            let directories = self.directories.borrow();
            let directory = directories.get(path).ok_or(AdmissionAdapterError::new(
                AdmissionOperation::ReadDirectory,
            ))?;
            let path_prefix_units = Self::child_path_prefix_units(path)?;
            let (entries, truncated, path_budget_exhausted) = query_directory_entries(
                directory,
                budget.path_limit(),
                path_prefix_units,
                budget.remaining_path_bytes(),
            )
            .map_err(|error| {
                AdmissionAdapterError::from_io(AdmissionOperation::ReadDirectory, &error)
            })?;
            let (paths, had_errors) = self
                .process_directory_entries(path, entries, None)
                .map_err(|error| match error {
                    AdmissionReadError::Adapter(error) => error,
                    AdmissionReadError::Cancelled => {
                        AdmissionAdapterError::new(AdmissionOperation::ReadDirectory)
                    }
                })?;
            Ok(AdmissionChildren {
                paths,
                had_errors,
                truncated,
                path_budget_exhausted,
            })
        }

        fn read_children_cancellable(
            &self,
            path: &Path,
            budget: AdmissionReadBudget,
            cancellation_requested: &dyn Fn() -> bool,
        ) -> Result<AdmissionChildren, AdmissionReadError> {
            self.ensure_directory_open(path)?;
            let directories = self.directories.borrow();
            let directory = directories
                .get(path)
                .ok_or_else(|| AdmissionAdapterError::new(AdmissionOperation::ReadDirectory))?;
            let path_prefix_units = Self::child_path_prefix_units(path)?;
            let (entries, truncated, path_budget_exhausted) = query_directory_entries_cancellable(
                directory,
                budget.path_limit(),
                path_prefix_units,
                budget.remaining_path_bytes(),
                cancellation_requested,
            )
            .map_err(|error| match error {
                DirectoryQueryError::Cancelled => AdmissionReadError::Cancelled,
                DirectoryQueryError::Io(error) => AdmissionReadError::Adapter(
                    AdmissionAdapterError::from_io(AdmissionOperation::ReadDirectory, &error),
                ),
            })?;
            let (paths, had_errors) =
                self.process_directory_entries(path, entries, Some(cancellation_requested))?;
            Ok(AdmissionChildren {
                paths,
                had_errors,
                truncated,
                path_budget_exhausted,
            })
        }

        fn legacy_path(&self, path: &Path) -> LegacyText {
            LegacyText::from_units(
                Self::legacy_projection(path)
                    .as_os_str()
                    .encode_wide()
                    .collect::<Vec<_>>(),
            )
        }

        fn path_utf16_units(&self, path: &Path) -> usize {
            path.as_os_str().encode_wide().count()
        }
    }
}

#[cfg(windows)]
pub use windows::WindowsAdmissionAdapter;
