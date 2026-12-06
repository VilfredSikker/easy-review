//! A note sent to the agent: the agent carries out a note and its replies in
//! the tab's working tree (ADR 0031). Planned here as every other run is
//! (ADR 0074).

use er_protocol::ErError;

use super::{agent, target, RunTab};
use crate::tasks::refused;

/// A request to send a note, checked to name a note. A front end builds it
/// before it looks up the tab, so another kind of thread is refused first.
#[derive(Debug)]
pub struct NoteAsk {
    note_id: String,
}

impl NoteAsk {
    pub fn new(note_id: String) -> Result<Self, ErError> {
        if !note_id.starts_with("n-") {
            return Err(refused("Send to agent works on notes only"));
        }
        Ok(Self { note_id })
    }
}

pub fn send_note(run: &RunTab<'_>, ask: NoteAsk) -> Result<(), ErError> {
    let NoteAsk { note_id } = ask;
    let content = run.content;
    let resolved = &content.tab;
    send_note_blocked(
        "Send to agent",
        content.context.is_remote,
        checked_out(content),
        &resolved.repo_root,
    )
    .map_err(refused)?;
    let name = SEND_NOTE_COMMAND;
    let er_dir = content.context.er_dir.clone();
    if let Some(busy) = tree_busy(&run.host.rows(), &er_dir) {
        return Err(refused(busy));
    }
    let (prompt, toast) = note_prompt(
        content.ai.state.notes.as_ref(),
        &note_id,
        &resolved.repo_root,
        &resolved.base_branch,
        &resolved.current_branch,
    )
    .map_err(refused)?;
    let target = target(content, er_dir, content.context.scope.clone());
    agent(run, target, name, &prompt)?;
    (run.hooks.notify)(toast, false);
    Ok(())
}

/// A plain local tab is the main checkout, even on a detached HEAD whose
/// branch resolves no checkout. A PR or branch view is one only where its
/// branch is checked out.
pub(super) fn checked_out(content: &crate::content::TabContent) -> Option<&str> {
    let resolved = &content.tab;
    if resolved.pr_number.is_some() || resolved.local_branch_view.is_some() {
        resolved.checkout_root.as_deref()
    } else {
        Some(resolved.repo_root.as_str())
    }
}

pub(crate) const TREE_EDITORS: [&str; 2] = [SEND_NOTE_COMMAND, super::fix::FIX_FINDINGS_COMMAND];

pub(crate) fn tree_conflicts(name: &str) -> &'static [&'static str] {
    if TREE_EDITORS.contains(&name) {
        &TREE_EDITORS
    } else {
        &[]
    }
}

pub(crate) fn tree_busy_message(kind: &str) -> String {
    if kind == SEND_NOTE_COMMAND {
        "An agent is already working on a note in this tab. Wait for it to finish.".into()
    } else {
        "An agent is already fixing findings in this tab. Wait for it to finish.".into()
    }
}

pub(super) fn tree_busy(rows: &[er_protocol::TaskJob], er_dir: &str) -> Option<String> {
    TREE_EDITORS
        .into_iter()
        .find(|kind| {
            rows.iter()
                .any(|row| row.kind == *kind && row.er_dir == er_dir && row.status == "running")
        })
        .map(tree_busy_message)
}

/// Tracked agent-command name for Send to agent. Single-flight per tab: two
/// agents editing one working tree would race over the same files.
pub const SEND_NOTE_COMMAND: &str = "send-to-agent";

struct SendNotePromptParams<'a> {
    repo_root: &'a str,
    base_branch: &'a str,
    current_branch: &'a str,
    file: &'a str,
    line_start: Option<usize>,
    line_end: Option<usize>,
    line_content: &'a str,
    /// The note followed by its replies, oldest first. An Elaborate rewrite is
    /// one of those replies, so the agent gets the expanded instruction too.
    thread_body: &'a str,
}

fn note_range_label(line_start: Option<usize>, line_end: Option<usize>) -> Option<String> {
    let a = line_start?;
    Some(match line_end {
        Some(b) if b > a => format!("L{a}–{b}"),
        _ => format!("L{a}"),
    })
}

