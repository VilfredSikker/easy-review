use super::control::ArenaRunControl;
use er_core::arena::progress::ProgressEvent;
use er_core::arena::schema::{Round1Output, Round2Output};
use er_core::config::ErConfig;
use er_store::arena_runs::ArenaPaths;
use std::sync::{Arc, Mutex};

pub(super) struct SupervisorCtx<'a> {
    pub(super) control: &'a Arc<ArenaRunControl>,
    pub(super) config: &'a ErConfig,
    pub(super) repo_root: &'a str,
    pub(super) er_dir: &'a str,
    pub(super) reviewed_ref_note: Option<&'a er_agent::prompts::ReviewedRef>,
    pub(super) paths: &'a ArenaPaths,
}

impl SupervisorCtx<'_> {
    pub(super) fn cancelled(&self) -> bool {
        self.control.is_cancelled()
    }
}

pub(super) fn record_reviewer_failure(
    control: &ArenaRunControl,
    failed: &Mutex<Vec<(String, String)>>,
    reviewer_id: &str,
    round: u8,
    reason: String,
) {
    failed
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .push((reviewer_id.to_string(), reason.clone()));
    control.emit(&ProgressEvent::ReviewerFailed {
        reviewer_id: reviewer_id.to_string(),
        round,
        reason,
    });
}

pub(super) struct Round1ParallelOutcome {
    pub(super) ok: Vec<(String, Round1Output)>,
    pub(super) failed: Vec<(String, String)>,
    pub(super) cancelled: bool,
}

pub(super) struct Round2ParallelOutcome {
    pub(super) ok: Vec<(String, Round2Output)>,
    pub(super) failed: Vec<(String, String)>,
    pub(super) cancelled: bool,
}
