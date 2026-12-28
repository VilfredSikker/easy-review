use er_core::activity::ActivityResult;
use er_core::dispositions::DispositionKind;
use er_core::memory::{self, MemoryEntry, MemoryKind, MemorySource};
use er_core::memory_edits;
use er_git::Git;
use er_github::ports::Ports;
use er_protocol as wire;
use er_store::kinds::memory::load_memory;
use er_store::ArtifactStore;

use crate::activity::Journaled;
use crate::error::WorkspaceError;
use crate::protocol::TabContext;

mod proposal;
mod usage;

pub use proposal::decide_memory_proposal;

fn store() -> ArtifactStore {
    ArtifactStore::new(er_store::root::storage_root())
}

pub fn tab_remote(git: &dyn Git, context: &TabContext) -> Option<String> {
    let (owner, repo) =
        crate::memory_prompt::owner_repo(git, &context.repo_root, context.remote_repo.as_deref())?;
    Some(format!("{owner}/{repo}"))
}

fn owner_repo(remote: &str) -> Result<(String, String), String> {
    er_github::RepoSlug::parse(remote.trim())
        .map(|slug| (slug.owner, slug.repo))
        .ok_or_else(|| format!("Memory needs a GitHub repository, not {remote:?}"))
}

pub fn memory_resource(remote: &str) -> wire::Memory {
    let Ok((owner, repo)) = owner_repo(remote) else {
        return wire::Memory::default();
    };
    let store = store();
    let entries = load_memory(&owner, &repo, &store)
        .map(|memory| memory.entries)
        .unwrap_or_default();
    let reads = usage::journal_reads(&store, &owner, &repo);
    wire_memory(
        er_core::slug::repo_name(&owner, &repo),
        &entries,
        reads.as_deref(),
    )
}

fn wire_disposition(kind: DispositionKind) -> wire::Disposition {
    match kind {
        DispositionKind::Fixed => wire::Disposition::Fixed,
        DispositionKind::Wrong => wire::Disposition::Wrong,
        DispositionKind::Intentional => wire::Disposition::Intentional,
        DispositionKind::DoesNotMatter => wire::Disposition::DoesNotMatter,
    }
}

fn evidence_detail(entry: &MemoryEntry) -> Option<Vec<wire::MemoryEvidenceItem>> {
    if entry.evidence.is_empty() {
        return None;
    }
    Some(
        entry
            .evidence
            .iter()
            .map(|evidence| wire::MemoryEvidenceItem {
                pr: evidence.pr,
                repeat_key: evidence.repeat_key.clone(),
                disposition: wire_disposition(evidence.kind),
                recorded_at: evidence.recorded_at.clone(),
            })
            .collect(),
    )
}

fn wire_kind(entry: &MemoryEntry) -> Option<wire::MemoryKind> {
    match entry.kind.as_ref()? {
        MemoryKind::Check => Some(wire::MemoryKind::Check),
        MemoryKind::Skip => Some(wire::MemoryKind::Skip),
        MemoryKind::Fact => Some(wire::MemoryKind::Fact),
        MemoryKind::Unknown(_) => None,
    }
}

pub(crate) fn status(entry: &MemoryEntry) -> wire::MemoryStatus {
    let proposal = entry.source == MemorySource::Learned || entry.proposed_by_agent();
    match (entry.enabled, entry.edited) {
        (true, _) => wire::MemoryStatus::Kept,
        (false, false) if matches!(entry.source, MemorySource::Learned | MemorySource::User) => {
            wire::MemoryStatus::Waiting
        }
        (false, true) if proposal => wire::MemoryStatus::Rejected,
        (false, _) => wire::MemoryStatus::Disabled,
    }
}

fn count(n: usize) -> u64 {
    u64::try_from(n).unwrap_or(u64::MAX)
}

fn counts(rows: &[wire::MemoryRow]) -> wire::MemoryCounts {
    let of = |status| count(rows.iter().filter(|row| row.status == status).count());
    wire::MemoryCounts {
        waiting: of(wire::MemoryStatus::Waiting),
        kept: of(wire::MemoryStatus::Kept),
        disabled: of(wire::MemoryStatus::Disabled),
        rejected: of(wire::MemoryStatus::Rejected),
    }
}

