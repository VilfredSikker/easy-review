use er_core::activity::{
    ActivityArea, ActivityEntry, ActivityJournal, ActivityResult, ActivityTrigger,
};
use er_protocol as wire;
use er_store::kinds::activity::{read_journal, JournalError};
use er_store::ArtifactStore;

pub const PAGE: usize = 100;

pub fn activity_resource(remote: &str, floor: Option<&str>) -> wire::Activity {
    activity_in(&er_store::layout::store(), remote, floor)
}

pub fn older_floor(remote: &str, before_id: &str, floor: Option<&str>) -> Option<String> {
    older_floor_in(&er_store::layout::store(), remote, before_id, floor)
}

fn activity_in(store: &ArtifactStore, remote: &str, floor: Option<&str>) -> wire::Activity {
    let empty = wire::Activity {
        repo: remote.to_string(),
        ..wire::Activity::default()
    };
    let journal = match journal_of(store, remote) {
        Ok(Some(journal)) => journal,
        Ok(None) => return empty,
        Err(JournalError::JournalDamaged(damage)) => {
            log::warn!("The journal of {remote} can't be read: {damage}");
            return wire::Activity {
                damaged: true,
                ..empty
            };
        }
        Err(error) => {
            log::warn!("The journal of {remote} was not read: {error}");
            return empty;
        }
    };
    let shown = shown_entries(&journal);
    let start = window_start(&shown, floor);
    wire::Activity {
        entries: shown[start..]
            .iter()
            .rev()
            .map(|(_, row)| row.clone())
            .collect(),
        by_area: area_counts(&shown),
        by_trigger: trigger_counts(&shown),
        has_older: start > 0,
        ..empty
    }
}

fn older_floor_in(
    store: &ArtifactStore,
    remote: &str,
    before_id: &str,
    floor: Option<&str>,
) -> Option<String> {
    let journal = journal_of(store, remote).ok()??;
    let shown = shown_entries(&journal);
    let before = shown.iter().position(|(_, row)| row.id == before_id)?;
    let start = before.saturating_sub(PAGE);
    if start >= window_start(&shown, floor) {
        return None;
    }
    shown.get(start).map(|(_, row)| row.id.clone())
}

fn journal_of(
    store: &ArtifactStore,
    remote: &str,
) -> Result<Option<ActivityJournal>, JournalError> {
    match er_github::RepoSlug::parse(remote.trim()) {
        Some(slug) => read_journal(&slug.owner, &slug.repo, store),
        None => Ok(None),
    }
}

fn window_start(
    shown: &[(wire::ActivityTriggerKind, wire::ActivityRow)],
    floor: Option<&str>,
) -> usize {
    let newest = shown.len().saturating_sub(PAGE);
    match floor {
        None => newest,
        Some(floor) => shown
            .iter()
            .position(|(_, row)| row.id == floor)
            .map_or(0, |at| at.min(newest)),
    }
}

fn shown_entries(journal: &ActivityJournal) -> Vec<(wire::ActivityTriggerKind, wire::ActivityRow)> {
    let undone: Vec<&str> = journal
        .entries
        .iter()
        .filter(|entry| crate::setup::undo::completes_undo(entry))
        .filter_map(|entry| match &entry.trigger {
            ActivityTrigger::SetupRun { run } => Some(run.as_str()),
            _ => None,
        })
        .collect();
    journal
        .entries
        .iter()
        .filter_map(|entry| {
            let (kind, mut row) = row(entry)?;
            if matches!(&entry.trigger, ActivityTrigger::SetupRun { run } if undone.contains(&run.as_str()))
            {
                row.can_undo = false;
            }
            Some((kind, row))
        })
        .collect()
}

