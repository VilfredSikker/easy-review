//! ADR 0067, 0070

use std::path::PathBuf;
use std::sync::mpsc::Sender;

use er_protocol::NoticeLevel;
use er_service::app_records::AppOwner;
use er_service::front_end::tabs_record::TabDescriptor;
use er_service::{Event, ServiceHost, WorkspaceDeps};

pub fn host(
    deps: WorkspaceDeps,
    settings_path: PathBuf,
    owner: &AppOwner,
    relay: impl Fn(u64) + Send + 'static,
    notify: impl Fn(String, bool, Option<NoticeLevel>) + Send + 'static,
    wake: Option<Sender<()>>,
) -> ServiceHost {
    let (tx, events) = std::sync::mpsc::channel();
    let _ = std::thread::Builder::new()
        .name("er-desktop-relay".into())
        .spawn(move || relay_events(events, &relay, &notify, wake.as_ref()));
    ServiceHost::with_app_records(deps, settings_path, owner).with_events(tx)
}

pub fn actor_key(tab: &TabDescriptor) -> String {
    tab.workspace_key()
}

fn relay_events(
    events: impl IntoIterator<Item = Event>,
    relay: &dyn Fn(u64),
    notify: &dyn Fn(String, bool, Option<NoticeLevel>),
    wake: Option<&Sender<()>>,
) {
    let mut latest = 0;
    for event in events {
        if let Event::TaskNotice {
            message,
            long,
            level,
        } = event
        {
            notify(message, long, level);
            continue;
        }
        if wakes_resources(&event) {
            if let Some(wake) = wake {
                let _ = wake.send(());
            }
        }
        if !bumps_revision(&event) {
            continue;
        }
        match event {
            Event::TabsChanged { revision } => relay(revision),
            Event::ViewPublished { revision } | Event::WorkflowChanged { revision, .. } => {
                latest = revision;
                relay(latest);
            }
            _ => relay(latest),
        }
    }
}

fn bumps_revision(event: &Event) -> bool {
    matches!(
        event,
        Event::ViewPublished { .. }
            | Event::WorkflowChanged { .. }
            | Event::PanelRunChanged { .. }
            | Event::TabsChanged { .. }
            | Event::AppRecordsChanged
    )
}

fn wakes_resources(event: &Event) -> bool {
    matches!(
        event,
        Event::ViewPublished { .. } | Event::TabsChanged { .. } | Event::SetupChanged { .. }
    )
}

#[cfg(test)]
pub(crate) fn test_host(
    ports: er_service::front_end::Ports,
    settings_path: PathBuf,
    owner: &AppOwner,
) -> std::sync::Arc<ServiceHost> {
    let deps = WorkspaceDeps::new(ports);
    std::sync::Arc::new(ServiceHost::with_app_records(deps, settings_path, owner))
}

#[cfg(test)]
mod tests {
    use er_service::test_support::{er_github, er_store};
    use std::sync::mpsc::Receiver;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use er_github::FakeGitHub;
    use er_github::Ports;
    use er_service::front_end::tabs_record::{TabDescriptor, TabKind};

    use er_service::app_records::AppOwner;
    use er_service::{Event, ServiceHost, WorkspaceDeps};

    use super::{bumps_revision, relay_events, NoticeLevel};

    fn owner() -> AppOwner {
        AppOwner::new(
            Arc::default(),
            Arc::default(),
            Arc::default(),
            Arc::default(),
            Default::default(),
        )
    }

    fn relayed(
        ports: Ports,
        owner: &AppOwner,
        dir: &std::path::Path,
    ) -> (ServiceHost, Receiver<u64>) {
        let (tx, revisions) = std::sync::mpsc::channel();
        let tx = Mutex::new(tx);
        let relay = move |rev| {
            if let Ok(tx) = tx.lock() {
                let _ = tx.send(rev);
            }
        };
        let deps = WorkspaceDeps::new(ports);
        let host = super::host(
            deps,
            dir.join("config.toml"),
            owner,
            relay,
            |_, _, _| {},
            None,
        );
        (host, revisions)
    }

    fn working(root: &str) -> TabDescriptor {
        TabDescriptor {
            kind: TabKind::Working,
            repo_root: root.to_string(),
            branch: None,
            pr_owner: None,
            pr_repo: None,
            pr_number: None,
            pr_head_ref: None,
            base_ref: None,
            extra: serde_json::Map::new(),
        }
    }

    #[test]
    fn an_actor_revision_reaches_the_relay() {
        let tmp = tempfile::tempdir().expect("temp dir");
        let github = Arc::new(FakeGitHub::default().with_pr_state(Ok("OPEN".to_string())));
        let (service, revisions) = relayed(Ports::with_github(github), &owner(), tmp.path());
        let target = er_service::OpenTarget::RemotePr {
            owner: "acme".to_string(),
            repo: "widgets".to_string(),
            number: 7,
            repo_root: "/repo".to_string(),
        };
        let command = er_service::Command::OpenTarget {
            target,
            replace: false,
        };
        let opened = service.send_and_wait("/repo", command);
        assert!(opened.is_ok(), "{opened:?}");
        assert_eq!(revisions.recv_timeout(Duration::from_secs(5)), Ok(1));
    }

