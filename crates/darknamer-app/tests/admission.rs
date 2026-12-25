use std::cell::Cell;
use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::io::Cursor;
use std::mem::size_of;
use std::path::{Path, PathBuf};

use darknamer_app::admission::{
    AdmissionAdapter, AdmissionAdapterError, AdmissionChildren, AdmissionIssueKind,
    AdmissionMetadata, AdmissionMode, AdmissionOperation, AdmissionReadBudget, MAX_ADMISSION_DEPTH,
    MAX_ADMITTED_PATH_BYTES, MAX_ADMITTED_SOURCES, MAX_IMPORT_BYTES, PathBudget,
    PathBudgetReservation, bounded_import_lines, bounded_selection, collect_admission,
    collect_admission_cancellable, collect_admission_cancellable_with_budget, read_bounded_import,
};
use darknamer_app::rename::EntryIdentity;
use darknamer_core::LegacyText;

#[cfg(windows)]
#[path = "support/windows_capabilities.rs"]
mod windows_capabilities;

#[cfg(windows)]
fn windows_path_with_separators(path: &Path, mixed: bool) -> PathBuf {
    use std::os::windows::ffi::{OsStrExt, OsStringExt};

    let mut separator_index = 0_usize;
    let units = path
        .as_os_str()
        .encode_wide()
        .map(|unit| {
            if unit != b'\\' as u16 && unit != b'/' as u16 {
                return unit;
            }
            let replacement = if mixed && separator_index % 2 == 1 {
                b'\\' as u16
            } else {
                b'/' as u16
            };
            separator_index += 1;
            replacement
        })
        .collect::<Vec<_>>();
    PathBuf::from(std::ffi::OsString::from_wide(&units))
}

#[cfg(windows)]
fn canonical_windows_legacy_path(path: &Path) -> LegacyText {
    use std::os::windows::ffi::OsStrExt;

    LegacyText::from_units(
        path.as_os_str()
            .encode_wide()
            .map(|unit| {
                if unit == b'/' as u16 {
                    b'\\' as u16
                } else {
                    unit
                }
            })
            .collect::<Vec<_>>(),
    )
}

#[cfg(windows)]
fn windows_path_with_extra_separator_before_leaf(path: &Path) -> std::io::Result<PathBuf> {
    use std::os::windows::ffi::{OsStrExt, OsStringExt};

    let mut units = path.as_os_str().encode_wide().collect::<Vec<_>>();
    let separator = units
        .iter()
        .rposition(|unit| *unit == b'\\' as u16 || *unit == b'/' as u16)
        .ok_or_else(|| std::io::Error::from(std::io::ErrorKind::InvalidInput))?;
    units.insert(separator, units[separator]);
    Ok(PathBuf::from(std::ffi::OsString::from_wide(&units)))
}

#[cfg(windows)]
fn windows_path_with_trailing_separator(path: &Path) -> PathBuf {
    use std::os::windows::ffi::{OsStrExt, OsStringExt};

    let mut units = path.as_os_str().encode_wide().collect::<Vec<_>>();
    units.push(b'\\' as u16);
    PathBuf::from(std::ffi::OsString::from_wide(&units))
}

#[cfg(windows)]
fn windows_path_with_current_directory_component(path: &Path) -> std::io::Result<PathBuf> {
    use std::os::windows::ffi::{OsStrExt, OsStringExt};

    let mut units = path.as_os_str().encode_wide().collect::<Vec<_>>();
    let separator = units
        .iter()
        .rposition(|unit| *unit == b'\\' as u16 || *unit == b'/' as u16)
        .ok_or_else(|| std::io::Error::from(std::io::ErrorKind::InvalidInput))?;
    units.splice(
        separator.saturating_add(1)..separator.saturating_add(1),
        [b'.' as u16, units[separator]],
    );
    Ok(PathBuf::from(std::ffi::OsString::from_wide(&units)))
}

#[cfg(windows)]
fn windows_verbatim_drive_path(path: &Path, trailing_separator: bool) -> PathBuf {
    use std::os::windows::ffi::{OsStrExt, OsStringExt};

    let mut units = r"\\?\".encode_utf16().collect::<Vec<_>>();
    units.extend(path.as_os_str().encode_wide());
    if trailing_separator {
        units.push(b'\\' as u16);
    }
    PathBuf::from(std::ffi::OsString::from_wide(&units))
}

