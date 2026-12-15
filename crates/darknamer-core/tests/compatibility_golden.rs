//! Golden behavior from `DarkNamerDlg.cpp`: `FileListAdd`, `InitList`,
//! `NameReplace`, `NameAddFront`, `NameAddRear`, `NameNumberOnly`, `NameDigit`,
//! `NameAddNum`, `NameEmpty`, `NameDelPos`, `NameDelToken`, the `Ext*` commands,
//! `NameAddPath*`, `NameSamePath`, `SortList`/`Compare`, and import/export.

use std::cell::Cell;

use darknamer_core::{
    DestinationParentMutationError, LegacyAppendIndex, LegacyInputError, LegacyList,
    LegacyListItem, LegacySequenceMode, LegacySortMode, LegacyText,
    MAX_DESTINATION_PARENT_UTF16_UNITS, MAX_PROPOSED_NAME_UTF16_UNITS,
    MAX_TOTAL_PLANNED_PATH_UTF16_UNITS, PlannedChangeKind, ProposalMutationError,
    parse_import_lines,
};

fn item(path: &str, is_directory: bool) -> LegacyListItem {
    LegacyListItem::new(path, is_directory, 0, 0, 0)
}

fn item_with_metadata(path: &str, size: u32, created: u64, modified: u64) -> LegacyListItem {
    LegacyListItem::new(path, false, size, created, modified)
}

fn list(paths: &[(&str, bool)]) -> LegacyList {
    let mut list = LegacyList::new();
    for (path, is_directory) in paths {
        assert_eq!(list.append(item(path, *is_directory)), Ok(true));
    }
    list
}

fn proposed(list: &LegacyList) -> Vec<String> {
    list.items()
        .iter()
        .map(|item| item.proposed_name().to_string_lossy())
        .collect()
}

fn current(list: &LegacyList) -> Vec<String> {
    list.items()
        .iter()
        .map(|item| item.current_name().to_string_lossy())
        .collect()
}

#[test]
fn file_list_add_skips_existing_duplicates_but_keeps_same_batch_duplicates() {
    let mut list = LegacyList::new();
    assert_eq!(list.append(item(r"C:\Alpha\a.txt", false)), Ok(true));
    assert_eq!(
        list.append_batch([
            item(r"c:\alpha\A.TXT", false),
            item(r"C:\Zeta\b.txt", false),
            item(r"c:\zeta\B.TXT", false),
        ]),
        Ok(2)
    );

    assert_eq!(current(&list), ["a.txt", "B.TXT", "b.txt"]);
    assert_eq!(list.items()[0].root_path().to_string_lossy(), r"C:\Alpha");
    assert_eq!(
        list.items()[1].source_path().to_string_lossy(),
        r"c:\zeta\B.TXT"
    );
}

#[test]
fn moving_one_same_path_duplicate_returns_its_new_row_identity() {
    let mut list = LegacyList::new();
    assert_eq!(
        list.append_batch([
            LegacyListItem::new(r"C:\same.txt", false, 1, 0, 0),
            LegacyListItem::new(r"C:\same.txt", false, 2, 0, 0),
        ]),
        Ok(2)
    );

    let selected_size = list.items()[1].size();
    let other_size = list.items()[0].size();
    let moved = list.move_rows_earlier(&[1]);

    assert_eq!(&*moved, &[0]);
    assert_eq!(list.items()[0].size(), selected_size);
    assert_eq!(list.items()[1].size(), other_size);
}

#[test]
fn stem_commands_discard_manual_path_prefix_like_get_name() {
    let mut list = list(&[(r"C:\root\source.txt", false)]);
    assert_eq!(list.manual_change(0, r"subdir\manual.name.txt"), Ok(true));
    assert!(
        list.suffix_before_extension(&LegacyText::from("-tail"))
            .is_ok()
    );
    assert_eq!(proposed(&list), ["manual.name-tail.txt"]);

    assert_eq!(list.manual_change(0, r"subdir\manual.name.txt"), Ok(true));
    list.clear_name();
    assert_eq!(proposed(&list), [".txt"]);

    assert_eq!(list.manual_change(0, r"subdir\manual.name.txt"), Ok(true));
    assert!(list.replace_extension(&LegacyText::from("new")).is_ok());
    assert_eq!(proposed(&list), ["manual.name.new"]);
}

#[test]
fn stem_commands_ignore_dots_before_the_leaf_separator() {
    let mut deleted = list(&[(r"C:\root\source.txt", false)]);
    assert_eq!(deleted.manual_change(0, r"a.b\file"), Ok(true));
    deleted.delete_extension();
    assert_eq!(proposed(&deleted), ["file"]);

    let mut replaced = list(&[(r"C:\root\source.txt", false)]);
    assert_eq!(replaced.manual_change(0, r"a.b\file"), Ok(true));
    assert!(
        replaced
            .replace_extension(&LegacyText::from(".new"))
            .is_ok()
    );
    assert_eq!(proposed(&replaced), ["file.new"]);

    let mut suffixed = list(&[(r"C:\root\source.txt", false)]);
    assert_eq!(suffixed.manual_change(0, r"a.b\file"), Ok(true));
    assert!(
        suffixed
            .suffix_before_extension(&LegacyText::from("-tail"))
            .is_ok()
    );
    assert_eq!(proposed(&suffixed), ["file-tail"]);

    let mut cleared = list(&[(r"C:\root\source.txt", false)]);
    assert_eq!(cleared.manual_change(0, r"a.b\file"), Ok(true));
    cleared.clear_name();
    assert_eq!(proposed(&cleared), [""]);
}

#[test]
fn complete_replace_prefix_and_pre_extension_suffix_match_name_commands() {
    let mut list = list(&[
        (r"C:\root\archive.tar.gz", false),
        (r"C:\root\.env", false),
        (r"C:\root\README", false),
        (r"C:\root\folder.name", true),
    ]);

    assert!(
        list.replace_complete(&LegacyText::from("."), &LegacyText::from("_"))
            .is_ok()
    );
    assert!(list.prefix_complete(&LegacyText::from("pre-")).is_ok());
    assert_eq!(
        proposed(&list),
        [
            "pre-archive_tar_gz",
            "pre-_env",
            "pre-README",
            "pre-folder_name",
        ]
    );

    assert_eq!(list.reset_proposals(), Ok(()));
    assert!(
        list.suffix_before_extension(&LegacyText::from("-tail"))
            .is_ok()
    );
    assert_eq!(
        proposed(&list),
        [
            "archive.tar-tail.gz",
            "-tail.env",
            "README-tail",
            "folder.name-tail",
        ]
    );
}

