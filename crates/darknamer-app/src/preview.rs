//! Pure preview counts and diagnostics for the native workbench.

use std::collections::{BTreeSet, HashMap, hash_map::Entry};
use std::rc::Rc;

use darknamer_core::{LegacyText, PlannedChangeKind, WindowsLeafNameError};

use crate::rename::PathKey;

/// Exact, non-authorizing counts shown by the native preview workbench.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct PreviewCounts {
    pub(crate) total: usize,
    pub(crate) changed: usize,
    pub(crate) selected: usize,
}

/// Cached model-only portion of preview counts.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct PreviewCountCache {
    total: usize,
    changed: usize,
}

impl PreviewCountCache {
    /// Replaces the cache from the authoritative model projection.
    pub(crate) fn refresh(&mut self, changes: impl IntoIterator<Item = PlannedChangeKind>) {
        let mut total = 0_usize;
        let mut changed = 0_usize;
        for change in changes {
            total = total.saturating_add(1);
            changed = changed.saturating_add(usize::from(change.is_changed()));
        }
        *self = Self { total, changed };
    }

    /// Updates the changed count for one row without rescanning the model.
    ///
    /// Returns `false` without mutation when the cached total does not match
    /// the authoritative model length or the requested transition contradicts
    /// the cached count.
    pub(crate) fn refresh_one(
        &mut self,
        model_len: usize,
        previous_changed: bool,
        current_changed: bool,
    ) -> bool {
        if self.total != model_len {
            return false;
        }
        let next_changed = match (previous_changed, current_changed) {
            (false, true) => self.changed.checked_add(1),
            (true, false) => self.changed.checked_sub(1),
            (false, false) | (true, true) => Some(self.changed),
        };
        let Some(next_changed) = next_changed.filter(|changed| *changed <= self.total) else {
            return false;
        };
        self.changed = next_changed;
        true
    }

    #[must_use]
    pub(crate) const fn with_selected(self, selected: usize) -> PreviewCounts {
        PreviewCounts {
            total: self.total,
            changed: self.changed,
            selected,
        }
    }
}

/// Model-only warning/blocker attached to one proposed-name row.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum PreviewRowIssue {
    #[default]
    None,
    EmptyStem,
    InvalidName(WindowsLeafNameError),
    DuplicateDestination,
}

#[cfg(test)]
const RENAME_STATUS: &str =
    crate::i18n::common::Text::PreviewRename.in_language(crate::i18n::Language::Korean);
#[cfg(test)]
const MOVE_STATUS: &str =
    crate::i18n::common::Text::PreviewMove.in_language(crate::i18n::Language::Korean);
#[cfg(test)]
const MOVE_AND_RENAME_STATUS: &str =
    crate::i18n::common::Text::PreviewMoveRename.in_language(crate::i18n::Language::Korean);
#[cfg(test)]
const EMPTY_STEM_STATUS: &str =
    crate::i18n::common::Text::PreviewEmptyBase.in_language(crate::i18n::Language::Korean);
#[cfg(test)]
const INVALID_NAME_STATUS: &str =
    crate::i18n::common::Text::PreviewBadName.in_language(crate::i18n::Language::Korean);
#[cfg(test)]
const DUPLICATE_DESTINATION_STATUS: &str =
    crate::i18n::common::Text::PreviewCollision.in_language(crate::i18n::Language::Korean);

/// Every nonempty row label measured by the native Status column.
#[cfg(test)]
pub(crate) const PREVIEW_STATUS_LABELS: [&str; 6] = [
    RENAME_STATUS,
    MOVE_STATUS,
    MOVE_AND_RENAME_STATUS,
    EMPTY_STEM_STATUS,
    INVALID_NAME_STATUS,
    DUPLICATE_DESTINATION_STATUS,
];

pub(crate) fn preview_status_labels() -> [&'static str; 6] {
    [
        crate::i18n::common::Text::PreviewRename.get(),
        crate::i18n::common::Text::PreviewMove.get(),
        crate::i18n::common::Text::PreviewMoveRename.get(),
        crate::i18n::common::Text::PreviewEmptyBase.get(),
        crate::i18n::common::Text::PreviewBadName.get(),
        crate::i18n::common::Text::PreviewCollision.get(),
    ]
}

/// Short, non-authorizing text rendered in the fixed native Status column.
#[must_use]
pub(crate) fn preview_status_label(
    issue: PreviewRowIssue,
    change: PlannedChangeKind,
) -> &'static str {
    match issue {
        PreviewRowIssue::None if matches!(change, PlannedChangeKind::Rename) => {
            crate::i18n::common::Text::PreviewRename.get()
        }
        PreviewRowIssue::None if matches!(change, PlannedChangeKind::Move) => {
            crate::i18n::common::Text::PreviewMove.get()
        }
        PreviewRowIssue::None if matches!(change, PlannedChangeKind::MoveAndRename) => {
            crate::i18n::common::Text::PreviewMoveRename.get()
        }
        PreviewRowIssue::None => "",
        PreviewRowIssue::EmptyStem => crate::i18n::common::Text::PreviewEmptyBase.get(),
        PreviewRowIssue::InvalidName(_) => crate::i18n::common::Text::PreviewBadName.get(),
        PreviewRowIssue::DuplicateDestination => crate::i18n::common::Text::PreviewCollision.get(),
    }
}

/// Model-only diagnosis shared by pointer tips and keyboard-accessible details.
#[must_use]
pub(crate) fn preview_issue_description(issue: PreviewRowIssue) -> Option<String> {
    match issue {
        PreviewRowIssue::InvalidName(error) => Some(crate::i18n::common::bad_name_advice(
            &(windows_leaf_name_error_message(error)),
        )),
        PreviewRowIssue::DuplicateDestination => {
            Some(crate::i18n::common::Text::CollisionAdvice.get().to_owned())
        }
        PreviewRowIssue::EmptyStem => {
            Some(crate::i18n::common::Text::EmptyBaseAdvice.get().to_owned())
        }
        PreviewRowIssue::None => None,
    }
}

/// The same before/after information for mouse tips and keyboard details.
pub(crate) fn preview_item_details(
    item: &darknamer_core::LegacyListItem,
    issue: PreviewRowIssue,
) -> String {
    let status = preview_status_label(issue, item.planned_change_kind());
    let status = if status.is_empty() {
        crate::i18n::common::Text::NoChange.get()
    } else {
        status
    };
    let names = crate::confirmation_display::pair(
        item.current_name().units(),
        item.proposed_name().units(),
        crate::confirmation_display::DETAIL_FIELD_UNITS,
    );
    let source = item.source_path();
    let destination = item.planned_path();
    let paths = crate::confirmation_display::pair(
        source.units(),
        destination.units(),
        crate::confirmation_display::DETAIL_FIELD_UNITS,
    );
    let mut text = crate::i18n::common::preview_details(
        &(status),
        &(names.before),
        &(names.after),
        &(paths.before),
        &(paths.after),
    );
    if names.elided || paths.elided {
        text.push_str(crate::i18n::common::Text::CopyElided.get());
    }
    if names.hidden || paths.hidden {
        text.push_str(crate::i18n::common::Text::HiddenDifference.get());
        text.push_str(&crate::confirmation_display::difference_evidence(
            source.units(),
            destination.units(),
        ));
    }
    text.push_str("\n\n");
    text.push_str(crate::confirmation_display::display_note());
    if let Some(description) = preview_issue_description(issue) {
        text.push_str("\n\n");
        text.push_str(&description);
    }
    text.push_str(crate::i18n::common::Text::ApplyChecksLater.get());
    text
}

