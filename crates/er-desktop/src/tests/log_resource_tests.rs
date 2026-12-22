use er_protocol::{Command, LineTarget, Log, LogEntry, LogStatus, Resource, ResourceKey};
use er_service::front_end::TabKey;

use super::annotation_write_tests::view;
use super::diff_command_tests::{send, with_tab};
use crate::resources::{self, Watched};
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
