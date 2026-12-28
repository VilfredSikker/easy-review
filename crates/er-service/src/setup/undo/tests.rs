use super::*;
use crate::setup::tests::{
    claude_config, fixture, git, memory, setup_with, two_rules, write, Agent, Fixture, OWNER, REPO,
};
use crate::setup::SetupOutcome;
use er_core::knowledge::{KnowledgeArtifact, KnowledgeSource};
use er_core::risk_rules::{RiskRule, RiskRuleTable};
use er_store::kinds::memory::update_memory;
use er_store::kinds::repo_profile::load_repo_profile;
use er_store::kinds::risk_rules::load_risk_rules_artifact;

fn store(fixture: &Fixture) -> ArtifactStore {
    ArtifactStore::new(&fixture.storage)
}

fn journal(fixture: &Fixture) -> Vec<ActivityEntry> {
    crate::activity::tests::entries(&store(fixture), OWNER, REPO)
}

fn run_id(entry: &ActivityEntry) -> String {
    match &entry.trigger {
        ActivityTrigger::SetupRun { run } => run.clone(),
        other => panic!("not a setup run: {other:?}"),
    }
}

fn last_run(fixture: &Fixture) -> String {
    run_id(journal(fixture).last().expect("a journal entry"))
}

fn undo(fixture: &Fixture, run: &str, config: &ErConfig) -> anyhow::Result<UndoOutcome> {
    undo_setup_run(&store(fixture), OWNER, REPO, run, config)
}

fn rows(entry: &ActivityEntry) -> Vec<(&str, &StepResult, Vec<&str>)> {
    entry
        .steps
        .iter()
        .map(|step| {
            (
                step.step.as_str(),
                &step.result,
                step.wrote.iter().map(String::as_str).collect(),
            )
        })
        .collect()
}

fn project_rule(config: &mut ErConfig) {
    config.risk.items.insert(
        REPO.to_string(),
        RiskRuleTable {
            default: None,
            rules: [("src/ledger/**".to_string(), RiskRule::from("high"))].into(),
        },
    );
}

#[test]
fn undo_keeps_an_edited_entry_and_edited_risk_rules_and_restores_the_rest() -> anyhow::Result<()> {
    let fixture = fixture();
    let config = claude_config();
    let outcome = setup_with(&fixture, &Agent::new(two_rules("")), &config)?;
    let SetupOutcome::Written(writes) = outcome else {
        panic!("setup wrote nothing");
    };
    assert_eq!(writes.before.memory.len(), 2);
    assert!(writes.before.profile.is_some());
    assert!(writes.before.risk_rules.is_some());
    let written = memory(&fixture);
    let (edited, other) = (written[0].id.clone(), written[1].id.clone());
    update_memory(OWNER, REPO, &store(&fixture), |entries| {
        let entry = entries.iter_mut().find(|entry| entry.id == edited).unwrap();
        entry.text = "Flag new comments in ledger code.".to_string();
        entry.edited = true;
    })?;
    let mut edited_config = config.clone();
    project_rule(&mut edited_config);
    let run = last_run(&fixture);

    let outcome = undo(&fixture, &run, &edited_config)?;

    let held = memory(&fixture);
    assert_eq!(held.len(), 1, "{held:#?}");
    assert_eq!(held[0].id, edited);
    assert_eq!(held[0].text, "Flag new comments in ledger code.");
    assert!(load_repo_profile(OWNER, REPO, &store(&fixture)).is_none());
    assert!(load_risk_rules_artifact(REPO, &store(&fixture)).is_some());
    assert_eq!(outcome.restored, [MEMORY_SUBJECT, PROFILE_SUBJECT]);
    assert_eq!(outcome.kept, [RISK_RULES_SUBJECT, MEMORY_SUBJECT]);
    assert!(outcome.failed.is_empty());
    assert_eq!(outcome.missed, None);
    let entries = journal(&fixture);
    let undone = entries.last().unwrap();
    assert_eq!(undone.result, ActivityResult::Undone);
    assert_eq!(undone.change.kind, UNDONE_KIND);
    assert_eq!(undone.change.subjects, [MEMORY_SUBJECT, PROFILE_SUBJECT]);
    assert_eq!(run_id(undone), run);
    assert_eq!(
        rows(undone),
        [
            (
                STEP_UNDO_RISK_RULES,
                &StepResult::Skipped,
                vec![RISK_RULES_SUBJECT]
            ),
            (STEP_UNDO_MEMORY, &StepResult::Done, vec![other.as_str()]),
            (
                STEP_UNDO_MEMORY,
                &StepResult::Skipped,
                vec![edited.as_str()]
            ),
            (STEP_UNDO_PROFILE, &StepResult::Done, vec![PROFILE_SUBJECT]),
        ]
    );
    let shown = er_store::root::with_test_storage_root(&fixture.storage, || {
        crate::setup::offer::last_run(&er_store::layout::store(), OWNER, REPO)
    })
    .expect("the undo is the last run");
    assert_eq!(shown.result, er_protocol::ActivityResult::Undone);
    assert_eq!(shown.steps.len(), 4);
    Ok(())
}

