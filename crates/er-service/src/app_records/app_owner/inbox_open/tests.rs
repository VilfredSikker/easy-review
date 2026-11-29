use std::collections::HashMap;
use std::sync::Arc;

use er_protocol::ResourceKey;

use super::{inbox_open_target_in, inbox_pr_hint_from_cache, InboxOpenTarget};
use crate::app_records::inbox::{load_inbox_state, InboxItem, InboxTarget};
use crate::app_records::projects::{ProjectRecord, ProjectsFile};
use crate::app_records::sidebar::{minimal_pr_info, PrInfo};
use crate::app_records::{AppOwner, SidebarOwner};

fn cached_pr(number: u64) -> PrInfo {
    let mut pr = minimal_pr_info(number, "t");
    pr.base_ref = "main".into();
    pr.head_ref = "feat/x".into();
    pr.head_oid = "abc123".into();
    pr
}

/// Inbox targets carry the lowercased slug; the cache keeps the project's
/// spelling. A miss drops the hint and the open takes the slow path.
#[test]
fn inbox_pr_hint_matches_mixed_case_cache_key() {
    let mut cache = HashMap::new();
    cache.insert(
        "VilfredSikker/TechProfessor".to_string(),
        vec![cached_pr(7)],
    );
    let hint = inbox_pr_hint_from_cache(&cache, 7, "vilfredsikker/techprofessor")
        .expect("hint from mixed-case cache key");
    assert_eq!(hint.head_oid, "abc123");
    assert_eq!(hint.base_ref, "main");
}

#[test]
fn inbox_pr_hint_ignores_other_repos_with_same_number() {
    let mut cache = HashMap::new();
    cache.insert("other/repo".to_string(), vec![cached_pr(7)]);
    assert!(inbox_pr_hint_from_cache(&cache, 7, "vilfredsikker/techprofessor").is_none());
}

fn project(id: &str, root_path: &str, remote: &str) -> ProjectRecord {
    ProjectRecord {
        id: id.to_string(),
        name: id.to_string(),
        root_path: root_path.to_string(),
        remote: Some(remote.to_string()),
        ..Default::default()
    }
}

fn pr_target(remote: &str, pr_number: u64) -> InboxTarget {
    InboxTarget {
        project_id: None,
        repo_root: None,
        remote: Some(remote.to_string()),
        pr_number: Some(pr_number),
        branch: Some("feat/x".to_string()),
        url: None,
    }
}

/// A remote-only project has no clone for `open_pr_review` to run in, so
/// its PR must open the way the sidebar opens it, via `open_remote_pr`.
#[test]
fn inbox_open_routes_remote_only_project_to_remote_pr() {
    let file = ProjectsFile {
        projects: vec![project("ai-models", "", "ReshapeBiotech/ai-models")],
        active_id: None,
    };
    let resolved = inbox_open_target_in(
        &file,
        &HashMap::new(),
        pr_target("reshapebiotech/ai-models", 3),
    );
    assert!(matches!(
        resolved,
        Some(InboxOpenTarget::RemotePr { ref owner, ref repo, number: 3 })
            if owner == "ReshapeBiotech" && repo == "ai-models"
    ));
}

#[test]
fn inbox_open_routes_local_project_to_pr_review_with_hint() {
    let file = ProjectsFile {
        projects: vec![project("tp", "/repo/tp", "VilfredSikker/TechProfessor")],
        active_id: None,
    };
    let mut cache = HashMap::new();
    cache.insert(
        "VilfredSikker/TechProfessor".to_string(),
        vec![cached_pr(7)],
    );
    let resolved = inbox_open_target_in(&file, &cache, pr_target("vilfredsikker/techprofessor", 7));
    assert!(matches!(
        resolved,
        Some(InboxOpenTarget::LocalPr { ref project_id, pr_number: 7, hint: Some(_) })
            if project_id == "tp"
    ));
}

fn item(id: &str, read_at_ms: Option<u64>) -> InboxItem {
    InboxItem {
        id: id.into(),
        kind: "ci_failed".into(),
        severity: "info".into(),
        title: id.into(),
        body: id.into(),
        source: "github".into(),
        target: pr_target("acme/a", 7),
        created_at_ms: 1,
        read_at_ms,
        dedupe_key: id.into(),
    }
}

/// Each typed inbox command moves `inbox` before it answers and saves what
/// it wrote, so a reload reads it back.
#[test]
fn each_inbox_command_moves_and_saves_the_inbox() {
    let tmp = tempfile::tempdir().unwrap();
    er_engine::storage::with_test_storage_root(tmp.path(), || {
        let owner = AppOwner::new(
            Default::default(),
            Default::default(),
            Default::default(),
            Arc::default(),
            Default::default(),
        );
        owner.read_inbox_prefs_from(|| Some(er_engine::config::InboxConfig::default()));
        let seeded = owner.seed_inbox(|inbox| {
            inbox.items = vec![item("a", None), item("b", None), item("c", Some(1))];
        });
        assert!(seeded.is_ok(), "{seeded:?}");
        let ids = |names: &[&str]| names.iter().map(|n| (*n).to_string()).collect::<Vec<_>>();
        let saved = || {
            let state = load_inbox_state();
            let ids = state.items.iter().map(|i| (i.id.clone(), i.read_at_ms));
            ids.collect::<Vec<_>>()
        };
        let version = |owner: &AppOwner| {
            let versions = owner.versions().into_iter();
            let mut inbox = versions.filter(|(key, _)| *key == ResourceKey::Inbox);
            inbox.next().map_or(0, |(_, version)| version)
        };

        let mut last = version(&owner);
        let mut moved = |what: &str, seeded: bool| {
            let now = version(&owner);
            assert!(seeded || now > last, "{what} did not move inbox");
            last = now;
        };

        let target = owner.read_inbox_item("a", 5).unwrap();
        assert_eq!(target.and_then(|t| t.pr_number), Some(7));
        moved("the read", false);
        assert_eq!(saved()[0], ("a".to_string(), Some(5)));

        owner.mark_inbox_items_read(&ids(&["b"]), 6).unwrap();
        moved("the items read", false);
        assert_eq!(saved()[1], ("b".to_string(), Some(6)));

        owner.clear_read_inbox_items(&ids(&["a"])).unwrap();
        moved("the items clear", false);
        assert_eq!(saved().len(), 2);

        owner
            .seed_inbox(|inbox| inbox.items.push(item("d", None)))
            .unwrap();
        moved("the seed", true);
        owner.mark_all_inbox_read(8).unwrap();
        moved("the read all", false);
        assert!(saved().iter().all(|(_, read)| read.is_some()));

        owner.clear_read_inbox().unwrap();
        moved("the clear", false);
        assert!(saved().is_empty());
    });
}
