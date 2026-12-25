use super::KnowledgeDoc;
use crate::repo_profile::{InstructionFile, InstructionKind, RepoProfile};
use crate::routes::RouteSet;
use std::collections::{BTreeMap, HashMap};

pub const MOST_CHANGED: usize = 5;
pub const MAX_COUNTED_FILES: usize = 2000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileChange {
    pub path: String,
    pub old_path: Option<String>,
    pub added: u64,
    pub removed: u64,
    pub binary: bool,
    pub new_file: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Since<'a> {
    Changes(&'a [FileChange]),
    CommitMissing,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HeadLines {
    pub counted: HashMap<String, u64>,
    pub uncounted: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnknownReason {
    NoStamp,
    CommitMissing,
    NoRoutes,
    NothingRouted,
    NotSetUp,
    TooLarge,
}

impl UnknownReason {
    pub const fn label(self) -> &'static str {
        match self {
            Self::NoStamp => "no commit stamp",
            Self::CommitMissing => "commit missing",
            Self::NoRoutes => "no routes",
            Self::NothingRouted => "routes match no file",
            Self::NotSetUp => "not read by repo setup",
            Self::TooLarge => "too much changed to read",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FreshnessState {
    Current,
    Aging,
    OutOfDate,
    Unknown(UnknownReason),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangedFile {
    pub path: String,
    pub lines: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Freshness {
    pub state: FreshnessState,
    pub changed_pct: u8,
    pub changed_lines: u64,
    pub routed_lines: u64,
    pub new_files: Vec<String>,
    pub most_changed: Vec<ChangedFile>,
    pub approximate: bool,
}

impl Freshness {
    pub const fn unknown(reason: UnknownReason) -> Self {
        Self {
            state: FreshnessState::Unknown(reason),
            changed_pct: 0,
            changed_lines: 0,
            routed_lines: 0,
            new_files: Vec::new(),
            most_changed: Vec::new(),
            approximate: false,
        }
    }
}

pub fn doc_routes(doc: &KnowledgeDoc) -> RouteSet {
    RouteSet::new(&doc.routes)
}

pub fn freshness(
    doc: &KnowledgeDoc,
    numstat: Since<'_>,
    line_totals: &HeadLines,
    threshold: u8,
) -> Freshness {
    if doc.commit.is_none() {
        return Freshness::unknown(UnknownReason::NoStamp);
    }
    if doc.routes.is_empty() {
        return Freshness::unknown(UnknownReason::NoRoutes);
    }
    let Since::Changes(changes) = numstat else {
        return Freshness::unknown(UnknownReason::CommitMissing);
    };
    let set = doc_routes(doc);
    let routed = |path: &str| set.matches(path);
    let mut per_file: BTreeMap<&str, u64> = BTreeMap::new();
    let mut new_files = Vec::new();
    for change in changes.iter().filter(|change| !change.binary) {
        let here = routed(&change.path);
        let before = change.old_path.as_deref().map_or(here, routed);
        if !here && !before {
            continue;
        }
        let edited = change.added.max(change.removed);
        let at_head = || {
            line_totals
                .counted
                .get(&change.path)
                .copied()
                .unwrap_or(0)
                .max(edited)
        };
        let lines = if here && (change.new_file || !before) {
            new_files.push(change.path.clone());
            at_head()
        } else if !here {
            at_head()
        } else {
            edited
        };
        if lines > 0 {
            *per_file.entry(change.path.as_str()).or_default() += lines;
        }
    }
    let counted: Vec<u64> = line_totals
        .counted
        .iter()
        .filter(|(path, _)| routed(path))
        .map(|(_, lines)| *lines)
        .collect();
    let counted_sum: u64 = counted.iter().sum();
    let approximate = line_totals.uncounted > 0;
    let estimated = if approximate && !counted.is_empty() {
        let average = u128::from(counted_sum) / counted.len() as u128;
        u64::try_from(average * line_totals.uncounted as u128).unwrap_or(u64::MAX)
    } else {
        0
    };
    let routed_lines = counted_sum.saturating_add(estimated);
    let changed_lines: u64 = per_file.values().sum();
    let mut most_changed: Vec<ChangedFile> = per_file
        .into_iter()
        .map(|(path, lines)| ChangedFile {
            path: path.to_string(),
            lines,
        })
        .collect();
    most_changed.sort_by(|a, b| b.lines.cmp(&a.lines).then_with(|| a.path.cmp(&b.path)));
    most_changed.truncate(MOST_CHANGED);
    new_files.sort();
    let (state, changed_pct) = grade(changed_lines, routed_lines, threshold);
    Freshness {
        state,
        changed_pct,
        changed_lines,
        routed_lines,
        new_files,
        most_changed,
        approximate,
    }
}

fn grade(changed: u64, total: u64, threshold: u8) -> (FreshnessState, u8) {
    if total == 0 {
        if changed == 0 {
            return (FreshnessState::Unknown(UnknownReason::NothingRouted), 0);
        }
        return (FreshnessState::OutOfDate, 100);
    }
    let threshold = u128::from(threshold.clamp(1, 100));
    let scaled = u128::from(changed) * 100;
    let total = u128::from(total);
    let pct = u8::try_from((scaled / total).min(100)).unwrap_or(100);
    let state = if scaled >= threshold * total {
        FreshnessState::OutOfDate
    } else if scaled * 2 >= threshold * total {
        FreshnessState::Aging
    } else {
        FreshnessState::Current
    };
    (state, pct)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WholeRepoDoc {
    pub path: String,
    pub kind: InstructionKind,
    pub state: FreshnessState,
}

pub fn instruction_freshness(
    stored: Option<&RepoProfile>,
    current: &[InstructionFile],
) -> Vec<WholeRepoDoc> {
    let held: HashMap<&str, &str> = stored
        .map(|profile| {
            profile
                .instruction_files
                .iter()
                .map(|file| (file.path.as_str(), file.hash.as_str()))
                .collect()
        })
        .unwrap_or_default();
    let mut docs: Vec<WholeRepoDoc> = current
        .iter()
        .filter(|file| !matches!(file.kind, InstructionKind::Unknown(_)))
        .map(|file| WholeRepoDoc {
            path: file.path.clone(),
            kind: file.kind.clone(),
            state: match held.get(file.path.as_str()) {
                None => FreshnessState::Unknown(UnknownReason::NotSetUp),
                Some(hash) if *hash == file.hash => FreshnessState::Current,
                Some(_) => FreshnessState::OutOfDate,
            },
        })
        .collect();
    docs.sort_by(|a, b| a.path.cmp(&b.path));
    docs
}

#[cfg(test)]
mod tests;