#[test]
fn name_empty_and_position_delete_preserve_last_dot_extension_rules() {
    let mut list = list(&[
        (r"C:\root\archive.tar.gz", false),
        (r"C:\root\.env", false),
        (r"C:\root\README", false),
        (r"C:\root\folder.name", true),
    ]);

    list.clear_name();
    assert_eq!(proposed(&list), [".gz", ".env", "", ""]);

    assert_eq!(list.reset_proposals(), Ok(()));
    assert_eq!(list.delete_front_range(2, 4), Ok(()));
    assert_eq!(proposed(&list), ["aive.tar.gz", ".env", "RME", "fer.name"]);

    assert_eq!(list.reset_proposals(), Ok(()));
    list.delete_last(3);
    assert_eq!(proposed(&list), ["archive..gz", ".env", "REA", "folder.n"]);
    let before = proposed(&list);
    assert_eq!(list.delete_front_range(0, 0), Ok(()));
    assert_eq!(proposed(&list), before);
    assert_eq!(
        list.delete_front_range(4, 2),
        Err(LegacyInputError::ReversedPositionRange)
    );
}

#[test]
fn cstring_position_deletion_can_split_a_non_bmp_surrogate_pair() {
    let mut list = list(&[(r"C:\root\unicode.txt", false)]);
    assert_eq!(
        list.manual_change(0, LegacyText::from("A😀BC.txt")),
        Ok(true)
    );

    assert_eq!(list.delete_front_range(2, 2), Ok(()));

    let expected = [
        b'A' as u16,
        0xDE00,
        b'B' as u16,
        b'C' as u16,
        b'.' as u16,
        b't' as u16,
        b'x' as u16,
        b't' as u16,
    ];
    assert_eq!(list.items()[0].proposed_name().units(), expected);
}

#[test]
fn shrinking_commands_keep_exact_changed_rows_and_aggregate_lengths() {
    fn fixture() -> LegacyList {
        let list = list(&[
            (r"C:\root\.env", false),
            (r"C:\root\ab12.txt", false),
            (r"C:\root\folder.name", true),
            (r"C:\root\unchanged", false),
        ]);
        assert_eq!(
            proposed(&list),
            [".env", "ab12.txt", "folder.name", "unchanged"]
        );
        list
    }

    fn assert_result(
        list: &LegacyList,
        expected: &[&str],
        previous_name_units: usize,
        previous_path_units: usize,
    ) {
        assert_eq!(proposed(list), expected);
        let actual_name_units = list
            .items()
            .iter()
            .map(|item| item.proposed_name().len())
            .sum();
        assert_eq!(list.proposed_name_utf16_units(), actual_name_units);
        assert_eq!(
            list.planned_path_utf16_units(),
            previous_path_units + actual_name_units - previous_name_units
        );
    }

    let mut cleared = fixture();
    let name_units = cleared.proposed_name_utf16_units();
    let path_units = cleared.planned_path_utf16_units();
    assert_eq!(&*cleared.clear_name_changed(), &[1, 2, 3]);
    assert_result(&cleared, &[".env", ".txt", "", ""], name_units, path_units);

    let mut extension = fixture();
    let name_units = extension.proposed_name_utf16_units();
    let path_units = extension.planned_path_utf16_units();
    assert_eq!(&*extension.delete_extension_changed(), &[0, 1]);
    assert_result(
        &extension,
        &["", "ab12", "folder.name", "unchanged"],
        name_units,
        path_units,
    );

    let mut front = fixture();
    let name_units = front.proposed_name_utf16_units();
    let path_units = front.planned_path_utf16_units();
    assert_eq!(
        front.delete_front_range_changed(2, 2).as_deref(),
        Ok(&[1, 2, 3][..])
    );
    assert_result(
        &front,
        &[".env", "a12.txt", "flder.name", "uchanged"],
        name_units,
        path_units,
    );

    let mut digits = fixture();
    let name_units = digits.proposed_name_utf16_units();
    let path_units = digits.planned_path_utf16_units();
    assert_eq!(&*digits.keep_ascii_digits_changed(), &[1, 2, 3]);
    assert_result(&digits, &[".env", "12.txt", "", ""], name_units, path_units);
}

#[test]
fn name_del_token_removes_only_the_first_inclusive_pair() {
    let mut list = list(&[(r"C:\root\a[first]b[second]c.txt", false)]);

    assert_eq!(
        list.delete_first_delimited(&LegacyText::from("[ignored"), &LegacyText::from("]ignored")),
        Ok(())
    );

    assert_eq!(proposed(&list), ["ab[second]c.txt"]);
    assert_eq!(
        list.delete_first_delimited(&LegacyText::default(), &LegacyText::from("]")),
        Err(LegacyInputError::EmptyDelimiter)
    );
}

#[test]
fn number_only_and_first_last_digit_padding_preserve_source_scan_quirks() {
    let mut digits_only = list(&[(r"C:\root\a1b23c.txt", false), (r"C:\root\.123", false)]);
    digits_only.keep_ascii_digits();
    assert_eq!(proposed(&digits_only), ["123.txt", ".123"]);

    let mut last = list(&[(r"C:\root\a1b23c.txt", false), (r"C:\root\123.txt", false)]);
    assert_eq!(last.pad_last_digit_run(4), Ok(()));
    assert_eq!(proposed(&last), ["a1b0023c.txt", "0123.txt"]);

    let mut first = list(&[
        (r"C:\root\a1b23c.txt", false),
        (r"C:\root\a1b23.txt", false),
        (r"C:\root\123.txt", false),
    ]);
    assert_eq!(first.pad_first_digit_run(3), Ok(()));
    assert_eq!(proposed(&first), ["a001b23c.txt", "a001b23.txt", "123.txt"]);
    assert_eq!(
        first.pad_first_digit_run(0),
        Err(ProposalMutationError::InvalidInput(
            LegacyInputError::NonPositiveWidth
        ))
    );
}

#[test]
fn oversized_digit_width_is_rejected_without_changing_any_proposal() {
    let mut list = list(&[
        ("C:\\work\\file1.txt", false),
        ("C:\\work\\file2.txt", false),
    ]);
    let before = list.clone();

    let result = list.pad_last_digit_run(256);

    assert!(result.is_err());
    assert_eq!(list, before);
}

#[test]
fn proposal_growth_limits_fail_before_any_row_changes() {
    let maximum_name = "a".repeat(MAX_PROPOSED_NAME_UTF16_UNITS);
    let mut per_name = list(&[
        (maximum_name.as_str(), false),
        (r"C:\work\small.txt", false),
    ]);
    let before_per_name = per_name.clone();
    assert_eq!(
        per_name.prefix_complete(&LegacyText::from("x")),
        Err(ProposalMutationError::NameBudgetExceeded {
            row: 0,
            requested_units: MAX_PROPOSED_NAME_UTF16_UNITS + 1,
            maximum_units: MAX_PROPOSED_NAME_UTF16_UNITS,
        })
    );
    assert_eq!(per_name, before_per_name);

    let leaf_units = MAX_TOTAL_PLANNED_PATH_UTF16_UNITS / 10_000 - 1;
    let leaf = "b".repeat(leaf_units);
    let rows = (0..10_000)
        .map(|_| item(leaf.as_str(), false))
        .collect::<Vec<_>>();
    let mut aggregate = LegacyList::new();
    assert_eq!(aggregate.append_batch(rows), Ok(10_000));
    let before_aggregate = aggregate.clone();
    let result = aggregate.prefix_complete(&LegacyText::from("x"));
    assert_eq!(
        result,
        Err(ProposalMutationError::PlannedPathAggregateBudgetExceeded {
            requested_units: 2_100_000,
            maximum_units: MAX_TOTAL_PLANNED_PATH_UTF16_UNITS,
        })
    );
    assert_eq!(aggregate, before_aggregate);
}

