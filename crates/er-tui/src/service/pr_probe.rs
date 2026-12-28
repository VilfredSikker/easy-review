use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;

use er_service::front_end::github::{BranchPrProbe, GitHub};
use er_service::front_end::TabKey;

pub struct Probe {
    key: TabKey,
    answer: Receiver<BranchPrProbe>,
}

impl Probe {
    pub fn spawn(github: Arc<dyn GitHub>, key: TabKey, repo_root: String) -> Self {
        let (tx, answer) = channel();
        std::thread::spawn(move || {
            let probe = github
                .probe_pr_for_current_branch(&repo_root)
                .unwrap_or(BranchPrProbe::Unknown);
            let _ = tx.send(probe);
        });
        Self { key, answer }
    }

    pub fn try_landed(&self) -> Option<(TabKey, BranchPrProbe)> {
        let probe = self.answer.try_recv().ok()?;
        Some((self.key, probe))
    }
}
