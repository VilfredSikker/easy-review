use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use er_core::knowledge::freshness::{
    doc_routes, freshness, instruction_freshness, FileChange, Freshness, HeadLines, Since,
    UnknownReason, WholeRepoDoc, MAX_COUNTED_FILES,
};
use er_core::knowledge::{is_commit, KnowledgeDoc};
use er_core::repo_profile::TREE_LISTING_MAX_BYTES;
use er_git::{Git, GitError};
use er_store::ArtifactStore;

use crate::repo_profile::{instruction_files_now, stored_profile, ProfileSource};

const PRESENCE_CHUNK: usize = 100;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct DocKey {
    commit: String,
    head: String,
    routes: Vec<String>,
    threshold: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct DiffKey {
    commit: String,
    head: String,
}

#[derive(Debug)]
enum Diff {
    Changes(Vec<FileChange>),
    CommitMissing,
    TooLarge,
}

#[derive(Debug, Default)]
struct RootCache {
    generation: u64,
    docs: HashMap<DocKey, Freshness>,
    diffs: HashMap<DiffKey, Arc<Diff>>,
    trees: HashMap<String, Arc<Vec<String>>>,
    counts: HashMap<DiffKey, Option<u64>>,
}

#[derive(Debug, Default)]
pub struct FreshnessCache {
    roots: HashMap<String, RootCache>,
}

fn too_large(error: &GitError) -> bool {
    matches!(error, GitError::Spawn { source, .. } if source.kind() == std::io::ErrorKind::InvalidData)
}

impl FreshnessCache {
    pub fn new() -> Self {
        Self::default()
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.roots.values().map(|root| root.docs.len()).sum()
    }

    pub fn doc_freshness(
        &mut self,
        git: &dyn Git,
        root: &str,
        head: &str,
        generation: u64,
        doc: &KnowledgeDoc,
        threshold: u8,
    ) -> Result<Freshness, GitError> {
        let Some(commit) = doc.commit.as_deref().filter(|_| !doc.routes.is_empty()) else {
            return Ok(freshness(
                doc,
                Since::Changes(&[]),
                &HeadLines::default(),
                threshold,
            ));
        };
        self.root(root, generation)
            .doc_freshness(git, root, head, commit, doc, threshold)
    }

    pub fn commits_since(
        &mut self,
        git: &dyn Git,
        root: &str,
        head: &str,
        generation: u64,
        commit: &str,
    ) -> Option<u64> {
        if !is_commit(commit) || !is_commit(head) {
            return None;
        }
        let key = DiffKey {
            commit: commit.to_string(),
            head: head.to_string(),
        };
        let cache = self.root(root, generation);
        if let Some(held) = cache.counts.get(&key) {
            return *held;
        }
        let counted = git
            .rev_list_count(root, &format!("{commit}..{head}"))
            .ok()
            .and_then(|count| count.trim().parse().ok());
        cache.counts.insert(key, counted);
        counted
    }

    fn root(&mut self, root: &str, generation: u64) -> &mut RootCache {
        let cache = self.roots.entry(root.to_string()).or_default();
        if cache.generation != generation {
            *cache = RootCache {
                generation,
                ..RootCache::default()
            };
        }
        cache
    }
}

impl RootCache {
    fn doc_freshness(
        &mut self,
        git: &dyn Git,
        root: &str,
        head: &str,
        commit: &str,
        doc: &KnowledgeDoc,
        threshold: u8,
    ) -> Result<Freshness, GitError> {
        let key = DocKey {
            commit: commit.to_string(),
            head: head.to_string(),
            routes: doc.routes.clone(),
            threshold,
        };
        if let Some(held) = self.docs.get(&key) {
            return Ok(held.clone());
        }
        let diff = self.diff(git, root, commit, head)?;
        let computed = match diff.as_ref() {
            Diff::CommitMissing => {
                freshness(doc, Since::CommitMissing, &HeadLines::default(), threshold)
            }
            Diff::TooLarge => Freshness::unknown(UnknownReason::TooLarge),
            Diff::Changes(changes) => match self.head_lines(git, root, head, doc, changes) {
                Ok(lines) => freshness(doc, Since::Changes(changes), &lines, threshold),
                Err(error) if too_large(&error) => Freshness::unknown(UnknownReason::TooLarge),
                Err(error) => return Err(error),
            },
        };
        self.docs.insert(key, computed.clone());
        Ok(computed)
    }

    fn diff(
        &mut self,
        git: &dyn Git,
        root: &str,
        commit: &str,
        head: &str,
    ) -> Result<Arc<Diff>, GitError> {
        let key = DiffKey {
            commit: commit.to_string(),
            head: head.to_string(),
        };
        if let Some(held) = self.diffs.get(&key) {
            return Ok(Arc::clone(held));
        }
        let diff = match read_diff(git, root, commit, head) {
            Err(error) if too_large(&error) => Diff::TooLarge,
            read => read?,
        };
        let diff = Arc::new(diff);
        self.diffs.insert(key, Arc::clone(&diff));
        Ok(diff)
    }

    fn tree(
        &mut self,
        git: &dyn Git,
        root: &str,
        head: &str,
    ) -> Result<Arc<Vec<String>>, GitError> {
        if let Some(held) = self.trees.get(head) {
            return Ok(Arc::clone(held));
        }
        let paths: Vec<String> = git
            .regular_files_at(root, head, TREE_LISTING_MAX_BYTES)?
            .into_iter()
            .map(|file| file.path)
            .collect();
        let paths = Arc::new(paths);
        self.trees.insert(head.to_string(), Arc::clone(&paths));
        Ok(paths)
    }

    fn head_lines(
        &mut self,
        git: &dyn Git,
        root: &str,
        head: &str,
        doc: &KnowledgeDoc,
        changes: &[FileChange],
    ) -> Result<HeadLines, GitError> {
        let routes = doc_routes(doc);
        let tree = self.tree(git, root, head)?;
        let routed: Vec<&String> = tree.iter().filter(|path| routes.matches(path)).collect();
        let changed: HashSet<&str> = changes.iter().map(|change| change.path.as_str()).collect();
        let (first, rest): (Vec<&String>, Vec<&String>) = routed
            .iter()
            .partition(|path| changed.contains(path.as_str()));
        let moved_out: Vec<String> = changes
            .iter()
            .filter(|change| {
                !change.binary
                    && change
                        .old_path
                        .as_deref()
                        .is_some_and(|old| routes.matches(old))
                    && !routes.matches(&change.path)
            })
            .map(|change| change.path.clone())
            .collect();
        let counted: Vec<String> = first
            .into_iter()
            .chain(rest)
            .take(MAX_COUNTED_FILES)
            .cloned()
            .collect();
        let uncounted = routed.len() - counted.len();
        let wanted: Vec<String> = counted.into_iter().chain(moved_out).collect();
        let counted = if wanted.is_empty() {
            HashMap::new()
        } else {
            git.line_counts_at(root, head, &wanted)?
        };
        Ok(HeadLines { counted, uncounted })
    }
}

fn read_diff(git: &dyn Git, root: &str, commit: &str, head: &str) -> Result<Diff, GitError> {
    if commit == head {
        return Ok(Diff::Changes(Vec::new()));
    }
    if git
        .rev_parse_verify(root, &format!("{commit}^{{commit}}"))?
        .is_none()
    {
        return Ok(Diff::CommitMissing);
    }
    let stats = git.diff_numstat(root, commit, head, &[])?;
    let maybe_new: Vec<String> = stats
        .iter()
        .filter(|stat| stat.old_path.is_none() && stat.removed == 0)
        .map(|stat| stat.path.clone())
        .collect();
    let mut present = HashSet::new();
    for chunk in maybe_new.chunks(PRESENCE_CHUNK) {
        present.extend(git.paths_present_at(root, commit, chunk)?);
    }
    Ok(Diff::Changes(
        stats
            .into_iter()
            .map(|stat| FileChange {
                new_file: stat.old_path.is_none()
                    && stat.removed == 0
                    && !present.contains(&stat.path),
                path: stat.path,
                old_path: stat.old_path,
                added: stat.added,
                removed: stat.removed,
                binary: stat.binary,
            })
            .collect(),
    ))
}

pub fn instruction_docs(
    git: &dyn Git,
    store: &ArtifactStore,
    source: &ProfileSource<'_>,
) -> anyhow::Result<Vec<WholeRepoDoc>> {
    let stored = stored_profile(store, source)?;
    let current = instruction_files_now(git, source)?;
    Ok(instruction_freshness(stored.as_ref(), &current))
}

#[cfg(test)]
mod tests;
