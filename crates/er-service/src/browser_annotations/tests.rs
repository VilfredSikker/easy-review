use std::collections::BTreeMap;
use std::sync::{Arc, Barrier};
use std::time::Duration;

use er_core::browser_annotations::{
    CapturedGeometry, ImageEvidence, Locator, Point, Rect, ResolutionStatus, Size,
    TargetDescription, TargetKind,
};
use er_github::ports::Ports;
use er_github::FakeGitHub;
use er_store::kinds::ui_annotations::{save_ui_annotations, UiAnnotation};

use super::*;
use crate::content::{self, TabContent};
use crate::protocol::{Command, Reply, TabContext};

fn deps() -> WorkspaceDeps {
    WorkspaceDeps::new(Ports::with_github(Arc::new(FakeGitHub::default())))
}

fn context(bucket: &str) -> TabContext {
    TabContext {
        er_dir: bucket.to_string(),
        comments_dir: bucket.to_string(),
        is_remote: false,
        repo_root: "/repo".to_string(),
        base_branch: "main".to_string(),
        scope: "branch".to_string(),
        remote_repo: None,
        pr_number: None,
        pr_head_ref: None,
        local_branch_view: None,
        checkout_root: None,
        branch_diff_hash: String::new(),
        diff_hash: String::new(),
        head_oid: None,
    }
}

fn png() -> Vec<u8> {
    let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
    bytes.extend_from_slice(&[0, 0, 0, 13]);
    bytes.extend_from_slice(b"IHDR");
    bytes.extend_from_slice(&16_u32.to_be_bytes());
    bytes.extend_from_slice(&9_u32.to_be_bytes());
    bytes.extend_from_slice(&[8, 6, 0, 0, 0, 0, 0, 0, 0]);
    bytes
}

fn note(client: &str, image: ImageEvidence) -> NewBrowserAnnotation {
    NewBrowserAnnotation {
        client_id: client.to_string(),
        created_at: "2026-12-24T10:00:00Z".to_string(),
        author: "You".to_string(),
        text: "The badge is cut off".to_string(),
        page: PageIdentity::from_url("https://ledger.northwind.test/invoices"),
        locator: Some(Locator {
            selector: "span.badge".to_string(),
            frame_chain: Vec::new(),
            shadow_chain: Vec::new(),
            fingerprint: "span".to_string(),
        }),
        target: TargetDescription {
            kind: TargetKind::Element,
            description: None,
            limitation: None,
        },
        captured: CapturedGeometry {
            rect: Rect {
                left: 4.0,
                top: 4.0,
                width: 40.0,
                height: 16.0,
            },
            viewport: Size {
                width: 1024.0,
                height: 768.0,
            },
            scroll: Point { x: 0.0, y: 0.0 },
            device_scale: 2.0,
            zoom: 1.0,
        },
        dom_context: None,
        resolution: Resolution::resolved(),
        image,
    }
}

fn add(client: &str) -> BrowserAnnotationWrite {
    BrowserAnnotationWrite::Add {
        new: Box::new(note(client, ImageEvidence::None)),
        asset: None,
    }
}

fn rows(state: &BrowserState) -> &BrowserAnnotations {
    match state {
        BrowserState::Rows(rows) => rows,
        BrowserState::Failed(message) => panic!("expected rows, got {message}"),
    }
}

fn send(
    handle: &crate::WorkspaceHandle,
    bucket: &str,
    write: BrowserAnnotationWrite,
) -> Result<Reply, String> {
    handle
        .send_and_wait_with(
            Command::WriteBrowserAnnotations {
                context: context(bucket),
                write,
            },
            Duration::from_secs(10),
        )
        .map_err(|error| error.to_string())
}

#[test]
fn a_missing_file_reads_as_no_rows() {
    let tmp = tempfile::tempdir().unwrap();
    let bucket = tmp.path().to_string_lossy().into_owned();
    let read = read(&deps(), &bucket);
    assert!(rows(&read.state).annotations.is_empty());
    assert!(!tmp
        .path()
        .join(<BrowserAnnotations as er_core::artifact::Artifact>::FILE)
        .exists());
}

