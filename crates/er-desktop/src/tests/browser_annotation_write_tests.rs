use std::path::Path;

use er_protocol::{
    BrowserAnnotationAnchor, BrowserAnnotationImage, BrowserAnnotationList,
    BrowserAnnotationStatus, Command, ErErrorKind, Resource, ResourceKey,
};
use er_service::front_end::TabKey;

use super::annotation_write_tests::view;
use super::annotations_resource_tests::branch_view_of_a_pr;
use super::diff_command_tests::send;
use super::diff_resource_tests::with_storage;
use crate::state::DesktopState;

fn fetched(state: &DesktopState, key: TabKey) -> (u64, BrowserAnnotationList) {
    let tab = er_service::wire_tab_key(key);
    let fetched = crate::resources::fetch(state, ResourceKey::BrowserAnnotations { tab })
        .unwrap_or_else(|e| panic!("{e:?}"));
    match fetched.value {
        Resource::BrowserAnnotations(list) => (fetched.version.0, list),
        other => panic!("not the browser annotations: {other:?}"),
    }
}

fn stored(dir: &str) {
    let file = serde_json::json!({
        "kind": "browser_annotations",
        "version": 1,
        "payload": {
            "next_number": 3,
            "annotations": [{
                "id": "ba-00000000000000a2",
                "number": 2,
                "client_id": "ui-2",
                "created_at": "2026-12-24T10:00:00Z",
                "author": "You",
                "text": "The total is cut off",
                "page": {"origin": "https://ledger.northwind.test", "path": "/", "query": null, "hash_route": null},
                "locator": {"selector": "td.total", "frame_chain": [], "shadow_chain": [], "fingerprint": "td"},
                "target": {"kind": "element", "description": null, "limitation": null},
                "captured": {
                    "rect": {"left": 1.0, "top": 2.0, "width": 3.0, "height": 4.0},
                    "viewport": {"width": 800.0, "height": 600.0},
                    "scroll": {"x": 0.0, "y": 0.0},
                    "device_scale": 1.0,
                    "zoom": 1.0
                },
                "dom_context": null,
                "resolution": {"status": "resolved", "current_rect": null},
                "image": {"status": "none"}
            }]
        }
    });
    std::fs::write(
        Path::new(dir).join("browser-annotations.json"),
        serde_json::to_vec(&file).unwrap(),
    )
    .unwrap();
}

#[test]
fn the_browser_annotation_commands_write_the_view_bucket_and_push_the_rows() {
    with_storage(|dir| {
        let (state, (key, tab)) = branch_view_of_a_pr(dir);
        let content = state
            .service
            .tab_content(key, &tab)
            .expect("the branch view");
        let er_dir = content.context.er_dir.clone();
        let comments_dir = content.context.comments_dir.clone();
        let (before, list) = fetched(&state, key);
        assert!(list.rows.is_empty() && list.error.is_none(), "{list:?}");

        stored(&er_dir);
        let wire = er_service::wire_tab_key(key);
        let anchors = Command::UpdateBrowserAnnotationAnchors {
            tab: wire,
            view: view(&state, key),
            updates: vec![BrowserAnnotationAnchor {
                id: "ba-00000000000000a2".into(),
                status: BrowserAnnotationStatus::Missing,
                current_rect: None,
            }],
        };
        let ack = send(&state, "update_browser_annotation_anchors", anchors).unwrap();
        assert_eq!(
            ack.changed[0].key,
            ResourceKey::BrowserAnnotations { tab: wire }
        );
        let (after, list) = fetched(&state, key);
        assert!(after > before, "the write left the version at {after}");
        assert_eq!(list.rows.len(), 1);
        assert_eq!(list.rows[0].number, 2);
        assert_eq!(
            list.rows[0].resolution.status,
            BrowserAnnotationStatus::Missing
        );
        assert_eq!(list.rows[0].image, BrowserAnnotationImage::None);
        assert!(!Path::new(&comments_dir)
            .join("browser-annotations.json")
            .exists());

        let delete = Command::DeleteBrowserAnnotation {
            tab: wire,
            view: view(&state, key),
            id: "ba-00000000000000a2".into(),
        };
        send(&state, "delete_browser_annotation", delete).unwrap();
        assert!(fetched(&state, key).1.rows.is_empty());

        let asset = crate::resources::fetch(
            &state,
            ResourceKey::BrowserAsset {
                tab: wire,
                asset_id: "../browser-annotations.json".into(),
            },
        );
        assert_eq!(asset.map(|_| ()).unwrap_err().kind, ErErrorKind::NotFound);
    });
}

#[test]
fn a_damaged_file_refuses_a_browser_annotation_write() {
    with_storage(|dir| {
        let (state, (key, tab)) = branch_view_of_a_pr(dir);
        let content = state
            .service
            .tab_content(key, &tab)
            .expect("the branch view");
        let path = Path::new(&content.context.er_dir).join("browser-annotations.json");
        std::fs::write(&path, "{ damaged").unwrap();
        let clear = Command::ClearBrowserAnnotations {
            tab: er_service::wire_tab_key(key),
            view: view(&state, key),
            page: None,
        };
        let refused = send(&state, "clear_browser_annotations", clear).unwrap_err();
        assert_eq!(refused.kind, ErErrorKind::Refused);
        assert!(refused.message.contains("damaged"), "{}", refused.message);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{ damaged");
    });
}
