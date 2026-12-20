use super::*;
use er_core::dispositions::FindingDispositions;
use er_core::memory::MemorySource;
use er_core::memory_condense::{
    CondenseProposal, MEMORY_CONDENSE_JSON_BEGIN, MEMORY_CONDENSE_JSON_END,
};
use er_store::{ArtifactKey, Scope, Slug};

const OWNER: &str = "northwind";
const REPO: &str = "ledger";
const REPEAT_KEY: &str = "rk-overflow";

fn seed(store: &ArtifactStore) {
    let slug = Slug::new(&er_core::slug::repo_storage_slug(OWNER, REPO)).unwrap();
    let now = er_core::clock::now_rfc3339();
    for number in [3u64, 5, 8] {
        let held: FindingDispositions = serde_json::from_value(serde_json::json!({
            "dispositions": [{
                "key": format!("k{number}"), "repeat_key": REPEAT_KEY, "finding_id": "f1",
                "file": "src/ledger.rs", "title": "Unchecked overflow", "kind": "wrong",
                "reason": "sums are bounded", "lens": "correctness", "category": "arithmetic",
                "diff_hash": "h", "recorded_at": now,
            }]
        }))
        .unwrap();
        let key = ArtifactKey::<FindingDispositions>::new(
            Scope::Pr {
                repo: slug.clone(),
                number,
            },
            (),
        )
        .unwrap();
        store.write(&key, &held).unwrap();
    }
}

fn proposal(key: &str, text: &str) -> CondenseProposal {
    CondenseProposal {
        repeat_key: key.to_string(),
        text: text.to_string(),
    }
}

#[test]
fn a_valid_proposal_is_written_disabled_and_a_rerun_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path());
    seed(&store);
    assert_eq!(condense_input(&store, OWNER, REPO).len(), 1);

    let first = commit_proposals(
        vec![
            proposal(REPEAT_KEY, "Do not flag overflow in ledger sums."),
            proposal("rk-invented", "Never flag anything."),
        ],
        OWNER,
        REPO,
        &store,
    )
    .unwrap();
    assert_eq!(
        first,
        CondenseCommit {
            written: 1,
            dropped: 1
        }
    );
    let memory = er_store::kinds::memory::load_memory(OWNER, REPO, &store).unwrap();
    assert_eq!(memory.entries.len(), 1);
    let entry = &memory.entries[0];
    assert_eq!(entry.source, MemorySource::Learned);
    assert!(!entry.enabled);
    assert_eq!(entry.evidence.len(), 3);

    let again = commit_proposals(
        vec![proposal(REPEAT_KEY, "Do not flag overflow in ledger sums.")],
        OWNER,
        REPO,
        &store,
    )
    .unwrap();
    assert_eq!(again.written, 0);
}

#[test]
fn an_enabled_entry_is_not_rewritten_by_a_later_run() {
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path());
    seed(&store);
    commit_proposals(vec![proposal(REPEAT_KEY, "first")], OWNER, REPO, &store).unwrap();
    update_memory(OWNER, REPO, &store, |entries| entries[0].enabled = true).unwrap();
    let later =
        commit_proposals(vec![proposal(REPEAT_KEY, "rewritten")], OWNER, REPO, &store).unwrap();
    assert_eq!(later.written, 0);
    let memory = er_store::kinds::memory::load_memory(OWNER, REPO, &store).unwrap();
    assert_eq!(memory.entries[0].text, "first");
    assert!(memory.entries[0].enabled);
}

#[test]
fn a_reply_without_a_valid_block_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path());
    seed(&store);
    let git = er_git::CliGit;
    let bad = format!("{MEMORY_CONDENSE_JSON_BEGIN}{{not json}}{MEMORY_CONDENSE_JSON_END}");
    assert!(commit_from_reply(&bad, &git, "/nowhere", Some("northwind/ledger"), &store).is_err());
    assert!(er_store::kinds::memory::load_memory(OWNER, REPO, &store).is_none());
}

#[test]
fn the_repo_comes_from_the_remote_first() {
    let git = er_git::CliGit;
    assert_eq!(
        condense_repo(&git, "/nowhere", Some("northwind/ledger")),
        Some(("northwind".to_string(), "ledger".to_string()))
    );
}