#[test]
fn a_damaged_or_newer_file_publishes_an_error_and_refuses_writes() {
    for (bytes, said) in [
        ("{ damaged".to_string(), "damaged"),
        (
            serde_json::json!({
                "kind": "browser_annotations", "version": 7,
                "payload": {"next_number": 1, "annotations": []}
            })
            .to_string(),
            "newer",
        ),
    ] {
        let tmp = tempfile::tempdir().unwrap();
        let bucket = tmp.path().to_string_lossy().into_owned();
        let path = tmp
            .path()
            .join(<BrowserAnnotations as er_core::artifact::Artifact>::FILE);
        std::fs::write(&path, &bytes).unwrap();

        let BrowserState::Failed(message) = read(&deps(), &bucket).state else {
            panic!("a {said} file read as rows");
        };
        assert!(message.contains(said), "{message}");

        let handle = crate::spawn(deps());
        assert!(send(&handle, &bucket, add("ui-1")).is_err());
        assert!(send(
            &handle,
            &bucket,
            BrowserAnnotationWrite::Clear { page: None }
        )
        .is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), bytes);
    }
}

#[test]
fn adds_sent_together_each_land_with_their_own_number() {
    let tmp = tempfile::tempdir().unwrap();
    let bucket = tmp.path().to_string_lossy().into_owned();
    let handle = crate::spawn(deps());
    let start = Barrier::new(8);
    let mut numbers: Vec<u32> = std::thread::scope(|scope| {
        let joins: Vec<_> = (1..=8)
            .map(|n| {
                let (start, handle, bucket) = (&start, handle.clone(), &bucket);
                scope.spawn(move || {
                    start.wait();
                    match send(&handle, bucket, add(&format!("ui-{n}"))) {
                        Ok(Reply::BrowserAnnotationsWritten { row: Some(row) }) => row.number,
                        other => panic!("{other:?}"),
                    }
                })
            })
            .collect();
        joins.into_iter().map(|join| join.join().unwrap()).collect()
    });
    numbers.sort_unstable();
    assert_eq!(numbers, (1..=8).collect::<Vec<_>>());
    let read = read(&deps(), &bucket);
    assert_eq!(rows(&read.state).annotations.len(), 8);
}

#[test]
fn an_add_with_an_image_reads_back_by_asset_id_and_a_retry_keeps_one_row() {
    let tmp = tempfile::tempdir().unwrap();
    let bucket = tmp.path().to_string_lossy().into_owned();
    let handle = crate::spawn(deps());
    let id = new_asset_id();
    let asset = PngAsset::validate(id.clone(), png()).unwrap();
    let image = ImageEvidence::Captured {
        asset_id: id.clone(),
        capture: None,
    };
    let write = BrowserAnnotationWrite::Add {
        new: Box::new(note("ui-retry", image)),
        asset: Some(asset),
    };
    let first = send(&handle, &bucket, write.clone()).unwrap();
    let Reply::BrowserAnnotationsWritten { row: Some(row) } = &first else {
        panic!("{first:?}");
    };
    assert_eq!(row.number, 1);
    let data_url = read_asset_data_url(&bucket, id.as_str()).unwrap();
    assert!(
        data_url.starts_with("data:image/png;base64,iVBORw0KGgo"),
        "{data_url}"
    );
    assert!(read_asset_data_url(&bucket, "../ui-annotations.json").is_err());

    let again = send(
        &handle,
        &bucket,
        BrowserAnnotationWrite::Add {
            new: Box::new(note("ui-retry", ImageEvidence::None)),
            asset: None,
        },
    )
    .unwrap();
    assert_eq!(again, first);
    assert_eq!(rows(&read(&deps(), &bucket).state).annotations.len(), 1);
}

fn v1(id: &str) -> UiAnnotation {
    UiAnnotation {
        id: id.to_string(),
        url: "https://ledger.northwind.test/invoices".to_string(),
        selector: Some(format!("#{id}")),
        box_x: 1.0,
        box_y: 2.0,
        box_w: 30.0,
        box_h: 10.0,
        viewport_w: 1280,
        viewport_h: 800,
        text: format!("old note {id}"),
        timestamp: "1766570400".to_string(),
        author: "You".to_string(),
        screenshot_path: Some(format!("screenshots/{id}.png")),
        stale: false,
        element_context: None,
        dom_context: None,
    }
}