#[test]
fn risk_rules_a_later_importance_run_replaced_are_kept() -> anyhow::Result<()> {
    let fixture = fixture();
    let config = claude_config();
    setup_with(&fixture, &Agent::new(two_rules("")), &config)?;
    let mut later = load_risk_rules_artifact(REPO, &store(&fixture)).unwrap();
    later
        .table
        .rules
        .insert("src/**".to_string(), RiskRule::from("high"));
    er_store::kinds::risk_rules::restore_risk_rules(REPO, &store(&fixture), Some(later))?;

    let outcome = undo(&fixture, &last_run(&fixture), &config)?;

    assert_eq!(outcome.kept, [RISK_RULES_SUBJECT]);
    let held = load_risk_rules_artifact(REPO, &store(&fixture)).unwrap();
    assert_eq!(held.table.rules["src/**"].tier, "high");
    assert!(memory(&fixture).is_empty());
    Ok(())
}

#[test]
fn undo_with_nothing_changed_since_restores_the_earlier_run() -> anyhow::Result<()> {
    let fixture = fixture();
    let config = claude_config();
    setup_with(&fixture, &Agent::new(two_rules("")), &config)?;
    let first_memory = memory(&fixture);
    let first_profile = load_repo_profile(OWNER, REPO, &store(&fixture)).unwrap();
    let first_rules = load_risk_rules_artifact(REPO, &store(&fixture)).unwrap();
    write(
        &fixture.repo,
        "CLAUDE.md",
        "committed rules, second edition",
    );
    git(&fixture.repo, &["commit", "-q", "-am", "rules"]);
    let second = Agent::new(two_rules(" in the second run"));
    *second.importance.lock().unwrap() = Some(serde_json::json!({
        "repo": REPO,
        "default": "ai",
        "rules": {"src/**": {"tier": "high", "label": "Source"}},
        "report": "ranked",
    }));
    setup_with(&fixture, &second, &config)?;
    assert_ne!(memory(&fixture), first_memory);

    let outcome = undo(&fixture, &last_run(&fixture), &config)?;

    assert!(outcome.kept.is_empty(), "{outcome:?}");
    assert_eq!(memory(&fixture), first_memory);
    assert_eq!(
        load_repo_profile(OWNER, REPO, &store(&fixture)).unwrap(),
        first_profile
    );
    let rules = load_risk_rules_artifact(REPO, &store(&fixture)).unwrap();
    assert_eq!(
        serde_json::to_value(rules)?,
        serde_json::to_value(first_rules)?
    );
    Ok(())
}

#[test]
fn a_run_is_undone_once_and_its_row_can_no_longer_be_undone() -> anyhow::Result<()> {
    let fixture = fixture();
    let config = claude_config();
    setup_with(&fixture, &Agent::new(two_rules("")), &config)?;
    let run = last_run(&fixture);
    let shown = |fixture: &Fixture| {
        er_store::root::with_test_storage_root(&fixture.storage, || {
            crate::activity::resource::activity_resource(&format!("{OWNER}/{REPO}"), None)
        })
    };
    assert!(shown(&fixture).entries[0].can_undo);

    undo(&fixture, &run, &config)?;
    let again = undo(&fixture, &run, &config).unwrap_err();

    assert!(again.to_string().contains("already undone"), "{again}");
    let activity = shown(&fixture);
    assert_eq!(activity.entries.len(), 2);
    assert!(activity.entries.iter().all(|row| !row.can_undo));
    let unknown = undo(&fixture, "setup-1", &config).unwrap_err();
    assert!(unknown.to_string().contains("no setup run"), "{unknown}");
    Ok(())
}

fn journal_run(fixture: &Fixture, run: &str, before: &SetupBefore) {
    with_repo_lock(&store(fixture), OWNER, REPO, |txn| {
        txn.journal(ActivityEntry {
            undo: before.snapshot(),
            written_hash: Some(before.written_hash()),
            ..ActivityEntry::new(
                ActivityArea::Setup,
                ActivityChange::new("setup_written", vec![KNOWLEDGE_SUBJECT.to_string()]),
                crate::activity::setup_run(run),
                ActivityResult::Applied,
            )
        })
    })
    .unwrap();
}