fn row(entry: &ActivityEntry) -> Option<(wire::ActivityTriggerKind, wire::ActivityRow)> {
    let area = match entry.area {
        ActivityArea::Knowledge => wire::ActivityArea::Knowledge,
        ActivityArea::Memory => wire::ActivityArea::Memory,
        ActivityArea::Map => wire::ActivityArea::Map,
        ActivityArea::Setup => wire::ActivityArea::Setup,
        ActivityArea::Unknown(_) => return None,
    };
    let (kind, trigger) = trigger(&entry.trigger)?;
    let result = wire_result(&entry.result)?;
    let row = wire::ActivityRow {
        id: entry.id.clone(),
        at: entry.at.clone(),
        area,
        change: wire::ActivityChange {
            kind: entry.change.kind.clone(),
            subjects: entry.change.subjects.clone(),
        },
        trigger,
        result,
        can_undo: entry.undo.is_some() && result != wire::ActivityResult::Undone,
    };
    Some((kind, row))
}

pub(crate) fn wire_result(result: &ActivityResult) -> Option<wire::ActivityResult> {
    Some(match result {
        ActivityResult::Applied => wire::ActivityResult::Applied,
        ActivityResult::Waiting => wire::ActivityResult::Waiting,
        ActivityResult::Kept => wire::ActivityResult::Kept,
        ActivityResult::KeptAfterEdit => wire::ActivityResult::KeptAfterEdit,
        ActivityResult::Rejected => wire::ActivityResult::Rejected,
        ActivityResult::MarkedOutOfDate => wire::ActivityResult::MarkedOutOfDate,
        ActivityResult::Undone => wire::ActivityResult::Undone,
        ActivityResult::Invalid => wire::ActivityResult::Invalid,
        ActivityResult::Unknown(_) => return None,
    })
}

fn trigger(
    trigger: &ActivityTrigger,
) -> Option<(wire::ActivityTriggerKind, wire::ActivityTrigger)> {
    use wire::ActivityTriggerKind as Kind;
    Some(match trigger.clone() {
        ActivityTrigger::ReviewRun { run, pr, flow } => (
            Kind::ReviewRun,
            wire::ActivityTrigger::ReviewRun { run, pr, flow },
        ),
        ActivityTrigger::User { action } => (Kind::User, wire::ActivityTrigger::User { action }),
        ActivityTrigger::SetupRun { run } => {
            (Kind::SetupRun, wire::ActivityTrigger::SetupRun { run })
        }
        ActivityTrigger::Watcher { reason } => {
            (Kind::Watcher, wire::ActivityTrigger::Watcher { reason })
        }
        ActivityTrigger::MapExtract { commit } => (
            Kind::MapExtract,
            wire::ActivityTrigger::MapExtract { commit },
        ),
        ActivityTrigger::Mcp { tool } => (Kind::Mcp, wire::ActivityTrigger::Mcp { tool }),
        ActivityTrigger::Unknown(_) => return None,
    })
}

fn area_counts(
    shown: &[(wire::ActivityTriggerKind, wire::ActivityRow)],
) -> Vec<wire::ActivityAreaCount> {
    use wire::ActivityArea as Area;
    [Area::Knowledge, Area::Memory, Area::Map, Area::Setup]
        .into_iter()
        .map(|area| wire::ActivityAreaCount {
            area,
            entries: shown.iter().filter(|(_, row)| row.area == area).count() as u64,
        })
        .collect()
}

fn trigger_counts(
    shown: &[(wire::ActivityTriggerKind, wire::ActivityRow)],
) -> Vec<wire::ActivityTriggerCount> {
    use wire::ActivityTriggerKind as Kind;
    [
        Kind::ReviewRun,
        Kind::User,
        Kind::SetupRun,
        Kind::Watcher,
        Kind::MapExtract,
        Kind::Mcp,
    ]
    .into_iter()
    .map(|trigger| wire::ActivityTriggerCount {
        trigger,
        entries: shown.iter().filter(|(kind, _)| *kind == trigger).count() as u64,
    })
    .collect()
}

#[cfg(test)]
mod tests;