#[test]
fn repeated_replacement_and_extreme_sequence_width_stop_at_the_budget() {
    let mut replacement = list(&[(r"C:\work\a", false)]);
    for _ in 0..7 {
        assert!(
            replacement
                .replace_complete(&LegacyText::from("a"), &LegacyText::from("aa"))
                .is_ok()
        );
    }
    assert_eq!(replacement.items()[0].proposed_name().len(), 128);
    let before_replacement = replacement.clone();
    assert!(matches!(
        replacement.replace_complete(&LegacyText::from("a"), &LegacyText::from("aa")),
        Err(ProposalMutationError::NameBudgetExceeded { .. })
    ));
    assert_eq!(replacement, before_replacement);

    let mut sequence = list(&[(r"C:\work\file.txt", false)]);
    let before_sequence = sequence.clone();
    assert_eq!(
        sequence.add_sequence(usize::MAX, 1, LegacySequenceMode::Append),
        Err(ProposalMutationError::NameBudgetExceeded {
            row: 0,
            requested_units: usize::MAX,
            maximum_units: MAX_PROPOSED_NAME_UTF16_UNITS,
        })
    );
    assert_eq!(sequence, before_sequence);
}

#[test]
fn empty_replacement_updates_exact_rows_and_retained_units() {
    let mut names = list(&[
        (r"C:\root\aa", false),
        (r"C:\root\baab", false),
        (r"C:\root\keep", true),
    ]);
    let prior_paths = names.planned_path_utf16_units();
    assert_eq!(
        names
            .replace_complete_changed(&LegacyText::from("aa"), &LegacyText::from(""))
            .as_deref(),
        Ok(&[0, 1][..])
    );
    assert_eq!(names.items()[0].proposed_name().units(), &[]);
    assert_eq!(names.items()[1].proposed_name(), &LegacyText::from("bb"));
    assert_eq!(names.items()[2].proposed_name(), &LegacyText::from("keep"));
    assert_eq!(names.proposed_name_utf16_units(), 6);
    assert_eq!(names.planned_path_utf16_units(), prior_paths - 4);
    let unchanged = names.clone();
    assert_eq!(
        names
            .replace_complete_changed(&LegacyText::from("aa"), &LegacyText::from(""))
            .as_deref(),
        Ok(&[][..])
    );
    assert_eq!(names, unchanged);
}

#[test]
fn replacement_noops_and_nonoverlap_preserve_raw_utf16() {
    let mut source = r"C:\root\a".encode_utf16().collect::<Vec<_>>();
    source.extend([0xD800, b'.' as u16, b't' as u16, b'x' as u16, b't' as u16]);
    let mut list = LegacyList::new();
    assert_eq!(
        list.append(LegacyListItem::new(
            LegacyText::from_units(source),
            false,
            0,
            0,
            0
        )),
        Ok(true)
    );
    let before = list.clone();
    for (needle, replacement) in [("", "replacement"), ("missing", "replacement"), ("a", "a")] {
        assert_eq!(
            list.replace_complete_changed(
                &LegacyText::from(needle),
                &LegacyText::from(replacement)
            )
            .as_deref(),
            Ok(&[][..])
        );
        assert_eq!(list, before);
    }

    assert_eq!(
        list.replace_complete_changed(&LegacyText::from("a"), &LegacyText::from("z"))
            .as_deref(),
        Ok(&[0][..])
    );
    assert_eq!(
        list.items()[0].proposed_name().units(),
        &[
            b'z' as u16,
            0xD800,
            b'.' as u16,
            b't' as u16,
            b'x' as u16,
            b't' as u16
        ]
    );
    assert_eq!(
        list.proposed_name_utf16_units(),
        before.proposed_name_utf16_units()
    );
    assert_eq!(
        list.planned_path_utf16_units(),
        before.planned_path_utf16_units()
    );

    let mut pairs = LegacyList::new();
    assert_eq!(
        pairs.append_batch([
            item(r"C:\root\aaaa.txt", false),
            item(r"C:\root\zzzz.txt", false),
        ]),
        Ok(2)
    );
    assert_eq!(
        pairs
            .replace_complete_changed(&LegacyText::from("aa"), &LegacyText::from("b"))
            .as_deref(),
        Ok(&[0][..])
    );
    assert_eq!(proposed(&pairs), ["bb.txt", "zzzz.txt"]);
}

#[test]
fn replacement_noop_accounting_and_late_failure_remain_atomic() {
    let source = format!(r"C:\root\a{}", "b".repeat(200));
    let rows = (0..10_000)
        .map(|_| item(&source, false))
        .collect::<Vec<_>>();
    let mut list = LegacyList::new();
    assert_eq!(list.append_batch(rows), Ok(10_000));
    let before = list.clone();
    assert_eq!(list.planned_path_utf16_units(), 2_090_000);

    assert_eq!(
        list.replace_complete_changed(&LegacyText::from("missing"), &LegacyText::from("x"))
            .as_deref(),
        Ok(&[][..])
    );
    assert_eq!(list, before);
    assert_eq!(
        list.replace_complete_changed(&LegacyText::from("a"), &LegacyText::from("a"))
            .as_deref(),
        Ok(&[][..])
    );
    assert_eq!(list, before);

    assert_eq!(
        list.replace_complete_changed(&LegacyText::from("a"), &LegacyText::from("aa")),
        Err(ProposalMutationError::PlannedPathAggregateBudgetExceeded {
            requested_units: 2_100_000,
            maximum_units: MAX_TOTAL_PLANNED_PATH_UTF16_UNITS,
        })
    );
    assert_eq!(list, before);
}

#[test]
fn manual_and_imported_names_share_the_atomic_proposal_budget() {
    let oversized = "x".repeat(MAX_PROPOSED_NAME_UTF16_UNITS + 1);
    let mut manual = list(&[(r"C:\work\one.txt", false)]);
    let before_manual = manual.clone();
    assert!(matches!(
        manual.manual_change(0, oversized.as_str()),
        Err(ProposalMutationError::NameBudgetExceeded { row: 0, .. })
    ));
    assert_eq!(manual, before_manual);

    let mut imported = list(&[(r"C:\work\one.txt", false), (r"C:\work\two.txt", false)]);
    let before_import = imported.clone();
    let input = LegacyText::from(format!("first.txt\r\n{oversized}\r\n"));
    assert!(matches!(
        imported.import_names_changed(&input),
        Err(ProposalMutationError::NameBudgetExceeded { row: 1, .. })
    ));
    assert_eq!(imported, before_import);
}