#[cfg(windows)]
fn assert_windows_admission_projection(
    imported: PathBuf,
    source: &Path,
    parent: &Path,
    leaf: &LegacyText,
) {
    use darknamer_app::admission::WindowsAdmissionAdapter;
    use std::os::windows::ffi::OsStrExt;

    let retained_path_units = imported.as_os_str().encode_wide().count();

    let report = collect_admission(
        &WindowsAdmissionAdapter::new(),
        vec![imported],
        AdmissionMode::Direct,
        MAX_ADMITTED_SOURCES,
        compare,
    );

    assert!(report.issues.is_empty());
    assert_eq!(report.items.len(), 1);
    let item = &report.items[0];
    let expected_source = canonical_windows_legacy_path(source);
    assert_eq!(item.source_path(), &expected_source);
    assert!(item.source_path().units().len() <= retained_path_units);
    assert_eq!(item.current_name(), leaf);
    assert_eq!(item.proposed_name(), leaf);
    assert_eq!(
        item.destination_parent(),
        &canonical_windows_legacy_path(parent)
    );
    assert_eq!(item.planned_path(), expected_source);
    assert!(!item.planned_change_kind().is_changed());
}

#[derive(Default)]
struct FakeAdapter {
    metadata: BTreeMap<PathBuf, AdmissionMetadata>,
    children: BTreeMap<PathBuf, Vec<PathBuf>>,
    rejected: BTreeMap<PathBuf, AdmissionAdapterError>,
    legacy_paths: BTreeMap<PathBuf, LegacyText>,
    metadata_calls: Cell<usize>,
    enumeration_calls: Cell<usize>,
    materialized_child_path_bytes: Cell<usize>,
    last_read_budget: Cell<Option<AdmissionReadBudget>>,
}

impl FakeAdapter {
    fn read_children_bounded(
        &self,
        path: &Path,
        budget: AdmissionReadBudget,
        cancellation_requested: &dyn Fn() -> bool,
    ) -> Result<AdmissionChildren, darknamer_app::admission::AdmissionReadError> {
        self.enumeration_calls.set(self.enumeration_calls.get() + 1);
        self.last_read_budget.set(Some(budget));
        let children = self.children.get(path).ok_or_else(|| {
            darknamer_app::admission::AdmissionReadError::Adapter(AdmissionAdapterError::new(
                AdmissionOperation::ReadDirectory,
            ))
        })?;
        let mut paths = Vec::new();
        let mut remaining_path_bytes = budget.remaining_path_bytes();
        let mut path_budget_exhausted = false;
        for child in children.iter().take(budget.path_limit()) {
            if cancellation_requested() {
                return Err(darknamer_app::admission::AdmissionReadError::Cancelled);
            }
            let Some(path_bytes) = self.path_utf16_units(child).checked_mul(size_of::<u16>())
            else {
                path_budget_exhausted = true;
                break;
            };
            if path_bytes > remaining_path_bytes {
                path_budget_exhausted = true;
                break;
            }
            remaining_path_bytes -= path_bytes;
            paths.push(child.clone());
        }
        self.materialized_child_path_bytes.set(
            budget
                .remaining_path_bytes()
                .saturating_sub(remaining_path_bytes),
        );
        Ok(AdmissionChildren {
            paths,
            had_errors: false,
            truncated: children.len() > budget.path_limit(),
            path_budget_exhausted,
        })
    }
}

impl AdmissionAdapter for FakeAdapter {
    fn validate_path(&self, path: &Path) -> Result<(), AdmissionAdapterError> {
        self.rejected.get(path).copied().map_or(Ok(()), Err)
    }

    fn metadata(&self, path: &Path) -> Result<AdmissionMetadata, AdmissionAdapterError> {
        self.metadata_calls.set(self.metadata_calls.get() + 1);
        self.metadata
            .get(path)
            .copied()
            .ok_or(AdmissionAdapterError::new(AdmissionOperation::Metadata))
    }

    fn read_children(
        &self,
        path: &Path,
        budget: AdmissionReadBudget,
    ) -> Result<AdmissionChildren, AdmissionAdapterError> {
        match self.read_children_bounded(path, budget, &|| false) {
            Ok(children) => Ok(children),
            Err(darknamer_app::admission::AdmissionReadError::Adapter(error)) => Err(error),
            Err(darknamer_app::admission::AdmissionReadError::Cancelled) => {
                unreachable!("the non-cancellable fake adapter cannot be cancelled")
            }
        }
    }

    fn read_children_cancellable(
        &self,
        path: &Path,
        budget: AdmissionReadBudget,
        cancellation_requested: &dyn Fn() -> bool,
    ) -> Result<AdmissionChildren, darknamer_app::admission::AdmissionReadError> {
        self.read_children_bounded(path, budget, cancellation_requested)
    }

    fn legacy_path(&self, path: &Path) -> LegacyText {
        self.legacy_paths
            .get(path)
            .cloned()
            .unwrap_or_else(|| LegacyText::from(path.to_string_lossy().into_owned()))
    }