    #[test]
    fn flow_events_bump_the_desktop_revision() {
        assert!(bumps_revision(&Event::WorkflowChanged {
            er_dir: "bucket".into(),
            revision: 3,
        }));
        assert!(bumps_revision(&Event::PanelRunChanged {
            er_dir: "bucket".into(),
            run_id: "run".into(),
        }));
        assert!(bumps_revision(&Event::ViewPublished { revision: 3 }));
        assert!(!bumps_revision(&Event::CommandFailed {
            message: "no".into(),
        }));
    }

    fn relayed_events(events: Vec<Event>) -> Vec<u64> {
        let seen = Mutex::new(Vec::new());
        relay_events(
            events,
            &|revision| {
                if let Ok(mut seen) = seen.lock() {
                    seen.push(revision);
                }
            },
            &|_, _, _| {},
            None,
        );
        seen.into_inner().unwrap_or_default()
    }

    #[test]
    fn a_task_notice_reaches_the_toast_and_not_the_revision() {
        let told = Mutex::new(Vec::new());
        let relayed = Mutex::new(Vec::new());
        relay_events(
            vec![
                Event::TaskNotice {
                    message: "Review flow started for northwind/ledger".into(),
                    long: false,
                    level: Some(NoticeLevel::Success),
                },
                Event::TaskNotice {
                    message: "Two proposals were dropped".into(),
                    long: true,
                    level: None,
                },
            ],
            &|revision| {
                if let Ok(mut relayed) = relayed.lock() {
                    relayed.push(revision);
                }
            },
            &|message, long, level| {
                if let Ok(mut told) = told.lock() {
                    told.push((message, long, level));
                }
            },
            None,
        );
        assert_eq!(
            told.into_inner().unwrap_or_default(),
            vec![
                (
                    "Review flow started for northwind/ledger".to_string(),
                    false,
                    Some(NoticeLevel::Success)
                ),
                ("Two proposals were dropped".to_string(), true, None),
            ]
        );
        assert!(relayed.into_inner().unwrap_or_default().is_empty());
    }

    #[test]
    fn a_lone_panel_record_reaches_the_relay() {
        let panel = || Event::PanelRunChanged {
            er_dir: "bucket".into(),
            run_id: "run".into(),
        };
        assert_eq!(relayed_events(vec![panel()]), vec![0]);
        assert_eq!(
            relayed_events(vec![
                Event::ViewPublished { revision: 5 },
                Event::CommandFailed {
                    message: "no".into(),
                },
                panel(),
            ]),
            vec![5, 5]
        );
    }

    #[test]
    fn reading_content_starts_no_actor() {
        let tmp = tempfile::tempdir().expect("temp dir");
        let service = super::test_host(Ports::for_test(), tmp.path().join("c.toml"), &owner());
        let tab = working("/nowhere");
        let key = er_service::front_end::TabKey::next();

        assert!(service.tab_content(key, &tab).is_none());
        let dropped = service
            .started("/nowhere")
            .map(|actor| actor.send_and_wait(er_service::Command::DropTab { key }));

        assert!(dropped.is_none());
        assert_eq!(service.actor_count(), 0, "a read started an actor");
    }

    #[test]
    fn a_tab_revision_reaches_the_relay() {
        let tmp = tempfile::tempdir().expect("temp dir");
        er_store::root::with_test_storage_root(tmp.path(), || {
            let (service, revisions) = relayed(Ports::for_test(), &owner(), tmp.path());
            let tab = working("/repo");
            let added = service
                .registry()
                .send(er_service::AppCommand::NewTab { tab });
            assert!(added.is_ok(), "{added:?}");
            assert_eq!(revisions.recv_timeout(Duration::from_secs(5)), Ok(1));
        });
    }

    #[test]
    fn a_records_publish_reaches_the_relay() {
        let tmp = tempfile::tempdir().expect("temp dir");
        er_store::root::with_test_storage_root(tmp.path(), || {
            let owner = owner();
            let (_service, revisions) = relayed(Ports::for_test(), &owner, tmp.path());
            let added = owner.ensure_remote_project("acme/widgets");
            assert!(added.is_ok(), "{added:?}");
            assert_eq!(revisions.recv_timeout(Duration::from_secs(5)), Ok(0));
        });
    }

    #[test]
    fn a_tab_change_runs_the_follower() {
        let tmp = tempfile::tempdir().expect("temp dir");
        er_store::root::with_test_storage_root(tmp.path(), || {
            let service = super::test_host(Ports::for_test(), tmp.path().join("c.toml"), &owner());
            let (tx, followed) = std::sync::mpsc::channel();
            let tx = Mutex::new(tx);
            crate::tabs::follow_tabs(service.registry(), move || {
                if let Ok(tx) = tx.lock() {
                    let _ = tx.send(());
                }
            });
            let tab = working("/repo");
            let added = service
                .registry()
                .send(er_service::AppCommand::NewTab { tab });
            assert!(added.is_ok(), "{added:?}");
            assert_eq!(followed.recv_timeout(Duration::from_secs(5)), Ok(()));
        });
    }
}