#[test]
fn a_snapshot_past_the_size_cap_is_dropped_and_the_run_cannot_be_undone() {
    let fixture = fixture();
    let before = SetupBefore {
        rules_key: REPO.to_string(),
        memory: vec![Restore {
            id: "m-1".to_string(),
            before: Some(Value::String("x".repeat(MAX_UNDO_BYTES))),
            written: ABSENT.to_string(),
        }],
        ..SetupBefore::default()
    };
    assert!(before.past_cap());
    journal_run(&fixture, "setup-9", &before);
    let held = journal(&fixture);
    assert!(held[0].undo.is_none());
    assert!(held[0].undo_dropped);

    let error = undo(&fixture, "setup-9", &claude_config()).unwrap_err();

    assert!(error.to_string().contains("can't be undone"), "{error}");
}

fn doc(id: &str, body: &str) -> KnowledgeDoc {
    KnowledgeDoc {
        id: id.to_string(),
        title: "Posting entries".to_string(),
        body: body.to_string(),
        routes: vec!["src/ledger/**".to_string()],
        part: None,
        commit: None,
        checked_at: "2026-12-01T00:00:00Z".to_string(),
        source: KnowledgeSource::Setup,
        edited: false,
        follows_part: false,
        extra: serde_json::Map::new(),
    }
}

#[test]
fn docs_are_restored_per_doc_and_an_edited_doc_stays() -> anyhow::Result<()> {
    let fixture = fixture();
    let store = store(&fixture);
    let was = vec![doc("posting", "Entries post through the ledger.")];
    let now = vec![
        doc("posting", "Entries post through `ledger::post`."),
        doc("testing", "Tests run with cargo."),
        doc("layers", "The ledger has three layers."),
    ];
    let before = SetupBefore {
        rules_key: REPO.to_string(),
        docs: diff(&was, &now, |doc| &doc.id),
        ..SetupBefore::default()
    };
    assert_eq!(before.docs.len(), 3);
    let mut held = KnowledgeArtifact::empty(format!("{OWNER}/{REPO}"));
    held.docs.clone_from(&now);
    held.docs[2].body = "The ledger has four layers.".to_string();
    held.docs[2].edited = true;
    with_repo_lock(&store, OWNER, REPO, |txn| {
        txn.write_knowledge(held.clone())
            .map_err(|error| anyhow::anyhow!("{error}"))
    })?;
    journal_run(&fixture, "setup-7", &before);

    let outcome = undo(&fixture, "setup-7", &claude_config())?;

    assert_eq!(outcome.restored, [KNOWLEDGE_SUBJECT]);
    assert_eq!(outcome.kept, [KNOWLEDGE_SUBJECT]);
    let docs = with_repo_lock(&store, OWNER, REPO, |txn| anyhow::Ok(knowledge_docs(txn)))?.unwrap();
    let ids: Vec<&str> = docs.iter().map(|doc| doc.id.as_str()).collect();
    assert_eq!(ids, ["posting", "layers"]);
    assert_eq!(docs[0].body, "Entries post through the ledger.");
    assert_eq!(docs[1].body, "The ledger has four layers.");
    Ok(())
}

fn damage_knowledge(store: &ArtifactStore) -> std::path::PathBuf {
    let path = store.path(&er_store::kinds::knowledge::knowledge_key(OWNER, REPO).unwrap());
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, b"{ \"kind\": \"knowledge\", \"payload\": [").unwrap();
    path
}

