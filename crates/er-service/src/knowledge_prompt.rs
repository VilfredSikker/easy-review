use std::sync::atomic::{AtomicU64, Ordering};

use er_agent::prompts::RepoSections;
use er_core::activity::{DocRead, ReadTally};
use er_core::arch::prompt::render_parts_section;
use er_core::arch::{parts_for_paths, ArchFacts};
use er_core::knowledge::freshness::FreshnessState;
use er_core::knowledge::prompt::{
    is_review_md, render_knowledge_section_within, PromptDoc, KNOWLEDGE_PROMPT_MAX_BYTES,
};
use er_git::Git;
use er_store::kinds::arch_map::load_arch_map;
use er_store::kinds::repo_txn::with_repo_lock;
use er_store::ArtifactStore;

use crate::knowledge::freshness::FreshnessCache;
use crate::knowledge::{default_branch_head, routed_docs, KnowledgeRepo};
use crate::memory_prompt::{memory_prompt, owner_repo};

static RUN_SEQ: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReviewContext {
    memory: Option<String>,
    knowledge: Option<String>,
    parts: Option<String>,
    reads: Option<Reads>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Reads {
    owner: String,
    repo: String,
    docs: Vec<DocRead>,
    memory: Vec<String>,
}

pub fn diff_paths(raw_diff: &str) -> Vec<String> {
    let mut paths: Vec<String> = er_core::diff::parse_diff_headers(raw_diff)
        .into_iter()
        .map(|header| header.path)
        .filter(|path| !path.is_empty())
        .collect();
    paths.sort();
    paths.dedup();
    paths
}

pub fn review_context(
    git: &dyn Git,
    repo_root: &str,
    remote_repo: Option<&str>,
    raw_diff: &str,
) -> ReviewContext {
    review_context_for_paths(git, repo_root, remote_repo, &diff_paths(raw_diff))
}

pub fn review_context_for_paths(
    git: &dyn Git,
    repo_root: &str,
    remote_repo: Option<&str>,
    paths: &[String],
) -> ReviewContext {
    let Some((owner, repo)) = owner_repo(git, repo_root, remote_repo) else {
        return ReviewContext::default();
    };
    let memory = memory_prompt(&owner, &repo, paths);
    let parts = parts_prompt(&owner, &repo, paths);
    let budget = KNOWLEDGE_PROMPT_MAX_BYTES.saturating_sub(parts.as_ref().map_or(0, String::len));
    let knowledge = knowledge_prompt(git, repo_root, &owner, &repo, paths, budget);
    let docs: Vec<DocRead> = knowledge
        .as_ref()
        .map(|rendered| {
            rendered
                .sent
                .iter()
                .map(|doc| DocRead::new(doc.id.clone(), doc.out_of_date))
                .collect()
        })
        .unwrap_or_default();
    let sent_memory = memory
        .as_ref()
        .map(|prompt| prompt.sent.clone())
        .unwrap_or_default();
    let reads = (!docs.is_empty() || !sent_memory.is_empty()).then_some(Reads {
        owner,
        repo,
        docs,
        memory: sent_memory,
    });
    ReviewContext {
        memory: memory.map(|prompt| prompt.section),
        knowledge: knowledge.map(|rendered| rendered.section),
        parts,
        reads,
    }
}

impl ReviewContext {
    pub fn memory(&self) -> Option<&str> {
        self.memory.as_deref()
    }

    pub fn knowledge(&self) -> Option<&str> {
        self.knowledge.as_deref()
    }

    pub fn parts(&self) -> Option<&str> {
        self.parts.as_deref()
    }

    pub fn sections(&self) -> RepoSections<'_> {
        RepoSections {
            memory: self.memory(),
            knowledge: self.knowledge(),
            parts: self.parts(),
        }
    }

    pub fn apply(&self, prompt: String) -> String {
        self.sections().apply(prompt)
    }

    pub fn record_reads(&self, pr: Option<u64>, flow: &str) {
        let Some(reads) = &self.reads else {
            return;
        };
        let store = ArtifactStore::new(er_store::root::storage_root());
        let tally = ReadTally::new(
            fresh_run_id(),
            pr,
            flow,
            reads.docs.clone(),
            reads.memory.clone(),
        );
        let recorded = with_repo_lock(&store, &reads.owner, &reads.repo, |txn| {
            txn.record_reads(tally)
        });
        if let Err(error) = recorded {
            log::warn!("The journal did not record what a review read: {error}");
        }
    }
}

pub(crate) fn fresh_run_id() -> String {
    let seq = RUN_SEQ.fetch_add(1, Ordering::Relaxed);
    format!("run-{}-{seq}", er_core::clock::now_epoch_ms())
}

fn knowledge_prompt(
    git: &dyn Git,
    repo_root: &str,
    owner: &str,
    repo: &str,
    paths: &[String],
    budget: usize,
) -> Option<er_core::knowledge::prompt::RenderedKnowledge> {
    let paths: Vec<String> = paths
        .iter()
        .filter(|path| !is_review_md(path))
        .cloned()
        .collect();
    if paths.is_empty() {
        return None;
    }
    let store = ArtifactStore::new(er_store::root::storage_root());
    let artifact = match KnowledgeRepo::new(&store, owner, repo).read() {
        Ok(artifact) => artifact,
        Err(error) => {
            log::warn!("Reviews read no knowledge docs: {error}");
            return None;
        }
    };
    let threshold = artifact.settings.stale_threshold_pct;
    let routed = routed_docs(artifact, &paths);
    if routed.is_empty() {
        return None;
    }
    let head = (!repo_root.is_empty())
        .then(|| default_branch_head(git, repo_root).ok())
        .flatten();
    let mut cache = FreshnessCache::new();
    let docs: Vec<PromptDoc> = routed
        .into_iter()
        .map(|routed| {
            let out_of_date = head.as_deref().is_some_and(|head| {
                cache
                    .doc_freshness(git, repo_root, head, 0, &routed.doc, threshold)
                    .is_ok_and(|freshness| freshness.state == FreshnessState::OutOfDate)
            });
            PromptDoc {
                id: routed.doc.id,
                title: routed.doc.title,
                body: routed.doc.body,
                paths: routed.paths,
                out_of_date,
            }
        })
        .collect();
    render_knowledge_section_within(&docs, budget)
}

fn parts_prompt(owner: &str, repo: &str, paths: &[String]) -> Option<String> {
    if paths.is_empty() {
        return None;
    }
    let store = ArtifactStore::new(er_store::root::storage_root());
    let run = load_arch_map(owner, repo, &store)?.latest().cloned()?;
    let facts = match ArchFacts::parse(&run.map) {
        Ok(facts) => facts,
        Err(error) => {
            log::warn!("Reviews read no er Map parts: {error}");
            return None;
        }
    };
    render_parts_section(&parts_for_paths(&facts, paths), &run.commit)
}

#[cfg(test)]
mod tests;