fn wire_memory(
    repo: String,
    entries: &[MemoryEntry],
    reads: Option<&usage::ReadsById>,
) -> wire::Memory {
    let now = usage::now();
    let sent = memory::sent_entry_ids(entries);
    let not_sent = memory::enabled_entries(entries).omitted;
    let mut rows: Vec<wire::MemoryRow> = entries
        .iter()
        .map(|entry| wire::MemoryRow {
            id: entry.id.clone(),
            text: entry.text.clone(),
            source: match entry.source {
                MemorySource::Setup => wire::MemorySource::Setup,
                MemorySource::Learned => wire::MemorySource::Learned,
                MemorySource::User if entry.proposed_by_agent() => wire::MemorySource::Agent,
                MemorySource::User => wire::MemorySource::User,
                MemorySource::Unknown(_) => wire::MemorySource::Other,
            },
            enabled: entry.enabled,
            edited: entry.edited,
            sent: sent.contains(&entry.id.as_str()),
            updated_at: entry.updated_at.clone(),
            evidence: count(entry.evidence.len()),
            status: status(entry),
            evidence_detail: evidence_detail(entry),
            proposed_by: entry
                .proposal
                .as_ref()
                .map(|proposal| wire::MemoryProposedBy {
                    flow: proposal.flow.clone(),
                    pr: proposal.pr,
                    votes_up: proposal.votes_up,
                    votes_down: proposal.votes_down,
                    prs: proposal.prs.clone(),
                }),
            from_contributor: entry
                .proposal
                .as_ref()
                .map(|proposal| proposal.from_contributor),
            used_30d: reads.map(|reads| usage::usage_at(reads, &entry.id, now).used_30d),
            last_used: reads
                .and_then(|reads| usage::usage_at(reads, &entry.id, now).last_used)
                .map(str::to_string),
            scope: entry.scope().map(str::to_string),
            kind: wire_kind(entry),
        })
        .collect();
    rows.sort_by(|a, b| {
        b.updated_at
            .cmp(&a.updated_at)
            .then_with(|| a.id.cmp(&b.id))
    });
    let waiting_from_pr = entries
        .iter()
        .filter(|entry| status(entry) == wire::MemoryStatus::Waiting)
        .filter(|entry| proposal::source_pr(entry).is_some())
        .count();
    wire::Memory {
        repo,
        counts: counts(&rows),
        entries: rows,
        not_sent: count(not_sent),
        waiting_from_pr: count(waiting_from_pr),
    }
}

fn core_edit(edit: wire::MemoryEdit) -> memory_edits::MemoryEdit {
    match edit {
        wire::MemoryEdit::Add { text } => memory_edits::MemoryEdit::Add { text },
        wire::MemoryEdit::Edit { id, text } => memory_edits::MemoryEdit::Edit { id, text },
        wire::MemoryEdit::SetEnabled { id, enabled } => {
            memory_edits::MemoryEdit::SetEnabled { id, enabled }
        }
        wire::MemoryEdit::Delete { id } => memory_edits::MemoryEdit::Delete { id },
    }
}

fn changed<E: std::fmt::Display>(
    remote: &str,
    action: &str,
    result: ActivityResult,
    change: impl FnOnce(&mut Vec<MemoryEntry>) -> Result<(), E>,
) -> Result<Option<String>, String> {
    let (owner, repo) = owner_repo(remote)?;
    let mut refused = None;
    let written = crate::activity::update_memory_journaled(
        &store(),
        &owner,
        &repo,
        crate::activity::user(action),
        result,
        |entries| {
            let mut next = entries.clone();
            match change(&mut next) {
                Ok(()) => *entries = next,
                Err(error) => refused = Some(error),
            }
            Ok(())
        },
    )
    .map_err(|error| format!("Failed to write memory: {error:#}"))?;
    refused.map_or(Ok(written.missed), |error| Err(error.to_string()))
}

fn edit_action(edit: &wire::MemoryEdit) -> &'static str {
    match edit {
        wire::MemoryEdit::Add { .. } => "add_memory",
        wire::MemoryEdit::Edit { .. } => "edit_memory",
        wire::MemoryEdit::SetEnabled { enabled: true, .. } => "enable_memory",
        wire::MemoryEdit::SetEnabled { enabled: false, .. } => "disable_memory",
        wire::MemoryEdit::Delete { .. } => "delete_memory",
    }
}

