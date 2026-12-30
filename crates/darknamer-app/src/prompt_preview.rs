#![forbid(unsafe_code)]

//! Pure O(1) single-item sample preview evaluator for transform input prompts.

#[cfg(any(windows, test))]
use crate::confirmation_display;
#[cfg(any(windows, test))]
use crate::i18n::common::Text as CommonText;
#[cfg(any(windows, test))]
use crate::i18n::native_ui::{self, Text as NativeText};
#[cfg(any(windows, test))]
use darknamer_core::{
    LegacyInputError, LegacyList, LegacyListItem, LegacySequenceMode, LegacySequencePosition,
    LegacyText, ProposalMutationError,
};

#[cfg(any(windows, test))]
const MIN_PREVIEW_NAME_BUDGET_UNITS: usize = 8;
#[cfg(any(windows, test))]
const MAX_PREVIEW_NAME_BUDGET_UNITS: usize = 48;

/// Transform kind evaluated synchronously on a single snapshot item inside a modal prompt.
#[cfg(any(windows, test))]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum PromptPreviewKind {
    ManualChange,
    Replace,
    Prefix,
    Suffix,
    ExtensionAdd,
    ExtensionReplace,
    PadDigits,
    Sequence(LegacySequencePosition),
    DeletePosition,
    DeleteDelimited,
}

/// Snapshot configuration attached to a transform prompt before the modal loop opens.
#[cfg(any(windows, test))]
#[derive(Clone, Debug)]
pub(crate) struct PromptPreviewConfig {
    pub(crate) kind: PromptPreviewKind,
    pub(crate) sample: LegacyListItem,
}

/// Visual tone for the live preview label inside an input prompt.
#[cfg(any(windows, test))]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum PromptPreviewTone {
    #[default]
    Unchanged,
    Changed,
    Invalid,
}

/// Evaluated live preview text and visual tone for the current prompt inputs.
#[cfg(any(windows, test))]
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct PromptPreviewOutput {
    pub(crate) text: String,
    pub(crate) tone: PromptPreviewTone,
}

/// Parses a legacy C `atoi`-style decimal integer from UTF-16 input.
#[cfg(any(windows, test))]
#[must_use]
pub(crate) fn parse_legacy_atoi(text: &LegacyText) -> i32 {
    let value = text.to_string_lossy();
    let mut characters = value.trim_start().chars().peekable();
    let sign = match characters.peek().copied() {
        Some('-') => {
            characters.next();
            -1_i64
        }
        Some('+') => {
            characters.next();
            1_i64
        }
        _ => 1_i64,
    };
    let mut found = false;
    let mut number = 0_i64;
    while let Some(character) = characters.peek().copied() {
        if !character.is_ascii_digit() {
            break;
        }
        let digit = u32::from(character as u8 - b'0');
        found = true;
        characters.next();
        number = number.saturating_mul(10).saturating_add(i64::from(digit));
    }
    if !found {
        0
    } else {
        i32::try_from(number.saturating_mul(sign)).unwrap_or(if sign < 0 {
            i32::MIN
        } else {
            i32::MAX
        })
    }
}

#[cfg(any(windows, test))]
pub(crate) const fn sequence_mode(choice: usize) -> LegacySequenceMode {
    match choice {
        0 => LegacySequenceMode::Append,
        1 => LegacySequenceMode::Prepend,
        2 => LegacySequenceMode::AppendRestartPerFolder,
        _ => LegacySequenceMode::PrependRestartPerFolder,
    }
}

#[cfg(any(windows, test))]
fn proposal_error_hint(error: ProposalMutationError) -> &'static str {
    match error {
        ProposalMutationError::InvalidInput(LegacyInputError::NonPositiveWidth) => {
            CommonText::InvalidWidth.get()
        }
        ProposalMutationError::InvalidInput(_) => CommonText::InvalidInput.get(),
        ProposalMutationError::ParentBudgetExceeded { .. } => CommonText::FolderLimit.get(),
        ProposalMutationError::NameBudgetExceeded { .. }
        | ProposalMutationError::AggregateBudgetExceeded { .. }
        | ProposalMutationError::PlannedPathAggregateBudgetExceeded { .. }
        | ProposalMutationError::ArithmeticOverflow => CommonText::ProposalLimit.get(),
        ProposalMutationError::AllocationFailed => CommonText::ProposalMemory.get(),
    }
}