    fn path_utf16_units(&self, path: &Path) -> usize {
        self.legacy_paths.get(path).map_or_else(
            || path.to_string_lossy().encode_utf16().count(),
            |legacy| legacy.units().len(),
        )
    }
}

fn file() -> AdmissionMetadata {
    AdmissionMetadata {
        is_directory: false,
        is_reparse_point: false,
        directory_identity: None,
        actual_size: 7,
        created: 8,
        modified: 9,
    }
}

fn directory(id: u128) -> AdmissionMetadata {
    AdmissionMetadata {
        is_directory: true,
        is_reparse_point: false,
        directory_identity: Some(EntryIdentity::new(1, id)),
        actual_size: 0,
        created: 1,
        modified: 2,
    }
}

fn compare(left: &Path, right: &Path) -> Ordering {
    left.cmp(right)
}

fn test_root() -> PathBuf {
    #[cfg(windows)]
    {
        PathBuf::from("C:\\admission-test")
    }
    #[cfg(not(windows))]
    {
        PathBuf::from("/admission-test")
    }
}

#[test]
fn iterative_recurse_is_deterministic_and_skips_reparse_and_repeated_directories() {
    let root = test_root();
    let a = root.join("a.txt");
    let nested = root.join("nested");
    let z = root.join("z.txt");
    let loop_dir = nested.join("loop");
    let reparse = root.join("reparse");
    let mut adapter = FakeAdapter::default();
    adapter.metadata.insert(root.clone(), directory(1));
    adapter.metadata.insert(a.clone(), file());
    adapter.metadata.insert(nested.clone(), directory(2));
    adapter.metadata.insert(z.clone(), file());
    adapter.metadata.insert(loop_dir.clone(), directory(1));
    adapter.metadata.insert(
        reparse.clone(),
        AdmissionMetadata {
            is_reparse_point: true,
            ..directory(3)
        },
    );
    adapter.children.insert(
        root.clone(),
        vec![z.clone(), reparse.clone(), nested.clone(), a.clone()],
    );
    adapter.children.insert(nested, vec![loop_dir]);

    let report = collect_admission(
        &adapter,
        vec![root],
        AdmissionMode::Recurse,
        MAX_ADMITTED_SOURCES,
        compare,
    );

    let paths = report
        .items
        .iter()
        .map(|item| item.source_path().to_string_lossy())
        .collect::<Vec<_>>();
    assert_eq!(paths, vec![a.to_string_lossy(), z.to_string_lossy()]);
    assert!(
        report
            .issues
            .iter()
            .any(|issue| issue.kind == AdmissionIssueKind::ReparsePoint)
    );
    assert!(
        report
            .issues
            .iter()
            .any(|issue| issue.kind == AdmissionIssueKind::RepeatedDirectory)
    );
}

#[test]
fn hard_limit_stops_before_inspecting_additional_metadata() {
    let mut adapter = FakeAdapter::default();
    let root = test_root();
    let roots = (0..=MAX_ADMITTED_SOURCES)
        .map(|index| root.join(format!("file-{index:05}")))
        .collect::<Vec<_>>();
    for path in &roots {
        adapter.metadata.insert(path.clone(), file());
    }

    let report = collect_admission(
        &adapter,
        roots,
        AdmissionMode::Direct,
        MAX_ADMITTED_SOURCES,
        compare,
    );

    assert_eq!(report.items.len(), MAX_ADMITTED_SOURCES);
    assert!(
        report
            .issues
            .iter()
            .any(|issue| issue.kind == AdmissionIssueKind::LimitReached)
    );
}

#[test]
fn cancellation_stops_during_child_enumeration_before_descendant_metadata() {
    let root = test_root();
    let children = (0..100)
        .map(|index| root.join(format!("child-{index:03}.txt")))
        .collect::<Vec<_>>();
    let mut adapter = FakeAdapter::default();
    adapter.metadata.insert(root.clone(), directory(1));
    adapter.children.insert(root.clone(), children);
    let checks = Cell::new(0_usize);

    let result = collect_admission_cancellable(
        &adapter,
        vec![root],
        AdmissionMode::Recurse,
        MAX_ADMITTED_SOURCES,
        compare,
        || {
            let next = checks.get().saturating_add(1);
            checks.set(next);
            next >= 12
        },
    );

    assert_eq!(result, Err(darknamer_app::admission::AdmissionCancelled));
    assert_eq!(adapter.enumeration_calls.get(), 1);
    assert_eq!(adapter.metadata_calls.get(), 1);
}