/// Finds rows whose rendered Status cell differs from refreshed preview state.
#[must_use]
pub(crate) fn preview_status_delta_rows<'a>(
    previous: impl IntoIterator<Item = &'a LegacyText>,
    refreshed: impl IntoIterator<Item = (PreviewRowIssue, PlannedChangeKind)>,
) -> Option<Box<[usize]>> {
    let mut previous = previous.into_iter();
    let mut refreshed = refreshed.into_iter();
    let mut changed_rows = Vec::new();
    let mut row = 0_usize;
    loop {
        match (previous.next(), refreshed.next()) {
            (Some(previous), Some((issue, change))) => {
                let expected = preview_status_label(issue, change);
                if !previous.units().iter().copied().eq(expected.encode_utf16()) {
                    changed_rows.push(row);
                }
                row = row.saturating_add(1);
            }
            (None, None) => return Some(changed_rows.into_boxed_slice()),
            (Some(_), None) | (None, Some(_)) => return None,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct CachedPreviewRow {
    destination_key: Rc<PathKey>,
    base_issue: PreviewRowIssue,
    issue: PreviewRowIssue,
    change: PlannedChangeKind,
}

/// Borrowed model input; movement semantics come from the authoritative model.
#[derive(Clone, Copy)]
pub(crate) struct PreviewRowInput<'a> {
    pub(crate) parent: &'a LegacyText,
    pub(crate) current: &'a LegacyText,
    pub(crate) proposed: &'a LegacyText,
    pub(crate) is_directory: bool,
    pub(crate) change: PlannedChangeKind,
}

/// Exact preview-cache effects of one proposed-name edit.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct PreviewIssueUpdate {
    pub(crate) affected_rows: Box<[usize]>,
    pub(crate) previous_changed: bool,
    pub(crate) current_changed: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum RowGroup {
    Single(usize),
    Many(BTreeSet<usize>),
}

impl RowGroup {
    fn len(&self) -> usize {
        match self {
            Self::Single(_) => 1,
            Self::Many(rows) => rows.len(),
        }
    }

    fn contains(&self, row: usize) -> bool {
        match self {
            Self::Single(only) => *only == row,
            Self::Many(rows) => rows.contains(&row),
        }
    }

    fn is_empty(&self) -> bool {
        match self {
            Self::Single(_) => false,
            Self::Many(rows) => rows.is_empty(),
        }
    }

    fn insert(&mut self, row: usize) {
        match self {
            Self::Single(first) if *first != row => {
                *self = Self::Many(BTreeSet::from([*first, row]));
            }
            Self::Single(_) => {}
            Self::Many(rows) => {
                rows.insert(row);
            }
        }
    }

    fn remove(&mut self, row: usize) -> bool {
        match self {
            Self::Single(only) if *only == row => true,
            Self::Single(_) => false,
            Self::Many(rows) => {
                rows.remove(&row);
                if rows.len() == 1
                    && let Some(&only) = rows.first()
                {
                    *self = Self::Single(only);
                }
                false
            }
        }
    }

    fn sole_row(&self) -> Option<usize> {
        match self {
            Self::Single(only) => Some(*only),
            Self::Many(rows) if rows.len() == 1 => rows.first().copied(),
            Self::Many(_) => None,
        }
    }

    fn for_each(&self, mut visit: impl FnMut(usize)) {
        match self {
            Self::Single(only) => visit(*only),
            Self::Many(rows) => {
                for &row in rows {
                    visit(row);
                }
            }
        }
    }

    fn remap(&mut self, destinations: &[usize]) {
        match self {
            Self::Single(only) => {
                *only = destinations[*only];
            }
            Self::Many(rows) => {
                let mut next = BTreeSet::new();
                for &row in rows.iter() {
                    next.insert(destinations[row]);
                }
                *rows = next;
            }
        }
    }
}

/// Cached preview-only diagnostics. These never authorize filesystem work.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct PreviewIssueCache {
    initialized: bool,
    rows: Vec<CachedPreviewRow>,
    destination_rows: HashMap<Rc<PathKey>, RowGroup>,
    warning_rows: usize,
    invalid_name_rows: usize,
    duplicate_destination_rows: usize,
    blocker_rows: usize,
}

impl PreviewIssueCache {
    pub(crate) fn refresh_by<'a, F>(
        &mut self,
        rows: impl IntoIterator<Item = PreviewRowInput<'a>>,
        mut destination_key: F,
    ) where
        F: FnMut(&LegacyText, &LegacyText) -> PathKey,
    {
        let rows = rows.into_iter();
        let (lower, _) = rows.size_hint();
        let mut next = Self {
            initialized: true,
            rows: Vec::with_capacity(lower),
            destination_rows: HashMap::with_capacity(lower),
            ..Self::default()
        };
        for PreviewRowInput {
            parent,
            current,
            proposed,
            is_directory,
            change,
        } in rows
        {
            let row = next.rows.len();
            let base_issue = preview_base_issue(current, proposed, is_directory, change);
            let computed_key = Rc::new(destination_key(parent, proposed));
            let destination_key = match next.destination_rows.entry(computed_key) {
                Entry::Occupied(mut entry) => {
                    let key = Rc::clone(entry.key());
                    entry.get_mut().insert(row);
                    key
                }
                Entry::Vacant(entry) => {
                    let key = Rc::clone(entry.key());
                    entry.insert(RowGroup::Single(row));
                    key
                }
            };
            next.rows.push(CachedPreviewRow {
                destination_key,
                base_issue,
                issue: base_issue,
                change,
            });
        }

        for group in next.destination_rows.values() {
            let colliding = group.len() > 1;
            group.for_each(|row| {
                let cached = &mut next.rows[row];
                cached.issue = resolved_preview_issue(cached.base_issue, cached.change, colliding);
                match cached.issue {
                    PreviewRowIssue::None => {}
                    PreviewRowIssue::EmptyStem => next.warning_rows += 1,
                    PreviewRowIssue::InvalidName(_) => next.invalid_name_rows += 1,
                    PreviewRowIssue::DuplicateDestination => {
                        next.duplicate_destination_rows += 1;
                    }
                }
            });
        }
        next.blocker_rows = next
            .invalid_name_rows
            .saturating_add(next.duplicate_destination_rows);
        *self = next;
    }

    /// Remaps cached row indices after a model sort permutation without
    /// recomputing destination keys or issue classifications.
    ///
    /// Returns `false` without mutation if the cache is uninitialized or
    /// `order` is not a valid permutation of the cached rows.
    pub(crate) fn remap_sort(&mut self, order: &[usize]) -> bool {
        if !self.initialized || self.rows.len() != order.len() {
            return false;
        }
        let len = order.len();
        let mut destinations = vec![usize::MAX; len];
        for (destination, &original) in order.iter().enumerate() {
            if original >= len || destinations[original] != usize::MAX {
                return false;
            }
            destinations[original] = destination;
        }
        let mut visited = vec![false; len];
        for start in 0..len {
            if visited[start] {
                continue;
            }
            let mut current = start;
            loop {
                visited[current] = true;
                let next = order[current];
                if next == start {
                    break;
                }
                self.rows.swap(current, next);
                current = next;
            }
        }
        for group in self.destination_rows.values_mut() {
            group.remap(&destinations);
        }
        true
    }

    /// Incrementally refreshes one row after a proposed-name edit.
    ///
    /// The destination callback is invoked exactly once after the cache/model
    /// boundary has been validated. `None` requests a full-refresh fallback and
    /// leaves the cache unchanged.
    pub(crate) fn refresh_one_by<F>(
        &mut self,
        model_len: usize,
        row: usize,
        values: PreviewRowInput<'_>,
        mut destination_key: F,
    ) -> Option<PreviewIssueUpdate>
    where
        F: FnMut(&LegacyText, &LegacyText) -> PathKey,
    {
        if !self.initialized || self.rows.len() != model_len || row >= model_len {
            return None;
        }
        let PreviewRowInput {
            parent,
            current,
            proposed,
            is_directory,
            change: current_change,
        } = values;
        let old_key = Rc::clone(&self.rows[row].destination_key);
        self.destination_rows
            .get(&old_key)
            .filter(|group| group.contains(row))?;
        // A peer's collision flag changes only at the singleton boundary.
        // A single edit can cross it once in each group.
        let mut affected_rows = vec![row];
        let previous_changed = self.rows[row].change.is_changed();
        let current_changed = current_change.is_changed();
        let base_issue = preview_base_issue(current, proposed, is_directory, current_change);
        let computed_key = destination_key(parent, proposed);

        let canonical_key = if old_key.as_ref() == &computed_key {
            Rc::clone(&old_key)
        } else {
            match self.destination_rows.entry(Rc::clone(&old_key)) {
                Entry::Occupied(mut entry) => {
                    let became_empty = entry.get_mut().remove(row);
                    if !became_empty && let Some(peer) = entry.get().sole_row() {
                        affected_rows.push(peer);
                    }
                    if became_empty || entry.get().is_empty() {
                        entry.remove();
                    }
                }
                Entry::Vacant(_) => return None,
            }
            let computed_key = Rc::new(computed_key);
            match self.destination_rows.entry(computed_key) {
                Entry::Occupied(mut entry) => {
                    let key = Rc::clone(entry.key());
                    if let Some(peer) = entry.get().sole_row() {
                        affected_rows.push(peer);
                    }
                    entry.get_mut().insert(row);
                    key
                }
                Entry::Vacant(entry) => {
                    let key = Rc::clone(entry.key());
                    entry.insert(RowGroup::Single(row));
                    key
                }
            }
        };
        affected_rows.sort_unstable();

        self.rows[row].destination_key = canonical_key;
        self.rows[row].base_issue = base_issue;
        self.rows[row].change = current_change;
        for affected in affected_rows.iter().copied() {
            let cached = &self.rows[affected];
            let colliding = self
                .destination_rows
                .get(&cached.destination_key)
                .is_some_and(|group| group.len() > 1);
            let issue = resolved_preview_issue(cached.base_issue, cached.change, colliding);
            self.replace_issue(affected, issue);
        }
        self.blocker_rows = self
            .invalid_name_rows
            .saturating_add(self.duplicate_destination_rows);

        Some(PreviewIssueUpdate {
            affected_rows: affected_rows.into_boxed_slice(),
            previous_changed,
            current_changed,
        })
    }

    fn replace_issue(&mut self, row: usize, issue: PreviewRowIssue) {
        let previous = self.rows[row].issue;
        if previous == issue {
            return;
        }
        match previous {
            PreviewRowIssue::None => {}
            PreviewRowIssue::EmptyStem => {
                debug_assert!(self.warning_rows > 0);
                self.warning_rows = self.warning_rows.saturating_sub(1);
            }
            PreviewRowIssue::InvalidName(_) => {
                debug_assert!(self.invalid_name_rows > 0);
                self.invalid_name_rows = self.invalid_name_rows.saturating_sub(1);
            }
            PreviewRowIssue::DuplicateDestination => {
                debug_assert!(self.duplicate_destination_rows > 0);
                self.duplicate_destination_rows = self.duplicate_destination_rows.saturating_sub(1);
            }
        }
        match issue {
            PreviewRowIssue::None => {}
            PreviewRowIssue::EmptyStem => self.warning_rows += 1,
            PreviewRowIssue::InvalidName(_) => self.invalid_name_rows += 1,
            PreviewRowIssue::DuplicateDestination => self.duplicate_destination_rows += 1,
        }
        self.rows[row].issue = issue;
    }

    #[must_use]
    pub(crate) fn issue(&self, row: usize) -> PreviewRowIssue {
        self.rows
            .get(row)
            .map(|cached| cached.issue)
            .unwrap_or_default()
    }

    #[must_use]
    pub(crate) const fn has_blocker(&self) -> bool {
        self.blocker_rows != 0
    }

    #[must_use]
    pub(crate) fn blocker_rows(&self) -> Box<[usize]> {
        self.rows
            .iter()
            .enumerate()
            .filter_map(|(row, cached)| {
                matches!(
                    cached.issue,
                    PreviewRowIssue::InvalidName(_) | PreviewRowIssue::DuplicateDestination
                )
                .then_some(row)
            })
            .collect::<Vec<_>>()
            .into_boxed_slice()
    }

    #[must_use]
    pub(crate) fn blocker_explanation(&self) -> Option<&'static str> {
        match (
            self.invalid_name_rows != 0,
            self.duplicate_destination_rows != 0,
        ) {
            (true, true) => Some(crate::i18n::common::Text::BadNamesAndCollisions.get()),
            (true, false) => Some(crate::i18n::common::Text::BadNames.get()),
            (false, true) => Some(crate::i18n::common::Text::Collisions.get()),
            (false, false) => None,
        }
    }

    #[must_use]
    pub(crate) fn notice(&self) -> Option<String> {
        let mut counts = Vec::new();
        if self.invalid_name_rows != 0 {
            counts.push(crate::i18n::common::bad_name_count(
                &(self.invalid_name_rows),
            ));
        }
        if self.duplicate_destination_rows != 0 {
            counts.push(crate::i18n::common::collision_count(
                &(self.duplicate_destination_rows),
            ));
        }
        if self.warning_rows != 0 {
            counts.push(crate::i18n::common::empty_base_count(&(self.warning_rows)));
        }
        if counts.is_empty() {
            return None;
        }
        let action = if self.blocker_rows != 0 {
            crate::i18n::common::Text::ApplyBlocked.get()
        } else {
            crate::i18n::common::Text::CheckBeforeApply.get()
        };
        Some(format!("{} · {action}", counts.join(" · ")))
    }
}

