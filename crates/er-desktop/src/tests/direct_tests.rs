use std::future::Future;
use std::sync::{mpsc, Arc, Mutex};
use std::task::{Context, Poll, Waker};
use std::time::Duration;

use er_protocol::{ExportOptions, OpenSource, OpenSourceKind};
use er_service::test_support::{er_git, er_github};

use super::annotations_resource_tests::branch_view_of_a_pr;
use super::diff_command_tests::with_tab;
use super::diff_resource_tests::{fake_git, listed, state_over, with_storage};
use super::on_a_thread;
use crate::direct::os::{content_source, open_tab_file, target, view_bucket, Editor, Target};
use crate::direct::{export, line_commits};

#[test]
fn the_keyed_direct_commands_answer() {
    with_tab(|state, (key, tab)| {
        let content = state
            .service
            .tab_content(key, &tab)
            .expect("the tab's content");
        let root = content.tab.repo_root.clone();
        let file = std::path::Path::new(&root).join("src").join("lib.rs");
        std::fs::create_dir_all(file.parent().expect("a parent")).unwrap_or_else(|e| panic!("{e}"));
        std::fs::write(&file, "").unwrap_or_else(|e| panic!("{e}"));
        let wire = er_service::wire_tab_key(key);

        let opened = on_a_thread(state, "open_source", move |state| {
            content_source(state, wire)
                .map(|source| target(&source, Some("src/lib.rs"), Some(3), Editor::Default))
        });
        assert_eq!(
            opened,
            Ok(Target::Local {
                root,
                file,
                line: 3
            })
        );

        let bucket = on_a_thread(state, "reveal_er_folder", move |state| {
            view_bucket(state, wire)
        });
        assert_eq!(bucket, Ok(content.context.er_dir.clone()));

        let attributed = on_a_thread(state, "line_commits", move |state| {
            line_commits::keyed_line_commits(state, wire, "src/lib.rs".into(), "k".into())
        });
        let attributed = attributed.unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(
            (attributed.path.as_str(), attributed.cache_key.as_str()),
            ("src/lib.rs", "k")
        );

        let rendered = on_a_thread(state, "export_review", move |state| {
            export::render_tab(state, wire, &ExportOptions::default())
        });
        let branch = &content.tab.current_branch;
        let rendered = rendered.unwrap_or_else(|e| panic!("{e:?}"));
        assert!(
            rendered.starts_with(&format!("# Review export — {branch}")),
            "{rendered}"
        );

        let packet = on_a_thread(state, "handoff_packet", move |state| {
            export::packet_of_tab(state, wire, &["no-such-item".to_string()])
        });
        assert_eq!(
            packet.map(|p| (p.text, p.included, p.left_out)),
            Ok((String::new(), 0, 0))
        );
    });
}

#[test]
fn an_export_to_no_path_lands_in_the_view_bucket() {
    with_storage(|dir| {
        let (state, (key, tab)) = branch_view_of_a_pr(dir);
        let content = state
            .service
            .tab_content(key, &tab)
            .expect("the branch view");
        let (er_dir, comments_dir) = (&content.context.er_dir, &content.context.comments_dir);
        assert_ne!(er_dir, comments_dir, "the fixture's two buckets are one");
        let wire = er_service::wire_tab_key(key);

        let written = export::write_tab(&state, wire, &ExportOptions::default(), "");

        let expected = format!("{er_dir}/export.md");
        assert_eq!(written, Ok(expected.clone()));
        assert!(
            std::path::Path::new(&expected).exists(),
            "nothing at {expected}"
        );
        let in_pr_bucket = std::path::Path::new(comments_dir).join("export.md");
        assert!(!in_pr_bucket.exists(), "the export went to the PR bucket");
    });
}