#[test]
fn cancellation_stops_inside_root_sort_with_bounded_additional_comparisons() {
    let root = test_root();
    let roots = (0..MAX_ADMITTED_SOURCES)
        .rev()
        .map(|index| root.join(format!("long-sort-path-{index:05}-{}", "x".repeat(128))))
        .collect::<Vec<_>>();
    let cancelled = Cell::new(false);
    let comparisons = Cell::new(0_usize);

    let result = collect_admission_cancellable(
        &FakeAdapter::default(),
        roots,
        AdmissionMode::Direct,
        MAX_ADMITTED_SOURCES,
        |left, right| {
            let next = comparisons.get().saturating_add(1);
            comparisons.set(next);
            if next == 7 {
                cancelled.set(true);
            }
            left.cmp(right)
        },
        || cancelled.get(),
    );

    assert_eq!(result, Err(darknamer_app::admission::AdmissionCancelled));
    assert_eq!(comparisons.get(), 7);
}

#[test]
fn relative_path_is_reported_without_metadata_access() {
    let report = collect_admission(
        &FakeAdapter::default(),
        vec![PathBuf::from("relative.txt")],
        AdmissionMode::Direct,
        MAX_ADMITTED_SOURCES,
        compare,
    );
    assert!(report.items.is_empty());
    assert_eq!(report.issues[0].kind, AdmissionIssueKind::RelativePath);
}

#[cfg(windows)]
#[test]
fn windows_reparse_loop_is_not_followed_and_missing_metadata_is_reported()
-> Result<(), Box<dyn std::error::Error>> {
    use std::fs;
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::fs::symlink_dir;

    use darknamer_app::admission::WindowsAdmissionAdapter;
    use darknamer_app::rename::{RenameBackend, WindowsRenameBackend};

    let directory = tempfile::tempdir()?;
    let root = directory.path().join("root");
    fs::create_dir(&root)?;
    fs::write(root.join("file.txt"), b"file")?;
    let probe = LegacyText::from_units(
        root.join("file.txt")
            .as_os_str()
            .encode_wide()
            .collect::<Vec<_>>(),
    );
    if let Err(error) = WindowsRenameBackend.validate_path_environment(&probe)
        && matches!(error.code, 87 | 120)
    {
        windows_capabilities::unavailable(
            "case-sensitive-query",
            Some(error.code as i32),
            "unsupported",
        )?;
        return Ok(());
    }
    let loop_path = root.join("loop");
    let symlink_available = match symlink_dir(&root, &loop_path) {
        Ok(()) => true,
        Err(error) if windows_capabilities::is_symlink_creation_capability_error(&error) => {
            windows_capabilities::unavailable(
                "symlink-creation",
                error.raw_os_error(),
                "permission-denied-or-privilege-not-held",
            )?;
            false
        }
        Err(error) => return Err(error.into()),
    };
    let missing = directory.path().join("missing.txt");

    let adapter = WindowsAdmissionAdapter::new();
    let report = collect_admission(
        &adapter,
        vec![root, missing],
        AdmissionMode::Recurse,
        MAX_ADMITTED_SOURCES,
        compare,
    );

    assert!(
        report
            .issues
            .iter()
            .any(|issue| issue.kind == AdmissionIssueKind::Metadata)
    );
    if symlink_available {
        assert!(
            report
                .issues
                .iter()
                .any(|issue| issue.kind == AdmissionIssueKind::ReparsePoint)
        );
    }
    assert_eq!(report.items.len(), 1);
    Ok(())
}

#[cfg(windows)]
#[test]
fn windows_admission_canonicalizes_all_slash_imported_paths_for_the_legacy_model()
-> Result<(), Box<dyn std::error::Error>> {
    use std::fs;

    const LEAF: &str = "\u{5b9f}\u{5341}\u{516d}.txt";

    let directory = tempfile::tempdir()?;
    let source = directory.path().join(LEAF);
    fs::write(&source, b"file")?;
    let imported = windows_path_with_separators(&source, false);

    assert_windows_admission_projection(
        imported,
        &source,
        directory.path(),
        &LegacyText::from(LEAF),
    );
    Ok(())
}

#[cfg(windows)]
#[test]
fn windows_admission_canonicalizes_mixed_separator_imported_paths_for_the_legacy_model()
-> Result<(), Box<dyn std::error::Error>> {
    use std::fs;

    const LEAF: &str = "\u{d63c}\u{d569}-\u{1f600}.dat";

    let directory = tempfile::tempdir()?;
    let source = directory.path().join(LEAF);
    fs::write(&source, b"file")?;
    let imported = windows_path_with_separators(&source, true);

    assert_windows_admission_projection(
        imported,
        &source,
        directory.path(),
        &LegacyText::from(LEAF),
    );
    Ok(())
}

