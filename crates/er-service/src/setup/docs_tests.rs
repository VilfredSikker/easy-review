use super::tests::{
    claude_config, fixture, git, memory, setup_with, write, Agent, Fixture, OWNER, REPO,
};
use super::*;
use crate::knowledge::setup_docs::{setup_doc_id, setup_part_doc_id};
use crate::knowledge::{DocEdit, KnowledgeRepo};
use er_core::arch_map::{ArchRun, ArchSource};
use er_core::knowledge::KnowledgeSource;
use er_core::routes;
use er_store::kinds::knowledge::load_knowledge;
use serde_json::json;

const MAP: &str = include_str!("../../../er-core/src/arch/fixtures/declared.er-arch.json");

fn digest(suffix: &str) -> serde_json::Value {
    json!({
        "entries": [
            {"file": "CLAUDE.md", "rule_key": "no-comments", "text": "Flag new code comments."},
        ],
        "docs": [
            {"topic": "architecture", "title": "Layout", "body": format!("The ledger crates{suffix}."), "routes": ["src/**"]},
            {"topic": "testing", "title": "Tests", "body": format!("Run cargo test{suffix}."), "routes": ["tests/**", "bad{"]},
            {"topic": "conventions", "title": "Style", "body": format!("No comments{suffix}."), "routes": ["**"]},
            {"topic": "part", "part": "ledger", "title": "Ledger", "body": format!("Posts entries{suffix}.")},
        ],
    })
}

fn run(fixture: &Fixture, agent: &Agent) -> anyhow::Result<SetupOutcome> {
    setup_with(fixture, agent, &claude_config())
}

fn docs(fixture: &Fixture) -> Vec<KnowledgeDoc> {
    load_knowledge(OWNER, REPO, &ArtifactStore::new(&fixture.storage))
        .map(|held| held.docs)
        .unwrap_or_default()
}

fn head(fixture: &Fixture) -> String {
    er_git::CliGit
        .rev_parse_commit(&fixture.repo.to_string_lossy(), "main")
        .unwrap()
        .trim()
        .to_string()
}

fn store_map(fixture: &Fixture) -> anyhow::Result<()> {
    let store = ArtifactStore::new(&fixture.storage);
    let map = ArchRun::parse(MAP, ArchSource::Import, "2026-12-20T00:00:00Z".to_string())
        .map_err(|error| anyhow::anyhow!("{error:?}"))?;
    with_repo_lock(&store, OWNER, REPO, |txn| txn.store_arch_run(map))
}

fn find<'a>(docs: &'a [KnowledgeDoc], id: &str) -> &'a KnowledgeDoc {
    docs.iter()
        .find(|doc| doc.id == id)
        .unwrap_or_else(|| panic!("no doc {id} in {docs:#?}"))
}

#[test]
fn a_setup_run_drafts_topic_docs_with_valid_routes_stamped_at_the_commit_read() -> anyhow::Result<()>
{
    let fixture = fixture();
    let agent = Agent::new(digest(""));

    let outcome = run(&fixture, &agent)?;

    let SetupOutcome::Written(writes) = outcome else {
        panic!("setup wrote nothing: {outcome:?}");
    };
    assert_eq!(writes.docs, 3, "a part doc was kept with no map");
    assert!(
        !writes.before.docs.is_empty(),
        "the run's docs cannot be undone"
    );
    let held = docs(&fixture);
    let ids: Vec<&str> = held.iter().map(|doc| doc.id.as_str()).collect();
    assert_eq!(
        ids,
        [
            setup_doc_id("architecture"),
            setup_doc_id("testing"),
            setup_doc_id("conventions")
        ]
    );
    let commit = head(&fixture);
    for doc in &held {
        assert_eq!(doc.source, KnowledgeSource::Setup);
        assert_eq!(doc.commit.as_deref(), Some(commit.as_str()));
        assert!(!doc.edited);
        assert!(!doc.routes.is_empty());
        assert!(doc
            .routes
            .iter()
            .all(|route| routes::validate(route).is_ok()));
    }
    assert_eq!(find(&held, &setup_doc_id("testing")).routes, ["tests/**"]);
    let store = ArtifactStore::new(&fixture.storage);
    let entry = crate::activity::tests::only_entry(&store, OWNER, REPO);
    assert!(entry.change.subjects.iter().any(|s| s == KNOWLEDGE_SUBJECT));
    let entries = memory(&fixture);
    assert!(
        entries.iter().all(|entry| entry.enabled),
        "setup memory is written enabled: {entries:#?}"
    );
    Ok(())
}

#[test]
fn with_a_stored_map_each_declared_part_gets_a_doc_that_follows_it() -> anyhow::Result<()> {
    let fixture = fixture();
    store_map(&fixture)?;
    let agent = Agent::new(digest(""));

    run(&fixture, &agent)?;

    let held = docs(&fixture);
    let ledger = find(&held, &setup_part_doc_id("ledger"));
    assert_eq!(ledger.part.as_deref(), Some("ledger"));
    assert_eq!(ledger.routes, ["src/ledger/**"]);
    assert!(ledger.follows_part);
    assert_eq!(ledger.source, KnowledgeSource::Setup);
    Ok(())
}

#[test]
fn a_rerun_keeps_an_edited_setup_doc_and_replaces_the_rest() -> anyhow::Result<()> {
    let fixture = fixture();
    let agent = Agent::new(digest(""));
    run(&fixture, &agent)?;
    let store = ArtifactStore::new(&fixture.storage);
    let testing = setup_doc_id("testing");
    KnowledgeRepo::new(&store, OWNER, REPO)
        .edit_doc(
            crate::activity::user("knowledge_edit"),
            &testing,
            DocEdit {
                title: "Tests".to_string(),
                body: "The person's own words.".to_string(),
                routes: vec!["tests/**".to_string()],
            },
        )
        .map_err(|error| anyhow::anyhow!("{error}"))?;
    write(&fixture.repo, "CLAUDE.md", "changed rules");
    git(&fixture.repo, &["commit", "-q", "-am", "rules"]);
    let mut next = digest(" as reread");
    next["docs"]
        .as_array_mut()
        .unwrap()
        .retain(|doc| doc["topic"] != "conventions");
    *agent.digest.lock().unwrap() = next;

    run(&fixture, &agent)?;

    let held = docs(&fixture);
    let edited = find(&held, &testing);
    assert!(edited.edited);
    assert_eq!(edited.body, "The person's own words.");
    assert_eq!(
        find(&held, &setup_doc_id("architecture")).body,
        "The ledger crates as reread."
    );
    assert_eq!(
        find(&held, &setup_doc_id("architecture")).commit.as_deref(),
        Some(head(&fixture).as_str())
    );
    assert!(
        held.iter().all(|doc| doc.id != setup_doc_id("conventions")),
        "a doc the new digest no longer gives stayed: {held:#?}"
    );
    Ok(())
}