pub fn edit_memory(remote: &str, edit: wire::MemoryEdit) -> Result<Option<String>, String> {
    let action = edit_action(&edit);
    let edit = core_edit(edit);
    changed(remote, action, ActivityResult::Applied, |entries| {
        memory_edits::apply(entries, edit)
    })
}

pub(crate) fn dismiss(
    git: &dyn Git,
    context: &TabContext,
    finding_id: &str,
    disposition: er_core::dispositions::DispositionKind,
    reason: Option<&str>,
    remember: bool,
) -> Result<Option<String>, WorkspaceError> {
    if !remember {
        return crate::finding_writes::dismiss_finding_recorded(
            context,
            finding_id,
            disposition,
            reason,
        )
        .map(|_| None);
    }
    let reason = reason.filter(|why| !memory_edits::visible_text(why).trim().is_empty());
    let (Some(reason), false) = (reason, disposition.keeps_finding()) else {
        return Err(WorkspaceError::Failed(
            "Remembering a dismissal needs the reason it was dismissed".into(),
        ));
    };
    let remote = tab_remote(git, context).ok_or_else(no_repo)?;
    let (owner, repo) = owner_repo(&remote).map_err(WorkspaceError::Failed)?;
    if !crate::finding_writes::locates(context, finding_id) {
        return Err(WorkspaceError::Failed(
            "er holds no record of this finding, so it cannot remember it; nothing was dismissed"
                .into(),
        ));
    }
    let mut dismissed = None;
    let written = crate::activity::update_memory_journaled(
        &store(),
        &owner,
        &repo,
        crate::activity::user("dismiss_finding"),
        ActivityResult::Kept,
        |entries| {
            dismissed = Some(remembered(
                context,
                finding_id,
                disposition,
                reason,
                entries,
            ));
            Ok(())
        },
    );
    match (dismissed, written) {
        (Some(Err(error)), _) => Err(error),
        (None, Err(error)) => Err(WorkspaceError::Failed(format!(
            "Memory could not be read, so nothing was dismissed: {error:#}"
        ))),
        (Some(Ok(())), Err(error)) => Err(not_written(format!("{error:#}"))),
        (_, Ok(written)) => Ok(written.missed),
    }
}

fn not_written(why: String) -> WorkspaceError {
    WorkspaceError::Failed(format!(
        "The finding was dismissed, but memory was not written: {why}"
    ))
}

fn remembered(
    context: &TabContext,
    finding_id: &str,
    disposition: er_core::dispositions::DispositionKind,
    reason: &str,
    entries: &mut Vec<MemoryEntry>,
) -> Result<(), WorkspaceError> {
    let record = crate::finding_writes::dismiss_finding_recorded(
        context,
        finding_id,
        disposition,
        Some(reason),
    )?
    .ok_or_else(|| not_written("er kept no record of the answer".into()))?;
    let mut next = entries.clone();
    memory_edits::remember_dismissal(&mut next, &record, context.pr_number)
        .map_err(|error| not_written(error.to_string()))?;
    *entries = next;
    Ok(())
}

pub(crate) fn dismiss_for_tab(
    ports: &Ports,
    context: &TabContext,
    finding_id: &str,
    disposition: er_core::dispositions::DispositionKind,
    reason: Option<&str>,
    remember: bool,
) -> Result<Option<String>, WorkspaceError> {
    dismiss(
        &*ports.git,
        context,
        finding_id,
        disposition,
        reason,
        remember,
    )
}

pub(crate) fn read_for_tab(ports: &Ports, context: &TabContext) -> wire::Memory {
    tab_remote(&*ports.git, context)
        .map_or_else(wire::Memory::default, |remote| memory_resource(&remote))
}

pub(crate) fn edit_for_tab(
    ports: &Ports,
    context: &TabContext,
    edit: wire::MemoryEdit,
) -> Result<Journaled<wire::Memory>, WorkspaceError> {
    let remote = tab_remote(&*ports.git, context).ok_or_else(no_repo)?;
    let missed = edit_memory(&remote, edit).map_err(WorkspaceError::Failed)?;
    Ok(Journaled {
        value: memory_resource(&remote),
        missed,
    })
}

pub(crate) fn no_repo() -> WorkspaceError {
    WorkspaceError::Failed("This tab has no GitHub repository to remember for".into())
}

#[cfg(test)]
mod proposal_tests;
#[cfg(test)]
mod provenance_tests;
#[cfg(test)]
mod tests;
