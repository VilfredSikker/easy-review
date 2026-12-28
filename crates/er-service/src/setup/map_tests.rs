use super::tests::{claude_config, fixture, setup_on, Agent, Fixture};
use super::*;
use crate::arch::{ArchRunner, MAX_LOG_BYTES, TIMEOUT};
use crate::knowledge::setup_docs::setup_part_doc_id;
use er_agent::script_run::ScriptLimits;
use er_core::activity::StepResult;
use er_store::kinds::activity::load_journal;
use er_store::kinds::arch_map::load_arch_map;
use er_store::kinds::knowledge::load_knowledge;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

const OWNER: &str = "northwind";
const REPO: &str = "ledger";
const MAP: &str = include_str!("../../../er-core/src/arch/fixtures/declared.er-arch.json");

fn ledger() -> Fixture {
    let mut fixture = fixture();
    fixture.request.owner = OWNER.into();
    fixture.request.repo = REPO.into();
    fixture
}

fn digest() -> Value {
    json!({
        "entries": [
            {"file": "CLAUDE.md", "rule_key": "no-comments", "text": "Flag new code comments."},
        ],
        "docs": [
            {"topic": "architecture", "title": "Layout", "body": "The ledger crates.", "routes": ["src/**"]},
            {"topic": "part", "part": "ledger", "title": "Ledger", "body": "Posts entries."},
        ],
    })
}

fn head(fixture: &Fixture) -> String {
    er_git::CliGit
        .rev_parse_commit(&fixture.repo.to_string_lossy(), "main")
        .unwrap()
        .trim()
        .to_string()
}

fn bin(fixture: &Fixture) -> PathBuf {
    let bin = fixture.storage.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    bin
}