#[test]
fn an_area_that_fails_reaches_the_caller_and_the_run_can_be_undone_again() -> anyhow::Result<()> {
    let fixture = fixture();
    let store = store(&fixture);
    let now = vec![doc("posting", "Entries post through `ledger::post`.")];
    let before = SetupBefore {
        rules_key: REPO.to_string(),
        docs: diff(&[], &now, |doc| &doc.id),
        ..SetupBefore::default()
    };
    let path = damage_knowledge(&store);
    journal_run(&fixture, "setup-5", &before);

    let outcome = undo(&fixture, "setup-5", &claude_config())?;

    assert!(outcome.restored.is_empty(), "{outcome:?}");
    assert_eq!(outcome.failed.len(), 1);
    assert_eq!(outcome.failed[0].area, KNOWLEDGE_SUBJECT);
    assert!(!outcome.failed[0].reason.is_empty());
    let told = outcome.failed_message().expect("a failure to tell");
    assert!(told.contains(KNOWLEDGE_SUBJECT), "{told}");
    let entries = journal(&fixture);
    assert_eq!(
        rows(entries.last().unwrap()),
        [(STEP_UNDO_DOCS, &StepResult::Failed, Vec::<&str>::new())]
    );
    let shown = er_store::root::with_test_storage_root(&fixture.storage, || {
        crate::activity::resource::activity_resource(&format!("{OWNER}/{REPO}"), None)
    });
    assert!(shown.entries.iter().any(|row| row.can_undo));

    std::fs::remove_file(&path)?;
    let mut held = KnowledgeArtifact::empty(format!("{OWNER}/{REPO}"));
    held.docs.clone_from(&now);
    with_repo_lock(&store, OWNER, REPO, |txn| {
        txn.write_knowledge(held.clone())
            .map_err(|error| anyhow::anyhow!("{error}"))
    })?;
    let retried = undo(&fixture, "setup-5", &claude_config())?;

    assert_eq!(retried.restored, [KNOWLEDGE_SUBJECT]);
    assert!(retried.failed.is_empty());
    assert_eq!(retried.failed_message(), None);
    let docs = with_repo_lock(&store, OWNER, REPO, |txn| anyhow::Ok(knowledge_docs(txn)))?.unwrap();
    assert!(docs.is_empty(), "{docs:#?}");
    let again = undo(&fixture, "setup-5", &claude_config()).unwrap_err();
    assert!(again.to_string().contains("already undone"), "{again}");
    Ok(())
}

#[test]
fn risk_rules_already_put_back_count_as_restored() -> anyhow::Result<()> {
    let fixture = fixture();
    let config = claude_config();
    setup_with(&fixture, &Agent::new(two_rules("")), &config)?;
    er_store::kinds::risk_rules::restore_risk_rules(REPO, &store(&fixture), None)?;

    let outcome = undo(&fixture, &last_run(&fixture), &config)?;

    assert!(outcome.kept.is_empty(), "{outcome:?}");
    assert!(outcome
        .restored
        .iter()
        .any(|area| area == RISK_RULES_SUBJECT));
    assert!(load_risk_rules_artifact(REPO, &store(&fixture)).is_none());
    Ok(())
}

#[test]
fn a_snapshot_naming_another_repos_risk_rules_leaves_them_alone() -> anyhow::Result<()> {
    let fixture = fixture();
    let config = claude_config();
    setup_with(&fixture, &Agent::new(two_rules("")), &config)?;
    let mut other = load_risk_rules_artifact(REPO, &store(&fixture)).unwrap();
    other.repo = "gadgets".to_string();
    er_store::kinds::risk_rules::restore_risk_rules("gadgets", &store(&fixture), Some(other))?;
    let before = SetupBefore {
        rules_key: "gadgets".to_string(),
        risk_rules: Some(Restore {
            id: RISK_RULES_SUBJECT.to_string(),
            before: None,
            written: state_hash(Some(&risk_state(&store(&fixture), "gadgets", &config))),
        }),
        ..SetupBefore::default()
    };
    journal_run(&fixture, "setup-6", &before);

    let outcome = undo(&fixture, "setup-6", &config)?;

    assert_eq!(outcome.failed.len(), 1);
    assert_eq!(outcome.failed[0].area, RISK_RULES_SUBJECT);
    assert!(load_risk_rules_artifact("gadgets", &store(&fixture)).is_some());
    assert!(load_risk_rules_artifact(REPO, &store(&fixture)).is_some());
    Ok(())
}

#[test]
fn the_snapshot_keeps_its_field_names() -> anyhow::Result<()> {
    let restore = |id: &str| Restore {
        id: id.to_string(),
        before: None,
        written: ABSENT.to_string(),
    };
    let before = SetupBefore {
        rules_key: REPO.to_string(),
        memory: vec![restore("m-1")],
        profile: Some(restore(PROFILE_SUBJECT)),
        risk_rules: Some(restore(RISK_RULES_SUBJECT)),
        docs: vec![restore("posting")],
    };
    let stored = serde_json::json!({
        "rules_key": REPO,
        "memory": [{"id": "m-1", "before": null, "written": ABSENT}],
        "profile": {"id": PROFILE_SUBJECT, "before": null, "written": ABSENT},
        "risk_rules": {"id": RISK_RULES_SUBJECT, "before": null, "written": ABSENT},
        "docs": [{"id": "posting", "before": null, "written": ABSENT}],
    });
    let snapshot = before.snapshot().expect("a snapshot");
    assert_eq!(Value::Object(snapshot.before.clone()), stored);
    assert_eq!(SetupBefore::from_snapshot(&snapshot)?, before);
    Ok(())
}