#[cfg(any(windows, test))]
fn format_preview_lines(
    before: &LegacyText,
    after: &LegacyText,
    changed: bool,
    budget_units: usize,
) -> (String, String) {
    let rendered = confirmation_display::pair(before.units(), after.units(), budget_units);
    if changed {
        (
            native_ui::prompt_preview_before_line(&rendered.before),
            native_ui::prompt_preview_after_line(&rendered.after),
        )
    } else {
        (
            NativeText::PromptPreviewUnchangedHeader.get().to_owned(),
            rendered.before,
        )
    }
}

/// Evaluates one transform prompt on its single cloned sample item in O(1) time
/// and binary-searches the filename elision budget so both display lines fit
/// the available control width at enlarged text scales (such as Text 150%).
#[cfg(any(windows, test))]
#[must_use]
pub(crate) fn evaluate_prompt_preview_fitting(
    config: &PromptPreviewConfig,
    value_one: &LegacyText,
    value_two: &LegacyText,
    choice: usize,
    mut line_fits: impl FnMut(&str) -> bool,
) -> PromptPreviewOutput {
    let before = config.sample.proposed_name().clone();
    let mut list = LegacyList::new();
    if let Err(error) = list.append(config.sample.clone()) {
        return PromptPreviewOutput {
            text: native_ui::prompt_preview_invalid(&proposal_error_hint(error)),
            tone: PromptPreviewTone::Invalid,
        };
    }

    let invalid_reason: Option<&'static str> = match config.kind {
        PromptPreviewKind::ManualChange => list
            .manual_change_changed(0, value_one.clone())
            .err()
            .map(proposal_error_hint),
        PromptPreviewKind::Replace => list
            .replace_complete_changed(value_one, value_two)
            .err()
            .map(proposal_error_hint),
        PromptPreviewKind::Prefix => list
            .prefix_complete_changed(value_one)
            .err()
            .map(proposal_error_hint),
        PromptPreviewKind::Suffix => list
            .suffix_before_extension_changed(value_one)
            .err()
            .map(proposal_error_hint),
        PromptPreviewKind::ExtensionAdd => list
            .add_extension_changed(value_one)
            .err()
            .map(proposal_error_hint),
        PromptPreviewKind::ExtensionReplace => list
            .replace_extension_changed(value_one)
            .err()
            .map(proposal_error_hint),
        PromptPreviewKind::PadDigits => {
            let width = parse_legacy_atoi(value_one);
            if value_one.is_empty() {
                None
            } else if width <= 0 {
                Some(NativeText::DispatchInvalidDigits.get())
            } else {
                let result = if choice == 0 {
                    list.pad_last_digit_run_changed(width as usize)
                } else {
                    list.pad_first_digit_run_changed(width as usize)
                };
                result.err().map(proposal_error_hint)
            }
        }
        PromptPreviewKind::Sequence(position) => {
            let width = parse_legacy_atoi(value_one);
            if value_one.is_empty() {
                None
            } else if width <= 0 {
                Some(NativeText::DispatchInvalidDigits.get())
            } else {
                position
                    .proposed_name(
                        &config.sample,
                        width as usize,
                        parse_legacy_atoi(value_two),
                        sequence_mode(choice),
                    )
                    .and_then(|name| list.manual_change_changed(0, name))
                    .err()
                    .map(proposal_error_hint)
            }
        }
        PromptPreviewKind::DeletePosition => {
            if value_one.is_empty() && value_two.is_empty() {
                None
            } else {
                let start = parse_legacy_atoi(value_one);
                let end = parse_legacy_atoi(value_two);
                if start < 0 || end < 0 {
                    Some(NativeText::DispatchInvalidNumber.get())
                } else if choice == 0 && end > 0 && start > end {
                    Some(NativeText::DispatchInvalidRange.get())
                } else if choice == 1 && start != 0 {
                    Some(NativeText::DispatchDeleteFromEnd.get())
                } else if choice == 0 {
                    let _ = list.delete_front_range_changed(start as usize, end as usize);
                    None
                } else {
                    let _ = list.delete_last_changed(end as usize);
                    None
                }
            }
        }
        PromptPreviewKind::DeleteDelimited => {
            if value_one.is_empty() && value_two.is_empty() {
                None
            } else {
                match list.delete_first_delimited_changed(value_one, value_two) {
                    Ok(_) => None,
                    Err(LegacyInputError::EmptyDelimiter) => {
                        Some(NativeText::DispatchInvalidDelimiters.get())
                    }
                    Err(_) => Some(CommonText::InvalidInput.get()),
                }
            }
        }
    };

    if let Some(reason) = invalid_reason {
        return PromptPreviewOutput {
            text: native_ui::prompt_preview_invalid(&reason),
            tone: PromptPreviewTone::Invalid,
        };
    }

    let after = list
        .items()
        .first()
        .map_or_else(|| before.clone(), |item| item.proposed_name().clone());
    let changed = before != after;
    let tone = if changed {
        PromptPreviewTone::Changed
    } else {
        PromptPreviewTone::Unchanged
    };
    let fits_lines = |line_one: &str, line_two: &str, check: &mut dyn FnMut(&str) -> bool| {
        if changed {
            check(line_one) && check(line_two)
        } else {
            // Unchanged header is constant; avoid shrinking the filename if only
            // an unusually narrow host makes the header exceed the box width.
            check(line_two)
        }
    };

    let (max_line_one, max_line_two) =
        format_preview_lines(&before, &after, changed, MAX_PREVIEW_NAME_BUDGET_UNITS);
    let (line_one, line_two) = if fits_lines(&max_line_one, &max_line_two, &mut line_fits) {
        (max_line_one, max_line_two)
    } else {
        let mut low = MIN_PREVIEW_NAME_BUDGET_UNITS;
        let mut high = MAX_PREVIEW_NAME_BUDGET_UNITS.saturating_sub(1);
        let mut best: Option<(String, String)> = None;
        while low <= high {
            let mid = low + (high - low) / 2;
            let (cand_one, cand_two) = format_preview_lines(&before, &after, changed, mid);
            if fits_lines(&cand_one, &cand_two, &mut line_fits) {
                best = Some((cand_one, cand_two));
                low = mid.saturating_add(1);
            } else if mid == 0 {
                break;
            } else {
                high = mid - 1;
            }
        }
        best.unwrap_or_else(|| {
            format_preview_lines(&before, &after, changed, MIN_PREVIEW_NAME_BUDGET_UNITS)
        })
    };

    PromptPreviewOutput {
        text: format!("{line_one}\n{line_two}"),
        tone,
    }
}