#[cfg(windows)]
#[test]
fn windows_admission_removes_a_trailing_directory_separator_from_the_legacy_model()
-> Result<(), Box<dyn std::error::Error>> {
    use std::fs;

    const LEAF: &str = "trailing-directory";

    let directory = tempfile::tempdir()?;
    let source = directory.path().join(LEAF);
    fs::create_dir(&source)?;
    let imported = windows_path_with_trailing_separator(&source);

    assert_windows_admission_projection(
        imported,
        &source,
        directory.path(),
        &LegacyText::from(LEAF),
    );
    Ok(())
}

#[cfg(windows)]
#[test]
fn windows_admission_collapses_redundant_separators_before_the_legacy_leaf()
-> Result<(), Box<dyn std::error::Error>> {
    use std::fs;

    const LEAF: &str = "doubled-separator.txt";

    let directory = tempfile::tempdir()?;
    let source = directory.path().join(LEAF);
    fs::write(&source, b"file")?;
    let imported = windows_path_with_extra_separator_before_leaf(&source)?;

    assert_windows_admission_projection(
        imported,
        &source,
        directory.path(),
        &LegacyText::from(LEAF),
    );
    Ok(())
}

#[cfg(windows)]
#[test]
fn windows_admission_removes_current_directory_components_from_the_legacy_model()
-> Result<(), Box<dyn std::error::Error>> {
    use std::fs;

    const LEAF: &str = "current-directory-component.txt";

    let directory = tempfile::tempdir()?;
    let source = directory.path().join(LEAF);
    fs::write(&source, b"file")?;
    let imported = windows_path_with_current_directory_component(&source)?;

    assert_windows_admission_projection(
        imported,
        &source,
        directory.path(),
        &LegacyText::from(LEAF),
    );
    Ok(())
}

#[cfg(windows)]
#[test]
fn windows_admission_preserves_unpaired_utf16_while_normalizing_separators()
-> Result<(), Box<dyn std::error::Error>> {
    use std::fs;
    use std::os::windows::ffi::OsStringExt;

    let leaf_units = [
        b'u' as u16,
        0xd800,
        b'.' as u16,
        b't' as u16,
        b'x' as u16,
        b't' as u16,
    ];
    let leaf = std::ffi::OsString::from_wide(&leaf_units);
    let directory = tempfile::tempdir()?;
    let source = directory.path().join(&leaf);
    fs::write(&source, b"file")?;
    let imported = windows_path_with_separators(&source, false);

    assert_windows_admission_projection(
        imported,
        &source,
        directory.path(),
        &LegacyText::from_units(leaf_units.to_vec()),
    );
    Ok(())
}

#[cfg(windows)]
#[test]
fn windows_admission_keeps_verbatim_drive_text_exact() {
    use std::os::windows::ffi::OsStrExt;

    use darknamer_app::admission::WindowsAdmissionAdapter;

    let path = Path::new(r"\\?\C:\literal/segment\.\leaf.txt");
    let expected = path.as_os_str().encode_wide().collect::<Vec<_>>();
    let adapter = WindowsAdmissionAdapter::new();

    assert_eq!(adapter.legacy_path(path).units(), expected);
    assert_eq!(adapter.path_utf16_units(path), expected.len());
}

#[cfg(windows)]
#[test]
fn windows_admission_removes_only_a_verbatim_directory_terminal_separator()
-> Result<(), Box<dyn std::error::Error>> {
    use std::fs;

    const LEAF: &str = "verbatim-trailing-directory";

    let directory = tempfile::tempdir()?;
    let source = directory.path().join(LEAF);
    fs::create_dir(&source)?;
    let verbatim_source = windows_verbatim_drive_path(&source, false);
    let verbatim_parent = windows_verbatim_drive_path(directory.path(), false);
    let imported = windows_verbatim_drive_path(&source, true);

    assert_windows_admission_projection(
        imported,
        &verbatim_source,
        &verbatim_parent,
        &LegacyText::from(LEAF),
    );
    Ok(())
}