fn preview_base_issue(
    _current: &LegacyText,
    proposed: &LegacyText,
    is_directory: bool,
    change: PlannedChangeKind,
) -> PreviewRowIssue {
    if !change.renames() {
        return PreviewRowIssue::None;
    }
    match darknamer_core::validate_windows_leaf_name(proposed) {
        Err(error) => PreviewRowIssue::InvalidName(error),
        Ok(()) if preview_name_has_empty_stem(proposed, is_directory) => PreviewRowIssue::EmptyStem,
        Ok(()) => PreviewRowIssue::None,
    }
}

fn resolved_preview_issue(
    base_issue: PreviewRowIssue,
    change: PlannedChangeKind,
    colliding: bool,
) -> PreviewRowIssue {
    if matches!(base_issue, PreviewRowIssue::InvalidName(_)) {
        base_issue
    } else if change.is_changed() && colliding {
        PreviewRowIssue::DuplicateDestination
    } else {
        base_issue
    }
}

#[must_use]
pub(crate) fn windows_leaf_name_error_message(error: WindowsLeafNameError) -> &'static str {
    match error {
        WindowsLeafNameError::Empty => crate::i18n::common::Text::NameEmpty.get(),
        WindowsLeafNameError::ContainsNul => crate::i18n::common::Text::NameNul.get(),
        WindowsLeafNameError::ContainsSeparator => crate::i18n::common::Text::NameSeparator.get(),
        WindowsLeafNameError::DotComponent => crate::i18n::common::Text::NameDot.get(),
        WindowsLeafNameError::InvalidCharacter => crate::i18n::common::Text::NameForbidden.get(),
        WindowsLeafNameError::ReservedDeviceName => crate::i18n::common::Text::NameReserved.get(),
        WindowsLeafNameError::TrailingDotOrSpace => crate::i18n::common::Text::NameTrailing.get(),
        WindowsLeafNameError::TooLong => crate::i18n::common::Text::NameTooLong.get(),
        _ => crate::i18n::common::Text::NameInvalid.get(),
    }
}

