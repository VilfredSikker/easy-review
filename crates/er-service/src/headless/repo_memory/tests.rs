use er_core::memory::{MemoryArtifact, MemoryEntry, MemoryOrigin, MemorySource};
use er_store::kinds::memory::update_memory;
use er_store::{ArtifactKey, Scope, Slug};

use super::*;

const OWNER: &str = "acme";
const REPO: &str = "widgets";

fn with_store(f: impl FnOnce()) {
    let dir = tempfile::tempdir().unwrap();
    er_store::root::with_test_storage_root(dir.path(), f);
}

fn memory_file() -> std::path::PathBuf {
    let slug = Slug::new(&er_core::slug::repo_storage_slug(OWNER, REPO)).unwrap();
    let key = ArtifactKey::<MemoryArtifact>::new(Scope::Repo { repo: slug }, ()).unwrap();
    er_store::layout::store().path(&key)
}

fn learned(id: &str, text: &str) -> MemoryEntry {
    MemoryEntry {
        id: id.to_string(),
        text: text.to_string(),
        source: MemorySource::Learned,
        origin: MemoryOrigin::Learned {
            repeat_key: "src/a.rs::leak".to_string(),
            lens: "correctness".to_string(),
            category: "bug".to_string(),
        },
        evidence: Vec::new(),
        enabled: true,
        created_at: "2026-12-01T00:00:00Z".to_string(),
        updated_at: "2026-12-01T00:00:00Z".to_string(),
        edited: false,
        scope: None,
        kind: None,
        proposal: None,
        extra: serde_json::Map::new(),
    }
}

fn seed_held() {
    update_memory(OWNER, REPO, &er_store::layout::store(), |entries| {
        entries.push(learned("held-1", " Do not report  \"Leak\"\nin src/a.rs. "));
    })
    .unwrap();
}

fn texts(raw: &[&str]) -> Vec<String> {
    raw.iter().map(|text| (*text).to_string()).collect()
}

#[test]
fn a_repo_with_no_memory_reads_as_no_entries() {
    with_store(|| {
        assert!(memory_entries(&managed_store(), OWNER, REPO)
            .unwrap()
            .is_empty());
    });
}

#[test]
fn a_proposal_is_a_disabled_user_entry_and_leaves_held_entries_alone() {
    with_store(|| {
        seed_held();
        let held = memory_entries(&managed_store(), OWNER, REPO).unwrap();
        let proposed = propose_memory_entries(
            &managed_store(),
            OWNER,
            REPO,
            &texts(&[
                "Prefer `Result`\nover panics.\u{202E}",
                "Keep SQL in one module.",
            ]),
        )
        .unwrap()
        .value;
        assert_eq!(proposed.len(), 2);
        assert_eq!(proposed[0].text, "Prefer `Result` over panics.");
        assert_ne!(proposed[0].id, proposed[1].id);
        for entry in &proposed {
            assert!(!entry.enabled);
            assert!(!entry.edited);
            assert!(entry.id.starts_with("agent-"), "{}", entry.id);
            assert!(entry.proposed_by_agent());
            assert_eq!(entry.source, MemorySource::User);
            assert_eq!(entry.origin, MemoryOrigin::User);
            assert!(entry.evidence.is_empty());
        }
        let now = memory_entries(&managed_store(), OWNER, REPO).unwrap();
        assert_eq!(now.len(), 3);
        assert_eq!(now[0], held[0]);
        assert_eq!(&now[1..], proposed.as_slice());
        assert!(er_core::memory::render_memory_section(&now)
            .is_some_and(|section| !section.contains("panics")));
    });
}

#[test]
fn a_refused_proposal_leaves_the_memory_file_byte_for_byte() {
    with_store(|| {
        seed_held();
        let path = memory_file();
        let before = std::fs::read(&path).unwrap();
        let too_long = "a".repeat(agent_text::MAX_MEMORY_CHARS + 1);
        let too_many: Vec<String> = (0..=MAX_PROPOSALS).map(|n| format!("rule {n}")).collect();
        for (proposal, want) in [
            (Vec::new(), "at least one"),
            (too_many, "limit per call"),
            (texts(&["fine", " \u{200B}\u{7} "]), "entry 2"),
            (texts(&[too_long.as_str()]), "limit is"),
            (texts(&["same", " same "]), "repeats an earlier entry"),
            (
                texts(&["new", "Do not report \"Leak\" in src/a.rs."]),
                "already holds",
            ),
        ] {
            let error =
                propose_memory_entries(&managed_store(), OWNER, REPO, &proposal).unwrap_err();
            assert!(format!("{error:#}").contains(want), "{error:#}");
            assert_eq!(std::fs::read(&path).unwrap(), before, "{want}");
        }
    });
}

