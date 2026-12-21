use std::path::Path;
use std::sync::Arc;

use er_protocol::{
    Command, LineTarget, Log, LogEntry, LogEventKind, LogStatus, Resource, ResourceKey,
};
use er_service::front_end::TabKey;
use er_service::test_support::{er_core, er_git, er_github, er_store};

use super::annotation_write_tests::view;
use super::annotations_resource_tests::{content, stamp_ahead, wait_until};
use super::diff_command_tests::{send, with_tab};
use super::diff_resource_tests::{fake_git, state_over, with_storage};
use crate::resources::{self, content_routes, tick, Watched};
use crate::state::DesktopState;

fn log(state: &DesktopState, key: TabKey) -> (u64, Log) {
    let tab = er_service::wire_tab_key(key);
    let fetched =
        resources::fetch(state, ResourceKey::Log { tab }).unwrap_or_else(|e| panic!("{e:?}"));
    match fetched.value {
        Resource::Log(log) => (fetched.version.0, *log),
        other => panic!("not the log: {other:?}"),
    }
}

#[test]
fn a_question_moves_the_log_the_relay_watches() {
    with_tab(|state, (key, _)| {
        let (before, empty) = log(state, key);
        assert!(empty.entries.is_empty(), "{empty:?}");

        let added = send(
            state,
            "add question",
            Command::AddQuestion {
                tab: er_service::wire_tab_key(key),
                view: view(state, key),
                target: LineTarget {
                    file: "src/f0.rs".into(),
                    hunk_idx: 0,
                    line_num: Some(1),
                    line_num_end: None,
                },
                body: "Why this line?".into(),
                side: None,
                client_id: Some("q-log-1".into()),
            },
        );
        assert!(added.is_ok(), "{added:?}");

        let (version, after) = log(state, key);
        assert!(version > before, "log(tab) stayed at {before}");
        let tab = er_service::wire_tab_key(key);
        assert_eq!(
            resources::version(state, ResourceKey::Log { tab })
                .ok()
                .map(|v| v.0),
            Some(version)
        );
        assert_eq!(
            resources::watched(state).get(&Watched::Log(key)),
            Some(&version)
        );
        assert_eq!(Watched::Log(key).wire(), Some(ResourceKey::Log { tab }));
        let items: Vec<_> = after
            .entries
            .iter()
            .filter_map(|entry| match entry {
                LogEntry::Item(item) => Some((item.id.as_str(), item.status)),
                LogEntry::Commit(_) => None,
            })
            .collect();
        assert_eq!(items, [("q-log-1", LogStatus::Open)]);
    });
}

#[test]
fn a_loaded_tab_with_nothing_in_it_reads_its_log_at_version_one_or_more() {
    with_tab(|state, (key, _)| {
        let (version, log) = log(state, key);
        assert!(log.entries.is_empty(), "{log:?}");
        assert!(
            version >= 1,
            "a loaded tab's log(tab) read version {version}"
        );
    });
}

fn trailer_commit(sha: &str, at: &str, items: &[&str]) -> er_core::commit::CommitInfo {
    er_core::commit::CommitInfo {
        hash: sha.to_string(),
        short_hash: sha.chars().take(7).collect(),
        subject: "Answer the question".to_string(),
        author: "agent".to_string(),
        date: at.to_string(),
        relative_date: String::new(),
        file_count: 1,
        adds: 1,
        dels: 0,
        is_merge: false,
        diffstat_known: true,
        er_items: items.iter().map(ToString::to_string).collect(),
    }
}

fn linked(log: &Log, id: &str) -> Vec<(Option<String>, String)> {
    log.entries
        .iter()
        .filter_map(|entry| match entry {
            LogEntry::Item(item) if item.id == id => Some(item.events.iter()),
            _ => None,
        })
        .flatten()
        .filter(|event| event.kind == LogEventKind::LinkedCommit)
        .map(|event| (event.commit.clone(), event.at.clone()))
        .collect()
}

#[test]
fn an_outside_resolve_and_a_trailer_reach_the_log_as_linked_commits_through_the_tick() {
    with_storage(|dir| {
        let resolved_by = "c".repeat(40);
        let named_by = "d".repeat(40);
        let git = fake_git()
            .with_log_range(Ok(vec![trailer_commit(
                &named_by,
                "2026-12-20T11:00:00Z",
                &["q-asked"],
            )]))
            .with_commit_shortstats(Default::default())
            .with_unpushed_shas(Default::default());
        let git: Arc<dyn er_git::Git> = Arc::new(git);
        let github: Arc<dyn er_github::GitHub> = Arc::new(er_github::FakeGitHub::default());
        let state = state_over(dir, er_github::Ports { git, github });
        let root = dir.path().join("repo");
        std::fs::create_dir_all(&root).unwrap_or_else(|e| panic!("repo dir: {e}"));
        let tab = content_routes::working_tab(root.to_string_lossy().into_owned());
        let opened = content_routes::open(&state, tab.clone(), false);
        assert!(opened.is_ok(), "{opened:?}");
        let key = state
            .service
            .registry()
            .tabs_view()
            .active
            .unwrap_or_else(|| panic!("no active tab"));
        let entry = (key, tab);
        wait_until("the tab to load", || {
            state.service.tab_content(entry.0, &entry.1).is_some()
        });
        let (before, _) = log(&state, key);
        let bucket = content(&state, &entry).context.er_dir.clone();
        er_store::sidecar_fixtures::write_sidecar_json::<er_core::annotations::ErQuestions>(
            Path::new(&bucket),
            serde_json::json!({ "version": 1, "diff_hash": "", "questions": [
                { "id": "q-resolved", "timestamp": "2026-12-20T09:00:00Z", "file": "src/f0.rs",
                  "hunk_index": 0, "line_start": 1, "line_content": "", "text": "Why?",
                  "resolved": true, "resolved_at": "2026-12-20T12:00:00Z",
                  "resolved_by_commit": resolved_by },
                { "id": "q-asked", "timestamp": "2026-12-20T09:30:00Z", "file": "src/f0.rs",
                  "hunk_index": 0, "line_start": 1, "line_content": "", "text": "And this?" },
            ] }),
        );
        stamp_ahead(&Path::new(&bucket).join("questions.json"));

        tick::run(&state);

        wait_until("the outside resolve in the log", || {
            log(&state, key).0 > before
        });
        let (_, after) = log(&state, key);
        assert_eq!(
            linked(&after, "q-resolved"),
            [(
                Some(resolved_by.clone()),
                "2026-12-20T12:00:00Z".to_string()
            )]
        );
        assert_eq!(
            linked(&after, "q-asked"),
            [(Some(named_by.clone()), "2026-12-20T11:00:00Z".to_string())]
        );
        let commits: Vec<_> = after
            .entries
            .iter()
            .filter_map(|entry| match entry {
                LogEntry::Commit(commit) => Some((commit.sha.clone(), commit.items.clone())),
                LogEntry::Item(_) => None,
            })
            .collect();
        assert_eq!(commits, [(named_by, vec!["q-asked".to_string()])]);
    });
}