#[test]
fn rejected_safe_gate_performs_zero_metadata_or_enumeration_calls() {
    let rejected = test_root().join("unsupported");
    let mut adapter = FakeAdapter::default();
    adapter.rejected.insert(
        rejected.clone(),
        AdmissionAdapterError {
            operation: AdmissionOperation::Validation,
            code: Some(53),
        },
    );
    adapter.metadata.insert(rejected.clone(), directory(1));
    adapter.children.insert(rejected.clone(), Vec::new());

    let report = collect_admission(
        &adapter,
        vec![rejected],
        AdmissionMode::Recurse,
        MAX_ADMITTED_SOURCES,
        compare,
    );

    assert!(report.items.is_empty());
    assert_eq!(adapter.metadata_calls.get(), 0);
    assert_eq!(adapter.enumeration_calls.get(), 0);
    assert_eq!(
        report.issues[0].operation,
        Some(AdmissionOperation::Validation)
    );
    assert_eq!(report.issues[0].code, Some(53));
    assert!(report.summary_korean(0).contains("Validation:53"));
    assert_eq!(report.status_summary_korean(0), "파일 0개 추가 · 1개 제외");
}

#[test]
fn directory_iterator_receives_only_remaining_budget_and_stops() {
    let root = test_root();
    let mut adapter = FakeAdapter::default();
    adapter.metadata.insert(root.clone(), directory(1));
    let children = (0..10)
        .map(|index| root.join(format!("child-{index}")))
        .collect::<Vec<_>>();
    for child in &children {
        adapter.metadata.insert(child.clone(), file());
    }
    adapter.children.insert(root.clone(), children);

    let report = collect_admission(&adapter, vec![root], AdmissionMode::Recurse, 3, compare);

    assert_eq!(report.items.len(), 2);
    assert!(
        report
            .issues
            .iter()
            .any(|issue| issue.kind == AdmissionIssueKind::LimitReached)
    );
    assert_eq!(adapter.enumeration_calls.get(), 1);
}

#[test]
fn repeated_batches_respect_one_global_capacity() {
    let root = test_root();
    let mut adapter = FakeAdapter::default();
    let first = (0..6)
        .map(|index| root.join(format!("first-{index}")))
        .collect::<Vec<_>>();
    let second = (0..6)
        .map(|index| root.join(format!("second-{index}")))
        .collect::<Vec<_>>();
    for path in first.iter().chain(&second) {
        adapter.metadata.insert(path.clone(), file());
    }
    let first_report = collect_admission(&adapter, first, AdmissionMode::Direct, 10, compare);
    let remaining = 10 - first_report.items.len();
    let second_report =
        collect_admission(&adapter, second, AdmissionMode::Direct, remaining, compare);

    assert_eq!(first_report.items.len() + second_report.items.len(), 10);
    assert!(
        second_report
            .issues
            .iter()
            .any(|issue| issue.kind == AdmissionIssueKind::LimitReached)
    );
}

#[test]
fn external_selection_is_bounded_before_path_allocation() {
    assert_eq!(bounded_selection(3, 5).take, 3);
    let overflow = bounded_selection(50_000, 10);
    assert_eq!(overflow.take, 11);
    assert!(overflow.truncated);
    assert_eq!(bounded_selection(5, 0).take, 1);
}

#[test]
fn utf16_path_budget_accepts_exact_boundary_and_rejects_first_overflow() {
    let mut budget = PathBudget::new();
    assert_eq!(
        budget.reserve_utf16_units(MAX_ADMITTED_PATH_BYTES / size_of::<u16>()),
        PathBudgetReservation::Reserved
    );
    assert_eq!(budget.remaining_bytes(), 0);
    assert_eq!(
        budget.reserve_utf16_units(1),
        PathBudgetReservation::Exhausted
    );
    assert_eq!(
        PathBudget::new().reserve_utf16_units(usize::MAX),
        PathBudgetReservation::Exhausted
    );
}

#[test]
fn recursive_admission_reports_aggregate_path_budget_exhaustion() {
    let root = test_root();
    let children = [root.join("one"), root.join("two"), root.join("three")];
    let mut adapter = FakeAdapter::default();
    adapter.metadata.insert(root.clone(), directory(1));
    adapter.children.insert(root.clone(), children.to_vec());
    for path in &children {
        adapter.metadata.insert(path.clone(), file());
        adapter
            .legacy_paths
            .insert(path.clone(), LegacyText::from_units(vec![b'x' as u16; 2]));
    }

    let report = collect_admission_cancellable_with_budget(
        &adapter,
        vec![root],
        AdmissionMode::Recurse,
        MAX_ADMITTED_SOURCES,
        PathBudget::from_remaining_bytes(8),
        compare,
        || false,
    )
    .unwrap_or_default();

    assert_eq!(report.items.len(), 2);
    assert_eq!(report.issues.len(), 1);
    assert_eq!(
        report.issues[0].kind,
        AdmissionIssueKind::PathBudgetExceeded
    );
    assert!(report.summary_korean(2).contains("경로 용량 1"));
}

