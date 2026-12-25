use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use er_core::knowledge::freshness::{
    freshness, instruction_freshness, routes_path, FileChange, Freshness, HeadLines, Since,
    WholeRepoDoc, MAX_COUNTED_FILES,
};
use er_core::knowledge::KnowledgeDoc;
use er_core::repo_profile::TREE_LISTING_MAX_BYTES;
use er_git::{Git, GitError};
use er_store::ArtifactStore;

use crate::repo_profile::{instruction_files_now, stored_profile, ProfileSource};

const PRESENCE_CHUNK: usize = 100;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct DocKey {
    root: String,
    commit: String,
    head: String,
    routes: u64,
    threshold: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct DiffKey {
    root: String,
    commit: String,
    head: String,
}

#[derive(Debug)]
enum Diff {
    Changes(Vec<FileChange>),
    CommitMissing,
}

#[derive(Debug, Default)]
pub struct FreshnessCache {
    generation: u64,
    docs: HashMap<DocKey, Freshness>,
    diffs: HashMap<DiffKey, Arc<Diff>>,
    trees: HashMap<(String, String), Arc<Vec<String>>>,
}

fn routes_hash(routes: &[String]) -> u64 {
    let mut hasher = DefaultHasher::new();
    routes.hash(&mut hasher);
    hasher.finish()
}

impl FreshnessCache {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.docs.len()
    }

    pub fn is_empty(&self) -> bool {
        self.docs.is_empty()
    }

    fn settle(&mut self, generation: u64) {
        if generation != self.generation {
            self.generation = generation;
            self.docs.clear();
            self.diffs.clear();
            self.trees.clear();
        }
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
        self.settle(generation);
        let Some(commit) = doc.commit.as_deref().filter(|_| !doc.routes.is_empty()) else {
            return Ok(freshness(
                doc,
                Since::Changes(&[]),
                &HeadLines::default(),
                threshold,
            ));
        };
        let key = DocKey {
            root: root.to_string(),
            commit: commit.to_string(),
            head: head.to_string(),
            routes: routes_hash(&doc.routes),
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
            Diff::Changes(changes) => {
                let lines = self.head_lines(git, root, head, doc, changes)?;
                freshness(doc, Since::Changes(changes), &lines, threshold)
            }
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
            root: root.to_string(),
            commit: commit.to_string(),
            head: head.to_string(),
        };
        if let Some(held) = self.diffs.get(&key) {
            return Ok(Arc::clone(held));
        }
        let diff = Arc::new(read_diff(git, root, commit, head)?);
        self.diffs.insert(key, Arc::clone(&diff));
        Ok(diff)
    }

    fn tree(
        &mut self,
        git: &dyn Git,
        root: &str,
        head: &str,
    ) -> Result<Arc<Vec<String>>, GitError> {
        let key = (root.to_string(), head.to_string());
        if let Some(held) = self.trees.get(&key) {
            return Ok(Arc::clone(held));
        }
        let paths: Vec<String> = git
            .regular_files_at(root, head, TREE_LISTING_MAX_BYTES)?
            .into_iter()
            .map(|file| file.path)
            .collect();
        let paths = Arc::new(paths);
        self.trees.insert(key, Arc::clone(&paths));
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
        let tree = self.tree(git, root, head)?;
        let routed: Vec<&String> = tree.iter().filter(|path| routes_path(doc, path)).collect();
        let changed: HashSet<&str> = changes.iter().map(|change| change.path.as_str()).collect();
        let (first, rest): (Vec<&String>, Vec<&String>) = routed
            .iter()
            .partition(|path| changed.contains(path.as_str()));
        let counted: Vec<String> = first
            .into_iter()
            .chain(rest)
            .take(MAX_COUNTED_FILES)
            .cloned()
            .collect();
        let uncounted = routed.len() - counted.len();
        let counted = if counted.is_empty() {
            HashMap::new()
        } else {
            git.line_counts_at(root, head, &counted)?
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