#[test]
fn all_four_sequence_modes_use_no_separator_and_folder_modes_restart() {
    let paths = [
        (r"C:\one\a.txt", false),
        (r"c:\ONE\b.txt", false),
        (r"C:\two\c.txt", false),
    ];

    let mut append = list(&paths);
    assert_eq!(
        append.add_sequence(2, 1, LegacySequenceMode::Append),
        Ok(())
    );
    assert_eq!(proposed(&append), ["a01.txt", "b02.txt", "c03.txt"]);

    let mut prepend = list(&paths);
    assert_eq!(
        prepend.add_sequence(2, 1, LegacySequenceMode::Prepend),
        Ok(())
    );
    assert_eq!(proposed(&prepend), ["01a.txt", "02b.txt", "03c.txt"]);

    let mut append_folder = list(&paths);
    assert_eq!(
        append_folder.add_sequence(2, 1, LegacySequenceMode::AppendRestartPerFolder),
        Ok(())
    );
    assert_eq!(proposed(&append_folder), ["a01.txt", "b02.txt", "c01.txt"]);

    let mut prepend_folder = list(&paths);
    assert_eq!(
        prepend_folder.add_sequence(2, -5, LegacySequenceMode::PrependRestartPerFolder),
        Ok(())
    );
    assert_eq!(proposed(&prepend_folder), ["00a.txt", "01b.txt", "00c.txt"]);
}

#[test]
fn extension_commands_reproduce_dotfile_directory_and_dot_normalization_rules() {
    let paths = [
        (r"C:\root\archive.tar.gz", false),
        (r"C:\root\.env", false),
        (r"C:\root\README", false),
        (r"C:\root\folder.name", true),
    ];

    let mut deleted = list(&paths);
    deleted.delete_extension();
    assert_eq!(
        proposed(&deleted),
        ["archive.tar", "", "README", "folder.name"]
    );

    let mut added = list(&paths);
    assert!(added.add_extension(&LegacyText::from("bak")).is_ok());
    assert_eq!(
        proposed(&added),
        [
            "archive.tar.gz.bak",
            ".env.bak",
            "README.bak",
            "folder.name.bak"
        ]
    );

    let mut replaced = list(&paths);
    assert!(
        replaced
            .replace_extension(&LegacyText::from(".new"))
            .is_ok()
    );
    assert_eq!(
        proposed(&replaced),
        ["archive.tar.new", ".new", "README.new", "folder.name.new"]
    );
}

