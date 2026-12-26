use super::*;
use crate::knowledge::refresh::tests::{ledger, seed_docs, Ledger, DOC, OWNER, REPO};
use er_git::CliGit;

fn suggest(ledger: &Ledger, files: &[&str]) -> Vec<String> {
    let store = ledger.store();
    let root = ledger.root();
    let files: BTreeSet<String> = files.iter().map(ToString::to_string).collect();
    suggest_out_of_date_docs(
        &HeadDocs {
            git: &CliGit,
            store: &store,
            owner: OWNER,
            repo: REPO,
            root: &root,
            head: &ledger.head,
        },
        &files,
    )
}

fn suggestions(ledger: &Ledger) -> Vec<ActivityEntry> {
    crate::activity::tests::entries(&ledger.store(), OWNER, REPO)
        .into_iter()
        .filter(|entry| entry.change.kind == REFRESH_OFFERED)
        .collect()
}

#[test]
fn a_doc_past_the_threshold_is_suggested_once_for_its_own_refresh() {
    let ledger = ledger();
    seed_docs(&ledger);

    assert_eq!(
        suggest(&ledger, &["src/ledger/post.rs", "src/other.rs"]),
        [DOC]
    );
    assert!(suggest(&ledger, &["src/ledger/post.rs"]).is_empty());

    let held = suggestions(&ledger);
    assert_eq!(held.len(), 1, "{held:#?}");
    assert_eq!(held[0].area, ActivityArea::Knowledge);
    assert_eq!(held[0].result, ActivityResult::Waiting);
    assert_eq!(
        held[0].change.subjects,
        [DOC.to_string(), ledger.stamp.clone()]
    );
    assert!(matches!(
        &held[0].trigger,
        ActivityTrigger::Watcher { reason } if reason == OUT_OF_DATE
    ));
}

#[test]
fn a_move_that_touches_no_routed_file_suggests_nothing() {
    let ledger = ledger();
    seed_docs(&ledger);

    assert!(suggest(&ledger, &["src/other.rs"]).is_empty());
    assert!(suggestions(&ledger).is_empty());
}

#[test]
fn a_setup_suggestion_repeats_only_after_a_setup_run_or_for_other_files() {
    let mut journal = ActivityJournal::empty("northwind/ledger");
    let claude = vec!["CLAUDE.md".to_string()];
    assert!(!setup_suggested(Some(&journal), &claude));
    journal
        .append(suggestion(
            ActivityArea::Setup,
            SETUP_OFFERED,
            INSTRUCTION_FILES,
            claude.clone(),
        ))
        .unwrap();
    assert!(setup_suggested(Some(&journal), &claude));
    assert!(!setup_suggested(Some(&journal), &["AGENTS.md".to_string()]));
    journal
        .append(ActivityEntry::new(
            ActivityArea::Setup,
            ActivityChange::new("setup_run", vec!["memory".to_string()]),
            ActivityTrigger::SetupRun {
                run: "setup-1".to_string(),
            },
            ActivityResult::Applied,
        ))
        .unwrap();
    assert!(!setup_suggested(Some(&journal), &claude));
}