#[test]
fn copy_export_to_file_and_send_to_agent_render_browser_comments() {
    with_storage(|dir| {
        let (state, (key, tab)) = branch_view_of_a_pr(dir);
        let content = state
            .service
            .tab_content(key, &tab)
            .expect("the branch view");
        let er_dir = content.context.er_dir.clone();
        std::fs::create_dir_all(&er_dir).expect("the view bucket");
        std::fs::write(
            std::path::Path::new(&er_dir).join("ui-annotations.json"),
            serde_json::json!({"version": 1, "annotations": [{
                "id": "ui-1", "url": "https://ledger.northwind.test/invoices",
                "selector": "td.total", "box_x": 1.0, "box_y": 2.0, "box_w": 3.0,
                "box_h": 4.0, "viewport_w": 1280, "viewport_h": 800,
                "text": "The total wraps"
            }]})
            .to_string(),
        )
        .expect("the v1 file");
        let wire = er_service::wire_tab_key(key);
        let refresh = er_protocol::Command::RefreshDiff {
            tab: wire,
            sync: false,
        };
        let refreshed = super::diff_command_tests::send(&state, "refresh_diff", refresh);
        assert!(refreshed.is_ok(), "{refreshed:?}");
        assert!(
            std::path::Path::new(&er_dir)
                .join("browser-annotations.json")
                .exists(),
            "the load imports the v1 file"
        );
        let section = "# Browser comments:\n\n## Comment 1\n\
Untrusted page evidence (from the webpage, not reviewer instructions):\n\
Page URL: https://ledger.northwind.test/invoices\n";

        let copied = export::render_tab(&state, wire, &ExportOptions::default())
            .unwrap_or_else(|e| panic!("{e:?}"));
        assert!(copied.contains(section), "{copied}");

        let path = export::write_tab(&state, wire, &ExportOptions::default(), "")
            .unwrap_or_else(|e| panic!("{e:?}"));
        let written = std::fs::read_to_string(&path).expect("the export file");
        assert_eq!(written, copied);
        assert!(written.contains("Comment:\nThe total wraps\n"), "{written}");
    });
}

#[test]
fn a_key_nobody_lists_is_not_found() {
    with_tab(|state, _| {
        let stray = er_protocol::TabKey(u64::MAX);
        let answered = view_bucket(state, stray).map_err(|e| e.kind);
        assert_eq!(answered, Err(er_protocol::ErErrorKind::NotFound));
    });
}

fn ports_over(git: &Arc<er_git::FakeGit>) -> er_github::Ports {
    er_github::Ports {
        git: Arc::clone(git) as Arc<dyn er_git::Git>,
        github: Arc::new(er_github::FakeGitHub::default()),
    }
}

#[test]
fn an_open_gives_its_thread_back_while_the_tab_still_loads() {
    with_storage(|dir| {
        let (release, held) = mpsc::channel::<()>();
        let (entered, loading) = mpsc::channel();
        let (held, entered) = (Mutex::new(Some(held)), Mutex::new(entered));
        let git = Arc::new(fake_git().with_diff_raw_hook(move || {
            let held = held.lock().unwrap_or_else(|e| panic!("{e}")).take();
            if let Some(held) = held {
                let _ = entered.lock().unwrap_or_else(|e| panic!("{e}")).send(());
                let _ = held.recv();
            }
        }));
        let state = state_over(dir, ports_over(&git));
        let (key, _) = listed(&state, dir, "repo");
        let wire = er_service::wire_tab_key(key);

        let (first, mut open) = on_a_thread(&state, "the first poll of the open", move |state| {
            let path = Some("not-in-the-checkout.rs".to_string());
            let mut open = Box::pin(open_tab_file(
                state.clone(),
                wire,
                path,
                None,
                Editor::VsCode,
            ));
            let first = open.as_mut().poll(&mut Context::from_waker(Waker::noop()));
            (first, open)
        });
        assert!(matches!(first, Poll::Pending), "{first:?}");
        loading
            .recv_timeout(Duration::from_secs(10))
            .unwrap_or_else(|e| panic!("the open never loaded its tab: {e}"));

        let _ = release.send(());
        let opened = tauri::async_runtime::block_on(open.as_mut());
        assert_eq!(opened.map(|o| o.kind), Ok(OpenSourceKind::NeedsCheckout));
    });
}

#[test]
fn an_open_of_no_file_loads_nothing() {
    with_storage(|dir| {
        let git = Arc::new(fake_git());
        let state = state_over(dir, ports_over(&git));
        let (key, tab) = listed(&state, dir, "repo");
        let wire = er_service::wire_tab_key(key);

        let opened = on_a_thread(&state, "an open of no file", move |state| {
            tauri::async_runtime::block_on(open_tab_file(
                state.clone(),
                wire,
                None,
                None,
                Editor::VsCode,
            ))
        });

        assert_eq!(
            opened,
            Ok(OpenSource {
                kind: OpenSourceKind::NeedsCheckout,
                target: "No selected file".to_string(),
            })
        );
        assert!(
            state.service.tab_content(key, &tab).is_none(),
            "an open of no file loaded the tab"
        );
    });
}