#[test]
fn parent_folder_commands_and_root_unification_match_root_column_behavior() {
    let mut prefixed = list(&[
        (r"C:\parent\file.ext", false),
        (r"C:\drive-root.txt", false),
        (r"C:\parent\folder.name", true),
    ]);
    assert!(prefixed.prefix_parent_folder().is_ok());
    assert_eq!(
        proposed(&prefixed),
        ["parent_file.ext", "drive-root.txt", "parent_folder.name"]
    );

    assert_eq!(prefixed.reset_proposals(), Ok(()));
    assert!(prefixed.suffix_parent_folder().is_ok());
    assert_eq!(
        proposed(&prefixed),
        ["file_parent.ext", "drive-root.txt", "folder.name_parent"]
    );

    assert_eq!(
        prefixed.unify_destination_parent_changed(&LegacyText::from(r"D:\target\")),
        Ok(Box::from([0, 1, 2]))
    );
    assert!(
        prefixed
            .items()
            .iter()
            .all(|item| item.root_path() == &LegacyText::from(r"D:\target"))
    );
}

#[test]
fn destination_parent_proposals_are_all_row_changed_aware_and_reset_independently() {
    let mut list = list(&[
        (r"C:\one\a.txt", false),
        (r"C:\two\b.txt", false),
        (r"D:\target\c.txt", false),
    ]);
    assert_eq!(list.manual_change(1, "renamed.txt"), Ok(true));

    assert_eq!(
        list.unify_destination_parent_changed(&LegacyText::from(r"D:\target\")),
        Ok(Box::from([0, 1]))
    );
    assert_eq!(
        list.items()
            .iter()
            .map(LegacyListItem::planned_change_kind)
            .collect::<Vec<_>>(),
        [
            PlannedChangeKind::Move,
            PlannedChangeKind::MoveAndRename,
            PlannedChangeKind::None,
        ]
    );

    assert_eq!(list.reset_destination_parents(), Ok(Box::from([0, 1])));
    assert_eq!(
        list.items()
            .iter()
            .map(LegacyListItem::planned_change_kind)
            .collect::<Vec<_>>(),
        [
            PlannedChangeKind::None,
            PlannedChangeKind::Rename,
            PlannedChangeKind::None,
        ]
    );
    assert_eq!(
        list.items()[1].proposed_name(),
        &LegacyText::from("renamed.txt")
    );
}

#[test]
fn destination_parent_budget_error_leaves_every_row_unchanged() {
    let mut list = list(&[(r"C:\one\a.txt", false), (r"C:\two\b.txt", false)]);
    let before = list.clone();
    let oversized =
        LegacyText::from_units(vec![b'x' as u16; MAX_DESTINATION_PARENT_UTF16_UNITS + 1]);

    assert_eq!(
        list.unify_destination_parent_changed(&oversized),
        Err(DestinationParentMutationError::ParentBudgetExceeded {
            requested_units: MAX_DESTINATION_PARENT_UTF16_UNITS + 1,
            maximum_units: MAX_DESTINATION_PARENT_UTF16_UNITS,
        })
    );
    assert_eq!(list, before);
}

#[test]
fn destination_parent_separator_variants_reconcile_exactly_after_success() {
    for (destination_parent, expected_parent, expected_path) in [
        (r"D:\target\", r"D:\target", r"D:\target\file.txt"),
        (r"D:\target/", r"D:\target", r"D:\target\file.txt"),
        (r"D:\target\\", r"D:\target", r"D:\target\file.txt"),
        (r"C:\", r"C:\", r"C:\file.txt"),
        (r"C:/", r"C:\", r"C:\file.txt"),
        (
            r"\\server\share\\",
            r"\\server\share",
            r"\\server\share\file.txt",
        ),
    ] {
        let mut list = list(&[(r"E:\source\file.txt", false)]);
        assert!(
            list.unify_destination_parent_changed(&LegacyText::from(destination_parent))
                .is_ok()
        );
        assert_eq!(
            list.items()[0].destination_parent(),
            &LegacyText::from(expected_parent),
            "normalized parent for {destination_parent}"
        );
        assert_eq!(
            list.items()[0].planned_path(),
            LegacyText::from(expected_path),
            "planned path for {destination_parent}"
        );

        assert!(list.record_move_success(0));
        assert_eq!(
            list.items()[0].source_path(),
            &LegacyText::from(expected_path),
            "recorded source for {destination_parent}"
        );
        assert_eq!(
            list.items()[0].destination_parent(),
            &LegacyText::from(expected_parent),
            "recorded parent for {destination_parent}"
        );
        assert_eq!(
            list.items()[0].planned_change_kind(),
            PlannedChangeKind::None,
            "reconciled change for {destination_parent}"
        );
    }
}

#[test]
fn selected_row_movement_remove_manual_change_and_ctrl_z_are_list_state_only() {
    let mut list = list(&[
        (r"C:\root\a.txt", false),
        (r"C:\root\b.txt", false),
        (r"C:\root\c.txt", false),
        (r"C:\root\d.txt", false),
    ]);

    assert_eq!(&*list.move_rows_earlier(&[1, 2]), [0, 1]);
    assert_eq!(current(&list), ["b.txt", "c.txt", "a.txt", "d.txt"]);
    assert_eq!(&*list.move_rows_later(&[0, 1]), [1, 2]);
    assert_eq!(current(&list), ["a.txt", "b.txt", "c.txt", "d.txt"]);

    let before = current(&list);
    assert_eq!(&*list.move_rows_earlier(&[0, 2]), [0, 2]);
    assert_eq!(current(&list), before);
    assert_eq!(&*list.move_rows_later(&[1, 3]), [1, 3]);
    assert_eq!(current(&list), before);

    assert_eq!(list.manual_change(1, "manual.name"), Ok(true));
    assert_eq!(list.manual_change(99, "ignored"), Ok(false));
    assert!(list.prefix_complete(&LegacyText::from("x-")).is_ok());
    assert_eq!(list.reset_proposals(), Ok(()));
    assert_eq!(proposed(&list), current(&list));

    assert_eq!(list.remove_rows(&[1, 3, 3, 99]), 2);
    assert_eq!(current(&list), ["a.txt", "c.txt"]);
}

#[test]
fn remove_rows_preserves_retained_rows_and_exact_utf16_totals() {
    const ROWS: usize = 128;
    let cases = [
        (
            (0..ROWS / 2).collect::<Vec<_>>(),
            (ROWS / 2..ROWS).collect::<Vec<_>>(),
        ),
        (
            (0..ROWS).step_by(2).collect(),
            (1..ROWS).step_by(2).collect(),
        ),
        ((0..ROWS).collect(), Vec::new()),
        (Vec::new(), (0..ROWS).collect()),
        (
            vec![usize::MAX, 127, 64, 1, 64, ROWS, 0, 127],
            (2..ROWS).filter(|row| ![64, 127].contains(row)).collect(),
        ),
    ];
    for (selected, retained) in cases {
        let mut list = LegacyList::new();
        assert_eq!(
            list.append_batch((0..ROWS).map(|row| {
                let path = if row % 7 == 0 {
                    format!(r"C:\{row:04}.txt")
                } else {
                    format!(r"C:\{}\{row:04}.txt", "p".repeat(row % 7))
                };
                LegacyListItem::new(path, false, row as u32, row as u64, row as u64 + 1)
            })),
            Ok(ROWS)
        );
        for row in 0..ROWS {
            assert_eq!(
                list.manual_change(row, format!("{}🙂.txt", "n".repeat(row % 11))),
                Ok(true)
            );
        }
        let before = list.items().to_vec();
        let expected = retained
            .iter()
            .map(|row| before[*row].clone())
            .collect::<Vec<_>>();

        assert_eq!(
            list.remove_rows(&selected),
            ROWS - retained.len(),
            "{selected:?}"
        );

        assert_eq!(list.items(), expected, "{selected:?}");
        assert_eq!(
            list.proposed_name_utf16_units(),
            expected
                .iter()
                .map(|row| row.proposed_name().len())
                .sum::<usize>(),
            "{selected:?}"
        );
        assert_eq!(
            list.planned_path_utf16_units(),
            expected
                .iter()
                .map(|row| row.planned_path().len())
                .sum::<usize>(),
            "{selected:?}"
        );
    }

    let mut empty = LegacyList::new();
    assert_eq!(empty.remove_rows(&[0, 0, usize::MAX]), 0);
    assert!(empty.is_empty());
    assert_eq!(empty.proposed_name_utf16_units(), 0);
    assert_eq!(empty.planned_path_utf16_units(), 0);
}

#[test]
fn successful_move_record_updates_only_that_row_for_partial_success() {
    let mut list = list(&[(r"C:\one\a.txt", false), (r"C:\two\b.txt", false)]);
    assert!(list.prefix_complete(&LegacyText::from("new-")).is_ok());
    assert!(list.record_move_success(0));

    assert_eq!(
        list.items()[0].source_path(),
        &LegacyText::from(r"C:\one\new-a.txt")
    );
    assert_eq!(
        list.items()[0].current_name(),
        &LegacyText::from("new-a.txt")
    );
    assert_eq!(
        list.items()[0].proposed_name(),
        &LegacyText::from("new-a.txt")
    );
    assert_eq!(list.items()[0].root_path(), &LegacyText::from(r"C:\one"));
    assert_eq!(list.items()[1].current_name(), &LegacyText::from("b.txt"));
    assert_eq!(
        list.items()[1].proposed_name(),
        &LegacyText::from("new-b.txt")
    );
    assert_eq!(
        list.items()[1].planned_path(),
        LegacyText::from(r"C:\two\new-b.txt")
    );
    assert!(!list.record_move_success(99));
}

#[test]
fn all_ten_sort_modes_use_original_metadata_not_proposals() {
    let make_list = || {
        let mut list = LegacyList::new();
        assert_eq!(
            list.append(item_with_metadata(r"C:\root\b.txt", 20, 3, 2)),
            Ok(true)
        );
        assert_eq!(
            list.append(item_with_metadata(r"C:\root\a.txt", 30, 1, 3)),
            Ok(true)
        );
        assert_eq!(
            list.append(item_with_metadata(r"C:\root\c.txt", 10, 2, 1)),
            Ok(true)
        );
        list
    };
    let cases = [
        (LegacySortMode::NameAscending, ["a.txt", "b.txt", "c.txt"]),
        (LegacySortMode::NameDescending, ["c.txt", "b.txt", "a.txt"]),
        (
            LegacySortMode::FullPathAscending,
            ["a.txt", "b.txt", "c.txt"],
        ),
        (
            LegacySortMode::FullPathDescending,
            ["c.txt", "b.txt", "a.txt"],
        ),
        (LegacySortMode::SizeAscending, ["c.txt", "b.txt", "a.txt"]),
        (LegacySortMode::SizeDescending, ["a.txt", "b.txt", "c.txt"]),
        (
            LegacySortMode::ModifiedAscending,
            ["c.txt", "b.txt", "a.txt"],
        ),
        (
            LegacySortMode::ModifiedDescending,
            ["a.txt", "b.txt", "c.txt"],
        ),
        (
            LegacySortMode::CreatedAscending,
            ["a.txt", "c.txt", "b.txt"],
        ),
        (
            LegacySortMode::CreatedDescending,
            ["b.txt", "c.txt", "a.txt"],
        ),
    ];

    for (mode, expected) in cases {
        let mut list = make_list();
        assert_eq!(list.manual_change(0, "000.txt"), Ok(true));
        list.sort(mode);
        assert_eq!(current(&list), expected, "mode: {mode:?}");
    }
}

#[test]
fn export_and_blank_line_import_preserve_order_crlf_and_utf16_text() {
    let mut list = list(&[
        (r"C:\root\one.txt", false),
        (r"C:\root\two.txt", false),
        (r"C:\root\three.txt", false),
    ]);
    assert_eq!(list.manual_change(0, "first"), Ok(true));
    assert_eq!(list.manual_change(1, "second"), Ok(true));
    assert_eq!(
        list.export_names(),
        LegacyText::from("first\r\nsecond\r\nthree.txt\r\n")
    );
    assert_eq!(
        list.export_paths(),
        LegacyText::from("C:\\root\\one.txt\r\nC:\\root\\two.txt\r\nC:\\root\\three.txt\r\n")
    );

    let imported = LegacyText::from("  alpha  \r\n\r\n beta\n \t\r\n😀gamma \r\nignored\n");
    assert_eq!(list.import_names(&imported), Ok(3));
    assert_eq!(proposed(&list), ["alpha", "beta", "😀gamma"]);
    assert_eq!(
        parse_import_lines(&LegacyText::from(" C:\\a \r\n\n C:\\b\r\n")),
        [LegacyText::from(r"C:\a"), LegacyText::from(r"C:\b")]
    );
}

#[test]
fn changed_aware_mutations_report_exact_no_ops_without_changing_legacy_results() {
    let mut list = list(&[
        (r"C:\root\a.txt", false),
        (r"C:\root\b.txt", false),
        (r"C:\root\c.txt", false),
    ]);

    assert_eq!(list.manual_change_changed(0, "a.txt"), Ok(false));
    assert_eq!(list.manual_change_changed(1, "renamed.txt"), Ok(true));
    assert_eq!(list.reset_proposals_changed().as_deref(), Ok(&[1][..]));
    assert!(
        list.reset_proposals_changed()
            .is_ok_and(|changed| changed.is_empty())
    );

    let blocked = list.move_rows_earlier_changed(&[0, 2]);
    assert!(!blocked.changed());
    assert_eq!(blocked.rows(), &[0, 2]);
    let moved = list.move_rows_later_changed(&[0]);
    assert!(moved.changed());
    assert_eq!(moved.rows(), &[1]);

    assert!(
        list.sort_by_changed(LegacySortMode::NameAscending, |left, right| {
            left.units().cmp(right.units())
        })
    );
    assert!(
        !list.sort_by_changed(LegacySortMode::NameAscending, |left, right| {
            left.units().cmp(right.units())
        })
    );

    assert!(
        list.import_names_changed(&LegacyText::from("a.txt\r\nb.txt\r\nc.txt\r\n"))
            .is_ok_and(|changed| changed.is_empty())
    );
    assert_eq!(
        list.import_names_changed(&LegacyText::from("a.txt\r\nchanged.txt\r\nc.txt\r\n"))
            .as_deref(),
        Ok(&[1][..])
    );
    assert!(list.clear());
    assert!(!list.clear());
}

#[test]
fn ten_thousand_row_proposal_transforms_return_pure_exact_change_sets() {
    let mut list = LegacyList::new();
    let rows = (0..10_000)
        .map(|index| item(&format!(r"C:\root\{index:05}.txt"), false))
        .collect::<Vec<_>>();
    assert_eq!(list.append_batch(rows), Ok(10_000));

    assert!(
        list.prefix_complete_changed(&LegacyText::default())
            .is_ok_and(|changed| changed.is_empty())
    );
    let changed_result = list.prefix_complete_changed(&LegacyText::from("x-"));
    assert!(changed_result.is_ok());
    let changed = changed_result.unwrap_or_default();
    assert_eq!(changed.len(), 10_000);
    assert_eq!(changed.first(), Some(&0));
    assert_eq!(changed.last(), Some(&9_999));
    assert!(
        changed
            .iter()
            .enumerate()
            .all(|(expected, actual)| expected == *actual)
    );

    let reset = list.reset_proposals_changed();
    assert_eq!(reset.as_deref(), Ok(changed.as_ref()));
    assert!(
        list.reset_proposals_changed()
            .is_ok_and(|changed| changed.is_empty())
    );
}

#[test]
fn appending_five_thousand_rows_uses_a_subquadratic_number_of_comparisons() {
    let mut list = LegacyList::new();
    let existing = (0..5_000)
        .map(|index| item(&format!(r"C:\existing\{index:05}.txt"), false))
        .collect::<Vec<_>>();
    assert_eq!(list.append_batch(existing), Ok(5_000));

    let comparisons = Cell::new(0_usize);
    let incoming = (0..5_000)
        .rev()
        .map(|index| item(&format!(r"C:\incoming\{index:05}.txt"), false))
        .collect::<Vec<_>>();
    let result = list.append_batch_by(incoming, |left, right| {
        comparisons.set(comparisons.get() + 1);
        left.units().cmp(right.units())
    });

    assert_eq!(result, Ok(5_000));
    assert!(
        comparisons.get() < 1_000_000,
        "5k+5k append used {} comparator calls",
        comparisons.get()
    );
}

#[test]
fn transformed_names_reject_an_over_budget_append_atomically() {
    let mut list = LegacyList::new();
    let existing = (0..8_000)
        .map(|index| item(&format!(r"C:\existing\{index:05}\a"), false))
        .collect::<Vec<_>>();
    assert_eq!(list.append_batch(existing), Ok(8_000));
    assert_eq!(
        list.prefix_complete(&LegacyText::from("x".repeat(220))),
        Ok(())
    );
    assert!(
        list.items()
            .iter()
            .all(|row| row.proposed_name().len() == 221)
    );
    let before = list.clone();

    let appended_leaf = "b".repeat(100);
    let incoming = (0..2_000)
        .map(|index| item(&format!(r"C:\incoming\{index:05}\{appended_leaf}"), false))
        .collect::<Vec<_>>();
    assert!(matches!(
        list.append_batch(incoming),
        Err(ProposalMutationError::PlannedPathAggregateBudgetExceeded { .. })
    ));
    assert_eq!(list, before);
}

#[test]
fn duplicate_only_batch_succeeds_at_the_exact_planned_path_budget() {
    let mut list = LegacyList::new();
    let mut source = vec![b'x' as u16; 32_766];
    source.extend([b'\\' as u16, b'a' as u16]);
    let rows = (0..64)
        .map(|_| LegacyListItem::new(LegacyText::from_units(source.clone()), false, 0, 0, 0))
        .collect::<Vec<_>>();
    assert_eq!(list.append_batch(rows), Ok(64));
    assert_eq!(
        list.planned_path_utf16_units(),
        MAX_TOTAL_PLANNED_PATH_UTF16_UNITS
    );
    let duplicates = list.items().to_vec();
    let before = list.clone();

    assert_eq!(list.append_batch(duplicates), Ok(0));
    assert_eq!(list, before);
}

#[test]
fn append_enforces_the_destination_parent_limit_before_committing_the_batch() {
    let parent = "z".repeat(MAX_DESTINATION_PARENT_UTF16_UNITS);
    let mut list = LegacyList::new();
    let mut index = LegacyAppendIndex::new(LegacyText::case_insensitive_cmp);
    assert_eq!(
        list.append_indexed(&mut index, item(&format!(r"{parent}\a"), false)),
        Ok(true)
    );
    assert!(
        list.reset_destination_parents()
            .is_ok_and(|rows| rows.is_empty())
    );

    let before = list.clone();
    let valid = item(r"C:\incoming\b", false);
    let oversized = item(&format!(r"{parent}z\c"), false);
    let result = list.append_batch_indexed(&mut index, [oversized, valid.clone()]);
    assert_eq!(
        result,
        Err(ProposalMutationError::ParentBudgetExceeded {
            row: 2,
            requested_units: MAX_DESTINATION_PARENT_UTF16_UNITS + 1,
            maximum_units: MAX_DESTINATION_PARENT_UTF16_UNITS,
        })
    );
    assert_eq!(list, before);
    assert_eq!(
        list.proposed_name_utf16_units(),
        before.proposed_name_utf16_units()
    );
    assert_eq!(
        list.planned_path_utf16_units(),
        before.planned_path_utf16_units()
    );
    assert_eq!(list.append_indexed(&mut index, valid), Ok(true));
}

#[test]
fn append_skips_existing_duplicates_before_validating_the_parent() {
    let mut list = list(&[(r"C:\existing\a", false)]);
    let parent = "x".repeat(MAX_DESTINATION_PARENT_UTF16_UNITS + 1);
    let duplicate = item(&format!(r"{parent}\a"), false);
    assert_eq!(
        list.append_batch_by([duplicate], |left, right| {
            left.units().last().cmp(&right.units().last())
        }),
        Ok(0)
    );
    assert_eq!(list.items().len(), 1);
}

#[test]
fn oversized_appended_name_is_rejected_atomically() {
    let mut list = list(&[(r"C:\existing\ok.txt", false)]);
    let before = list.clone();
    let oversized = "x".repeat(MAX_PROPOSED_NAME_UTF16_UNITS + 1);

    assert_eq!(
        list.append(item(&format!(r"C:\incoming\{oversized}"), false)),
        Err(ProposalMutationError::NameBudgetExceeded {
            row: 1,
            requested_units: MAX_PROPOSED_NAME_UTF16_UNITS + 1,
            maximum_units: MAX_PROPOSED_NAME_UTF16_UNITS,
        })
    );
    assert_eq!(list, before);
}

#[test]
fn indexed_single_row_appends_reuse_the_source_index() {
    let comparisons = Cell::new(0_usize);
    let compare = |left: &LegacyText, right: &LegacyText| {
        comparisons.set(comparisons.get() + 1);
        left.units().cmp(right.units())
    };
    let mut index = LegacyAppendIndex::new(compare);
    let mut list = LegacyList::new();

    for value in 0..5_000 {
        assert_eq!(
            list.append_indexed(
                &mut index,
                item(&format!(r"C:\single\{value:05}.txt"), false),
            ),
            Ok(true)
        );
    }

    eprintln!(
        "5k indexed single-row appends: {} comparator calls",
        comparisons.get()
    );
    assert!(
        comparisons.get() < 150_000,
        "5k indexed single-row appends used {} comparator calls",
        comparisons.get()
    );
}

#[test]
fn indexed_five_thousand_plus_five_thousand_is_subquadratic() {
    let comparisons = Cell::new(0_usize);
    let compare = |left: &LegacyText, right: &LegacyText| {
        comparisons.set(comparisons.get() + 1);
        left.units().cmp(right.units())
    };
    let mut index = LegacyAppendIndex::new(compare);
    let mut list = LegacyList::new();
    let existing = (0..5_000).map(|value| item(&format!(r"C:\existing\{value:05}.txt"), false));
    assert_eq!(list.append_batch_indexed(&mut index, existing), Ok(5_000));
    comparisons.set(0);

    let incoming = (0..5_000)
        .rev()
        .map(|value| item(&format!(r"C:\incoming\{value:05}.txt"), false));
    assert_eq!(list.append_batch_indexed(&mut index, incoming), Ok(5_000));

    eprintln!(
        "indexed 5k+5k second append: {} comparator calls",
        comparisons.get()
    );
    assert!(
        comparisons.get() < 300_000,
        "indexed 5k+5k append used {} comparator calls",
        comparisons.get()
    );
}

#[test]
fn indexed_append_preserves_custom_order_and_batch_internal_duplicates() {
    let mut index = LegacyAppendIndex::new(|left: &LegacyText, right: &LegacyText| {
        left.units().cmp(right.units()).reverse()
    });
    let mut list = LegacyList::new();
    assert_eq!(
        list.append_batch_indexed(
            &mut index,
            [
                LegacyListItem::new(r"C:\same.txt", false, 1, 0, 0),
                LegacyListItem::new(r"C:\z.txt", false, 2, 0, 0),
                LegacyListItem::new(r"C:\same.txt", false, 3, 0, 0),
                LegacyListItem::new(r"C:\a.txt", false, 4, 0, 0),
            ],
        ),
        Ok(4)
    );

    assert_eq!(
        list.items()
            .iter()
            .map(LegacyListItem::size)
            .collect::<Vec<_>>(),
        [2, 3, 1, 4]
    );
    assert_eq!(
        list.append_indexed(
            &mut index,
            LegacyListItem::new(r"C:\same.txt", false, 5, 0, 0),
        ),
        Ok(false)
    );
}

#[test]
fn indexed_append_rebuilds_only_after_source_set_changes() {
    let comparisons = Cell::new(0_usize);
    let compare = |left: &LegacyText, right: &LegacyText| {
        comparisons.set(comparisons.get() + 1);
        left.units().cmp(right.units())
    };
    let mut index = LegacyAppendIndex::new(compare);
    let mut list = LegacyList::new();
    let rows = (0..1_024).map(|value| item(&format!(r"C:\root\{value:04}.txt"), false));
    assert_eq!(list.append_batch_indexed(&mut index, rows), Ok(1_024));

    assert_eq!(list.remove_rows(&[]), 0);
    assert_eq!(list.remove_rows(&[1_024, usize::MAX, 1_024]), 0);
    comparisons.set(0);
    assert_eq!(
        list.append_indexed(&mut index, item(r"C:\root\0512.txt", false)),
        Ok(false)
    );
    assert!(
        comparisons.get() < 64,
        "ineffective remove rebuilt the source index"
    );

    assert_eq!(list.manual_change_changed(0, "renamed.txt"), Ok(true));
    assert!(list.move_rows_later_changed(&[0]).changed());
    comparisons.set(0);
    assert_eq!(
        list.append_indexed(&mut index, item(r"C:\root\new.txt", false)),
        Ok(true)
    );
    assert!(
        comparisons.get() < 64,
        "proposal edit or row reorder rebuilt the source index"
    );

    assert_eq!(list.remove_rows(&[10]), 1);
    comparisons.set(0);
    assert_eq!(
        list.append_indexed(&mut index, item(r"C:\root\0010.txt", false)),
        Ok(true)
    );
    assert!(
        comparisons.get() > 1_000,
        "remove did not rebuild the index"
    );
    comparisons.set(0);
    assert_eq!(
        list.append_indexed(&mut index, item(r"C:\root\0010.txt", false)),
        Ok(false)
    );
    assert_eq!(
        list.append_indexed(&mut index, item(r"C:\root\0011.txt", false)),
        Ok(false)
    );
    assert!(
        comparisons.get() < 128,
        "append did not reuse the rebuilt index"
    );

    assert_eq!(list.manual_change_changed(0, "moved.txt"), Ok(true));
    let old_source = list.items()[0].source_path().clone();
    assert!(list.record_move_success(0));
    comparisons.set(0);
    assert_eq!(
        list.append_indexed(&mut index, LegacyListItem::new(old_source, false, 0, 0, 0),),
        Ok(true)
    );
    assert!(
        comparisons.get() > 1_000,
        "successful source move did not rebuild the index"
    );

    let row_count = list.len();
    assert_eq!(
        list.remove_rows(&(0..row_count).collect::<Vec<_>>()),
        row_count
    );
    comparisons.set(0);
    assert_eq!(
        list.append_indexed(&mut index, item(r"C:\root\0000.txt", false)),
        Ok(true)
    );
    assert_eq!(comparisons.get(), 0);
    assert_eq!(
        list.append_indexed(&mut index, item(r"C:\root\0000.txt", false)),
        Ok(false)
    );

    assert!(list.clear());
    comparisons.set(0);
    assert_eq!(
        list.append_indexed(&mut index, item(r"C:\root\0000.txt", false)),
        Ok(true)
    );
    assert_eq!(comparisons.get(), 0);
}

#[test]
fn clone_is_semantically_equal_but_does_not_share_an_index_binding() {
    let comparisons = Cell::new(0_usize);
    let compare = |left: &LegacyText, right: &LegacyText| {
        comparisons.set(comparisons.get() + 1);
        left.units().cmp(right.units())
    };
    let mut index = LegacyAppendIndex::new(compare);
    let mut original = LegacyList::new();
    let rows = (0..512).map(|value| item(&format!(r"C:\root\{value:04}.txt"), false));
    assert_eq!(original.append_batch_indexed(&mut index, rows), Ok(512));
    let mut cloned = original.clone();
    assert_eq!(cloned, original);

    comparisons.set(0);
    assert_eq!(
        cloned.append_indexed(&mut index, item(r"C:\root\0511.txt", false)),
        Ok(false)
    );
    assert!(
        comparisons.get() > 500,
        "the clone incorrectly reused the original model binding"
    );
}

#[test]
fn cached_proposal_units_stay_exact_across_composed_mutations() {
    let mut index = LegacyAppendIndex::new(LegacyText::case_insensitive_cmp);
    let mut list = LegacyList::new();
    assert_eq!(
        list.append_batch_indexed(
            &mut index,
            [
                item(r"C:\root\a.txt", false),
                item(r"C:\root\bb.txt", false)
            ],
        ),
        Ok(2)
    );
    assert_eq!(list.proposed_name_utf16_units(), 11);

    assert!(list.prefix_complete(&LegacyText::from("xy")).is_ok());
    assert_eq!(list.proposed_name_utf16_units(), 15);
    assert_eq!(
        list.append_indexed(&mut index, item(r"C:\root\ccc.txt", false)),
        Ok(true)
    );
    assert_eq!(list.proposed_name_utf16_units(), 22);

    assert_eq!(list.manual_change_changed(1, "z"), Ok(true));
    assert_eq!(list.proposed_name_utf16_units(), 15);
    assert!(list.suffix_before_extension(&LegacyText::from("q")).is_ok());
    assert_eq!(
        list.proposed_name_utf16_units(),
        list.items()
            .iter()
            .map(|row| row.proposed_name().len())
            .sum::<usize>()
    );
    assert!(
        list.import_names_changed(&LegacyText::from("u\r\nvv\r\nwww\r\n"))
            .is_ok()
    );
    assert_eq!(list.proposed_name_utf16_units(), 6);
    assert_eq!(list.reset_proposals(), Ok(()));
    assert_eq!(list.proposed_name_utf16_units(), 18);
    assert_eq!(list.remove_rows(&[1]), 1);
    assert_eq!(list.proposed_name_utf16_units(), 12);
}

#[test]
fn rejected_indexed_append_does_not_poison_the_index_and_retry_succeeds() {
    let mut index = LegacyAppendIndex::new(LegacyText::case_insensitive_cmp);
    let mut list = LegacyList::new();
    let oversized = "x".repeat(MAX_PROPOSED_NAME_UTF16_UNITS + 1);
    assert!(matches!(
        list.append_indexed(
            &mut index,
            item(&format!(r"C:\incoming\{oversized}"), false),
        ),
        Err(ProposalMutationError::NameBudgetExceeded { .. })
    ));
    assert_eq!(
        list.append_indexed(&mut index, item(r"C:\incoming\x", false)),
        Ok(true)
    );

    let existing = (0..8_000).map(|value| item(&format!(r"C:\full\{value:04}\a"), false));
    assert_eq!(list.append_batch_indexed(&mut index, existing), Ok(8_000));
    assert!(
        list.prefix_complete(&LegacyText::from("y".repeat(220)))
            .is_ok()
    );
    let incoming_leaf = "b".repeat(100);
    let incoming = (0..2_000)
        .map(|value| item(&format!(r"C:\retry\{value:04}\{incoming_leaf}"), false))
        .collect::<Vec<_>>();
    let before = list.clone();
    assert!(matches!(
        list.append_batch_indexed(&mut index, incoming.clone()),
        Err(ProposalMutationError::PlannedPathAggregateBudgetExceeded { .. })
    ));
    assert_eq!(list, before);

    assert_eq!(list.reset_proposals(), Ok(()));
    assert_eq!(list.append_batch_indexed(&mut index, incoming), Ok(2_000));
}