fn preview_name_has_empty_stem(name: &LegacyText, is_directory: bool) -> bool {
    if is_directory {
        return name.is_empty();
    }
    name.units().iter().rposition(|unit| *unit == b'.' as u16) == Some(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_change<T: PartialEq + ?Sized>(current: &T, proposed: &T) -> PlannedChangeKind {
        if current == proposed {
            PlannedChangeKind::None
        } else {
            PlannedChangeKind::Rename
        }
    }

    fn test_row_input<'a>(
        parent: &'a LegacyText,
        current: &'a LegacyText,
        proposed: &'a LegacyText,
        is_directory: bool,
    ) -> PreviewRowInput<'a> {
        PreviewRowInput {
            parent,
            current,
            proposed,
            is_directory,
            change: test_change(current, proposed),
        }
    }

    #[test]
    fn details_preserve_raw_utf16_while_rendering_injective_diagnostics() {
        let mut units: Vec<_> = r"C:\work\日本語-".encode_utf16().collect();
        units.extend_from_slice(&[0xD800, 0x202E, 0xFFFD]);
        units.extend("-[U+D800]-𠮷.txt".encode_utf16());
        let source = LegacyText::from_units(units);
        let mut list = darknamer_core::LegacyList::default();
        assert!(
            list.append(darknamer_core::LegacyListItem::new(
                source.clone(),
                false,
                1,
                0,
                0
            ))
            .is_ok()
        );
        let original_export = list.export_paths();
        assert!(
            list.prefix_complete(&LegacyText::from_units(vec![0xD801]))
                .is_ok()
        );
        let item = &list.items()[0];
        let proposed = item.proposed_name().clone();
        let text = preview_item_details(item, PreviewRowIssue::None);
        for expected in [
            "[U+D800]",
            "[U+D801]",
            "[U+202E]",
            "[U+FFFD]",
            "[U+005B]U+D800[U+005D]",
            "日本語",
            "𠮷",
        ] {
            assert!(text.contains(expected), "{text}");
        }
        assert!(!text.contains('\u{202E}'));
        assert!(!text.contains('\u{FFFD}'));
        assert_eq!(list.items()[0].source_path().units(), source.units());
        assert_eq!(list.items()[0].proposed_name().units(), proposed.units());
        assert_eq!(list.export_paths(), original_export);
    }

    #[test]
    fn details_preserve_full_korean_source_and_moved_destination() {
        let source = format!(r"C:\{}한글😀.txt", "긴경로\\".repeat(40));
        let mut list = darknamer_core::LegacyList::default();
        assert!(
            list.append(darknamer_core::LegacyListItem::new(
                source.clone(),
                false,
                1,
                0,
                0
            ))
            .is_ok()
        );
        let unchanged = preview_item_details(&list.items()[0], PreviewRowIssue::None);
        assert!(unchanged.starts_with("변경 없음"));
        assert!(unchanged.contains(&source));
        assert!(list.prefix_complete(&LegacyText::from("완료-")).is_ok());
        assert!(
            list.unify_destination_parent_changed(&LegacyText::from(r"C:\이동 위치"))
                .is_ok()
        );
        let item = &list.items()[0];
        let text = preview_item_details(item, PreviewRowIssue::DuplicateDestination);
        assert!(text.contains(&format!("현재 전체 경로: {source}")));
        assert!(text.contains(r"대상 전체 경로: C:\이동 위치\완료-한글😀.txt"));
        assert!(text.contains("이름이나 대상 위치를 수정"));
        assert_eq!(item.source_path(), &LegacyText::from(source));
    }

    #[test]
    fn row_diagnostics_explain_the_model_issue_and_corrective_action() {
        assert_eq!(preview_issue_description(PreviewRowIssue::None), None);
        let invalid = preview_issue_description(PreviewRowIssue::InvalidName(
            WindowsLeafNameError::ReservedDeviceName,
        ))
        .unwrap_or_default();
        assert!(invalid.contains("Windows 예약 장치 이름"));
        assert!(invalid.contains("수정하세요"));
        let duplicate =
            preview_issue_description(PreviewRowIssue::DuplicateDestination).unwrap_or_default();
        assert!(duplicate.contains("목록의 다른 항목"));
        assert!(duplicate.contains("이름이나 대상 위치를 수정"));
        let warning = preview_issue_description(PreviewRowIssue::EmptyStem).unwrap_or_default();
        assert!(warning.contains("확인하세요"));
        assert!(!warning.contains("차단"));
    }

    #[test]
    fn root_only_moves_count_render_and_block_duplicate_full_destinations() {
        let target = LegacyText::from(r"C:\target");
        let current = LegacyText::from("same.txt");
        let mut counts = PreviewCountCache::default();
        counts.refresh([PlannedChangeKind::Move, PlannedChangeKind::Move]);
        assert_eq!(counts.with_selected(0).changed, 2);

        let mut cache = PreviewIssueCache::default();
        cache.refresh_by(
            [
                PreviewRowInput {
                    parent: &target,
                    current: &current,
                    proposed: &current,
                    is_directory: false,
                    change: PlannedChangeKind::Move,
                },
                PreviewRowInput {
                    parent: &target,
                    current: &current,
                    proposed: &current,
                    is_directory: false,
                    change: PlannedChangeKind::Move,
                },
            ],
            preview_test_destination_key,
        );

        assert_eq!(cache.issue(0), PreviewRowIssue::DuplicateDestination);
        assert_eq!(cache.issue(1), PreviewRowIssue::DuplicateDestination);
        assert_eq!(
            preview_status_label(PreviewRowIssue::None, PlannedChangeKind::Move),
            "이동 예정"
        );
        assert_eq!(cache.blocker_rows().as_ref(), &[0, 1]);
    }

    #[test]
    fn incremental_preview_preserves_explicit_movement_kinds() {
        let work = LegacyText::from(r"C:\work");
        let target = LegacyText::from(r"C:\target");
        let a = LegacyText::from("a.txt");
        let b = LegacyText::from("b.txt");
        let renamed = LegacyText::from("renamed.txt");
        let mut rows = [
            PreviewRowInput {
                parent: &work,
                current: &a,
                proposed: &a,
                is_directory: false,
                change: PlannedChangeKind::None,
            },
            PreviewRowInput {
                parent: &target,
                current: &b,
                proposed: &b,
                is_directory: false,
                change: PlannedChangeKind::None,
            },
        ];
        let mut incremental = PreviewIssueCache::default();
        incremental.refresh_by(rows, preview_test_destination_key);
        for (parent, proposed, change, label) in [
            (&work, &renamed, PlannedChangeKind::Rename, "이름 변경 예정"),
            (
                &target,
                &renamed,
                PlannedChangeKind::MoveAndRename,
                "이동·이름 변경 예정",
            ),
            (&target, &a, PlannedChangeKind::Move, "이동 예정"),
            (&target, &b, PlannedChangeKind::MoveAndRename, "차단: 충돌"),
            (&work, &a, PlannedChangeKind::None, ""),
        ] {
            rows[0] = PreviewRowInput {
                parent,
                proposed,
                change,
                ..rows[0]
            };
            assert!(
                incremental
                    .refresh_one_by(2, 0, rows[0], preview_test_destination_key)
                    .is_some()
            );
            let mut full = PreviewIssueCache::default();
            full.refresh_by(rows, preview_test_destination_key);
            assert_eq!(incremental, full);
            assert_eq!(preview_status_label(incremental.issue(0), change), label);
            let mut counts = PreviewCountCache::default();
            counts.refresh(rows.map(|row| row.change));
            assert_eq!(
                counts.with_selected(0).changed,
                usize::from(change.is_changed())
            );
        }
    }

    #[test]
    fn preview_count_cache_updates_only_at_the_authoritative_refresh_boundary() {
        let mut names = [
            ("photo.jpg", "photo.jpg"),
            ("photo.jpg", "PHOTO.jpg"),
            ("한글.txt", "한글-01.txt"),
        ];
        let mut cache = PreviewCountCache::default();
        cache.refresh(
            names
                .iter()
                .map(|(current, proposed)| test_change(current, proposed)),
        );

        assert_eq!(
            cache.with_selected(2),
            PreviewCounts {
                total: 3,
                changed: 2,
                selected: 2,
            }
        );

        names[1].1 = "photo.jpg";
        assert_eq!(cache.with_selected(1).changed, 2);
        cache.refresh(
            names
                .iter()
                .map(|(current, proposed)| test_change(current, proposed)),
        );
        assert_eq!(
            cache.with_selected(1),
            PreviewCounts {
                total: 3,
                changed: 1,
                selected: 1,
            }
        );
    }

    #[test]
    fn preview_count_cache_updates_one_row_only_from_prior_and_current_state() {
        let mut cache = PreviewCountCache::default();
        cache.refresh(
            [(1, 1), (2, 3), (4, 4)]
                .iter()
                .map(|(current, proposed)| test_change(current, proposed)),
        );

        assert!(cache.refresh_one(3, true, false));
        assert_eq!(cache.with_selected(0).changed, 0);
        assert!(cache.refresh_one(3, false, true));
        assert_eq!(cache.with_selected(0).changed, 1);
        assert!(cache.refresh_one(3, true, true));
        assert_eq!(cache.with_selected(0).changed, 1);
        let before = cache;
        assert!(!cache.refresh_one(4, false, true));
        assert_eq!(cache, before);
    }

    fn preview_test_destination_key(
        parent: &darknamer_core::LegacyText,
        leaf: &darknamer_core::LegacyText,
    ) -> crate::rename::PathKey {
        fn push_ascii_folded(output: &mut Vec<u16>, text: &darknamer_core::LegacyText) {
            output.extend(text.units().iter().map(|unit| {
                if (b'A' as u16..=b'Z' as u16).contains(unit) {
                    unit + u16::from(b'a' - b'A')
                } else {
                    *unit
                }
            }));
        }

        let mut path = Vec::with_capacity(parent.len() + 1 + leaf.len());
        push_ascii_folded(&mut path, parent);
        path.push(b'\\' as u16);
        push_ascii_folded(&mut path, leaf);
        crate::rename::PathKey::exact(&darknamer_core::LegacyText::from_units(path))
    }

    struct PreviewTestRow {
        parent: LegacyText,
        current: LegacyText,
        proposed: LegacyText,
        is_directory: bool,
    }

    impl PreviewTestRow {
        fn input(&self) -> PreviewRowInput<'_> {
            test_row_input(
                &self.parent,
                &self.current,
                &self.proposed,
                self.is_directory,
            )
        }
    }

    fn refresh_test_rows(cache: &mut PreviewIssueCache, rows: &[PreviewTestRow]) {
        cache.refresh_by(
            rows.iter().map(PreviewTestRow::input),
            preview_test_destination_key,
        );
    }

    fn rendered_test_statuses(
        cache: &PreviewIssueCache,
        rows: &[PreviewTestRow],
    ) -> Vec<&'static str> {
        rows.iter()
            .enumerate()
            .map(|(row, item)| {
                let change = if item.current == item.proposed {
                    PlannedChangeKind::None
                } else {
                    PlannedChangeKind::Rename
                };
                preview_status_label(cache.issue(row), change)
            })
            .collect()
    }

    #[test]
    fn single_edit_refreshes_only_peers_crossing_the_collision_boundary() {
        let mut rows = ["a", "b", "a", "c", "c", "c", "c"].map(|name| PreviewTestRow {
            parent: LegacyText::from(r"C:\work"),
            current: LegacyText::from("original"),
            proposed: LegacyText::from(name),
            is_directory: false,
        });
        let mut cache = PreviewIssueCache::default();
        refresh_test_rows(&mut cache, &rows);
        for (row, next, affected) in [
            (2, "b", &[0, 1, 2][..]),
            (2, "c", &[1, 2]),
            (2, "C", &[2]),
            (2, "d", &[2]),
            (5, "b", &[1, 5]),
            (3, "b", &[3]),
            (6, "b", &[4, 6]),
        ] {
            rows[row].proposed = LegacyText::from(next);
            let update = cache.refresh_one_by(
                rows.len(),
                row,
                rows[row].input(),
                preview_test_destination_key,
            );
            assert_eq!(
                update.as_ref().map(|change| change.affected_rows.as_ref()),
                Some(affected)
            );
            let mut rebuilt = PreviewIssueCache::default();
            refresh_test_rows(&mut rebuilt, &rows);
            assert_eq!(cache, rebuilt);
        }
    }

    #[test]
    fn incremental_preview_matches_full_refresh_across_collision_boundaries() {
        use std::cell::Cell;

        let work = LegacyText::from(r"C:\work");
        let other = LegacyText::from(r"C:\other");
        let mut rows = vec![
            PreviewTestRow {
                parent: work.clone(),
                current: LegacyText::from("a.txt"),
                proposed: LegacyText::from("first.txt"),
                is_directory: false,
            },
            PreviewTestRow {
                parent: work.clone(),
                current: LegacyText::from("b.txt"),
                proposed: LegacyText::from("second.txt"),
                is_directory: false,
            },
            PreviewTestRow {
                parent: work.clone(),
                current: LegacyText::from("occupied.txt"),
                proposed: LegacyText::from("occupied.txt"),
                is_directory: false,
            },
            PreviewTestRow {
                parent: other,
                current: LegacyText::from("c.txt"),
                proposed: LegacyText::from("first.txt"),
                is_directory: false,
            },
            PreviewTestRow {
                parent: work.clone(),
                current: LegacyText::from("d.txt"),
                proposed: LegacyText::from("clean.txt"),
                is_directory: false,
            },
            PreviewTestRow {
                parent: work.clone(),
                current: LegacyText::from("e.jpg"),
                proposed: LegacyText::from(".txt"),
                is_directory: false,
            },
            PreviewTestRow {
                parent: work.clone(),
                current: LegacyText::from("f.jpg"),
                proposed: LegacyText::from("spare.txt"),
                is_directory: false,
            },
            PreviewTestRow {
                parent: work,
                current: LegacyText::from("bad?.txt"),
                proposed: LegacyText::from("bad?.txt"),
                is_directory: false,
            },
        ];
        let mut incremental = PreviewIssueCache::default();
        refresh_test_rows(&mut incremental, &rows);

        for (edited_row, proposal) in [
            (1, "FIRST.txt"),
            (0, "occupied.txt"),
            (1, "OCCUPIED.TXT"),
            (4, "bad?.txt"),
            (3, "occupied.txt"),
            (6, ".TXT"),
            (6, "spare.txt"),
            (0, "first.txt"),
            (0, "FIRST.TXT"),
        ] {
            let before_statuses = rendered_test_statuses(&incremental, &rows);
            let previous_changed = rows[edited_row].current != rows[edited_row].proposed;
            rows[edited_row].proposed = LegacyText::from(proposal);
            let current_changed = rows[edited_row].current != rows[edited_row].proposed;
            let calls = Cell::new(0_usize);
            let update = incremental.refresh_one_by(
                rows.len(),
                edited_row,
                rows[edited_row].input(),
                |parent, leaf| {
                    calls.set(calls.get() + 1);
                    preview_test_destination_key(parent, leaf)
                },
            );
            assert!(
                update.is_some(),
                "incremental update rejected row {edited_row}"
            );
            let update = update.unwrap_or_default();
            assert_eq!(calls.get(), 1, "row {edited_row}");
            assert_eq!(update.previous_changed, previous_changed);
            assert_eq!(update.current_changed, current_changed);

            let mut full = PreviewIssueCache::default();
            refresh_test_rows(&mut full, &rows);
            let after_statuses = rendered_test_statuses(&full, &rows);
            let status_changes = before_statuses
                .iter()
                .zip(&after_statuses)
                .enumerate()
                .filter_map(|(row, (before, after))| (before != after).then_some(row))
                .collect::<Vec<_>>();
            assert!(
                status_changes
                    .iter()
                    .all(|row| update.affected_rows.contains(row)),
                "row {edited_row}: missing status rows {status_changes:?} from {:?}",
                update.affected_rows
            );
            assert_eq!(incremental, full, "row {edited_row}: {proposal}");
        }

        assert_eq!(
            incremental.issue(4),
            PreviewRowIssue::InvalidName(WindowsLeafNameError::InvalidCharacter)
        );
        assert_eq!(incremental.issue(5), PreviewRowIssue::EmptyStem);
        assert_eq!(incremental.issue(7), PreviewRowIssue::None);
    }

    #[test]
    fn incremental_preview_falls_back_without_mutating_an_invalid_cache_boundary() {
        use std::cell::Cell;

        let parent = LegacyText::from(r"C:\work");
        let current = LegacyText::from("a.txt");
        let proposed = LegacyText::from("b.txt");
        let calls = Cell::new(0_usize);
        let key = |parent: &LegacyText, leaf: &LegacyText| {
            calls.set(calls.get() + 1);
            preview_test_destination_key(parent, leaf)
        };
        let mut uninitialized = PreviewIssueCache::default();
        let before_uninitialized = uninitialized.clone();
        assert!(
            uninitialized
                .refresh_one_by(
                    1,
                    0,
                    test_row_input(&parent, &current, &proposed, false),
                    key
                )
                .is_none()
        );
        assert_eq!(uninitialized, before_uninitialized);
        assert_eq!(calls.get(), 0);

        let mut initialized = PreviewIssueCache::default();
        initialized.refresh_by(
            [test_row_input(&parent, &current, &current, false)],
            preview_test_destination_key,
        );
        for (model_len, row) in [(2, 0), (1, 1)] {
            let before = initialized.clone();
            assert!(
                initialized
                    .refresh_one_by(
                        model_len,
                        row,
                        test_row_input(&parent, &current, &proposed, false),
                        key,
                    )
                    .is_none()
            );
            assert_eq!(initialized, before);
        }
        assert_eq!(calls.get(), 0);
    }

    #[test]
    fn preview_issues_compute_each_final_destination_key_once() {
        use std::cell::Cell;

        use darknamer_core::LegacyText;

        let parent = LegacyText::from(r"C:\work");
        let current_a = LegacyText::from("a.txt");
        let current_b = LegacyText::from("b.txt");
        let proposed_b = LegacyText::from("b.txt");
        let calls = Cell::new(0_usize);
        let mut cache = PreviewIssueCache::default();

        cache.refresh_by(
            [
                test_row_input(&parent, &current_a, &proposed_b, false),
                test_row_input(&parent, &current_b, &current_b, false),
            ],
            |destination_parent, destination_leaf| {
                calls.set(calls.get().saturating_add(1));
                preview_test_destination_key(destination_parent, destination_leaf)
            },
        );

        assert_eq!(calls.get(), 2);
        assert_eq!(cache.issue(0), PreviewRowIssue::DuplicateDestination);
        assert_eq!(cache.issue(1), PreviewRowIssue::None);
        assert!(Rc::ptr_eq(
            &cache.rows[0].destination_key,
            &cache.rows[1].destination_key
        ));
    }

    #[test]
    fn native_preview_status_labels_are_short_korean_text_without_filename_prefixes() {
        use darknamer_core::WindowsLeafNameError;

        assert_eq!(
            PREVIEW_STATUS_LABELS,
            [
                "이름 변경 예정",
                "이동 예정",
                "이동·이름 변경 예정",
                "주의: 이름 본체",
                "차단: 이름",
                "차단: 충돌",
            ]
        );
        assert_eq!(
            preview_status_label(PreviewRowIssue::None, PlannedChangeKind::None),
            ""
        );
        assert_eq!(
            preview_status_label(PreviewRowIssue::None, PlannedChangeKind::Rename),
            "이름 변경 예정"
        );
        assert_eq!(
            preview_status_label(PreviewRowIssue::None, PlannedChangeKind::Move),
            "이동 예정"
        );
        assert_eq!(
            preview_status_label(PreviewRowIssue::None, PlannedChangeKind::MoveAndRename),
            "이동·이름 변경 예정"
        );
        assert_eq!(
            preview_status_label(PreviewRowIssue::EmptyStem, PlannedChangeKind::Rename),
            "주의: 이름 본체"
        );
        assert_eq!(
            preview_status_label(
                PreviewRowIssue::InvalidName(WindowsLeafNameError::InvalidCharacter),
                PlannedChangeKind::Rename,
            ),
            "차단: 이름"
        );
        assert_eq!(
            preview_status_label(
                PreviewRowIssue::DuplicateDestination,
                PlannedChangeKind::Rename,
            ),
            "차단: 충돌"
        );
    }

    #[test]
    fn status_delta_includes_collision_peers_when_collision_appears_and_clears() {
        use darknamer_core::LegacyText;

        let parent = LegacyText::from(r"C:\work");
        let current_a = LegacyText::from("a.txt");
        let current_b = LegacyText::from("b.txt");
        let proposed_a = LegacyText::from("first.txt");
        let mut proposed_b = LegacyText::from("second.txt");
        let mut cache = PreviewIssueCache::default();
        cache.refresh_by(
            [
                test_row_input(&parent, &current_a, &proposed_a, false),
                test_row_input(&parent, &current_b, &proposed_b, false),
            ],
            preview_test_destination_key,
        );
        let ordinary = [0, 1].map(|row| {
            LegacyText::from(preview_status_label(
                cache.issue(row),
                PlannedChangeKind::Rename,
            ))
        });

        proposed_b = proposed_a.clone();
        cache.refresh_by(
            [
                test_row_input(&parent, &current_a, &proposed_a, false),
                test_row_input(&parent, &current_b, &proposed_b, false),
            ],
            preview_test_destination_key,
        );
        let introduced = preview_status_delta_rows(
            ordinary.iter(),
            [0, 1].map(|row| (cache.issue(row), PlannedChangeKind::Rename)),
        );
        assert_eq!(introduced.as_deref(), Some([0, 1].as_slice()));

        let collision = [0, 1].map(|row| {
            LegacyText::from(preview_status_label(
                cache.issue(row),
                PlannedChangeKind::Rename,
            ))
        });
        proposed_b = LegacyText::from("second.txt");
        cache.refresh_by(
            [
                test_row_input(&parent, &current_a, &proposed_a, false),
                test_row_input(&parent, &current_b, &proposed_b, false),
            ],
            preview_test_destination_key,
        );
        let removed = preview_status_delta_rows(
            collision.iter(),
            [0, 1].map(|row| (cache.issue(row), PlannedChangeKind::Rename)),
        );
        assert_eq!(removed.as_deref(), Some([0, 1].as_slice()));
    }

    #[test]
    fn ten_thousand_row_preview_validation_derives_one_key_per_row_and_exact_counts() {
        use std::cell::Cell;

        use darknamer_core::LegacyText;

        let parent = LegacyText::from(r"C:\work");
        let mut names = (0..9_996)
            .map(|row| {
                let name = LegacyText::from(format!("item-{row}.txt"));
                (name.clone(), name)
            })
            .collect::<Vec<_>>();
        names.extend([
            (LegacyText::from("a.txt"), LegacyText::from("collision.txt")),
            (LegacyText::from("b.txt"), LegacyText::from("collision.txt")),
            (LegacyText::from("c.txt"), LegacyText::from("bad?.txt")),
            (LegacyText::from("d.txt"), LegacyText::from(".txt")),
        ]);
        let calls = Cell::new(0_usize);
        let mut cache = PreviewIssueCache::default();

        cache.refresh_by(
            names
                .iter()
                .map(|(current, proposed)| test_row_input(&parent, current, proposed, false)),
            |destination_parent, destination_leaf| {
                calls.set(calls.get().saturating_add(1));
                preview_test_destination_key(destination_parent, destination_leaf)
            },
        );

        assert_eq!(calls.get(), 10_000);
        assert_eq!(cache.rows.len(), 10_000);
        assert_eq!(cache.warning_rows, 1);
        assert_eq!(cache.invalid_name_rows, 1);
        assert_eq!(cache.duplicate_destination_rows, 2);
        assert_eq!(cache.blocker_rows, 3);
    }

    #[test]
    #[ignore = "manual release-mode measurement; reports duration without a CI threshold"]
    fn measure_ten_thousand_row_preview_validation_duration() {
        use darknamer_core::LegacyText;

        let parent = LegacyText::from(r"C:\work");
        let names = (0..10_000)
            .map(|row| {
                let name = LegacyText::from(format!("item-{row}.txt"));
                (name.clone(), name)
            })
            .collect::<Vec<_>>();
        let mut cache = PreviewIssueCache::default();
        let started = std::time::Instant::now();
        cache.refresh_by(
            names
                .iter()
                .map(|(current, proposed)| test_row_input(&parent, current, proposed, false)),
            preview_test_destination_key,
        );
        let elapsed = started.elapsed();

        eprintln!("10,000-row preview validation: {elapsed:?}");
        assert_eq!(cache.rows.len(), 10_000);
    }

    #[test]
    fn preview_issues_block_a_changed_name_that_occupies_an_unchanged_destination() {
        use darknamer_core::LegacyText;

        let parent = LegacyText::from(r"C:\work");
        let current_a = LegacyText::from("a.txt");
        let current_b = LegacyText::from("b.txt");
        let proposed_b = LegacyText::from("b.txt");
        let mut cache = PreviewIssueCache::default();

        cache.refresh_by(
            [
                test_row_input(&parent, &current_a, &proposed_b, false),
                test_row_input(&parent, &current_b, &current_b, false),
            ],
            preview_test_destination_key,
        );

        assert_eq!(cache.issue(0), PreviewRowIssue::DuplicateDestination);
        assert_eq!(cache.issue(1), PreviewRowIssue::None);
        assert_eq!(cache.blocker_rows().as_ref(), &[0]);
        assert_eq!(
            cache.blocker_explanation(),
            Some(
                "둘 이상의 항목이 같은 대상 경로를 사용합니다. 표시된 행의 이름이나 대상 위치를 수정해 주세요."
            )
        );
    }

    #[test]
    fn preview_issues_preserve_chains_swaps_cross_parent_names_and_case_only_renames() {
        use darknamer_core::LegacyText;

        let parent = LegacyText::from(r"C:\work");
        let other_parent = LegacyText::from(r"C:\other");
        let a = LegacyText::from("a.txt");
        let upper_a = LegacyText::from("A.txt");
        let b = LegacyText::from("b.txt");
        let c = LegacyText::from("c.txt");
        let d = LegacyText::from("d.txt");
        let same = LegacyText::from("same.txt");
        let mut cache = PreviewIssueCache::default();

        cache.refresh_by(
            [
                test_row_input(&parent, &a, &b, false),
                test_row_input(&parent, &b, &c, false),
                test_row_input(&parent, &c, &d, false),
            ],
            preview_test_destination_key,
        );
        assert!(!cache.has_blocker(), "a rename chain remains schedulable");

        cache.refresh_by(
            [
                test_row_input(&parent, &a, &b, false),
                test_row_input(&parent, &b, &a, false),
            ],
            preview_test_destination_key,
        );
        assert!(!cache.has_blocker(), "a swap remains schedulable");

        cache.refresh_by(
            [
                test_row_input(&parent, &a, &same, false),
                test_row_input(&other_parent, &b, &same, false),
            ],
            preview_test_destination_key,
        );
        assert!(
            !cache.has_blocker(),
            "same names in different parents are valid"
        );

        cache.refresh_by(
            [test_row_input(&parent, &a, &upper_a, false)],
            preview_test_destination_key,
        );
        assert!(!cache.has_blocker(), "a case-only rename remains valid");
    }

    #[test]
    fn preview_issues_block_invalid_changed_windows_leaf_names() {
        use darknamer_core::{LegacyText, WindowsLeafNameError};

        let parent = LegacyText::from(r"C:\work");
        let current_a = LegacyText::from("a.txt");
        let current_b = LegacyText::from("b.txt");
        let current_c = LegacyText::from("c.txt");
        let empty = LegacyText::from("");
        let reserved = LegacyText::from("CON.txt");
        let forbidden = LegacyText::from("bad?.txt");
        let mut cache = PreviewIssueCache::default();

        cache.refresh_by(
            [
                test_row_input(&parent, &current_a, &empty, false),
                test_row_input(&parent, &current_b, &reserved, false),
                test_row_input(&parent, &current_c, &forbidden, false),
            ],
            preview_test_destination_key,
        );

        assert_eq!(
            cache.issue(0),
            PreviewRowIssue::InvalidName(WindowsLeafNameError::Empty)
        );
        assert_eq!(
            cache.issue(1),
            PreviewRowIssue::InvalidName(WindowsLeafNameError::ReservedDeviceName)
        );
        assert_eq!(
            cache.issue(2),
            PreviewRowIssue::InvalidName(WindowsLeafNameError::InvalidCharacter)
        );
        assert_eq!(cache.blocker_rows().as_ref(), &[0, 1, 2]);
        assert_eq!(
            cache.notice().as_deref(),
            Some("잘못된 대상 이름 3개 · 변경 적용이 차단되었습니다.")
        );
        assert_eq!(
            cache.blocker_explanation(),
            Some(
                "Windows에서 사용할 수 없는 대상 이름이 있습니다. 표시된 행의 이름을 Windows 이름 규칙에 맞게 수정해 주세요."
            )
        );

        let trailing = LegacyText::from("trailing.");
        cache.refresh_by(
            [test_row_input(&parent, &current_a, &trailing, false)],
            preview_test_destination_key,
        );
        assert_eq!(
            cache.issue(0),
            PreviewRowIssue::InvalidName(WindowsLeafNameError::TrailingDotOrSpace)
        );
        assert_eq!(
            windows_leaf_name_error_message(WindowsLeafNameError::TrailingDotOrSpace),
            "점 또는 공백으로 끝남"
        );
    }

    #[test]
    fn preview_issues_keep_valid_dotfile_boundaries_as_warnings_or_collisions() {
        use darknamer_core::LegacyText;

        let parent = LegacyText::from(r"C:\work");
        let current_a = LegacyText::from("a.jpg");
        let current_b = LegacyText::from("b.jpg");
        let dot_jpg = LegacyText::from(".jpg");
        let dot_env = LegacyText::from(".env");
        let mut cache = PreviewIssueCache::default();

        cache.refresh_by(
            [test_row_input(&parent, &current_a, &dot_jpg, false)],
            preview_test_destination_key,
        );
        assert_eq!(cache.issue(0), PreviewRowIssue::EmptyStem);
        assert!(!cache.has_blocker());

        cache.refresh_by(
            [
                test_row_input(&parent, &current_a, &dot_jpg, false),
                test_row_input(&parent, &current_b, &dot_jpg, false),
            ],
            preview_test_destination_key,
        );
        assert_eq!(cache.issue(0), PreviewRowIssue::DuplicateDestination);
        assert_eq!(cache.issue(1), PreviewRowIssue::DuplicateDestination);

        cache.refresh_by(
            [test_row_input(&parent, &dot_env, &dot_env, false)],
            preview_test_destination_key,
        );
        assert_eq!(cache.issue(0), PreviewRowIssue::None);
        assert_eq!(cache.notice(), None);
    }

    #[test]
    fn preview_issues_aggregate_invalid_duplicate_and_warning_counts_in_priority_order() {
        use darknamer_core::LegacyText;

        let parent = LegacyText::from(r"C:\work");
        let invalid_current = LegacyText::from("invalid.txt");
        let duplicate_current_a = LegacyText::from("a.txt");
        let duplicate_current_b = LegacyText::from("b.txt");
        let warning_current = LegacyText::from("photo.png");
        let empty = LegacyText::from("");
        let duplicate = LegacyText::from("same.txt");
        let warning = LegacyText::from(".png");
        let mut cache = PreviewIssueCache::default();

        cache.refresh_by(
            [
                test_row_input(&parent, &invalid_current, &empty, false),
                test_row_input(&parent, &duplicate_current_a, &duplicate, false),
                test_row_input(&parent, &duplicate_current_b, &duplicate, false),
                test_row_input(&parent, &warning_current, &warning, false),
            ],
            preview_test_destination_key,
        );

        assert_eq!(cache.blocker_rows().as_ref(), &[0, 1, 2]);
        assert_eq!(
            cache.notice().as_deref(),
            Some(
                "잘못된 대상 이름 1개 · 대상 경로 충돌 2개 · 이름 본체가 비어 있는 항목 1개 · 변경 적용이 차단되었습니다."
            )
        );
        assert_eq!(
            cache.blocker_explanation(),
            Some(
                "Windows에서 사용할 수 없는 대상 이름과 대상 경로 충돌이 있습니다. 표시된 행의 이름이나 대상 위치를 수정해 주세요."
            )
        );
    }

    #[test]
    fn remap_sort_matches_full_refresh_and_rejects_invalid_permutations() {
        let parent = LegacyText::from(r"C:\work");
        let a = LegacyText::from("a.txt");
        let b = LegacyText::from("b.txt");
        let c = LegacyText::from("c.txt");
        let d = LegacyText::from("d.txt");
        let empty = LegacyText::from("");
        let dup = LegacyText::from("same.txt");
        let rows = [
            test_row_input(&parent, &a, &empty, false),
            test_row_input(&parent, &b, &dup, false),
            test_row_input(&parent, &c, &dup, false),
            test_row_input(&parent, &d, &d, false),
        ];

        let mut remapped = PreviewIssueCache::default();
        remapped.refresh_by(rows, preview_test_destination_key);
        assert!(!remapped.remap_sort(&[0, 0, 1, 2]));
        assert!(!remapped.remap_sort(&[0, 1, 2]));

        let order = [3, 1, 0, 2];
        assert!(remapped.remap_sort(&order));
        let reordered = order.map(|index| rows[index]);
        let mut rebuilt = PreviewIssueCache::default();
        rebuilt.refresh_by(reordered, preview_test_destination_key);
        assert_eq!(remapped, rebuilt);

        let update = remapped.refresh_one_by(
            4,
            1,
            test_row_input(&parent, &b, &b, false),
            preview_test_destination_key,
        );
        assert!(update.is_some());
        let mut updated_rows = reordered;
        updated_rows[1] = test_row_input(&parent, &b, &b, false);
        let mut full = PreviewIssueCache::default();
        full.refresh_by(updated_rows, preview_test_destination_key);
        assert_eq!(remapped, full);
    }
}