#[cfg(unix)]
fn fake_node(dir: &Path, body: &str) {
    use std::os::unix::fs::PermissionsExt;
    let script = format!(
        "#!/bin/sh\nif [ \"$1\" = \"--version\" ]; then echo v20.0.0; exit 0; fi\nout=\"\"; prev=\"\"\nfor a in \"$@\"; do [ \"$prev\" = \"-o\" ] && out=\"$a\"; prev=\"$a\"; done\n{body}\n"
    );
    let path = dir.join("node");
    std::fs::write(&path, script).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

fn runner(fixture: &Fixture, bin: &Path) -> ArchRunner {
    ArchRunner::with(
        fixture.storage.join("tools"),
        std::env::join_paths([
            bin.to_path_buf(),
            PathBuf::from("/usr/bin"),
            PathBuf::from("/bin"),
        ])
        .unwrap(),
        ScriptLimits {
            timeout: TIMEOUT,
            max_output: MAX_LOG_BYTES,
        },
    )
}

fn map_at(fixture: &Fixture, commit: &str) -> PathBuf {
    let mut map: Value = serde_json::from_str(MAP).unwrap();
    map["repo"]["commit"] = Value::from(commit);
    map["extractor"]["sha"] = Value::from(ArchRunner::extractor_sha());
    let path = fixture.storage.join("ledger.er-arch.json");
    std::fs::write(&path, map.to_string()).unwrap();
    path
}

fn entries(fixture: &Fixture) -> Vec<ActivityEntry> {
    load_journal(OWNER, REPO, &ArtifactStore::new(&fixture.storage))
        .map(|journal| journal.entries)
        .unwrap_or_default()
}

fn setup_entry(fixture: &Fixture) -> ActivityEntry {
    let held: Vec<ActivityEntry> = entries(fixture)
        .into_iter()
        .filter(|entry| entry.area == ActivityArea::Setup)
        .collect();
    assert_eq!(held.len(), 1, "{held:#?}");
    held.into_iter().next().unwrap()
}

fn map_step(entry: &ActivityEntry) -> &ActivityStep {
    let steps: Vec<&str> = entry.steps.iter().map(|step| step.step.as_str()).collect();
    assert_eq!(
        steps,
        [
            STEP_READ,
            STEP_MAP,
            STEP_DIGEST,
            STEP_RANK,
            STEP_GITHUB_FEEDBACK,
            STEP_WRITE
        ]
    );
    &entry.steps[1]
}

fn docs(fixture: &Fixture) -> Vec<KnowledgeDoc> {
    load_knowledge(OWNER, REPO, &ArtifactStore::new(&fixture.storage))
        .map(|held| held.docs)
        .unwrap_or_default()
}

#[cfg(unix)]
#[test]
fn a_runtime_extracts_the_map_at_the_commit_read_and_seeds_a_doc_per_part() -> anyhow::Result<()> {
    let fixture = ledger();
    let commit = head(&fixture);
    let bin = bin(&fixture);
    let map = map_at(&fixture, &commit);
    fake_node(&bin, &format!("cp '{}' \"$out\"", map.display()));

    let outcome = setup_on(
        &fixture,
        &Agent::new(digest()),
        &claude_config(),
        &runner(&fixture, &bin),
    )?;

    let SetupOutcome::Written(writes) = outcome else {
        panic!("setup wrote nothing: {outcome:?}");
    };
    assert_eq!(writes.docs, 2);
    let store = ArtifactStore::new(&fixture.storage);
    let cache = load_arch_map(OWNER, REPO, &store).expect("the map is stored");
    assert!(cache.find(&commit, &ArchRunner::extractor_sha()).is_some());
    let entry = setup_entry(&fixture);
    let step = map_step(&entry);
    assert_eq!(step.result, StepResult::Done);
    assert_eq!(step.agent, None);
    assert_eq!(step.wrote, [MAP_SUBJECT]);
    assert!(entry.change.subjects.iter().any(|s| s == MAP_SUBJECT));
    assert!(entries(&fixture)
        .iter()
        .any(|entry| entry.area == ActivityArea::Map && entry.change.kind == "map_extracted"));
    let held = docs(&fixture);
    let part = held
        .iter()
        .find(|doc| doc.id == setup_part_doc_id("ledger"))
        .unwrap_or_else(|| panic!("no part doc in {held:#?}"));
    assert_eq!(part.part.as_deref(), Some("ledger"));
    assert!(part.follows_part);
    assert_eq!(part.routes, ["src/ledger/**"]);
    assert_eq!(part.commit.as_deref(), Some(commit.as_str()));
    Ok(())
}

#[test]
fn with_no_runtime_the_step_is_skipped_with_an_import_offer_and_the_run_succeeds(
) -> anyhow::Result<()> {
    let fixture = ledger();
    let none = ArchRunner::on_path(fixture.storage.join("tools"), std::ffi::OsString::new());

    let outcome = setup_on(&fixture, &Agent::new(digest()), &claude_config(), &none)?;

    let SetupOutcome::Written(writes) = outcome else {
        panic!("setup wrote nothing: {outcome:?}");
    };
    assert_eq!(writes.docs, 1, "a part doc was kept with no map");
    let store = ArtifactStore::new(&fixture.storage);
    assert!(load_arch_map(OWNER, REPO, &store).is_none());
    let entry = setup_entry(&fixture);
    assert_eq!(entry.result, ActivityResult::Applied);
    assert!(!entry.change.subjects.iter().any(|s| s == MAP_SUBJECT));
    let step = map_step(&entry);
    assert_eq!(step.result, StepResult::Skipped);
    assert!(step.wrote.is_empty());
    assert!(docs(&fixture).iter().all(|doc| doc.part.is_none()));
    let shown = er_store::root::with_test_storage_root(&fixture.storage, || {
        offer::last_run(&er_store::layout::store(), OWNER, REPO)
    })
    .expect("the run is shown as the last run");
    let row = shown
        .steps
        .iter()
        .find(|row| row.step == STEP_MAP)
        .expect("a map step row");
    assert_eq!(row.note.as_deref(), Some(MAP_RUNTIME_NOTE));
    assert_eq!(row.action.as_deref(), Some(crate::arch::IMPORT_ACTION));
    assert!(shown
        .steps
        .iter()
        .filter(|row| row.step != STEP_MAP && row.step != STEP_GITHUB_FEEDBACK)
        .all(|row| row.note.is_none() && row.action.is_none()));
    Ok(())
}

#[cfg(unix)]
#[test]
fn a_failing_extractor_fails_only_its_step() -> anyhow::Result<()> {
    let fixture = ledger();
    let bin = bin(&fixture);
    fake_node(&bin, "echo broken >&2; exit 3");

    let outcome = setup_on(
        &fixture,
        &Agent::new(digest()),
        &claude_config(),
        &runner(&fixture, &bin),
    )?;

    assert!(matches!(outcome, SetupOutcome::Written(_)));
    let entry = setup_entry(&fixture);
    assert_eq!(map_step(&entry).result, StepResult::Failed);
    assert!(load_arch_map(OWNER, REPO, &ArtifactStore::new(&fixture.storage)).is_none());
    Ok(())
}
