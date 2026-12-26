//! The desktop side of the workspace seam (ADR 0067): the desktop's
//! `ServiceHost` and the relay its events feed.
//!
//! The desktop's host is the one built with the app records (ADR 0070). Every
//! event from it goes to one relay thread, which bumps the desktop revision
//! for each event that changes what the page shows, so the backend tick
//! follows it, and wakes the resource relay for each published view and tab
//! list. The records owner wakes the resource relay itself.

use std::path::PathBuf;
use std::sync::mpsc::Sender;

use er_service::app_records::AppOwner;
use er_service::front_end::tabs_record::TabDescriptor;
use er_service::{Event, ServiceHost, WorkspaceDeps};

/// The desktop's host over `deps`, hooked to `owner`'s publishes, with every
/// event it sends handed to `relay` and, when given, to `wake`. The relay
/// hears the revision to re-read; see [`relay_events`].
pub fn host(
    deps: WorkspaceDeps,
    settings_path: PathBuf,
    owner: &AppOwner,
    relay: impl Fn(u64) + Send + 'static,
    wake: Option<Sender<()>>,
) -> ServiceHost {
    let (tx, events) = std::sync::mpsc::channel();
    let _ = std::thread::Builder::new()
        .name("er-desktop-relay".into())
        .spawn(move || relay_events(events, &relay, wake.as_ref()));
    ServiceHost::with_app_records(deps, settings_path, owner).with_events(tx)
}

/// The actor a tab's content lives on. The open routes key the same way.
pub fn actor_key(tab: &TabDescriptor) -> String {
    tab.workspace_key()
}

/// Each event that changes what the front end reads goes to the relay with
/// the revision to re-read: a tab list its own, a view or a flow change its
/// view's. A panel record and a records publish carry no revision of their
/// own, so each re-sends the latest. A published view and a tab list also
/// wake `wake`.
fn relay_events(
    events: impl IntoIterator<Item = Event>,
    relay: &dyn Fn(u64),
    wake: Option<&Sender<()>>,
) {
    let mut latest = 0;
    for event in events {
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

/// A published view, a flow's record change, a panel record the view does
/// not carry, a tab list and a records publish all change what the page
/// shows, so each makes it re-read.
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

/// A host for a test, with no relay: the desktop's builder over `ports`.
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

    use super::{bumps_revision, relay_events};

    fn owner() -> AppOwner {
        AppOwner::new(
            Arc::default(),
            Arc::default(),
            Arc::default(),
            Arc::default(),
            Default::default(),
        )
    }

    /// The desktop's host, its relay sending each revision to the receiver.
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
        let host = super::host(deps, dir.join("config.toml"), owner, relay, None);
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

    /// An actor's change reaches the relay as an event; nothing polls the
    /// desktop revision for it.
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

    /// The flow events reach the page through the same revision as a view,
    /// with no poll of their own.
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
            None,
        );
        seen.into_inner().unwrap_or_default()
    }

    /// A panel record the view does not carry makes the page re-read on its
    /// own, with no view published beside it, at the latest revision.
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

    /// Reading a tab's content, or dropping it, for a repo with no actor
    /// starts none: a reader must never pay an actor's start.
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

    /// A tab command's new list reaches the relay the same way, so the tab
    /// strip refreshes on the event rather than a poll.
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

    /// A sidebar write reaches the relay through the host's events, so the
    /// tick follows it with no bump of its own.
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

    /// A tab change runs the follower on its own thread, so the desktop
    /// follows the registry without a tab command waiting on it.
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