/// Evaluates one transform prompt using the default maximum preview width budget.
#[cfg(any(windows, test))]
#[must_use]
pub(crate) fn evaluate_prompt_preview(
    config: &PromptPreviewConfig,
    value_one: &LegacyText,
    value_two: &LegacyText,
    choice: usize,
) -> PromptPreviewOutput {
    evaluate_prompt_preview_fitting(config, value_one, value_two, choice, |_| true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{Language, with_language};

    fn sample_item(path: &str) -> LegacyListItem {
        LegacyListItem::new(path, false, 1024, 0, 0)
    }

    #[test]
    fn parse_legacy_atoi_matches_c_prefix_semantics() {
        assert_eq!(parse_legacy_atoi(&LegacyText::from("")), 0);
        assert_eq!(parse_legacy_atoi(&LegacyText::from("  42abc")), 42);
        assert_eq!(parse_legacy_atoi(&LegacyText::from("-7")), -7);
        assert_eq!(parse_legacy_atoi(&LegacyText::from("+12")), 12);
        assert_eq!(parse_legacy_atoi(&LegacyText::from("abc")), 0);
    }

    #[test]
    fn prefix_and_replace_preview_distinguish_unchanged_and_changed() {
        with_language(Language::Korean, || {
            let prefix = PromptPreviewConfig {
                kind: PromptPreviewKind::Prefix,
                sample: sample_item(r"C:\photos\IMG_001.jpg"),
            };
            let unchanged =
                evaluate_prompt_preview(&prefix, &LegacyText::default(), &LegacyText::default(), 0);
            assert_eq!(unchanged.tone, PromptPreviewTone::Unchanged);
            let lines: Vec<&str> = unchanged.text.lines().collect();
            assert_eq!(lines.len(), 2);
            assert_eq!(lines[0], "미리보기 (변경 없음)");
            assert_eq!(lines[1], "IMG_001.jpg");

            let changed = evaluate_prompt_preview(
                &prefix,
                &LegacyText::from("2026_"),
                &LegacyText::default(),
                0,
            );
            assert_eq!(changed.tone, PromptPreviewTone::Changed);
            let changed_lines: Vec<&str> = changed.text.lines().collect();
            assert_eq!(changed_lines.len(), 2);
            assert_eq!(changed_lines[0], "변경 전: IMG_001.jpg");
            assert_eq!(changed_lines[1], "변경 후: 2026_IMG_001.jpg");

            let replace = PromptPreviewConfig {
                kind: PromptPreviewKind::Replace,
                sample: sample_item(r"C:\photos\IMG_001.jpg"),
            };
            let replaced = evaluate_prompt_preview(
                &replace,
                &LegacyText::from("IMG"),
                &LegacyText::from("TRIP"),
                0,
            );
            assert_eq!(replaced.tone, PromptPreviewTone::Changed);
            assert!(replaced.text.contains("TRIP_001.jpg"));
        });
    }

    #[test]
    fn manual_suffix_and_extension_add_preview_matches_core_transform() {
        with_language(Language::Korean, || {
            let manual = PromptPreviewConfig {
                kind: PromptPreviewKind::ManualChange,
                sample: sample_item(r"C:\photos\IMG_001.jpg"),
            };
            let manual_changed = evaluate_prompt_preview(
                &manual,
                &LegacyText::from("HERO_001.jpg"),
                &LegacyText::default(),
                0,
            );
            assert_eq!(manual_changed.tone, PromptPreviewTone::Changed);
            assert!(manual_changed.text.contains("HERO_001.jpg"));

            let suffix = PromptPreviewConfig {
                kind: PromptPreviewKind::Suffix,
                sample: sample_item(r"C:\photos\IMG_001.jpg"),
            };
            let suffixed = evaluate_prompt_preview(
                &suffix,
                &LegacyText::from("_edit"),
                &LegacyText::default(),
                0,
            );
            assert_eq!(suffixed.tone, PromptPreviewTone::Changed);
            assert!(suffixed.text.contains("IMG_001_edit.jpg"));

            let ext_add = PromptPreviewConfig {
                kind: PromptPreviewKind::ExtensionAdd,
                sample: sample_item(r"C:\photos\IMG_001.jpg"),
            };
            let added = evaluate_prompt_preview(
                &ext_add,
                &LegacyText::from("bak"),
                &LegacyText::default(),
                0,
            );
            assert_eq!(added.tone, PromptPreviewTone::Changed);
            assert!(added.text.contains("IMG_001.jpg.bak"));
        });
    }

    #[test]
    fn invalid_inputs_report_safe_hints_without_panicking() {
        with_language(Language::Korean, || {
            let pad = PromptPreviewConfig {
                kind: PromptPreviewKind::PadDigits,
                sample: sample_item(r"C:\photos\img_7.jpg"),
            };
            let invalid =
                evaluate_prompt_preview(&pad, &LegacyText::from("-2"), &LegacyText::default(), 0);
            assert_eq!(invalid.tone, PromptPreviewTone::Invalid);
            assert!(invalid.text.contains("자릿수"));

            let del_pos = PromptPreviewConfig {
                kind: PromptPreviewKind::DeletePosition,
                sample: sample_item(r"C:\photos\abcdef.jpg"),
            };
            let inverted = evaluate_prompt_preview(
                &del_pos,
                &LegacyText::from("5"),
                &LegacyText::from("2"),
                0,
            );
            assert_eq!(inverted.tone, PromptPreviewTone::Invalid);

            let del_end_with_start = evaluate_prompt_preview(
                &del_pos,
                &LegacyText::from("1"),
                &LegacyText::from("3"),
                1,
            );
            assert_eq!(del_end_with_start.tone, PromptPreviewTone::Invalid);

            let delimited = PromptPreviewConfig {
                kind: PromptPreviewKind::DeleteDelimited,
                sample: sample_item(r"C:\photos\a[1]b.jpg"),
            };
            let missing_end = evaluate_prompt_preview(
                &delimited,
                &LegacyText::from("["),
                &LegacyText::default(),
                0,
            );
            assert_eq!(missing_end.tone, PromptPreviewTone::Invalid);
        });
    }

    fn sequence_preview(
        list: &LegacyList,
        row: usize,
    ) -> Result<PromptPreviewConfig, &'static str> {
        let position = list
            .sequence_position_by(row, LegacyText::case_insensitive_cmp)
            .ok_or("missing sequence sample")?;
        Ok(PromptPreviewConfig {
            kind: PromptPreviewKind::Sequence(position),
            sample: list.items()[row].clone(),
        })
    }

    #[test]
    fn sequence_preview_matches_the_focused_proposal_in_all_modes()
    -> Result<(), Box<dyn std::error::Error>> {
        with_language(Language::English, || {
            let mut list = LegacyList::new();
            for path in [
                r"C:\a\first.jpg",
                r"C:\b\second.jpg",
                r"C:\a\third.jpg",
                r"c:\A\focused.jpg",
            ] {
                list.append(sample_item(path))?;
            }
            for (choice, start, expected) in [
                (0, 1, "focused04.jpg"),
                (1, 1, "04focused.jpg"),
                (2, 1, "focused02.jpg"),
                (3, -1, "01focused.jpg"),
                (2, i32::MAX, "focused-2147483648.jpg"),
            ] {
                let row = 3;
                let preview = evaluate_prompt_preview(
                    &sequence_preview(&list, row)?,
                    &LegacyText::from("2"),
                    &LegacyText::from(start.to_string()),
                    choice,
                );
                let mut full = list.clone();
                full.add_sequence_changed(2, start, sequence_mode(choice))?;
                assert_eq!(
                    full.items()[row].proposed_name().to_string_lossy(),
                    expected
                );
                assert_eq!(preview.tone, PromptPreviewTone::Changed);
                assert!(preview.text.ends_with(expected));
            }
            Ok(())
        })
    }

    #[test]
    fn sequence_preview_uses_proposed_destination_folder() -> Result<(), Box<dyn std::error::Error>>
    {
        with_language(Language::English, || {
            let mut list = LegacyList::new();
            list.append(sample_item(r"C:\first\first.jpg"))?;
            list.append(sample_item(r"C:\second\second.jpg"))?;
            list.unify_destination_parent_changed(&LegacyText::from(r"C:\target"))?;
            let preview = evaluate_prompt_preview(
                &sequence_preview(&list, 1)?,
                &LegacyText::from("2"),
                &LegacyText::from("1"),
                2,
            );
            assert_eq!(preview.tone, PromptPreviewTone::Changed);
            assert!(preview.text.ends_with("second02.jpg"));
            Ok(())
        })
    }

    #[test]
    fn sequence_pad_extension_and_manual_change_previews_work()
    -> Result<(), Box<dyn std::error::Error>> {
        with_language(Language::English, || {
            let mut list = LegacyList::new();
            list.append(sample_item(r"C:\photos\clip.mp4"))?;
            let seq = sequence_preview(&list, 0)?;
            let appended =
                evaluate_prompt_preview(&seq, &LegacyText::from("3"), &LegacyText::from("5"), 0);
            assert_eq!(appended.tone, PromptPreviewTone::Changed);
            assert!(appended.text.contains("clip005.mp4"));

            let prepended =
                evaluate_prompt_preview(&seq, &LegacyText::from("3"), &LegacyText::from("5"), 1);
            assert_eq!(prepended.tone, PromptPreviewTone::Changed);
            assert!(prepended.text.contains("005clip.mp4"));

            let ext = PromptPreviewConfig {
                kind: PromptPreviewKind::ExtensionReplace,
                sample: sample_item(r"C:\photos\clip.mp4"),
            };
            let ext_out =
                evaluate_prompt_preview(&ext, &LegacyText::from("mkv"), &LegacyText::default(), 0);
            assert_eq!(ext_out.tone, PromptPreviewTone::Changed);
            assert!(ext_out.text.contains("clip.mkv"));
            Ok(())
        })
    }

    #[test]
    fn text_150_width_oracle_splits_unchanged_header_and_elides_both_lines_to_fit() {
        // Approximate Text 150% glyph width: CJK = 24px, ASCII = 12px, box = 360px.
        let approx_px = |text: &str| {
            text.chars()
                .fold(0_usize, |acc, ch| acc + if ch.is_ascii() { 12 } else { 24 })
        };
        let box_width_px = 360_usize;

        with_language(Language::Korean, || {
            let prefix = PromptPreviewConfig {
                kind: PromptPreviewKind::Prefix,
                sample: sample_item(r"C:\photos\아주긴파일이름_여행사진_최종본_20261226.jpg"),
            };
            let unchanged = evaluate_prompt_preview_fitting(
                &prefix,
                &LegacyText::default(),
                &LegacyText::default(),
                0,
                |line| approx_px(line) <= box_width_px,
            );
            assert_eq!(unchanged.tone, PromptPreviewTone::Unchanged);
            let lines: Vec<&str> = unchanged.text.lines().collect();
            assert_eq!(lines.len(), 2);
            assert_eq!(lines[0], "미리보기 (변경 없음)");
            assert!(approx_px(lines[0]) <= box_width_px);
            assert!(approx_px(lines[1]) <= box_width_px);
            assert!(lines[1].contains("...") || lines[1].contains('…'));

            let changed = evaluate_prompt_preview_fitting(
                &prefix,
                &LegacyText::from("PREFIX_"),
                &LegacyText::default(),
                0,
                |line| approx_px(line) <= box_width_px,
            );
            assert_eq!(changed.tone, PromptPreviewTone::Changed);
            let changed_lines: Vec<&str> = changed.text.lines().collect();
            assert_eq!(changed_lines.len(), 2);
            assert!(approx_px(changed_lines[0]) <= box_width_px);
            assert!(approx_px(changed_lines[1]) <= box_width_px);
        });

        with_language(Language::English, || {
            let prefix = PromptPreviewConfig {
                kind: PromptPreviewKind::Prefix,
                sample: sample_item(r"C:\photos\very_long_english_filename_20261226.jpg"),
            };
            let unchanged = evaluate_prompt_preview_fitting(
                &prefix,
                &LegacyText::default(),
                &LegacyText::default(),
                0,
                |line| approx_px(line) <= 280,
            );
            let lines: Vec<&str> = unchanged.text.lines().collect();
            assert_eq!(lines.len(), 2);
            assert_eq!(lines[0], "Preview (unchanged)");
            assert!(approx_px(lines[0]) <= 280);
            assert!(approx_px(lines[1]) <= 280);
        });
    }
}
