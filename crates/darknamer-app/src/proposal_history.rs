#![forbid(unsafe_code)]

//! Bounded sparse-diff proposal history for in-memory Undo/Redo (`Ctrl+Z`/`Ctrl+Y`).
//!
//! This module records only in-memory proposal changes (proposed names and
//! proposed destination parents). It never authorizes or reverses filesystem
//! renames or moves.

use darknamer_core::{
    DestinationParentMutationError, LegacyList, LegacyListItem, LegacyText, ProposalMutationError,
};
use std::collections::{HashSet, VecDeque};
use std::sync::Arc;

/// Maximum number of retained undo/redo steps across the history stack.
pub(crate) const MAX_PROPOSAL_HISTORY_STEPS: usize = 12;
/// Maximum retained UTF-16 code units across both undo and redo stacks (4 MiB).
pub(crate) const MAX_PROPOSAL_HISTORY_UTF16_UNITS: usize = 2 * 1024 * 1024;
/// Maximum retained sparse row deltas across both undo and redo stacks.
pub(crate) const MAX_PROPOSAL_HISTORY_DELTAS: usize = 200_000;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct NameDelta {
    pub(crate) row: u32,
    pub(crate) before: LegacyText,
    pub(crate) after: LegacyText,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct DestinationDelta {
    pub(crate) row: u32,
    pub(crate) before: Arc<LegacyText>,
    pub(crate) after: Arc<LegacyText>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum ProposalDelta {
    Names(Box<[NameDelta]>),
    Destinations(Box<[DestinationDelta]>),
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct ProposalHistoryEntry {
    delta: ProposalDelta,
    utf16_units: usize,
    delta_count: usize,
}

/// Error reported when a stored proposal delta cannot be replayed on the model.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum HistoryApplyError {
    Proposal(ProposalMutationError),
    Destination(DestinationParentMutationError),
    Stale,
}

/// Outcome of one in-memory proposal Undo or Redo step.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum HistoryStepOutcome {
    Empty,
    AppliedNames(Box<[usize]>),
    AppliedDestinations(Box<[usize]>),
    Rejected(HistoryApplyError),
}

/// Captures a bounded transient snapshot of proposed names before a bulk transform.
///
/// Returns `None` when the model exceeds the sparse-diff memory budget so callers
/// avoid large transient allocations and clear history on mutation instead.
#[must_use]
pub(crate) fn snapshot_proposed_names_for_history(model: &LegacyList) -> Option<Vec<LegacyText>> {
    if model.len() > MAX_PROPOSAL_HISTORY_DELTAS
        || model.proposed_name_utf16_units() > MAX_PROPOSAL_HISTORY_UTF16_UNITS
    {
        return None;
    }
    Some(
        model
            .items()
            .iter()
            .map(|item| item.proposed_name().clone())
            .collect(),
    )
}

/// Captures cheap `Arc` clones of destination parents before a destination-folder edit.
#[must_use]
pub(crate) fn snapshot_destination_parents_for_history(
    model: &LegacyList,
) -> Option<Vec<Arc<LegacyText>>> {
    if model.len() > MAX_PROPOSAL_HISTORY_DELTAS {
        return None;
    }
    Some(
        model
            .items()
            .iter()
            .map(LegacyListItem::shared_destination_parent)
            .collect(),
    )
}

/// Strictly bounded sparse-diff history for proposal-only Undo and Redo.
#[derive(Debug, Default)]
pub(crate) struct ProposalHistory {
    undo: VecDeque<ProposalHistoryEntry>,
    redo: Vec<ProposalHistoryEntry>,
    retained_utf16_units: usize,
    retained_deltas: usize,
}

impl ProposalHistory {
    #[must_use]
    pub(crate) fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    #[must_use]
    pub(crate) fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    #[cfg(test)]
    #[must_use]
    pub(crate) fn undo_len(&self) -> usize {
        self.undo.len()
    }

    #[cfg(test)]
    #[must_use]
    pub(crate) fn redo_len(&self) -> usize {
        self.redo.len()
    }

    #[cfg(test)]
    #[must_use]
    pub(crate) const fn retained_utf16_units(&self) -> usize {
        self.retained_utf16_units
    }

    #[cfg(test)]
    #[must_use]
    pub(crate) const fn retained_deltas(&self) -> usize {
        self.retained_deltas
    }

    /// Clears all retained proposal history, releasing every delta allocation.
    pub(crate) fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
        self.retained_utf16_units = 0;
        self.retained_deltas = 0;
    }

    /// Records a single-row proposed-name change.
    pub(crate) fn record_single_name_change(
        &mut self,
        row: usize,
        before: LegacyText,
        after: LegacyText,
    ) -> bool {
        if before == after {
            return false;
        }
        let Ok(row) = u32::try_from(row) else {
            self.clear();
            return false;
        };
        self.record_name_deltas(vec![NameDelta { row, before, after }])
    }

    /// Records only the rows in `changed` from a prior name snapshot and current model.
    pub(crate) fn record_changed_names(
        &mut self,
        before_snapshot: Option<Vec<LegacyText>>,
        model: &LegacyList,
        changed: &[usize],
    ) -> bool {
        if changed.is_empty() {
            return false;
        }
        let Some(mut before_snapshot) = before_snapshot else {
            self.clear();
            return false;
        };
        let mut deltas = Vec::with_capacity(changed.len());
        for &row in changed {
            let (Ok(row_u32), Some(before_slot), Some(item)) = (
                u32::try_from(row),
                before_snapshot.get_mut(row),
                model.items().get(row),
            ) else {
                self.clear();
                return false;
            };
            let before = std::mem::take(before_slot);
            let after = item.proposed_name().clone();
            if before != after {
                deltas.push(NameDelta {
                    row: row_u32,
                    before,
                    after,
                });
            }
        }
        self.record_name_deltas(deltas)
    }

    /// Records only the rows in `changed` from a prior destination-parent snapshot.
    pub(crate) fn record_changed_destinations(
        &mut self,
        before_snapshot: Option<Vec<Arc<LegacyText>>>,
        model: &LegacyList,
        changed: &[usize],
    ) -> bool {
        if changed.is_empty() {
            return false;
        }
        let Some(before_snapshot) = before_snapshot else {
            self.clear();
            return false;
        };
        let mut deltas = Vec::with_capacity(changed.len());
        for &row in changed {
            let (Ok(row_u32), Some(before), Some(item)) = (
                u32::try_from(row),
                before_snapshot.get(row),
                model.items().get(row),
            ) else {
                self.clear();
                return false;
            };
            let after = item.shared_destination_parent();
            if !Arc::ptr_eq(before, &after) && before.as_ref() != after.as_ref() {
                deltas.push(DestinationDelta {
                    row: row_u32,
                    before: Arc::clone(before),
                    after,
                });
            }
        }
        self.record_destination_deltas(deltas)
    }

    fn record_name_deltas(&mut self, deltas: Vec<NameDelta>) -> bool {
        if deltas.is_empty() {
            return false;
        }
        let mut utf16_units = 0_usize;
        for delta in &deltas {
            utf16_units = utf16_units
                .saturating_add(delta.before.len())
                .saturating_add(delta.after.len());
        }
        let delta_count = deltas.len();
        self.push_entry(ProposalHistoryEntry {
            delta: ProposalDelta::Names(deltas.into_boxed_slice()),
            utf16_units,
            delta_count,
        })
    }

    fn record_destination_deltas(&mut self, deltas: Vec<DestinationDelta>) -> bool {
        if deltas.is_empty() {
            return false;
        }
        // Count each distinct Arc<LegacyText> allocation once so unifying
        // thousands of rows to a shared folder uses its true heap footprint.
        let mut seen = HashSet::<usize>::new();
        let mut utf16_units = 0_usize;
        for delta in &deltas {
            let before_addr = Arc::as_ptr(&delta.before) as usize;
            if seen.insert(before_addr) {
                utf16_units = utf16_units.saturating_add(delta.before.len());
            }
            let after_addr = Arc::as_ptr(&delta.after) as usize;
            if seen.insert(after_addr) {
                utf16_units = utf16_units.saturating_add(delta.after.len());
            }
        }
        let delta_count = deltas.len();
        self.push_entry(ProposalHistoryEntry {
            delta: ProposalDelta::Destinations(deltas.into_boxed_slice()),
            utf16_units,
            delta_count,
        })
    }

    fn clear_redo(&mut self) {
        for entry in self.redo.drain(..) {
            self.retained_utf16_units = self.retained_utf16_units.saturating_sub(entry.utf16_units);
            self.retained_deltas = self.retained_deltas.saturating_sub(entry.delta_count);
        }
    }

    fn push_entry(&mut self, entry: ProposalHistoryEntry) -> bool {
        self.clear_redo();
        if entry.utf16_units > MAX_PROPOSAL_HISTORY_UTF16_UNITS
            || entry.delta_count > MAX_PROPOSAL_HISTORY_DELTAS
        {
            // Never leave a gap where Undo silently skips an unrecorded edit.
            self.clear();
            return false;
        }
        while self.undo.len() >= MAX_PROPOSAL_HISTORY_STEPS
            || self.retained_utf16_units.saturating_add(entry.utf16_units)
                > MAX_PROPOSAL_HISTORY_UTF16_UNITS
            || self.retained_deltas.saturating_add(entry.delta_count) > MAX_PROPOSAL_HISTORY_DELTAS
        {
            let Some(evicted) = self.undo.pop_front() else {
                break;
            };
            self.retained_utf16_units = self
                .retained_utf16_units
                .saturating_sub(evicted.utf16_units);
            self.retained_deltas = self.retained_deltas.saturating_sub(evicted.delta_count);
        }
        self.retained_utf16_units = self.retained_utf16_units.saturating_add(entry.utf16_units);
        self.retained_deltas = self.retained_deltas.saturating_add(entry.delta_count);
        self.undo.push_back(entry);
        true
    }

    /// Reverts the most recent in-memory proposal edit and pushes it onto redo.
    pub(crate) fn undo(&mut self, model: &mut LegacyList) -> HistoryStepOutcome {
        let Some(entry) = self.undo.back() else {
            return HistoryStepOutcome::Empty;
        };
        let outcome = apply_delta(model, &entry.delta, false);
        match outcome {
            HistoryStepOutcome::AppliedNames(_) | HistoryStepOutcome::AppliedDestinations(_) => {
                if let Some(entry) = self.undo.pop_back() {
                    self.redo.push(entry);
                }
            }
            HistoryStepOutcome::Rejected(HistoryApplyError::Stale) => self.clear(),
            HistoryStepOutcome::Empty | HistoryStepOutcome::Rejected(_) => {}
        }
        outcome
    }

    /// Reapplies the most recently undone in-memory proposal edit.
    pub(crate) fn redo(&mut self, model: &mut LegacyList) -> HistoryStepOutcome {
        let Some(entry) = self.redo.last() else {
            return HistoryStepOutcome::Empty;
        };
        let outcome = apply_delta(model, &entry.delta, true);
        match outcome {
            HistoryStepOutcome::AppliedNames(_) | HistoryStepOutcome::AppliedDestinations(_) => {
                if let Some(entry) = self.redo.pop() {
                    self.undo.push_back(entry);
                }
            }
            HistoryStepOutcome::Rejected(HistoryApplyError::Stale) => self.clear(),
            HistoryStepOutcome::Empty | HistoryStepOutcome::Rejected(_) => {}
        }
        outcome
    }
}

