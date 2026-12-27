use er_protocol::{Memory, MemoryEdit, MemoryRow, MemorySource, MemoryStatus};
use er_service::front_end::TabKey;
use er_service::FEEDBACK_FLOW;
use er_service::{Command, TabContent, TabContext};

use crate::input::keys::{Edit, MemoryKey, OverlayAction};
use crate::screen::view::HubItem;

#[derive(Clone, Debug, PartialEq, Eq)]
enum Draft {
    Add,
    Rewrite(String),
}

pub struct MemoryPage {
    pub key: TabKey,
    pub workspace: String,
    memory: Option<Memory>,
    pub rows: Vec<HubItem>,
    ids: Vec<Option<String>>,
    pub selected: usize,
    pub draft: String,
    drafting: Option<Draft>,
    sending: Option<Draft>,
    pub deleting: Option<String>,
}

pub enum PageStep {
    Stay,
    Close,
    Type,
    AskDelete,
    Send(MemoryEdit),
}

fn row(label: String, hint: &str, description: String, is_header: bool, enabled: bool) -> HubItem {
    HubItem {
        label,
        hint: hint.into(),
        description,
        is_header,
        enabled,
        opens_stack_pr: false,
    }
}

fn first_line(text: &str, max: usize) -> String {
    let line = text.lines().next().unwrap_or_default();
    if line.chars().count() <= max && !text.contains('\n') {
        return line.to_string();
    }
    let kept: String = line.chars().take(max.saturating_sub(1)).collect();
    format!("{kept}…")
}

const fn source_label(row: &MemoryRow) -> &'static str {
    match (row.source, row.edited) {
        (MemorySource::User, _) => "you",
        (_, true) => "edited",
        (MemorySource::Agent, false) => "agent",
        (MemorySource::Setup, false) => "setup",
        (MemorySource::Learned, false) => "learned",
        (MemorySource::Other, false) => "other",
    }
}

fn vote_provenance(row: &MemoryRow) -> Vec<String> {
    let waiting = row.status == MemoryStatus::Waiting;
    let by = row
        .proposed_by
        .as_ref()
        .filter(|by| waiting && by.flow == FEEDBACK_FLOW);
    let Some(by) = by else {
        return Vec::new();
    };
    let mut lines = vec!["From GitHub votes at setup".to_string()];
    let (Some(up), Some(down)) = (by.votes_up, by.votes_down) else {
        return lines;
    };
    let prs: Vec<String> = by.prs.iter().map(|pr| format!("#{pr}")).collect();
    let on = match prs.len() {
        0 => String::new(),
        1 => format!(" on PR {}", prs[0]),
        _ => format!(" on PRs {}", prs.join(", ")),
    };
    let total = u64::from(up) + u64::from(down);
    lines.push(format!("voted down {down} of {total} times{on}"));
    lines
}

fn state_label(row: &MemoryRow) -> String {
    match (row.enabled, row.sent) {
        (false, _) => "off".into(),
        (true, true) => String::new(),
        (true, false) => "over the cap, not sent".into(),
    }
}

impl MemoryPage {
    pub fn open(key: TabKey, workspace: &str) -> Self {
        let mut page = Self {
            key,
            workspace: workspace.to_string(),
            memory: None,
            rows: Vec::new(),
            ids: Vec::new(),
            selected: 0,
            draft: String::new(),
            drafting: None,
            sending: None,
            deleting: None,
        };
        page.build();
        page
    }

    pub fn load(&mut self, memory: Memory) {
        if self.sending.take().is_some() {
            self.draft.clear();
        }
        self.memory = Some(memory);
        self.build();
    }

