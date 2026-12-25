use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use er_core::ai_state::AiState;
use er_core::identity::finding_key;
use er_core::review::{ErReview, Finding, RiskLevel};
use er_protocol as wire;
use er_store::kinds::experts::load_expert_reviews;
use er_store::kinds::loader::load_ai_state;
use er_store::{ArtifactStore, JsonMark, Scope};

use crate::analytics_resource::repo_slug;
use crate::annotations_resource::open_rows;

const MARK_DEPTH: usize = 3;

type Mark = Vec<JsonMark>;

#[derive(Clone, Default)]
pub struct RepoFindingsCache {
    held: Arc<Mutex<Held>>,
}

#[derive(Default)]
struct Held {
    stamp: u64,
    announced: u64,
    repos: BTreeMap<String, Entry>,
}

struct Entry {
    mark: Mark,
    version: u64,
    value: wire::RepoFindings,
}

impl RepoFindingsCache {
    pub fn read(&self, remote: &str) -> (u64, wire::RepoFindings) {
        let store = ArtifactStore::new(er_store::root::storage_root());
        let scopes = scopes_of(&store, remote);
        let mark = mark_of(&store, &scopes);
        if let Some(entry) = self.lock().repos.get(remote) {
            if entry.mark == mark {
                return (entry.version, entry.value.clone());
            }
        }
        let value = build(&store, remote, &scopes);
        let mut held = self.lock();
        let version = match held.repos.get(remote) {
            Some(entry) if entry.value == value => entry.version,
            _ => {
                held.stamp += 1;
                held.stamp
            }
        };
        held.repos.insert(
            remote.to_string(),
            Entry {
                mark,
                version,
                value: value.clone(),
            },
        );
        (version, value)
    }

    pub fn versions(&self) -> Vec<(String, u64)> {
        self.lock()
            .repos
            .iter()
            .map(|(remote, entry)| (remote.clone(), entry.version))
            .collect()
    }

    pub fn take_moved(&self) -> bool {
        let remotes: Vec<String> = self.lock().repos.keys().cloned().collect();
        for remote in remotes {
            self.read(&remote);
        }
        let mut held = self.lock();
        let moved = held.stamp != held.announced;
        held.announced = held.stamp;
        moved
    }

    fn lock(&self) -> MutexGuard<'_, Held> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn scopes_of(store: &ArtifactStore, remote: &str) -> Vec<Scope> {
    let Some(repo) = repo_slug(remote) else {
        return Vec::new();
    };
    let mut scopes = store.pr_scopes(&repo);
    scopes.extend(store.branch_bucket_scopes(&repo));
    scopes
}

fn mark_of(store: &ArtifactStore, scopes: &[Scope]) -> Mark {
    scopes
        .iter()
        .flat_map(|scope| store.json_marks(scope, MARK_DEPTH))
        .collect()
}

struct Found {
    row: wire::RepoFindingRow,
    rank: u8,
}

fn build(store: &ArtifactStore, remote: &str, scopes: &[Scope]) -> wire::RepoFindings {
    let mut seen = BTreeSet::new();
    let mut found = Vec::new();
    for scope in scopes {
        collect(store, scope, &mut seen, &mut found);
    }
    found.sort_by(|a, b| {
        a.rank
            .cmp(&b.rank)
            .then_with(|| b.row.pr.cmp(&a.row.pr))
            .then_with(|| a.row.branch.cmp(&b.row.branch))
            .then_with(|| a.row.file.cmp(&b.row.file))
            .then_with(|| a.row.line.cmp(&b.row.line))
            .then_with(|| a.row.finding_id.cmp(&b.row.finding_id))
    });
    wire::RepoFindings {
        repo: remote.to_string(),
        findings: found.into_iter().map(|found| found.row).collect(),
    }
}

type Seen = BTreeSet<(Option<u64>, Option<String>, String)>;

fn collect(store: &ArtifactStore, scope: &Scope, seen: &mut Seen, found: &mut Vec<Found>) {
    let dir = store.scope_dir(scope).to_string_lossy().into_owned();
    let Some(hash) = review_hash(&dir) else {
        return;
    };
    let ai = load_ai_state(&dir, &hash, None);
    let (pr, slug) = match scope {
        Scope::Pr { number, .. } => (Some(*number), None),
        Scope::Branch { branch, .. } => (None, Some(branch.as_str())),
        _ => return,
    };
    let branch = slug.map(|slug| {
        ai.review
            .as_ref()
            .map(|review| review.head_branch.trim())
            .filter(|head| !head.is_empty())
            .unwrap_or(slug)
            .to_string()
    });
    let decided = decided_keys(&ai);
    for (file, finding) in open_rows(&ai) {
        let key = finding_key(file, finding.line_start, finding.hunk_index, &finding.title);
        if decided.contains(key.as_str()) && !finding.recurring {
            continue;
        }
        if !seen.insert((pr, branch.clone(), key)) {
            continue;
        }
        found.push(Found {
            rank: rank(finding),
            row: row(file, finding, pr, branch.clone()),
        });
    }
}

fn review_hash(dir: &str) -> Option<String> {
    er_store::layout::read_found::<ErReview>(dir, ())
        .map(|review| review.diff_hash)
        .or_else(|| {
            load_expert_reviews(dir)
                .into_iter()
                .next()
                .map(|expert| expert.diff_hash)
        })
}

fn decided_keys(ai: &AiState) -> BTreeSet<&str> {
    ai.dispositions
        .iter()
        .flat_map(|held| &held.dispositions)
        .map(|record| record.key.as_str())
        .collect()
}

const fn rank(finding: &Finding) -> u8 {
    match finding.severity {
        RiskLevel::High => 0,
        RiskLevel::Medium => 1,
        RiskLevel::Low => 2,
        RiskLevel::Info => 3,
    }
}

fn row(
    file: &str,
    finding: &Finding,
    pr: Option<u64>,
    branch: Option<String>,
) -> wire::RepoFindingRow {
    let severity = match finding.severity {
        RiskLevel::High => "high",
        RiskLevel::Medium => "medium",
        RiskLevel::Low => "low",
        RiskLevel::Info => "info",
    };
    wire::RepoFindingRow {
        finding_id: finding.id.clone(),
        pr,
        branch,
        title: finding.title.clone(),
        severity: severity.to_string(),
        file: file.to_string(),
        line: finding.line_start.map(|line| line as u64),
    }
}

#[cfg(test)]
mod tests;
