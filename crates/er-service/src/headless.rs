//! What the MCP server calls: PR resolution, the review queue, the sidecar
//! summary, diagram uploads, and the review feedback and repo memory tools.
//!
//! These are plain functions over the store and the ports. MCP calls them
//! from its own runtime and starts no workspace actor (ADR 0075).

pub mod agent_text;
pub mod browser_annotations;
pub mod diagram_upload;
pub mod item_commit;
pub mod open_items;
pub mod pr_resolve;
pub mod pr_review_feedback;
pub mod repo_knowledge;
pub mod repo_memory;
pub mod review_queue;
pub mod sidecar_summary;

pub use crate::agent_jobs::sidecar_upload::{
    artifact_specs_for_dir, PreparedReviewKit, SidecarKind, UploadArtifactsRequest,
    UploadArtifactsResult,
};
pub use er_core::diff::ProdDiffStats;
pub use er_github::ports::Ports;
pub use er_github::{parse_github_pr_url, with_gh_sentence, RepoSlug};

use crate::agent_jobs::sidecar_upload::DiffInputs;
use er_github::ThreadAddressingSummary;
use review_queue::QueuePr;

pub fn store_audit() {
    crate::store_registry::startup_audit(
        crate::store_registry::FrontEnd::Mcp,
        &crate::store_registry::registry(),
    );
}

pub fn gh_pr_prod_diff_stats(
    ports: &Ports,
    owner: &str,
    repo: &str,
    number: u64,
) -> anyhow::Result<ProdDiffStats> {
    er_github::gh_pr_prod_diff_stats(&*ports.git, &*ports.github, owner, repo, number)
}

pub fn prepare_review_kit(
    ports: &Ports,
    owner: &str,
    repo: &str,
    pr: u64,
    kinds: &[SidecarKind],
    ignore_globs: &[String],
) -> anyhow::Result<PreparedReviewKit> {
    crate::agent_jobs::sidecar_upload::prepare_review_kit(
        &*ports.git,
        &*ports.github,
        owner,
        repo,
        pr,
        kinds,
        &review_diff_inputs(ignore_globs),
    )
}

pub(crate) fn review_diff_inputs(ignore_globs: &[String]) -> DiffInputs<'_> {
    DiffInputs {
        ignore_globs,
        ensure_review_inputs: &crate::config::ensure_review_inputs_from_config,
    }
}

pub fn upload_pr_artifacts(
    ports: &Ports,
    req: UploadArtifactsRequest,
) -> anyhow::Result<UploadArtifactsResult> {
    crate::agent_jobs::sidecar_upload::upload_pr_artifacts(
        &*ports.git,
        &*ports.github,
        req,
        &review_diff_inputs(&[]),
    )
}

pub fn pr_title(ports: &Ports, owner: &str, repo: &str, number: u64) -> Option<String> {
    ports.github.pr_title(owner, repo, number).ok().flatten()
}

pub fn open_queue(
    ports: &Ports,
    owner: &str,
    repo: &str,
    limit: usize,
) -> anyhow::Result<Vec<QueuePr>> {
    ports
        .github
        .pr_list_queue(owner, repo, "open", limit)
        .map_err(|error| with_gh_sentence("gh pr list failed", error))
}

pub fn checks_state(ports: &Ports, owner: &str, repo: &str, number: u64) -> &'static str {
    ports
        .github
        .pr_checks_state_remote(owner, repo, number)
        .unwrap_or("unknown")
}

pub fn thread_addressing(
    ports: &Ports,
    owner: &str,
    repo: &str,
    number: u64,
) -> ThreadAddressingSummary {
    ports
        .github
        .pr_thread_addressing_remote(owner, repo, number)
        .unwrap_or_default()
}