    fn build(&mut self) {
        let was = self.ids.get(self.selected).cloned().flatten();
        let mut rows = Vec::new();
        match &self.memory {
            None => rows.push((
                row("Memory: reading…".into(), "", String::new(), true, true),
                None,
            )),
            Some(memory) => {
                let title = match memory.repo.as_str() {
                    "" => "Memory: no GitHub repository".to_string(),
                    repo => format!("Memory for {repo}: {} entries", memory.entries.len()),
                };
                rows.push((row(title, "", String::new(), true, true), None));
                if memory.not_sent > 0 {
                    let cap = format!(
                        "{} enabled entries are over the prompt cap",
                        memory.not_sent
                    );
                    rows.push((row(cap, "", String::new(), true, true), None));
                }
                for entry in &memory.entries {
                    let item = row(
                        first_line(&entry.text, 48),
                        source_label(entry),
                        state_label(entry),
                        false,
                        entry.enabled,
                    );
                    rows.push((item, Some(entry.id.clone())));
                    for line in vote_provenance(entry) {
                        let under = row(format!("  {line}"), "", String::new(), false, false);
                        rows.push((under, None));
                    }
                }
                if memory.entries.is_empty() {
                    let empty = "Nothing remembered yet: a adds an entry".to_string();
                    rows.push((row(empty, "", String::new(), true, true), None));
                }
            }
        }
        (self.rows, self.ids) = rows.into_iter().unzip();
        let at = was.and_then(|was| self.ids.iter().position(|id| id.as_ref() == Some(&was)));
        self.selected = at
            .or_else(|| self.ids.iter().position(Option::is_some))
            .unwrap_or(0);
    }

    fn selected_entry(&self) -> Option<&MemoryRow> {
        let id = self.ids.get(self.selected)?.as_ref()?;
        self.memory
            .as_ref()?
            .entries
            .iter()
            .find(|entry| &entry.id == id)
    }

    fn step(&mut self, forward: bool) {
        let mut at = self.selected;
        loop {
            at = match (forward, at) {
                (true, at) if at + 1 < self.ids.len() => at + 1,
                (false, at) if at > 0 => at - 1,
                _ => return,
            };
            if self.ids[at].is_some() {
                self.selected = at;
                return;
            }
        }
    }

    pub fn act(&mut self, action: OverlayAction) -> PageStep {
        match action {
            OverlayAction::Next => self.step(true),
            OverlayAction::Prev => self.step(false),
            OverlayAction::Close => return PageStep::Close,
            OverlayAction::Memory(MemoryKey::Add) if self.memory.is_some() => {
                self.draft.clear();
                self.drafting = Some(Draft::Add);
                return PageStep::Type;
            }
            OverlayAction::Memory(key) => return self.on_entry(key),
            OverlayAction::SelectRow => return self.on_entry(MemoryKey::Edit),
            _ => {}
        }
        PageStep::Stay
    }

    fn on_entry(&mut self, key: MemoryKey) -> PageStep {
        let Some(entry) = self.selected_entry() else {
            return PageStep::Stay;
        };
        let (id, text, enabled) = (entry.id.clone(), entry.text.clone(), entry.enabled);
        match key {
            MemoryKey::Toggle => PageStep::Send(MemoryEdit::SetEnabled {
                id,
                enabled: !enabled,
            }),
            MemoryKey::Edit => {
                self.draft = text;
                self.drafting = Some(Draft::Rewrite(id));
                PageStep::Type
            }
            MemoryKey::Delete => {
                self.deleting = Some(id);
                PageStep::AskDelete
            }
            MemoryKey::Add => PageStep::Stay,
        }
    }

    pub fn text_key(&mut self, edit: Edit) -> Option<PageStep> {
        match edit {
            Edit::Insert(c) => self.draft.push(c),
            Edit::Backspace => {
                self.draft.pop();
            }
            Edit::Left | Edit::Right => {}
            Edit::Cancel => {
                self.drafting = None;
                return Some(PageStep::Stay);
            }
            Edit::Submit => {
                let text = self.draft.clone();
                let drafting = self.drafting.take();
                if text.trim().is_empty() {
                    return Some(PageStep::Stay);
                }
                self.sending.clone_from(&drafting);
                return Some(match drafting {
                    Some(Draft::Add) => PageStep::Send(MemoryEdit::Add { text }),
                    Some(Draft::Rewrite(id)) => PageStep::Send(MemoryEdit::Edit { id, text }),
                    None => PageStep::Stay,
                });
            }
        }
        None
    }

    pub fn refused(&mut self) -> bool {
        self.drafting = self.sending.take();
        self.drafting.is_some()
    }

    pub fn delete(&mut self) -> Option<MemoryEdit> {
        self.deleting.take().map(|id| MemoryEdit::Delete { id })
    }
}

pub fn read(content: &TabContent) -> Command {
    Command::ReadMemory {
        context: content.context.clone(),
    }
}

pub fn edit(context: &TabContext, edit: MemoryEdit) -> Command {
    Command::EditMemory {
        context: context.clone(),
        edit,
    }
}