#[test]
fn a_proposal_refuses_a_file_it_cannot_read_or_that_holds_another_repo() {
    with_store(|| {
        let path = memory_file();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, b"{ not json").unwrap();
        let error =
            propose_memory_entries(&managed_store(), OWNER, REPO, &texts(&["rule"])).unwrap_err();
        assert!(error.to_string().contains("cannot be read"), "{error:#}");
        let error = memory_entries(&managed_store(), OWNER, REPO).unwrap_err();
        assert!(error.to_string().contains("cannot be read"), "{error:#}");
        assert_eq!(std::fs::read(&path).unwrap(), b"{ not json");

        std::fs::remove_file(&path).unwrap();
        seed_held();
        let held = std::fs::read(&path).unwrap();
        let other = String::from_utf8(held)
            .unwrap()
            .replace("\"acme/widgets\"", "\"other/widgets\"");
        std::fs::write(&path, &other).unwrap();
        let error =
            propose_memory_entries(&managed_store(), OWNER, REPO, &texts(&["rule"])).unwrap_err();
        assert!(error.to_string().contains("refusing"), "{error:#}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), other);
        let error = memory_entries(&managed_store(), OWNER, REPO).unwrap_err();
        assert!(error.to_string().contains("other/widgets"), "{error:#}");
    });
}

#[test]
fn a_refused_proposal_on_a_repo_with_no_memory_writes_no_file() {
    with_store(|| {
        assert!(propose_memory_entries(&managed_store(), OWNER, REPO, &texts(&[""])).is_err());
        assert!(!memory_file().exists());
    });
}

fn user(id: &str, enabled: bool, edited: bool) -> MemoryEntry {
    MemoryEntry {
        source: MemorySource::User,
        origin: MemoryOrigin::User,
        enabled,
        edited,
        ..learned(id, id)
    }
}

#[test]
fn proposals_stop_at_the_pending_limit_and_a_refusal_writes_nothing() {
    with_store(|| {
        update_memory(OWNER, REPO, &er_store::layout::store(), |entries| {
            for n in 0..MAX_PENDING_PROPOSALS - 2 {
                entries.push(user(&format!("pending-{n}"), false, false));
            }
            entries.push(user("rejected", false, true));
            entries.push(user("adopted", true, false));
            entries.push(MemoryEntry {
                enabled: false,
                ..learned("learned-off", "a learned rule")
            });
        })
        .unwrap();
        propose_memory_entries(&managed_store(), OWNER, REPO, &texts(&["one", "two"])).unwrap();
        let path = memory_file();
        let before = std::fs::read(&path).unwrap();
        let error =
            propose_memory_entries(&managed_store(), OWNER, REPO, &texts(&["three"])).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("ask the user to review the pending proposals"),
            "{error:#}"
        );
        assert_eq!(std::fs::read(&path).unwrap(), before);
    });
}

#[test]
fn an_mcp_proposal_is_journaled_as_waiting_and_a_refused_one_is_not() {
    use er_core::activity::{ActivityArea, ActivityResult, ActivityTrigger};
    with_store(|| {
        let store = managed_store();
        let proposed =
            propose_memory_entries(&store, OWNER, REPO, &texts(&["one", "two"])).unwrap();
        assert_eq!(proposed.missed, None);
        let proposed = proposed.value;
        assert!(propose_memory_entries(&store, OWNER, REPO, &texts(&["one"])).is_err());
        let entry = crate::activity::tests::only_entry(&store, OWNER, REPO);
        assert_eq!(entry.area, ActivityArea::Memory);
        assert_eq!(entry.change.kind, "memory_added");
        let mut ids: Vec<String> = proposed.into_iter().map(|entry| entry.id).collect();
        ids.sort();
        assert_eq!(entry.change.subjects, ids);
        assert_eq!(
            entry.trigger,
            ActivityTrigger::Mcp {
                tool: "memory_add".into()
            }
        );
        assert_eq!(entry.result, ActivityResult::Waiting);
    });
}

#[test]
fn an_mcp_proposal_over_a_damaged_journal_reports_the_miss() {
    with_store(|| {
        let store = managed_store();
        let path = store.path(&er_store::kinds::activity::journal_key(OWNER, REPO).unwrap());
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, b"{ not json").unwrap();
        let proposed = propose_memory_entries(&store, OWNER, REPO, &texts(&["one"])).unwrap();
        assert_eq!(proposed.value.len(), 1);
        assert!(proposed.missed.unwrap().contains("journal did not record"));
    });
}