/// The prompt that hands a note to a coding agent, compiled in like every other
/// prompt (ADR 0023). The agent edits the working tree and nothing else: the
/// review's sidecars stay `er`'s to write, and committing stays the reviewer's
/// call, since the diff under review is the working tree being changed.
fn build_send_note_prompt(p: &SendNotePromptParams<'_>) -> String {
    let location = match note_range_label(p.line_start, p.line_end) {
        Some(range) => format!("{}, {range}", p.file),
        None => format!("{} (the file as a whole)", p.file),
    };
    let anchor = if p.line_content.trim().is_empty() {
        String::new()
    } else {
        format!(
            "The anchored line currently reads:\n```\n{}\n```\n\n",
            p.line_content
        )
    };
    format!(
        "You are a coding agent. A reviewer left the note below on a change under review and is handing it to you to carry out.

Repository: {repo_root}
Branch: {current_branch} (compared against {base_branch})
Location: {location}

{anchor}Note thread (the reviewer's note first, then any replies; a reply may restate the note as a fuller instruction):
---
{thread_body}
---

Do this:
1. Read {file} and what it depends on before changing anything.
2. Make the change the note asks for, in the working tree of {repo_root}. Keep to what the note asks; do not refactor around it.
3. If the note no longer applies to the current code, or is too ambiguous to act on without guessing, change nothing and say why.

Do not commit, push, stash, switch branches or reset. Do not write anything under the review tool's storage directory.

Finish with a short markdown summary: the files you changed and what changed in each, or why you changed nothing.",
        repo_root = p.repo_root,
        current_branch = p.current_branch,
        base_branch = p.base_branch,
        file = p.file,
        thread_body = p.thread_body.trim(),
    )
}

pub(super) fn send_note_blocked(
    action: &str,
    is_remote: bool,
    checked_out: Option<&str>,
    repo_root: &str,
) -> Result<(), String> {
    if is_remote {
        return Err(format!(
            "{action} edits the working tree, so it is off on a remote PR tab. Check the PR out locally to use it."
        ));
    }
    match checked_out {
        Some(root) if root == repo_root => Ok(()),
        Some(root) => Err(format!(
            "This branch is checked out at {root}. Open that worktree to hand work to an agent."
        )),
        None => Err(
            "This branch is not checked out, so there is no working tree for an agent to edit."
                .to_string(),
        ),
    }
}

fn note_prompt(
    notes: Option<&er_core::annotations::ErNotes>,
    note_id: &str,
    repo_root: &str,
    base_branch: &str,
    current_branch: &str,
) -> Result<(String, String), String> {
    let notes: &[er_core::annotations::PrivateAnnotation] =
        notes.map(|ns| ns.notes.as_slice()).unwrap_or(&[]);
    let note = notes
        .iter()
        .find(|n| n.id == note_id)
        .ok_or_else(|| "Note not found".to_string())?;
    let mut thread_body = note.text.clone();
    for r in notes
        .iter()
        .filter(|r| r.in_reply_to.as_deref() == Some(note_id))
    {
        thread_body.push_str(&format!("\n\n**{}** replied:\n{}", r.author, r.text));
    }
    let prompt = build_send_note_prompt(&SendNotePromptParams {
        repo_root,
        base_branch,
        current_branch,
        file: &note.file,
        line_start: note.line_start,
        line_end: note.line_end,
        line_content: &note.line_content,
        thread_body: &thread_body,
    });
    let name = note.file.rsplit('/').next().unwrap_or(&note.file);
    let toast = match note_range_label(note.line_start, note.line_end) {
        Some(range) => format!("Note sent to the agent with {range} of {name} as context"),
        None => format!("Note sent to the agent with {name} as context"),
    };
    Ok((prompt, toast))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn send_note_params<'a>(
        thread_body: &'a str,
        line_content: &'a str,
    ) -> SendNotePromptParams<'a> {
        SendNotePromptParams {
            repo_root: "/repo",
            base_branch: "main",
            current_branch: "feat/x",
            file: ".github/workflows/ci.yml",
            line_start: Some(8),
            line_end: Some(9),
            line_content,
            thread_body,
        }
    }

    #[test]
    fn send_note_prompt_carries_the_note_its_replies_and_the_location() {
        let body = "pin python\n\n**Claude** replied:\nAdd actions/setup-python@v5";
        let prompt = build_send_note_prompt(&send_note_params(body, "  - run: python x.py"));
        assert!(prompt.contains("Location: .github/workflows/ci.yml, L8–9"));
        assert!(prompt.contains("Branch: feat/x (compared against main)"));
        assert!(prompt.contains("pin python"));
        assert!(prompt.contains("Add actions/setup-python@v5"));
        assert!(prompt.contains("```\n  - run: python x.py\n```"));
        // The reviewer commits; the agent only edits the working tree.
        assert!(prompt.contains("Do not commit, push"));
        assert!(prompt.contains("change nothing and say why"));
    }

    #[test]
    fn send_note_prompt_handles_file_level_notes_without_an_anchor() {
        let mut p = send_note_params("tidy this file", "   ");
        p.line_start = None;
        p.line_end = None;
        let prompt = build_send_note_prompt(&p);
        assert!(prompt.contains("Location: .github/workflows/ci.yml (the file as a whole)"));
        assert!(!prompt.contains("anchored line"));
    }

    #[test]
    fn note_range_label_matches_the_card() {
        assert_eq!(note_range_label(Some(8), Some(9)).as_deref(), Some("L8–9"));
        assert_eq!(note_range_label(Some(8), Some(8)).as_deref(), Some("L8"));
        assert_eq!(note_range_label(Some(8), None).as_deref(), Some("L8"));
        assert_eq!(note_range_label(None, Some(3)), None);
    }

    #[test]
    fn send_note_needs_the_viewed_branch_checked_out_here() {
        let send_note_blocked = |remote, checked_out, root| {
            send_note_blocked("Send to agent", remote, checked_out, root)
        };
        assert_eq!(send_note_blocked(false, Some("/repo"), "/repo"), Ok(()));
        assert!(send_note_blocked(true, Some("/repo"), "/repo")
            .unwrap_err()
            .contains("remote PR"));
        // A PR or branch view is only a working tree once its head is checked out.
        assert!(send_note_blocked(false, None, "/repo")
            .unwrap_err()
            .contains("not checked out"));
        // Checked out in another worktree: the command would run in the wrong one.
        assert!(send_note_blocked(false, Some("/repo-wt"), "/repo")
            .unwrap_err()
            .contains("/repo-wt"));
    }
}