#[test]
fn the_first_load_imports_the_old_notes_once() {
    let tmp = tempfile::tempdir().unwrap();
    let bucket = tmp.path().to_string_lossy().into_owned();
    save_ui_annotations(&bucket, &[v1("ui-a"), v1("ui-b"), v1("ui-c")]).unwrap();
    let shots = tmp.path().join("screenshots");
    std::fs::create_dir_all(&shots).unwrap();
    std::fs::write(shots.join("ui-a.png"), png()).unwrap();
    std::fs::write(shots.join("ui-c.png"), png()).unwrap();
    let old = std::fs::read(tmp.path().join("ui-annotations.json")).unwrap();

    let first = read(&deps(), &bucket);
    let file = rows(&first.state);
    let numbers: Vec<u32> = file.annotations.iter().map(|row| row.number).collect();
    assert_eq!(numbers, [1, 2, 3]);
    let clients: Vec<&str> = file
        .annotations
        .iter()
        .map(|row| row.client_id.as_str())
        .collect();
    assert_eq!(clients, ["ui-a", "ui-b", "ui-c"]);
    let assets: Vec<&AssetId> = file.asset_ids();
    assert_eq!(assets.len(), 2);
    for asset in &assets {
        assert!(read_asset_data_url(&bucket, asset.as_str()).is_ok());
    }
    assert_eq!(
        std::fs::read(tmp.path().join("ui-annotations.json")).unwrap(),
        old
    );
    assert_eq!(std::fs::read(shots.join("ui-a.png")).unwrap(), png());

    let second = read(&deps(), &bucket);
    assert_eq!(rows(&second.state), file);
    let copies = std::fs::read_dir(tmp.path().join("browser-assets"))
        .unwrap()
        .count();
    assert_eq!(copies, 2);

    let handle = crate::spawn(deps());
    let Ok(Reply::BrowserAnnotationsWritten { row: Some(row) }) =
        send(&handle, &bucket, add("ui-new"))
    else {
        panic!("a write after the import was refused");
    };
    assert_eq!(row.number, 4);
    assert_eq!(
        std::fs::read(tmp.path().join("ui-annotations.json")).unwrap(),
        old
    );
}

#[test]
fn a_damaged_old_file_blocks_the_load() {
    let tmp = tempfile::tempdir().unwrap();
    let bucket = tmp.path().to_string_lossy().into_owned();
    std::fs::write(tmp.path().join("ui-annotations.json"), "[not the v1 shape").unwrap();
    let BrowserState::Failed(message) = read(&deps(), &bucket).state else {
        panic!("a damaged old file loaded as rows");
    };
    assert!(
        message.contains("ui-annotations.json could not be imported"),
        "{message}"
    );
    assert!(!message.contains(&bucket), "{message}");
    let handle = crate::spawn(deps());
    let refused = send(&handle, &bucket, add("ui-new")).unwrap_err();
    assert!(refused.contains("not been imported"), "{refused}");
    assert!(!tmp
        .path()
        .join(<BrowserAnnotations as er_core::artifact::Artifact>::FILE)
        .exists());
    assert_eq!(
        std::fs::read_to_string(tmp.path().join("ui-annotations.json")).unwrap(),
        "[not the v1 shape"
    );
}

#[test]
fn a_load_error_names_no_path() {
    let tmp = tempfile::tempdir().unwrap();
    let bucket = tmp.path().to_string_lossy().into_owned();
    let file = tmp
        .path()
        .join(<BrowserAnnotations as er_core::artifact::Artifact>::FILE);
    std::fs::create_dir_all(&file).unwrap();
    let BrowserState::Failed(message) = read(&deps(), &bucket).state else {
        panic!("a directory in the file's place loaded as rows");
    };
    assert!(
        message.starts_with("browser-annotations.json "),
        "{message}"
    );
    assert!(!message.contains(&bucket), "{message}");
}

fn tabs_on(bucket: &str) -> BTreeMap<crate::tab_key::TabKey, Arc<TabContent>> {
    let mut loaded = crate::content_tests::loaded_tab("/repo");
    loaded.context.er_dir = bucket.to_string();
    loaded.browser = BrowserRows {
        state: BrowserState::default(),
        seq: 1,
    };
    let key = crate::tab_key::TabKey::next();
    BTreeMap::from([(key, Arc::new(TabContent::from_loaded(key, *loaded, 1)))])
}

