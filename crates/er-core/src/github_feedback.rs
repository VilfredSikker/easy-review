use std::collections::{BTreeMap, BTreeSet, HashSet};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::agent_text::one_line;
use crate::clock::parse_rfc3339_secs;
use crate::memory::{
    entry_id, upsert, MemoryEntry, MemoryKind, MemoryOrigin, MemoryProposal, MemorySource,
};
use crate::memory_edits::folder_scope;
use crate::pr_bot_post::{comment_title, parse_marker, FindingMarker};

pub const DEFAULT_BOT_LOGINS: [&str; 1] = ["github-actions[bot]"];
pub const FEEDBACK_FLOW: &str = "setup_github_feedback";
pub const GROUP_ID_PREFIX: &str = "gh:";
pub const VOTE_MIN_COUNTED: u32 = 3;
pub const VOTE_MIN_PRS: usize = 2;
pub const VOTE_MAX_NEW_ENTRIES: usize = 10;
pub const VOTE_MAX_PROPOSAL_PRS: usize = 20;
pub const VOTE_MAX_TEXT_PRS: usize = 5;
pub const VOTE_MAX_TEXT_CHARS: usize = 300;
pub const VOTE_MAX_TITLE_CHARS: usize = 120;
pub const SUGGESTION_NEAR_LINES: usize = 20;
const TRUSTED_ASSOCIATIONS: [&str; 3] = ["OWNER", "MEMBER", "COLLABORATOR"];
const BOT_SUFFIX: &str = "[bot]";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Vote {
    Up,
    Down,
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Authors {
    pub bot_logins: Vec<String>,
    pub viewer: Option<String>,
}

impl Default for Authors {
    fn default() -> Self {
        Self {
            bot_logins: DEFAULT_BOT_LOGINS.iter().map(ToString::to_string).collect(),
            viewer: None,
        }
    }
}

impl Authors {
    pub fn is_bot(&self, author: &Author) -> bool {
        author.is_bot
            || ends_with_bot(&author.login)
            || self
                .bot_logins
                .iter()
                .any(|bot| same_login(bot, &author.login))
    }

    pub fn is_pr_bot(&self, author: &Author) -> bool {
        self.bot_logins.iter().any(|bot| {
            same_login(bot, &author.login)
                || (self.is_bot(author) && same_login(bare(bot), bare(&author.login)))
        })
    }

    pub fn is_viewer(&self, author: &Author) -> bool {
        !self.is_bot(author)
            && self
                .viewer
                .as_deref()
                .is_some_and(|viewer| same_login(viewer, &author.login))
    }
}

fn ends_with_bot(login: &str) -> bool {
    login.to_ascii_lowercase().ends_with(BOT_SUFFIX)
}

fn bare(login: &str) -> &str {
    let cut = login.len().saturating_sub(BOT_SUFFIX.len());
    match (login.get(..cut), login.get(cut..)) {
        (Some(head), Some(tail)) if tail.eq_ignore_ascii_case(BOT_SUFFIX) => head,
        _ => login,
    }
}

fn same_login(a: &str, b: &str) -> bool {
    !a.trim().is_empty() && a.trim().eq_ignore_ascii_case(b.trim())
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Author {
    pub login: String,
    pub is_bot: bool,
}

impl Author {
    pub fn named(login: &str) -> Self {
        Self {
            login: login.to_string(),
            is_bot: ends_with_bot(login),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Attribution {
    ErFinding(FindingMarker),
    OtherBot,
    Human,
}

pub fn attribute(author: &Author, body: &str, authors: &Authors) -> Attribution {
    let er_author = authors.is_pr_bot(author) || authors.is_viewer(author);
    match parse_marker(body) {
        Some(marker) if er_author => Attribution::ErFinding(marker),
        _ if authors.is_bot(author) => Attribution::OtherBot,
        _ => Attribution::Human,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reaction {
    pub login: String,
    pub vote: Vote,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HarvestComment {
    pub id: u64,
    pub author: Author,
    pub association: String,
    pub body: String,
    pub reply_to: Option<u64>,
    pub created_at: String,
    pub reactions: Vec<Reaction>,
    pub viewer_vote: Option<Vote>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HarvestThread {
    pub path: String,
    pub line: Option<usize>,
    pub resolved: bool,
    pub outdated: bool,
    pub resolved_by: Option<String>,
    pub suggestion_applied: bool,
    pub comments: Vec<HarvestComment>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HarvestReview {
    pub author: Author,
    pub association: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HarvestPr {
    pub number: u64,
    pub author: String,
    pub threads: Vec<HarvestThread>,
    pub reviews: Vec<HarvestReview>,
    pub issue_comments: Vec<HarvestComment>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Trusted {
    trusted: BTreeSet<String>,
}

impl Trusted {
    pub fn from_harvest(prs: &[HarvestPr], authors: &Authors) -> Self {
        let mut trusted = BTreeSet::new();
        let mut note = |author: &Author, association: &str| {
            if !authors.is_bot(author)
                && !author.login.trim().is_empty()
                && TRUSTED_ASSOCIATIONS
                    .iter()
                    .any(|held| held.eq_ignore_ascii_case(association.trim()))
            {
                trusted.insert(author.login.trim().to_ascii_lowercase());
            }
        };
        for pr in prs {
            let comments = pr
                .threads
                .iter()
                .flat_map(|thread| &thread.comments)
                .chain(&pr.issue_comments);
            for comment in comments {
                note(&comment.author, &comment.association);
            }
            for review in &pr.reviews {
                note(&review.author, &review.association);
            }
        }
        Self { trusted }
    }

    pub fn is_trusted(&self, login: &str, authors: &Authors) -> bool {
        let author = Author::named(login);
        if authors.is_bot(&author) {
            return false;
        }
        authors.is_viewer(&author) || self.trusted.contains(&login.trim().to_ascii_lowercase())
    }

    pub fn counts(&self, reaction: &Reaction, pr_author: &str, authors: &Authors) -> bool {
        let voter = Author::named(&reaction.login);
        if !matches!(reaction.vote, Vote::Up | Vote::Down)
            || !self.is_trusted(&reaction.login, authors)
        {
            return false;
        }
        let own_pr = same_login(&reaction.login, pr_author);
        !(own_pr && reaction.vote == Vote::Down && !authors.is_viewer(&voter))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Signal {
    pub pr: u64,
    pub comment_id: u64,
    pub marker: FindingMarker,
    pub file: String,
    pub title: String,
    pub at: String,
    pub up: u32,
    pub down: u32,
    pub resolved: bool,
    pub resolved_by_trusted: bool,
    pub outdated: bool,
    pub suggestion_applied: bool,
    pub trusted_replies: u32,
}

impl Signal {
    pub fn addressed(&self) -> bool {
        self.resolved && self.resolved_by_trusted && (self.outdated || self.suggestion_applied)
    }

    fn voted(&self) -> bool {
        self.up + self.down > 0
    }
}

pub fn signals(prs: &[HarvestPr], authors: &Authors) -> Vec<Signal> {
    let trust = Trusted::from_harvest(prs, authors);
    let mut out = Vec::new();
    for pr in prs {
        for thread in &pr.threads {
            if let Some(signal) = thread_signal(pr, thread, &trust, authors) {
                out.push(signal);
            }
        }
    }
    out
}

fn thread_signal(
    pr: &HarvestPr,
    thread: &HarvestThread,
    trust: &Trusted,
    authors: &Authors,
) -> Option<Signal> {
    let root = thread
        .comments
        .iter()
        .find(|comment| comment.reply_to.is_none())
        .or_else(|| thread.comments.first())?;
    let Attribution::ErFinding(marker) = attribute(&root.author, &root.body, authors) else {
        return None;
    };
    let (up, down) = counted_votes(root, &pr.author, trust, authors);
    let trusted_replies = thread
        .comments
        .iter()
        .filter(|comment| comment.id != root.id && parse_marker(&comment.body).is_none())
        .filter(|comment| trust.is_trusted(&comment.author.login, authors))
        .count();
    Some(Signal {
        pr: pr.number,
        comment_id: root.id,
        marker,
        file: thread.path.clone(),
        title: comment_title(&root.body),
        at: root.created_at.clone(),
        up,
        down,
        resolved: thread.resolved,
        resolved_by_trusted: thread
            .resolved_by
            .as_deref()
            .is_some_and(|login| trust.is_trusted(login, authors)),
        outdated: thread.outdated,
        suggestion_applied: thread.suggestion_applied,
        trusted_replies: u32::try_from(trusted_replies).unwrap_or(u32::MAX),
    })
}

fn counted_votes(
    root: &HarvestComment,
    pr_author: &str,
    trust: &Trusted,
    authors: &Authors,
) -> (u32, u32) {
    let mut seen: HashSet<(String, Vote)> = HashSet::new();
    let viewer = authors.viewer.as_deref().map(str::trim).unwrap_or_default();
    let others = root.reactions.iter().cloned();
    let own = root.viewer_vote.and_then(|vote| {
        (!viewer.is_empty()).then(|| Reaction {
            login: viewer.to_string(),
            vote,
        })
    });
    let (mut up, mut down) = (0u32, 0u32);
    for reaction in others.chain(own) {
        if !trust.counts(&reaction, pr_author, authors)
            || !seen.insert((reaction.login.trim().to_ascii_lowercase(), reaction.vote))
        {
            continue;
        }
        match reaction.vote {
            Vote::Up => up += 1,
            Vote::Down => down += 1,
            Vote::Unknown => {}
        }
    }
    (up, down)
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum GroupKey {
    Finding(String),
    LensCategory {
        lens: String,
        category: String,
        folder: String,
    },
}

impl GroupKey {
    fn text(&self) -> String {
        match self {
            Self::Finding(key) => key.clone(),
            Self::LensCategory {
                lens,
                category,
                folder,
            } => format!("lc:{lens}:{category}:{folder}"),
        }
    }
}

struct Group<'a> {
    key: GroupKey,
    signals: Vec<&'a Signal>,
}

impl Group<'_> {
    fn up(&self) -> u32 {
        self.signals.iter().map(|signal| signal.up).sum()
    }

    fn down(&self) -> u32 {
        self.signals.iter().map(|signal| signal.down).sum()
    }

    fn addressed(&self) -> u32 {
        let count = self
            .signals
            .iter()
            .filter(|signal| signal.addressed())
            .count();
        u32::try_from(count).unwrap_or(u32::MAX)
    }

    fn prs(&self) -> Vec<u64> {
        self.signals
            .iter()
            .filter(|signal| signal.voted())
            .map(|signal| signal.pr)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect()
    }

    fn newest(&self) -> Option<&Signal> {
        self.signals.iter().copied().max_by(|a, b| {
            time_of(&a.at)
                .cmp(&time_of(&b.at))
                .then_with(|| a.pr.cmp(&b.pr))
                .then_with(|| a.comment_id.cmp(&b.comment_id))
        })
    }

    fn distinct_findings(&self) -> usize {
        self.signals
            .iter()
            .map(|signal| signal.marker.key.as_str())
            .collect::<HashSet<_>>()
            .len()
    }
}

fn time_of(at: &str) -> i64 {
    parse_rfc3339_secs(at).unwrap_or(i64::MIN)
}

pub fn passes_vote_rule(up: u32, down: u32, addressed: u32, prs: usize) -> bool {
    let (up, down, addressed) = (u64::from(up), u64::from(down), u64::from(addressed));
    up + down >= u64::from(VOTE_MIN_COUNTED)
        && prs >= VOTE_MIN_PRS
        && 2 * down >= 6 * up + 3 * addressed
}

pub fn vote_rule(signals: &[Signal], run: &str, now: &str) -> Vec<MemoryEntry> {
    let mut groups: BTreeMap<GroupKey, Vec<&Signal>> = BTreeMap::new();
    for signal in signals {
        groups
            .entry(GroupKey::Finding(signal.marker.key.clone()))
            .or_default()
            .push(signal);
        if let Some(key) = lens_category_key(signal) {
            groups.entry(key).or_default().push(signal);
        }
    }
    let mut passing: Vec<(Group<'_>, u32, u32)> = groups
        .into_iter()
        .map(|(key, signals)| Group { key, signals })
        .filter(|group| matches!(group.key, GroupKey::Finding(_)) || group.distinct_findings() > 1)
        .filter_map(|group| {
            let (up, down) = (group.up(), group.down());
            passes_vote_rule(up, down, group.addressed(), group.prs().len())
                .then_some((group, up, down))
        })
        .collect();
    passing.sort_by(|(a, a_up, a_down), (b, b_up, b_down)| {
        b_down
            .cmp(a_down)
            .then_with(|| a_up.cmp(b_up))
            .then_with(|| a.key.cmp(&b.key))
    });
    passing
        .iter()
        .filter_map(|(group, up, down)| group_entry(group, *up, *down, run, now))
        .collect()
}

fn lens_category_key(signal: &Signal) -> Option<GroupKey> {
    let lens = signal.marker.lens.clone()?;
    let category = signal.marker.category.clone()?;
    let scope = folder_scope(&signal.file)?;
    let folder = scope.strip_suffix("/**")?.to_string();
    Some(GroupKey::LensCategory {
        lens,
        category,
        folder,
    })
}

fn group_entry(group: &Group<'_>, up: u32, down: u32, run: &str, now: &str) -> Option<MemoryEntry> {
    let newest = group.newest()?;
    let prs = group.prs();
    let total = up + down;
    let pr_list = pr_list(&prs);
    let (text, scope, lens, category) = match &group.key {
        GroupKey::Finding(_) => (
            format!(
                "Do not report \"{}\" in {}: voted down {down} of {total} times on GitHub ({pr_list}).",
                clean(&newest.title, VOTE_MAX_TITLE_CHARS),
                clean(&newest.file, VOTE_MAX_TEXT_CHARS),
            ),
            folder_scope(&newest.file),
            newest.marker.lens.clone().unwrap_or_default(),
            newest.marker.category.clone().unwrap_or_default(),
        ),
        GroupKey::LensCategory {
            lens,
            category,
            folder,
        } => (
            format!(
                "Findings of category {category} from the {lens} lens in {}/ were voted down {down} of {total} times on GitHub ({pr_list}).",
                clean(folder, VOTE_MAX_TEXT_CHARS),
            ),
            Some(format!("{folder}/**")),
            lens.clone(),
            category.clone(),
        ),
    };
    let key = group.key.text();
    Some(MemoryEntry {
        id: entry_id(&MemorySource::Learned, &format!("{GROUP_ID_PREFIX}{key}")),
        text: text.chars().take(VOTE_MAX_TEXT_CHARS).collect(),
        source: MemorySource::Learned,
        origin: MemoryOrigin::Learned {
            repeat_key: key.clone(),
            lens,
            category,
        },
        evidence: Vec::new(),
        enabled: false,
        created_at: now.to_string(),
        updated_at: now.to_string(),
        edited: false,
        scope,
        kind: Some(MemoryKind::Skip),
        proposal: Some(MemoryProposal {
            run: run.to_string(),
            pr: None,
            flow: FEEDBACK_FLOW.to_string(),
            from_contributor: false,
            finding_keys: vec![key],
            votes_up: Some(up),
            votes_down: Some(down),
            prs: prs.into_iter().take(VOTE_MAX_PROPOSAL_PRS).collect(),
            extra: serde_json::Map::new(),
        }),
        extra: serde_json::Map::new(),
    })
}

fn pr_list(prs: &[u64]) -> String {
    let shown: Vec<String> = prs
        .iter()
        .take(VOTE_MAX_TEXT_PRS)
        .map(|pr| format!("#{pr}"))
        .collect();
    let label = if prs.len() == 1 { "PR" } else { "PRs" };
    let more = prs.len().saturating_sub(VOTE_MAX_TEXT_PRS);
    if more == 0 {
        format!("{label} {}", shown.join(", "))
    } else {
        format!("{label} {} and {more} more", shown.join(", "))
    }
}

fn clean(raw: &str, max_chars: usize) -> String {
    let line = one_line(raw);
    let count = line.chars().count();
    if count <= max_chars {
        return line;
    }
    let mut cut: String = line.chars().take(max_chars.saturating_sub(1)).collect();
    cut.push('…');
    cut
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VoteOutcome {
    pub created: Vec<String>,
    pub changed: usize,
    pub skipped_rejected: usize,
    pub skipped_cap: usize,
}

impl VoteOutcome {
    pub fn wrote(&self) -> bool {
        !self.created.is_empty() || self.changed > 0
    }
}

pub fn apply_votes(entries: &mut Vec<MemoryEntry>, proposed: Vec<MemoryEntry>) -> VoteOutcome {
    let mut outcome = VoteOutcome::default();
    let rejected: HashSet<String> = entries
        .iter()
        .filter(|held| is_rejected(held))
        .map(|held| folded(&held.text))
        .collect();
    for entry in proposed {
        if rejected.contains(&folded(&entry.text)) {
            outcome.skipped_rejected += 1;
            continue;
        }
        if entries.iter().any(|held| held.id == entry.id) {
            if upsert(entries, entry) {
                outcome.changed += 1;
            }
            continue;
        }
        let text = folded(&entry.text);
        if entries.iter().any(|held| folded(&held.text) == text) {
            continue;
        }
        if outcome.created.len() >= VOTE_MAX_NEW_ENTRIES {
            outcome.skipped_cap += 1;
            continue;
        }
        outcome.created.push(entry.id.clone());
        entries.push(entry);
    }
    outcome
}

fn is_rejected(entry: &MemoryEntry) -> bool {
    let proposal = entry.source == MemorySource::Learned || entry.proposed_by_agent();
    proposal && !entry.enabled && entry.edited
}

fn folded(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn suggestion_applied(comment_body: &str, file_at_merge: &str, line: Option<usize>) -> bool {
    let Some(line) = line.filter(|line| *line > 0) else {
        return false;
    };
    let Some(block) = suggestion_block(comment_body) else {
        return false;
    };
    if block.iter().all(|text| text.trim().is_empty()) {
        return false;
    }
    let file: Vec<&str> = file_at_merge.lines().map(str::trim_end).collect();
    if block.len() > file.len() {
        return false;
    }
    let anchor = line - 1;
    let first = anchor.saturating_sub(SUGGESTION_NEAR_LINES + block.len());
    let last = (anchor + SUGGESTION_NEAR_LINES).min(file.len() - block.len());
    (first..=last).any(|start| {
        file.get(start..start + block.len())
            .is_some_and(|window| window.iter().zip(&block).all(|(a, b)| a == b))
    })
}

fn suggestion_block(body: &str) -> Option<Vec<&str>> {
    let mut lines = body.lines();
    let fence = loop {
        let line = lines.next()?.trim();
        let rest = line.trim_start_matches('`');
        let ticks = line.len() - rest.len();
        if ticks >= 3 && rest.trim() == "suggestion" {
            break ticks;
        }
    };
    let mut block = Vec::new();
    for line in lines {
        let trimmed = line.trim();
        if trimmed.len() >= fence && trimmed.trim_start_matches('`').is_empty() {
            return Some(block);
        }
        block.push(line.trim_end());
    }
    None
}

#[cfg(test)]
mod tests;