#[test]
fn recursive_frontier_is_bounded_before_child_paths_are_materialized() {
    let root = test_root().join("p".repeat(256));
    let children = (0..MAX_ADMITTED_SOURCES)
        .map(|index| root.join(format!("child-{index:05}-{}", "x".repeat(32))))
        .collect::<Vec<_>>();
    let mut adapter = FakeAdapter::default();
    adapter.metadata.insert(root.clone(), directory(1));
    adapter.children.insert(root.clone(), children.clone());
    for child in &children {
        adapter.metadata.insert(child.clone(), file());
    }
    let frontier_budget_bytes = 1_024;

    let report = collect_admission_cancellable_with_budget(
        &adapter,
        vec![root],
        AdmissionMode::Recurse,
        MAX_ADMITTED_SOURCES,
        PathBudget::from_remaining_bytes(frontier_budget_bytes),
        compare,
        || false,
    )
    .unwrap_or_default();

    assert!(
        adapter.materialized_child_path_bytes.get() <= frontier_budget_bytes,
        "the adapter materialized {} bytes before the {}-byte frontier budget was enforced",
        adapter.materialized_child_path_bytes.get(),
        frontier_budget_bytes,
    );
    assert_eq!(report.items.len(), 1);
    assert!(
        report
            .issues
            .iter()
            .any(|issue| issue.kind == AdmissionIssueKind::PathBudgetExceeded)
    );
}

#[test]
fn recursive_frontier_budget_accounts_for_already_queued_paths() {
    let root = test_root();
    let directory_root = root.join("a-directory");
    let child = directory_root.join("child.txt");
    let queued_root = root.join("z-queued.txt");
    let child_bytes = child.to_string_lossy().encode_utf16().count() * size_of::<u16>();
    let queued_bytes = queued_root.to_string_lossy().encode_utf16().count() * size_of::<u16>();
    let mut adapter = FakeAdapter::default();
    adapter
        .metadata
        .insert(directory_root.clone(), directory(1));
    adapter.metadata.insert(child.clone(), file());
    adapter.metadata.insert(queued_root.clone(), file());
    adapter
        .children
        .insert(directory_root.clone(), vec![child.clone()]);

    let report = collect_admission_cancellable_with_budget(
        &adapter,
        vec![queued_root.clone(), directory_root],
        AdmissionMode::Recurse,
        MAX_ADMITTED_SOURCES,
        PathBudget::from_remaining_bytes(child_bytes + queued_bytes),
        compare,
        || false,
    )
    .unwrap_or_default();

    assert_eq!(
        adapter
            .last_read_budget
            .get()
            .map(AdmissionReadBudget::remaining_path_bytes),
        Some(child_bytes),
    );
    assert_eq!(
        report
            .items
            .iter()
            .map(|item| item.source_path().to_string_lossy())
            .collect::<Vec<_>>(),
        vec![child.to_string_lossy(), queued_root.to_string_lossy()],
    );
    assert!(report.issues.is_empty());
}

#[test]
fn repeated_batches_reduce_one_global_path_budget() {
    let root = test_root();
    let paths = [
        root.join("first"),
        root.join("second"),
        root.join("third"),
        root.join("fourth"),
    ];
    let mut adapter = FakeAdapter::default();
    for path in &paths {
        adapter.metadata.insert(path.clone(), file());
        adapter
            .legacy_paths
            .insert(path.clone(), LegacyText::from_units(vec![b'x' as u16; 2]));
    }

    let first = collect_admission_cancellable_with_budget(
        &adapter,
        paths[..2].to_vec(),
        AdmissionMode::Direct,
        MAX_ADMITTED_SOURCES,
        PathBudget::from_remaining_bytes(12),
        compare,
        || false,
    )
    .unwrap_or_default();
    assert_eq!(first.items.len(), 2);

    let mut remaining = PathBudget::from_remaining_bytes(12);
    for item in &first.items {
        assert_eq!(
            remaining.reserve_utf16_units(item.source_path().units().len()),
            PathBudgetReservation::Reserved
        );
    }
    let second = collect_admission_cancellable_with_budget(
        &adapter,
        paths[2..].to_vec(),
        AdmissionMode::Direct,
        MAX_ADMITTED_SOURCES,
        remaining,
        compare,
        || false,
    )
    .unwrap_or_default();

    assert_eq!(second.items.len(), 1);
    assert_eq!(second.issues.len(), 1);
    assert_eq!(
        second.issues[0].kind,
        AdmissionIssueKind::PathBudgetExceeded
    );
}

