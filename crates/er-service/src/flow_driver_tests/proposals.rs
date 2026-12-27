use std::path::Path;
use std::process::Command;

use er_core::activity::{ActivityResult, ActivityTrigger};
use er_core::config::ErConfig;
use er_core::proposals::KnowledgeProposal;
use er_core::review_flow::FlowState;
use er_github::ports::Ports;

use super::driver::{dirs, view, with_script};
use super::Harness;
use crate::review_flow::driver::ProposalHandling;

const GENERAL_PROPOSALS: &str = r##"{"knowledge":[{"body":"# Refunds\nRefunds reverse a posted transfer.","reason":"No doc covers refunds"}]}"##;
const SECURITY_PROPOSALS: &str = r##"{"knowledge":[{"body":"# Refunds\nRefunds   reverse a posted transfer.","reason":"Refunds are undocumented"}]}"##;

fn proposing_config(bucket: &str) -> ErConfig {
    let script = er_agent::test_support::staged_script(
        &"case \"$1\" in\n\
         *triage.json*) __PREAMBLE__; printf '{\"version\":1,\"diff_hash\":\"%s\",\"verdict\":{\"primary\":\"expert\",\"experts\":[\"security\"]},\"sensitive\":{\"reasons\":[]}}' \"$h\" > \"$out/triage.json\" ;;\n\
         *experts/security.json*) __PREAMBLE__; mkdir -p \"$out/experts\"; printf '{\"version\":1,\"expert_id\":\"security\",\"diff_hash\":\"%s\",\"files\":{}}' \"$h\" > \"$out/experts/security.json\"; printf '%s' '__SECURITY__' > \"$out/proposals.json\" ;;\n\
         *review.json*) __PREAMBLE__; __REVIEW__; printf '%s' '__GENERAL__' > \"$out/proposals.json\" ;;\n\
         *) echo \"unexpected review-flow prompt\" >&2; exit 2 ;;\n\
         esac"
            .replace("__PREAMBLE__", er_agent::test_support::STAGING_PREAMBLE)
            .replace("__REVIEW__", er_agent::test_support::WRITE_REVIEW_SIDECARS)
            .replace("__SECURITY__", SECURITY_PROPOSALS)
            .replace("__GENERAL__", GENERAL_PROPOSALS),
        bucket,
    );
    with_script(script)
}

#[cfg(test)]
fn git(repo: &str, args: &[&str]) {
    let status = Command::new("git")
        .args(args)
        .current_dir(repo)
        .output()
        .unwrap();
    assert!(status.status.success(), "git {args:?}: {status:?}");
}

fn run_flow(root: &Path, handling: ProposalHandling) -> er_core::review_flow::ReviewFlow {
    let dirs = dirs(root);
    git(&dirs.repo, &["init", "--quiet"]);
    git(
        &dirs.repo,
        &[
            "remote",
            "add",
            "origin",
            "git@github.com:northwind/ledger.git",
        ],
    );
    let config = proposing_config(&dirs.bucket);
    let harness = Harness::new(Ports::cli());
    let mut inputs = view(&dirs);
    inputs.proposals = handling;
    harness.set_context(&config, inputs);
    harness.start("branch").unwrap();
    harness.run_until_terminal(&dirs.bucket);
    let flow = harness.flow(&dirs.bucket);
    assert!(
        matches!(flow.state, FlowState::Done { .. }),
        "state={:?}, failed_finders={:?}",
        flow.state,
        flow.failed_finders
    );
    flow
}

#[test]
fn two_finders_proposing_the_same_text_give_one_pending_entry() {
    let _serial = er_agent::agent_slots::test_serial();
    let dir = tempfile::tempdir().unwrap();
    er_store::root::with_process_test_storage_root(dir.path(), || {
        let flow = run_flow(dir.path(), ProposalHandling::Commit);
        assert_eq!(flow.listed_proposals, None);

        let store = er_store::layout::store();
        let knowledge = er_store::kinds::knowledge::read_knowledge("northwind", "ledger", &store)
            .unwrap()
            .expect("the flow queued its proposal");
        assert_eq!(knowledge.pending.len(), 1, "{:?}", knowledge.pending);
        let journal = er_store::kinds::activity::load_journal("northwind", "ledger", &store)
            .expect("the flow journaled its proposal");
        assert_eq!(journal.entries.len(), 1, "{:?}", journal.entries);
        assert_eq!(journal.entries[0].result, ActivityResult::Waiting);
        assert!(
            matches!(
                &journal.entries[0].trigger,
                ActivityTrigger::ReviewRun { flow, pr: None, .. } if flow == "review_flow"
            ),
            "{:?}",
            journal.entries[0].trigger
        );
    });
}

#[test]
fn a_flow_that_only_lists_its_proposals_leaves_the_store_untouched() {
    let _serial = er_agent::agent_slots::test_serial();
    let dir = tempfile::tempdir().unwrap();
    er_store::root::with_process_test_storage_root(dir.path(), || {
        let flow = run_flow(dir.path(), ProposalHandling::ListOnly);

        let listed = flow
            .listed_proposals
            .expect("the flow listed its proposals");
        assert_eq!(listed.knowledge.len(), 1, "{listed:?}");
        assert!(matches!(
            &listed.knowledge[0],
            KnowledgeProposal::Change(change) if change.doc_id.is_none()
        ));
        let store = er_store::layout::store();
        assert!(
            er_store::kinds::knowledge::read_knowledge("northwind", "ledger", &store)
                .unwrap()
                .is_none()
        );
        assert!(er_store::kinds::memory::load_memory("northwind", "ledger", &store).is_none());
        assert!(
            er_store::kinds::activity::load_journal("northwind", "ledger", &store)
                .is_none_or(|journal| journal.entries.is_empty())
        );
    });
}
