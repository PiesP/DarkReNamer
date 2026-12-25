use std::collections::{BTreeSet, HashMap};

use darknamer_core::LegacyText;

use super::model::PlanRow;
#[cfg(test)]
use super::ports::path_leaf;
use super::{
    BackendError, EntryId, EntryIdentity, EntryKind, MoveScope, PathKey, RenameBackend, RenamePlan,
};

/// Maximum temporary-name probes for one cycle pivot.
pub const MAX_TEMP_CANDIDATES: usize = 32;

/// Whether a primitive step enters or leaves a temporary endpoint.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TemporaryPhase {
    /// Direct source-to-final-destination move.
    None,
    /// Source-to-temporary move opening a cycle.
    IntoTemporary,
    /// Temporary-to-final move closing a cycle.
    FromTemporary,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct ScheduleStep {
    pub entry: EntryId,
    pub source: LegacyText,
    pub destination: LegacyText,
    pub identity: EntryIdentity,
    pub source_parent: EntryIdentity,
    pub destination_parent: EntryIdentity,
    pub kind: EntryKind,
    pub scope: MoveScope,
    pub temporary_phase: TemporaryPhase,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum ScheduleError {
    Cancelled,
    Invalid,
    Backend(BackendError),
    StaleParent(EntryId),
    TemporaryExhausted(EntryId),
}

#[cfg(test)]
pub(super) fn build_schedule(
    plan: &RenamePlan,
    backend: &mut dyn RenameBackend,
) -> Result<Vec<ScheduleStep>, ScheduleError> {
    build_schedule_cancellable(plan, backend, &|| false)
}

pub(super) fn build_schedule_cancellable(
    plan: &RenamePlan,
    backend: &mut dyn RenameBackend,
    cancellation_requested: &dyn Fn() -> bool,
) -> Result<Vec<ScheduleStep>, ScheduleError> {
    let mut reserved: Option<BTreeSet<PathKey>> = None;
    let mut source_owners = HashMap::with_capacity(plan.entries.len());
    for (index, entry) in plan.entries.iter().enumerate() {
        check_cancelled(cancellation_requested)?;
        if source_owners
            .insert(&entry.source_entry_key, index)
            .is_some()
        {
            return Err(ScheduleError::Invalid);
        }
    }
    let mut dependencies = vec![None; plan.entries.len()];
    let mut predecessors = vec![None; plan.entries.len()];
    for (index, entry) in plan.entries.iter().enumerate() {
        check_cancelled(cancellation_requested)?;
        let Some(owner) = source_owners.get(&entry.destination_entry_key).copied() else {
            continue;
        };
        dependencies[index] = Some(owner);
        if predecessors[owner].replace(index).is_some() {
            return Err(ScheduleError::Invalid);
        }
    }
    let mut pending = vec![true; plan.entries.len()];
    let mut remaining = pending.len();
    let mut next_pivot = 0_usize;
    let mut ready = BTreeSet::new();
    for (index, dependency) in dependencies.iter().enumerate() {
        check_cancelled(cancellation_requested)?;
        if dependency.is_none() {
            ready.insert(index);
        }
    }
    let mut schedule = Vec::with_capacity(plan.entries.len().saturating_mul(2));

    while remaining > 0 {
        check_cancelled(cancellation_requested)?;
        if let Some(index) = ready.pop_first() {
            if !pending[index] {
                return Err(ScheduleError::Invalid);
            }
            schedule.push(direct_step(&plan.entries[index], plan.scope)?);
            pending[index] = false;
            remaining -= 1;
            if let Some(predecessor) = predecessors[index]
                && pending[predecessor]
            {
                ready.insert(predecessor);
            }
            continue;
        }

        while next_pivot < pending.len() && !pending[next_pivot] {
            next_pivot += 1;
        }
        let pivot = if next_pivot < pending.len() {
            next_pivot
        } else {
            return Err(ScheduleError::Invalid);
        };
        let pivot_entry = &plan.entries[pivot];
        let temporary = unique_temporary_path(
            plan,
            pivot_entry,
            backend,
            &mut reserved,
            cancellation_requested,
        )?;
        let identity = source_identity(pivot_entry)?;
        schedule.push(ScheduleStep {
            entry: pivot_entry.id,
            source: pivot_entry.source.clone(),
            destination: temporary.clone(),
            identity,
            source_parent: pivot_entry.source_snapshot.parent,
            destination_parent: pivot_entry.source_snapshot.parent,
            kind: pivot_entry.kind,
            scope: plan.scope,
            temporary_phase: TemporaryPhase::IntoTemporary,
        });

        let mut freed = pivot;
        while let Some(index) = predecessors[freed] {
            check_cancelled(cancellation_requested)?;
            if index == pivot {
                break;
            }
            if !pending[index] {
                return Err(ScheduleError::Invalid);
            }
            schedule.push(direct_step(&plan.entries[index], plan.scope)?);
            freed = index;
            pending[index] = false;
            remaining -= 1;
        }

        schedule.push(ScheduleStep {
            entry: pivot_entry.id,
            source: temporary,
            destination: pivot_entry.destination.clone(),
            identity,
            source_parent: pivot_entry.source_snapshot.parent,
            destination_parent: pivot_entry.destination_snapshot.parent,
            kind: pivot_entry.kind,
            scope: plan.scope,
            temporary_phase: TemporaryPhase::FromTemporary,
        });
        pending[pivot] = false;
        remaining -= 1;
    }

    Ok(schedule)
}

fn direct_step(entry: &PlanRow, scope: MoveScope) -> Result<ScheduleStep, ScheduleError> {
    Ok(ScheduleStep {
        entry: entry.id,
        source: entry.source.clone(),
        destination: entry.destination.clone(),
        identity: source_identity(entry)?,
        source_parent: entry.source_snapshot.parent,
        destination_parent: entry.destination_snapshot.parent,
        kind: entry.kind,
        scope,
        temporary_phase: TemporaryPhase::None,
    })
}

fn source_identity(entry: &PlanRow) -> Result<EntryIdentity, ScheduleError> {
    entry
        .source_snapshot
        .entry
        .map(|source| source.identity)
        .ok_or(ScheduleError::Invalid)
}

fn unique_temporary_path(
    plan: &RenamePlan,
    pivot: &PlanRow,
    backend: &mut dyn RenameBackend,
    reserved: &mut Option<BTreeSet<PathKey>>,
    cancellation_requested: &dyn Fn() -> bool,
) -> Result<LegacyText, ScheduleError> {
    check_cancelled(cancellation_requested)?;
    let reserved = match reserved {
        Some(set) => set,
        slot @ None => {
            let mut set = BTreeSet::new();
            for entry in &plan.entries {
                check_cancelled(cancellation_requested)?;
                set.insert(entry.source_entry_key.clone());
            }
            for entry in &plan.entries {
                check_cancelled(cancellation_requested)?;
                set.insert(entry.destination_entry_key.clone());
            }
            slot.insert(set)
        }
    };
    let nonce = backend
        .next_transaction_nonce()
        .map_err(ScheduleError::Backend)?;
    let parent = parent_units(pivot.source.units());
    for ordinal in 0..MAX_TEMP_CANDIDATES {
        check_cancelled(cancellation_requested)?;
        let leaf = format!(
            ".__darknamer_{:016x}_{nonce:032x}_{:08x}_{ordinal:02x}.tmp",
            plan.id.value(),
            pivot.id.value()
        );
        let leaf = LegacyText::from(leaf);
        let mut units = Vec::with_capacity(parent.len() + 1 + leaf.len());
        units.extend_from_slice(parent);
        units.push(b'\\' as u16);
        units.extend_from_slice(leaf.units());
        let path = LegacyText::from_units(units);
        let key = backend
            .planned_entry_key(pivot.source_snapshot.parent, &leaf)
            .map_err(ScheduleError::Backend)?;
        if reserved.contains(&key) {
            continue;
        }
        let snapshot = backend.observe(&path).map_err(ScheduleError::Backend)?;
        if snapshot.parent != pivot.source_snapshot.parent {
            return Err(ScheduleError::StaleParent(pivot.id));
        }
        if snapshot.entry.is_none() {
            reserved.insert(key);
            return Ok(path);
        }
    }
    Err(ScheduleError::TemporaryExhausted(pivot.id))
}

fn check_cancelled(cancellation_requested: &dyn Fn() -> bool) -> Result<(), ScheduleError> {
    if cancellation_requested() {
        Err(ScheduleError::Cancelled)
    } else {
        Ok(())
    }
}

fn parent_units(path: &[u16]) -> &[u16] {
    path.iter()
        .rposition(|unit| *unit == b'\\' as u16 || *unit == b'/' as u16)
        .map_or(&[], |index| &path[..index])
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::rename::{EntryKind, MemoryBackend, ModelRevision, MoveScope, PlanId};

    fn build_plan(
        backend: &MemoryBackend,
        paths: impl IntoIterator<Item = (u32, String, String)>,
    ) -> Result<RenamePlan, BackendError> {
        let entries = paths
            .into_iter()
            .map(|(id, source, destination)| {
                let source = LegacyText::from(source);
                let destination = LegacyText::from(destination);
                let source_snapshot = backend.observe(&source)?;
                let destination_snapshot = backend.observe(&destination)?;
                Ok(PlanRow {
                    id: EntryId::new(id),
                    source_entry_key: backend
                        .planned_entry_key(source_snapshot.parent, &path_leaf(&source))?,
                    destination_entry_key: backend
                        .planned_entry_key(destination_snapshot.parent, &path_leaf(&destination))?,
                    source_snapshot,
                    destination_snapshot,
                    source,
                    destination,
                    kind: EntryKind::File,
                })
            })
            .collect::<Result<Vec<_>, BackendError>>()?;
        Ok(RenamePlan {
            id: PlanId::from_fingerprint(1),
            revision: ModelRevision::new(1),
            entries: entries.into_boxed_slice(),
            scope: MoveScope::SameParent,
        })
    }

    #[test]
    fn small_rename_graphs_replay_without_overwriting_an_entry()
    -> Result<(), Box<dyn std::error::Error>> {
        const PATHS: [&str; 5] = [
            r"C:\work\a.txt",
            r"C:\work\b.txt",
            r"C:\work\c.txt",
            r"C:\work\d.txt",
            r"C:\work\spare.txt",
        ];
        let paths = PATHS.map(LegacyText::from);
        let sources = [0_u32, 1, 2, 3]
            .map(|id| (EntryId::new(id), EntryIdentity::new(1, u128::from(id) + 1)));
        let mut backend = MemoryBackend::new();
        let mut initial = BTreeMap::new();
        for (index, (entry, identity)) in sources.into_iter().enumerate() {
            backend = backend.with_file_identity(PATHS[index], identity);
            initial.insert(paths[index].clone(), (entry, identity));
        }

        let mut checked = 0;
        for mut assignment in 0..PATHS.len().pow(4) {
            let destinations: [usize; 4] = std::array::from_fn(|_| {
                let destination = assignment % PATHS.len();
                assignment /= PATHS.len();
                destination
            });
            if destinations
                .iter()
                .enumerate()
                .any(|(source, &destination)| {
                    source == destination || destinations[..source].contains(&destination)
                })
            {
                continue;
            }

            let plan = build_plan(
                &backend,
                destinations
                    .iter()
                    .enumerate()
                    .map(|(source, &destination)| {
                        (
                            sources[source].0.value(),
                            PATHS[source].to_owned(),
                            PATHS[destination].to_owned(),
                        )
                    }),
            )?;
            let schedule = build_schedule(&plan, &mut backend.clone()).map_err(|error| {
                std::io::Error::other(format!("schedule failed for {destinations:?}: {error:?}"))
            })?;
            let mut occupied = initial.clone();
            for step in schedule {
                let route = (&step.source, &step.destination);
                assert_eq!(
                    occupied.remove(&step.source),
                    Some((step.entry, step.identity)),
                    "source identity for {destinations:?}: {route:?}"
                );
                assert_eq!(
                    occupied.insert(step.destination.clone(), (step.entry, step.identity)),
                    None,
                    "destination occupied for {destinations:?}: {route:?}"
                );
            }
            let expected = destinations
                .into_iter()
                .zip(sources)
                .map(|(destination, entry)| (paths[destination].clone(), entry))
                .collect();
            assert_eq!(occupied, expected, "final entries for {destinations:?}");
            checked += 1;
        }
        assert_eq!(checked, 53);
        Ok(())
    }

    #[test]
    fn ten_thousand_independent_entries_keep_input_order() -> Result<(), Box<dyn std::error::Error>>
    {
        const COUNT: usize = 10_000;
        let mut backend = MemoryBackend::new();
        let mut paths = Vec::with_capacity(COUNT);
        for index in 0..COUNT {
            let source = format!("C:\\work\\source-{index:05}.txt");
            let destination = format!("C:\\work\\target-{index:05}.txt");
            backend = backend.with_file(source.clone(), index as u128 + 1);
            paths.push((index as u32, source, destination));
        }
        let plan = build_plan(&backend, paths)?;

        let schedule = build_schedule(&plan, &mut backend)
            .map_err(|error| std::io::Error::other(format!("schedule failed: {error:?}")))?;

        assert_eq!(schedule.len(), COUNT);
        assert!(
            schedule
                .iter()
                .enumerate()
                .all(|(index, step)| step.entry == EntryId::new(index as u32))
        );
        Ok(())
    }

    #[test]
    fn ten_thousand_entry_chain_runs_in_reverse_dependency_order()
    -> Result<(), Box<dyn std::error::Error>> {
        const COUNT: usize = 10_000;
        let mut backend = MemoryBackend::new();
        let mut paths = Vec::with_capacity(COUNT);
        for index in 0..COUNT {
            let source = format!("C:\\work\\node-{index:05}.txt");
            let destination = if index + 1 == COUNT {
                "C:\\work\\final.txt".to_owned()
            } else {
                format!("C:\\work\\node-{:05}.txt", index + 1)
            };
            backend = backend.with_file(source.clone(), index as u128 + 1);
            paths.push((index as u32, source, destination));
        }
        let plan = build_plan(&backend, paths)?;

        let schedule = build_schedule(&plan, &mut backend)
            .map_err(|error| std::io::Error::other(format!("schedule failed: {error:?}")))?;

        assert_eq!(schedule.len(), COUNT);
        assert!(schedule.iter().enumerate().all(|(index, step)| {
            step.entry == EntryId::new(u32::try_from(COUNT - index - 1).unwrap_or_default())
        }));
        Ok(())
    }

    #[test]
    fn separate_cycles_each_use_one_temporary_hop() -> Result<(), Box<dyn std::error::Error>> {
        let mut backend = MemoryBackend::new()
            .with_file("C:\\work\\a.txt", 1)
            .with_file("C:\\work\\b.txt", 2)
            .with_file("C:\\work\\c.txt", 3)
            .with_file("C:\\work\\d.txt", 4);
        let plan = build_plan(
            &backend,
            [
                (
                    0,
                    "C:\\work\\a.txt".to_owned(),
                    "C:\\work\\b.txt".to_owned(),
                ),
                (
                    1,
                    "C:\\work\\b.txt".to_owned(),
                    "C:\\work\\a.txt".to_owned(),
                ),
                (
                    2,
                    "C:\\work\\c.txt".to_owned(),
                    "C:\\work\\d.txt".to_owned(),
                ),
                (
                    3,
                    "C:\\work\\d.txt".to_owned(),
                    "C:\\work\\c.txt".to_owned(),
                ),
            ],
        )?;

        let schedule = build_schedule(&plan, &mut backend)
            .map_err(|error| std::io::Error::other(format!("schedule failed: {error:?}")))?;

        assert_eq!(schedule.len(), 6);
        assert_eq!(
            schedule
                .iter()
                .filter(|step| step.temporary_phase == TemporaryPhase::IntoTemporary)
                .count(),
            2
        );
        assert_eq!(
            schedule
                .iter()
                .filter(|step| step.temporary_phase == TemporaryPhase::FromTemporary)
                .count(),
            2
        );
        Ok(())
    }

    #[test]
    fn parent_alias_chain_uses_the_actual_entry_dependency()
    -> Result<(), Box<dyn std::error::Error>> {
        let shared_parent = EntryIdentity::new(1, 90);
        let mut backend = MemoryBackend::new()
            .with_file("C:\\work\\a.txt", 1)
            .with_file(r"\\?\C:\work\b.txt", 2)
            .with_parent_identity("C:\\work", shared_parent)
            .with_parent_identity(r"\\?\C:\work", shared_parent);
        let plan = build_plan(
            &backend,
            [
                (
                    0,
                    "C:\\work\\a.txt".to_owned(),
                    "C:\\work\\b.txt".to_owned(),
                ),
                (
                    1,
                    r"\\?\C:\work\b.txt".to_owned(),
                    r"\\?\C:\work\c.txt".to_owned(),
                ),
            ],
        )?;

        let schedule = build_schedule(&plan, &mut backend)
            .map_err(|error| std::io::Error::other(format!("schedule failed: {error:?}")))?;

        assert_eq!(schedule.len(), 2);
        assert_eq!(schedule[0].entry, EntryId::new(1));
        assert_eq!(schedule[1].entry, EntryId::new(0));
        Ok(())
    }

    #[test]
    fn parent_alias_swap_uses_one_temporary_hop() -> Result<(), Box<dyn std::error::Error>> {
        let shared_parent = EntryIdentity::new(1, 90);
        let mut backend = MemoryBackend::new()
            .with_file("C:\\work\\a.txt", 1)
            .with_file(r"\\?\C:\work\b.txt", 2)
            .with_parent_identity("C:\\work", shared_parent)
            .with_parent_identity(r"\\?\C:\work", shared_parent);
        let plan = build_plan(
            &backend,
            [
                (
                    0,
                    "C:\\work\\a.txt".to_owned(),
                    "C:\\work\\b.txt".to_owned(),
                ),
                (
                    1,
                    r"\\?\C:\work\b.txt".to_owned(),
                    r"\\?\C:\work\a.txt".to_owned(),
                ),
            ],
        )?;

        let schedule = build_schedule(&plan, &mut backend)
            .map_err(|error| std::io::Error::other(format!("schedule failed: {error:?}")))?;

        assert_eq!(schedule.len(), 3);
        assert_eq!(
            schedule
                .iter()
                .filter(|step| step.temporary_phase == TemporaryPhase::IntoTemporary)
                .count(),
            1
        );
        assert_eq!(
            schedule
                .iter()
                .filter(|step| step.temporary_phase == TemporaryPhase::FromTemporary)
                .count(),
            1
        );
        Ok(())
    }

    #[test]
    fn ten_thousand_case_only_cycles_use_bounded_pivot_selection()
    -> Result<(), Box<dyn std::error::Error>> {
        const COUNT: usize = 10_000;
        let mut backend = MemoryBackend::new();
        let mut paths = Vec::with_capacity(COUNT);
        for index in 0..COUNT {
            let source = format!("C:\\work\\FILE-{index:05}.TXT");
            let destination = format!("C:\\work\\file-{index:05}.txt");
            backend = backend.with_file(source.clone(), index as u128 + 1);
            paths.push((index as u32, source, destination));
        }
        let plan = build_plan(&backend, paths)?;

        let schedule = build_schedule(&plan, &mut backend)
            .map_err(|error| std::io::Error::other(format!("schedule failed: {error:?}")))?;

        assert_eq!(schedule.len(), COUNT * 2);
        assert_eq!(
            schedule
                .iter()
                .filter(|step| step.temporary_phase == TemporaryPhase::IntoTemporary)
                .count(),
            COUNT
        );
        assert_eq!(
            schedule
                .iter()
                .filter(|step| step.temporary_phase == TemporaryPhase::FromTemporary)
                .count(),
            COUNT
        );
        Ok(())
    }

    #[test]
    fn non_cycle_chain_schedules_without_temporary_steps() -> Result<(), Box<dyn std::error::Error>>
    {
        let mut backend = MemoryBackend::new();
        let mut paths = Vec::new();
        for index in 0..8 {
            let source = format!(r"C:\work\f-{index:02}.txt");
            let destination = format!(r"C:\work\f-{:02}.txt", index + 1);
            backend = backend.with_file(source.clone(), index as u128 + 1);
            paths.push((index as u32, source, destination));
        }
        let plan = build_plan(&backend, paths)?;
        let schedule = build_schedule(&plan, &mut backend)
            .map_err(|error| std::io::Error::other(format!("schedule failed: {error:?}")))?;
        assert_eq!(schedule.len(), 8);
        assert!(
            schedule
                .iter()
                .all(|step| step.temporary_phase == TemporaryPhase::None)
        );
        assert_eq!(schedule[0].entry, EntryId::new(7));
        assert_eq!(schedule[7].entry, EntryId::new(0));
        Ok(())
    }
}