#[test]
fn import_reader_and_line_parser_are_bounded() -> Result<(), Box<dyn std::error::Error>> {
    let bytes = read_bounded_import(Cursor::new(vec![b'a'; MAX_IMPORT_BYTES]))?;
    assert_eq!(bytes.len(), MAX_IMPORT_BYTES);
    assert!(read_bounded_import(Cursor::new(vec![b'a'; MAX_IMPORT_BYTES + 1])).is_err());

    let text = LegacyText::from(" one \n\n two\nthree\nfour\n");
    let (lines, truncated) = bounded_import_lines(&text, 3);
    assert_eq!(
        lines
            .iter()
            .map(LegacyText::to_string_lossy)
            .collect::<Vec<_>>(),
        vec!["one", "two", "three"]
    );
    assert!(truncated);

    let root = test_root();
    let imported = [LegacyText::from("one"), LegacyText::from("two")];
    let paths = [root.join("one"), root.join("two")];
    let mut adapter = FakeAdapter::default();
    for (path, legacy) in paths.iter().zip(imported) {
        adapter.metadata.insert(path.clone(), file());
        adapter.legacy_paths.insert(path.clone(), legacy);
    }
    let report = collect_admission_cancellable_with_budget(
        &adapter,
        paths.to_vec(),
        AdmissionMode::Direct,
        MAX_ADMITTED_SOURCES,
        PathBudget::from_remaining_bytes(6),
        compare,
        || false,
    )?;
    assert_eq!(report.items.len(), 1);
    assert_eq!(
        report.issues[0].kind,
        AdmissionIssueKind::PathBudgetExceeded
    );
    Ok(())
}

#[test]
fn nested_directory_depth_stops_before_unbounded_enumeration() {
    let root = test_root();
    let mut adapter = FakeAdapter::default();
    let mut current = root.clone();
    for depth in 0..=MAX_ADMISSION_DEPTH {
        adapter
            .metadata
            .insert(current.clone(), directory(depth as u128 + 1));
        let child = current.join("child");
        adapter.children.insert(current, vec![child.clone()]);
        current = child;
    }

    let report = collect_admission(
        &adapter,
        vec![root],
        AdmissionMode::Recurse,
        MAX_ADMITTED_SOURCES,
        compare,
    );

    assert!(
        report
            .issues
            .iter()
            .any(|issue| issue.kind == AdmissionIssueKind::DepthExceeded)
    );
    assert!(adapter.enumeration_calls.get() <= MAX_ADMISSION_DEPTH);
}

#[test]
fn admitted_siblings_share_destination_parent_arc_and_distinct_dirs_differ() {
    use std::sync::Arc;

    let root = test_root();
    let dir_a = root.join("alpha");
    let dir_b = root.join("beta");
    let a1 = dir_a.join("01.txt");
    let a2 = dir_a.join("02.txt");
    let b1 = dir_b.join("01.txt");
    let b2 = dir_b.join("02.txt");

    let mut adapter = FakeAdapter::default();
    adapter.metadata.insert(dir_a.clone(), directory(10));
    adapter.metadata.insert(dir_b.clone(), directory(20));
    adapter
        .children
        .insert(dir_a.clone(), vec![a1.clone(), a2.clone()]);
    adapter
        .children
        .insert(dir_b.clone(), vec![b1.clone(), b2.clone()]);
    for path in [&a1, &a2, &b1, &b2] {
        adapter.metadata.insert(path.clone(), file());
    }
    adapter
        .legacy_paths
        .insert(a1.clone(), LegacyText::from(r"C:\work\alpha\01.txt"));
    adapter
        .legacy_paths
        .insert(a2.clone(), LegacyText::from(r"C:\work\alpha\02.txt"));
    adapter
        .legacy_paths
        .insert(b1.clone(), LegacyText::from(r"C:\work\beta\01.txt"));
    adapter
        .legacy_paths
        .insert(b2.clone(), LegacyText::from(r"C:\work\beta\02.txt"));

    let report = collect_admission(
        &adapter,
        vec![dir_a, dir_b],
        AdmissionMode::Recurse,
        MAX_ADMITTED_SOURCES,
        compare,
    );

    assert!(report.issues.is_empty());
    assert_eq!(report.items.len(), 4);
    assert!(Arc::ptr_eq(
        &report.items[0].shared_destination_parent(),
        &report.items[1].shared_destination_parent(),
    ));
    assert!(Arc::ptr_eq(
        &report.items[2].shared_destination_parent(),
        &report.items[3].shared_destination_parent(),
    ));
    assert!(!Arc::ptr_eq(
        &report.items[0].shared_destination_parent(),
        &report.items[2].shared_destination_parent(),
    ));
    assert_eq!(
        report.items[0].destination_parent().to_string_lossy(),
        r"C:\work\alpha"
    );
    assert_eq!(
        report.items[2].destination_parent().to_string_lossy(),
        r"C:\work\beta"
    );
}