fn apply_delta(model: &mut LegacyList, delta: &ProposalDelta, forward: bool) -> HistoryStepOutcome {
    match delta {
        ProposalDelta::Names(deltas) => {
            let updates = deltas
                .iter()
                .map(|item| {
                    (
                        item.row as usize,
                        if forward { &item.after } else { &item.before },
                    )
                })
                .collect::<Vec<_>>();
            match model.apply_proposed_name_deltas(&updates) {
                Ok(Some(changed)) => HistoryStepOutcome::AppliedNames(changed),
                Ok(None) => HistoryStepOutcome::Rejected(HistoryApplyError::Stale),
                Err(error) => HistoryStepOutcome::Rejected(HistoryApplyError::Proposal(error)),
            }
        }
        ProposalDelta::Destinations(deltas) => {
            let updates = deltas
                .iter()
                .map(|item| {
                    (
                        item.row as usize,
                        if forward { &item.after } else { &item.before },
                    )
                })
                .collect::<Vec<_>>();
            match model.apply_destination_parent_deltas(&updates) {
                Ok(Some(changed)) => HistoryStepOutcome::AppliedDestinations(changed),
                Ok(None) => HistoryStepOutcome::Rejected(HistoryApplyError::Stale),
                Err(error) => HistoryStepOutcome::Rejected(HistoryApplyError::Destination(error)),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use darknamer_core::LegacyListItem;

    fn sample_list(count: usize) -> LegacyList {
        let mut list = LegacyList::new();
        let items = (0..count)
            .map(|index| {
                LegacyListItem::new(format!(r"C:\photos\img_{index:03}.jpg"), false, 0, 0, 0)
            })
            .collect::<Vec<_>>();
        assert_eq!(list.append_batch(items), Ok(count));
        list
    }

    #[test]
    fn multi_step_name_undo_and_redo_roundtrips_and_new_edit_clears_redo()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut list = sample_list(3);
        let mut history = ProposalHistory::default();

        let snap1 = snapshot_proposed_names_for_history(&list);
        let changed1 = list.prefix_complete_changed(&LegacyText::from("trip_"))?;
        assert!(history.record_changed_names(snap1, &list, &changed1));
        assert_eq!(
            list.items()[0].proposed_name(),
            &LegacyText::from("trip_img_000.jpg")
        );

        let before_manual = list.items()[1].proposed_name().clone();
        assert_eq!(list.manual_change_changed(1, "hero.jpg"), Ok(true));
        assert!(history.record_single_name_change(
            1,
            before_manual,
            list.items()[1].proposed_name().clone(),
        ));
        assert_eq!(history.undo_len(), 2);
        assert_eq!(history.redo_len(), 0);

        // Undo manual change touches only row 1.
        assert_eq!(
            history.undo(&mut list),
            HistoryStepOutcome::AppliedNames(vec![1].into_boxed_slice())
        );
        assert_eq!(
            list.items()[1].proposed_name(),
            &LegacyText::from("trip_img_001.jpg")
        );
        assert_eq!(history.undo_len(), 1);
        assert_eq!(history.redo_len(), 1);

        // Undo prefix touches all 3 rows.
        assert_eq!(
            history.undo(&mut list),
            HistoryStepOutcome::AppliedNames(vec![0, 1, 2].into_boxed_slice())
        );
        assert_eq!(
            list.items()[0].proposed_name(),
            &LegacyText::from("img_000.jpg")
        );
        assert!(!history.can_undo());
        assert!(history.can_redo());

        // Redo prefix restores trip_ prefix.
        assert_eq!(
            history.redo(&mut list),
            HistoryStepOutcome::AppliedNames(vec![0, 1, 2].into_boxed_slice())
        );
        assert_eq!(
            list.items()[2].proposed_name(),
            &LegacyText::from("trip_img_002.jpg")
        );

        // A new edit discards remaining redo branch.
        let snap3 = snapshot_proposed_names_for_history(&list);
        let changed3 = list.suffix_before_extension_changed(&LegacyText::from("_v2"))?;
        assert!(history.record_changed_names(snap3, &list, &changed3));
        assert!(!history.can_redo());
        assert_eq!(history.undo_len(), 2);
        Ok(())
    }

    #[test]
    fn destination_parent_unify_and_reset_undo_deduplicates_arc_budget()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut list = sample_list(100);
        let mut history = ProposalHistory::default();

        let snap = snapshot_destination_parents_for_history(&list);
        let target = LegacyText::from(r"D:\archive\2026");
        let changed = list.unify_destination_parent_changed(&target)?;
        assert_eq!(changed.len(), 100);
        assert!(history.record_changed_destinations(snap, &list, &changed));
        // Distinct Arc accounting counts the single shared target once (15 units)
        // alongside the 100 uninterned source Arcs (100 * 9 = 900 units).
        assert_eq!(history.retained_utf16_units(), 915);
        assert_eq!(history.retained_deltas(), 100);

        // Resetting destination parents interns identical source folders into one Arc.
        let reset_snap = snapshot_destination_parents_for_history(&list);
        let reset_changed = list.reset_destination_parents()?;
        assert_eq!(reset_changed.len(), 100);
        history.clear();
        assert!(history.record_changed_destinations(reset_snap, &list, &reset_changed));
        // Now both before (D:\archive\2026 = 15) and after (C:\photos = 9) are interned Arcs.
        assert_eq!(history.retained_utf16_units(), 24);
        assert_eq!(history.retained_deltas(), 100);

        assert_eq!(
            history.undo(&mut list),
            HistoryStepOutcome::AppliedDestinations(
                (0..100).collect::<Vec<_>>().into_boxed_slice()
            )
        );
        assert_eq!(list.items()[0].destination_parent(), &target);

        assert_eq!(
            history.redo(&mut list),
            HistoryStepOutcome::AppliedDestinations(
                (0..100).collect::<Vec<_>>().into_boxed_slice()
            )
        );
        assert_eq!(
            list.items()[99].destination_parent(),
            &LegacyText::from(r"C:\photos")
        );
        Ok(())
    }

    #[test]
    fn step_cap_evicts_oldest_entries_cleanly() {
        let mut list = sample_list(1);
        let mut history = ProposalHistory::default();
        for step in 0..(MAX_PROPOSAL_HISTORY_STEPS + 5) {
            let before = list.items()[0].proposed_name().clone();
            let after = LegacyText::from(format!("step_{step}.jpg"));
            assert_eq!(list.manual_change_changed(0, after.clone()), Ok(true));
            assert!(history.record_single_name_change(0, before, after));
        }
        assert_eq!(history.undo_len(), MAX_PROPOSAL_HISTORY_STEPS);
        assert!(history.retained_deltas() <= MAX_PROPOSAL_HISTORY_STEPS);
    }

    #[test]
    fn oversized_entry_clears_history_instead_of_leaving_a_gap() {
        let mut list = sample_list(1);
        let mut history = ProposalHistory::default();
        let before = list.items()[0].proposed_name().clone();
        assert_eq!(list.manual_change_changed(0, "ok.jpg"), Ok(true));
        assert!(history.record_single_name_change(0, before, LegacyText::from("ok.jpg")));
        assert!(history.can_undo());

        // Passing None snapshot simulates an over-budget bulk mutation.
        assert!(!history.record_changed_names(None, &list, &[0]));
        assert!(!history.can_undo());
        assert!(!history.can_redo());
        assert_eq!(history.retained_utf16_units(), 0);
        assert_eq!(history.retained_deltas(), 0);
    }

    #[test]
    fn stale_history_after_row_removal_rejects_and_clears_without_mutating_model() {
        let mut list = sample_list(3);
        let mut history = ProposalHistory::default();
        let before = list.items()[2].proposed_name().clone();
        assert_eq!(list.manual_change_changed(2, "last.jpg"), Ok(true));
        assert!(history.record_single_name_change(2, before, LegacyText::from("last.jpg")));

        // Remove row 2 without clearing history to verify defensive stale rejection.
        assert_eq!(list.remove_rows(&[2]), 1);
        let snapshot = list.clone();
        assert_eq!(
            history.undo(&mut list),
            HistoryStepOutcome::Rejected(HistoryApplyError::Stale)
        );
        assert_eq!(list, snapshot);
        assert!(!history.can_undo());
    }
}