#[test]
fn a_write_moves_the_published_version_and_an_older_one_is_dropped() {
    let mut tabs = tabs_on("/bucket");
    let before = browser_annotations_version(tabs.values().next().unwrap());
    let mut file = BrowserAnnotations::default();
    file.add(new_annotation_id(), note("ui-1", ImageEvidence::None))
        .unwrap();
    let patch = |file: &BrowserAnnotations, seq| ContentPatch::Browser {
        er_dir: "/bucket".into(),
        state: BrowserState::Rows(Arc::new(file.clone())),
        seq,
    };
    content::apply(&mut tabs, patch(&file, 5), 2);
    let content = tabs.values().next().unwrap();
    assert!(browser_annotations_version(content) > before);
    assert_eq!(rows(&content.browser.state).annotations.len(), 1);

    content::apply(&mut tabs, patch(&BrowserAnnotations::default(), 3), 3);
    let content = tabs.values().next().unwrap();
    assert_eq!(rows(&content.browser.state).annotations.len(), 1);
    assert_eq!(
        rows(&content.browser.state).annotations[0]
            .resolution
            .status,
        ResolutionStatus::Resolved
    );
}

#[test]
fn a_load_read_before_a_write_does_not_replace_its_rows() {
    let mut tabs = tabs_on("/bucket");
    let mut file = BrowserAnnotations::default();
    file.add(new_annotation_id(), note("ui-1", ImageEvidence::None))
        .unwrap();
    content::apply(
        &mut tabs,
        ContentPatch::Browser {
            er_dir: "/bucket".into(),
            state: BrowserState::Rows(Arc::new(file)),
            seq: 5,
        },
        2,
    );

    let mut stale = crate::content_tests::loaded_tab("/repo");
    stale.context.er_dir = "/bucket".into();
    stale.browser = BrowserRows {
        state: BrowserState::default(),
        seq: 4,
    };
    let key = *tabs.keys().next().unwrap();
    content::apply(&mut tabs, ContentPatch::loaded(key, None, stale), 3);
    let content = tabs.values().next().unwrap();
    assert_eq!(rows(&content.browser.state).annotations.len(), 1);

    let mut fresh = crate::content_tests::loaded_tab("/repo");
    fresh.context.er_dir = "/bucket".into();
    fresh.browser = BrowserRows {
        state: BrowserState::default(),
        seq: 6,
    };
    content::apply(&mut tabs, ContentPatch::loaded(key, None, fresh), 4);
    let content = tabs.values().next().unwrap();
    assert!(rows(&content.browser.state).annotations.is_empty());
}

#[test]
fn a_refused_write_names_no_path() {
    let tmp = tempfile::tempdir().unwrap();
    let elsewhere = tempfile::tempdir().unwrap();
    let bucket = tmp.path().to_string_lossy().into_owned();
    std::os::unix::fs::symlink(elsewhere.path(), tmp.path().join("browser-assets")).unwrap();
    let id = new_asset_id();
    let write = BrowserAnnotationWrite::Add {
        new: Box::new(note(
            "ui-new",
            ImageEvidence::Captured {
                asset_id: id.clone(),
                capture: None,
            },
        )),
        asset: Some(PngAsset::validate(id, png()).unwrap()),
    };
    let handle = crate::spawn(deps());
    let refused = send(&handle, &bucket, write).unwrap_err();
    assert!(refused.contains("symlink"), "{refused}");
    assert!(!refused.contains(&bucket), "{refused}");
    let outside = elsewhere.path().to_string_lossy();
    assert!(!refused.contains(outside.as_ref()), "{refused}");
    assert_eq!(std::fs::read_dir(elsewhere.path()).unwrap().count(), 0);
}

#[test]
fn a_screenshot_read_names_no_path() {
    let tmp = tempfile::tempdir().unwrap();
    let elsewhere = tempfile::tempdir().unwrap();
    let bucket = tmp.path().to_string_lossy().into_owned();
    let id = new_asset_id();
    std::fs::write(elsewhere.path().join(id.file_name()), png()).unwrap();
    std::os::unix::fs::symlink(elsewhere.path(), tmp.path().join("browser-assets")).unwrap();
    let refused = read_asset_data_url(&bucket, id.as_str()).unwrap_err();
    assert!(!refused.contains(&bucket), "{refused}");
    let outside = elsewhere.path().to_string_lossy();
    assert!(!refused.contains(outside.as_ref()), "{refused}");
    let missing = read_asset_data_url("relative/bucket", id.as_str()).unwrap_err();
    assert!(!missing.contains("relative/bucket"), "{missing}");
}
