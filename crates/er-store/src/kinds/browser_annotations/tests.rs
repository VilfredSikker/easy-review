use std::sync::Arc;

use er_core::browser_annotations::{
    CapturedGeometry, Locator, Point, Rect, ResolutionStatus, Size, TargetDescription, TargetKind,
};

use super::*;
use crate::kinds::ui_annotations::write_v1_fixture;

struct Bucket {
    _dir: tempfile::TempDir,
    root: PathBuf,
    store: ArtifactStore,
    scope: Scope,
}

fn bucket() -> Bucket {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("bucket");
    std::fs::create_dir_all(&root).unwrap();
    Bucket {
        store: ArtifactStore::new(dir.path()),
        scope: Scope::dir(&root).unwrap(),
        root,
        _dir: dir,
    }
}

fn hexes() -> impl FnMut() -> String {
    let mut n = 0_u64;
    move || {
        n += 1;
        format!("{n:016x}")
    }
}

fn png(width: u32, height: u32) -> Vec<u8> {
    let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
    bytes.extend_from_slice(&[0, 0, 0, 13]);
    bytes.extend_from_slice(b"IHDR");
    bytes.extend_from_slice(&width.to_be_bytes());
    bytes.extend_from_slice(&height.to_be_bytes());
    bytes.extend_from_slice(&[8, 6, 0, 0, 0, 0, 0, 0, 0]);
    bytes.extend_from_slice(b"rest of the image");
    bytes
}

fn asset_id(n: u32) -> AssetId {
    AssetId::from_hex(&format!("{n:016x}")).unwrap()
}

fn note(client: &str, image: ImageEvidence) -> NewBrowserAnnotation {
    NewBrowserAnnotation {
        client_id: client.to_string(),
        created_at: "2026-12-24T10:00:00Z".to_string(),
        author: "You".to_string(),
        text: "Header overlaps the logo".to_string(),
        page: PageIdentity::from_url("https://ledger.northwind.test/"),
        locator: Some(Locator {
            selector: "header img".to_string(),
            frame_chain: Vec::new(),
            shadow_chain: Vec::new(),
            fingerprint: "img".to_string(),
        }),
        target: TargetDescription {
            kind: TargetKind::Element,
            description: None,
            limitation: None,
        },
        captured: CapturedGeometry {
            rect: Rect {
                left: 0.0,
                top: 0.0,
                width: 10.0,
                height: 10.0,
            },
            viewport: Size {
                width: 800.0,
                height: 600.0,
            },
            scroll: Point { x: 0.0, y: 0.0 },
            device_scale: 1.0,
            zoom: 1.0,
        },
        dom_context: None,
        resolution: Resolution::resolved(),
        image,
    }
}

fn file_path(bucket: &Bucket) -> PathBuf {
    bucket.root.join(BrowserAnnotations::FILE)
}

fn asset_path(bucket: &Bucket, id: &AssetId) -> PathBuf {
    bucket.root.join(ASSETS_DIR).join(id.file_name())
}

#[test]
fn the_kind_is_registered_once_and_its_assets_are_ignored() {
    let mut registry = Registry::new();
    crate::kinds::register(&mut registry).unwrap();
    assert_eq!(
        registry.kind_for(Path::new("browser-annotations.json")),
        Some("browser_annotations")
    );
    assert!(register(&mut registry).is_err());
    let bucket = bucket();
    add(
        &bucket.store,
        &bucket.scope,
        "ba-00000000000000a1".to_string(),
        note(
            "ui-1",
            ImageEvidence::Captured {
                asset_id: asset_id(1),
                capture: None,
            },
        ),
        Some(&PngAsset::validate(asset_id(1), png(4, 4)).unwrap()),
    )
    .unwrap();
    let unaccounted = registry
        .unaccounted(&bucket.root, &crate::ignore_patterns())
        .unwrap();
    assert!(unaccounted.is_empty(), "{unaccounted:?}");
}

#[test]
fn a_missing_file_reads_empty_and_writes_nothing() {
    let bucket = bucket();
    assert_eq!(load(&bucket.store, &bucket.scope).unwrap(), None);
    let file = load_or_import(&bucket.store, &bucket.scope, &mut hexes()).unwrap();
    assert_eq!(file, BrowserAnnotations::default());
    assert!(!file_path(&bucket).exists());
}

#[test]
fn a_damaged_file_is_an_error_and_refuses_every_write() {
    for damage in [
        "{ not json".to_string(),
        serde_json::json!({"next_number": 1, "annotations": []}).to_string(),
        serde_json::json!({
            "kind": "browser_annotations", "version": 1,
            "payload": {"next_number": 0, "annotations": []}
        })
        .to_string(),
    ] {
        let bucket = bucket();
        std::fs::write(file_path(&bucket), &damage).unwrap();
        let error = load(&bucket.store, &bucket.scope).unwrap_err();
        assert!(
            matches!(error, BrowserAnnotationsError::Unreadable(_)),
            "{error}"
        );
        assert!(load_or_import(&bucket.store, &bucket.scope, &mut hexes()).is_err());

        let asset = PngAsset::validate(asset_id(1), png(4, 4)).unwrap();
        let image = ImageEvidence::Captured {
            asset_id: asset_id(1),
            capture: None,
        };
        let id = "ba-00000000000000a1".to_string();
        assert!(add(
            &bucket.store,
            &bucket.scope,
            id,
            note("ui-1", image),
            Some(&asset)
        )
        .is_err());
        assert!(delete(&bucket.store, &bucket.scope, "ba-00000000000000a1").is_err());
        assert!(clear(&bucket.store, &bucket.scope, None).is_err());
        assert!(update_anchors(&bucket.store, &bucket.scope, &[]).is_err());
        assert!(set_resolution(
            &bucket.store,
            &bucket.scope,
            "ba-00000000000000a1",
            Resolution::resolved()
        )
        .is_err());
        assert_eq!(std::fs::read_to_string(file_path(&bucket)).unwrap(), damage);
        assert!(!asset_path(&bucket, &asset_id(1)).exists());
    }
}

#[test]
fn a_newer_version_is_refused() {
    let bucket = bucket();
    let newer = serde_json::json!({
        "kind": "browser_annotations", "version": 2,
        "payload": {"next_number": 1, "annotations": []}
    })
    .to_string();
    std::fs::write(file_path(&bucket), &newer).unwrap();
    let error = load(&bucket.store, &bucket.scope).unwrap_err();
    assert!(matches!(
        error,
        BrowserAnnotationsError::Unreadable(Unreadable::NewerVersion { found: 2 })
    ));
    assert!(error.to_string().contains("newer"), "{error}");
    let id = "ba-00000000000000a1".to_string();
    assert!(add(
        &bucket.store,
        &bucket.scope,
        id,
        note("ui-1", ImageEvidence::None),
        None
    )
    .is_err());
    assert_eq!(std::fs::read_to_string(file_path(&bucket)).unwrap(), newer);
}

#[test]
fn an_add_writes_the_asset_and_the_record_and_a_retry_returns_the_stored_row() {
    let bucket = bucket();
    let asset = PngAsset::validate(asset_id(1), png(4, 4)).unwrap();
    let image = ImageEvidence::Captured {
        asset_id: asset_id(1),
        capture: None,
    };
    let (_, first) = add(
        &bucket.store,
        &bucket.scope,
        "ba-00000000000000a1".to_string(),
        note("ui-1", image),
        Some(&asset),
    )
    .unwrap();
    assert!(matches!(first, Added::New(_)));
    assert_eq!(
        std::fs::read(asset_path(&bucket, &asset_id(1))).unwrap(),
        asset.bytes()
    );

    let (file, again) = add(
        &bucket.store,
        &bucket.scope,
        "ba-00000000000000a2".to_string(),
        note("ui-1", ImageEvidence::None),
        None,
    )
    .unwrap();
    assert_eq!(again, Added::Stored(first.row().clone()));
    assert_eq!(file.annotations.len(), 1);
    assert_eq!(load(&bucket.store, &bucket.scope).unwrap(), Some(file));
    let raw: serde_json::Value =
        serde_json::from_slice(&std::fs::read(file_path(&bucket)).unwrap()).unwrap();
    assert_eq!(raw["kind"], "browser_annotations");
    assert_eq!(raw["version"], 1);
    assert!(!raw.to_string().contains(&bucket.root.display().to_string()));
}

#[test]
fn a_failed_record_write_removes_the_new_asset() {
    let bucket = bucket();
    let asset = PngAsset::validate(asset_id(1), png(4, 4)).unwrap();
    let image = ImageEvidence::Captured {
        asset_id: asset_id(1),
        capture: None,
    };
    let result = add_with(
        &bucket.store,
        &bucket.scope,
        "ba-00000000000000a1".to_string(),
        note("ui-1", image),
        Some(&asset),
        None,
        |_, _, _| Err(StoreError::Io(std::io::Error::other("disk full"))),
    );
    assert!(result.is_err());
    assert!(!asset_path(&bucket, &asset_id(1)).exists());
    assert_eq!(load(&bucket.store, &bucket.scope).unwrap(), None);
}

#[test]
fn an_image_that_names_another_asset_is_refused() {
    let bucket = bucket();
    let asset = PngAsset::validate(asset_id(1), png(4, 4)).unwrap();
    let image = ImageEvidence::Captured {
        asset_id: asset_id(2),
        capture: None,
    };
    let id = "ba-00000000000000a1".to_string();
    assert!(matches!(
        add(
            &bucket.store,
            &bucket.scope,
            id,
            note("ui-1", image),
            Some(&asset)
        ),
        Err(BrowserAnnotationsError::ImageMismatch)
    ));
    assert!(!asset_path(&bucket, &asset_id(1)).exists());
}

#[test]
fn concurrent_adds_each_get_their_own_number() {
    let bucket = Arc::new(bucket());
    let handles: Vec<_> = (1..=8_u32)
        .map(|n| {
            let bucket = Arc::clone(&bucket);
            std::thread::spawn(move || {
                add(
                    &bucket.store,
                    &bucket.scope,
                    format!("ba-{n:016x}"),
                    note(&format!("ui-{n}"), ImageEvidence::None),
                    None,
                )
                .unwrap()
                .1
                .into_row()
                .number
            })
        })
        .collect();
    let mut numbers: Vec<u32> = handles.into_iter().map(|h| h.join().unwrap()).collect();
    numbers.sort_unstable();
    assert_eq!(numbers, (1..=8).collect::<Vec<_>>());
    let file = load(&bucket.store, &bucket.scope).unwrap().unwrap();
    assert_eq!(file.annotations.len(), 8);
    assert_eq!(file.next_number, 9);
}

#[test]
fn delete_and_clear_remove_rows_and_their_assets() {
    let bucket = bucket();
    for n in 1..=3_u32 {
        let asset = PngAsset::validate(asset_id(n), png(4, 4)).unwrap();
        let image = ImageEvidence::Captured {
            asset_id: asset_id(n),
            capture: None,
        };
        add(
            &bucket.store,
            &bucket.scope,
            format!("ba-{n:016x}"),
            note(&format!("ui-{n}"), image),
            Some(&asset),
        )
        .unwrap();
    }
    let (file, removed) = delete(&bucket.store, &bucket.scope, &format!("ba-{:016x}", 2)).unwrap();
    assert_eq!(removed.map(|row| row.number), Some(2));
    assert!(!asset_path(&bucket, &asset_id(2)).exists());
    assert_eq!(file.annotations.len(), 2);

    let (_, missed) = delete(&bucket.store, &bucket.scope, "ba-ffffffffffffffff").unwrap();
    assert!(missed.is_none());

    let missing = Resolution {
        status: ResolutionStatus::Missing,
        current_rect: None,
    };
    let (file, changed) = update_anchors(
        &bucket.store,
        &bucket.scope,
        &[AnchorUpdate {
            id: format!("ba-{:016x}", 1),
            resolution: missing,
        }],
    )
    .unwrap();
    assert_eq!(changed, 1);
    assert_eq!(file.annotations[0].resolution, missing);

    let (file, removed) = clear(&bucket.store, &bucket.scope, None).unwrap();
    assert_eq!(removed.len(), 2);
    assert!(file.annotations.is_empty());
    assert_eq!(file.next_number, 4);
    assert!(!asset_path(&bucket, &asset_id(1)).exists());
    assert!(!asset_path(&bucket, &asset_id(3)).exists());
}

#[test]
fn an_asset_is_read_by_id_and_checked_again() {
    let bucket = bucket();
    assert!(read_asset(&bucket.store, &bucket.scope, &asset_id(1))
        .unwrap()
        .is_none());
    let asset = PngAsset::validate(asset_id(1), png(4, 4)).unwrap();
    write_asset(&bucket.store, &bucket.scope, &asset).unwrap();
    assert!(matches!(
        write_asset(&bucket.store, &bucket.scope, &asset),
        Err(BrowserAnnotationsError::AssetExists(_))
    ));
    let read = read_asset(&bucket.store, &bucket.scope, &asset_id(1))
        .unwrap()
        .unwrap();
    assert_eq!(read, asset);

    std::fs::write(asset_path(&bucket, &asset_id(2)), b"not a png").unwrap();
    assert!(read_asset(&bucket.store, &bucket.scope, &asset_id(2)).is_err());
    let mut big = png(4, 4);
    big.resize(MAX_PNG_BYTES + 1, 0);
    std::fs::write(asset_path(&bucket, &asset_id(3)), big).unwrap();
    assert!(matches!(
        read_asset(&bucket.store, &bucket.scope, &asset_id(3)),
        Err(BrowserAnnotationsError::Asset(AssetError::TooLarge { .. }))
    ));
    delete_asset(&bucket.store, &bucket.scope, &asset_id(1)).unwrap();
    assert!(read_asset(&bucket.store, &bucket.scope, &asset_id(1))
        .unwrap()
        .is_none());
}

#[cfg(unix)]
#[test]
fn an_asset_directory_that_is_a_link_is_refused() {
    let bucket = bucket();
    let outside = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink(outside.path(), bucket.root.join(ASSETS_DIR)).unwrap();
    let asset = PngAsset::validate(asset_id(1), png(4, 4)).unwrap();
    assert!(write_asset(&bucket.store, &bucket.scope, &asset).is_err());
    assert!(std::fs::read_dir(outside.path()).unwrap().next().is_none());
    assert!(read_asset(&bucket.store, &bucket.scope, &asset_id(1)).is_err());
}

fn v1(id: &str, screenshot: Option<&str>) -> UiAnnotation {
    UiAnnotation {
        id: id.to_string(),
        url: "https://ledger.northwind.test/invoices".to_string(),
        selector: Some("td.total".to_string()),
        box_x: 1.0,
        box_y: 2.0,
        box_w: 30.0,
        box_h: 40.0,
        viewport_w: 1280,
        viewport_h: 800,
        text: format!("note for {id}"),
        timestamp: "1766570400".to_string(),
        author: "You".to_string(),
        screenshot_path: screenshot.map(str::to_string),
        stale: false,
        element_context: None,
        dom_context: None,
    }
}

fn bytes_under(root: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut out: Vec<_> = walk(root)
        .into_iter()
        .map(|path| {
            let bytes = std::fs::read(&path).unwrap();
            (path, bytes)
        })
        .collect();
    out.sort();
    out
}

fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            out.extend(walk(&path));
        } else {
            out.push(path);
        }
    }
    out
}

#[test]
fn a_v1_file_imports_once_with_its_screenshots_and_stays_on_disk() {
    let bucket = bucket();
    let dir = bucket.root.to_string_lossy().into_owned();
    let outside = tempfile::tempdir().unwrap();
    let elsewhere = outside.path().join("ui-3.png");
    std::fs::write(&elsewhere, png(8, 8)).unwrap();
    write_v1_fixture(
        &dir,
        &[
            v1("ui-1", Some("screenshots/ui-1.png")),
            v1("ui-2", None),
            v1("ui-3", Some(&elsewhere.to_string_lossy())),
            v1("ui-4", Some("screenshots/ui-4.png")),
        ],
    )
    .unwrap();
    let shots = bucket.root.join(UI_SCREENSHOTS_DIR);
    std::fs::create_dir_all(&shots).unwrap();
    std::fs::write(shots.join("ui-1.png"), png(16, 16)).unwrap();
    std::fs::write(shots.join("ui-2.png"), png(32, 16)).unwrap();
    std::fs::write(shots.join("ui-4.png"), b"not a png").unwrap();
    let before = bytes_under(&bucket.root);

    let file = load_or_import(&bucket.store, &bucket.scope, &mut hexes()).unwrap();
    let numbers: Vec<(u32, &str)> = file
        .annotations
        .iter()
        .map(|row| (row.number, row.client_id.as_str()))
        .collect();
    assert_eq!(
        numbers,
        [(1, "ui-1"), (2, "ui-2"), (3, "ui-3"), (4, "ui-4")]
    );
    let first = file.annotations[0].image.asset_id().unwrap();
    assert_eq!(
        std::fs::read(asset_path(&bucket, first)).unwrap(),
        std::fs::read(shots.join("ui-1.png")).unwrap()
    );
    let second = file.annotations[1].image.asset_id().unwrap();
    assert_eq!(
        std::fs::read(asset_path(&bucket, second)).unwrap(),
        std::fs::read(shots.join("ui-2.png")).unwrap()
    );
    assert!(matches!(
        file.annotations[2].image,
        ImageEvidence::Unavailable { .. }
    ));
    assert!(matches!(
        file.annotations[3].image,
        ImageEvidence::Unavailable { .. }
    ));
    assert_eq!(
        load(&bucket.store, &bucket.scope).unwrap(),
        Some(file.clone())
    );

    let after = bytes_under(&bucket.root);
    for (path, bytes) in &before {
        assert!(
            after.contains(&(path.clone(), bytes.clone())),
            "{path:?} changed"
        );
    }

    let assets = walk(&bucket.root.join(ASSETS_DIR)).len();
    let again = load_or_import(&bucket.store, &bucket.scope, &mut hexes()).unwrap();
    assert_eq!(again, file);
    assert_eq!(walk(&bucket.root.join(ASSETS_DIR)).len(), assets);
}

#[test]
fn a_damaged_v1_file_blocks_the_load_and_writes_nothing() {
    let bucket = bucket();
    std::fs::write(bucket.root.join("ui-annotations.json"), "{ damaged").unwrap();
    let shots = bucket.root.join(UI_SCREENSHOTS_DIR);
    std::fs::create_dir_all(&shots).unwrap();
    std::fs::write(shots.join("ui-1.png"), png(16, 16)).unwrap();

    let error = load_or_import(&bucket.store, &bucket.scope, &mut hexes()).unwrap_err();
    assert!(
        matches!(error, BrowserAnnotationsError::Legacy(_)),
        "{error}"
    );
    let message = error.to_string();
    assert!(
        message.contains("ui-annotations.json is damaged"),
        "{message}"
    );
    assert!(
        message.contains("Fix or move ui-annotations.json"),
        "{message}"
    );
    assert!(matches!(
        add(
            &bucket.store,
            &bucket.scope,
            "ba-00000000000000a1".to_string(),
            note("ui-9", ImageEvidence::None),
            None
        ),
        Err(BrowserAnnotationsError::ImportPending)
    ));
    assert!(!file_path(&bucket).exists());
    assert!(!bucket.root.join(ASSETS_DIR).exists());
    let id = "ba-00000000000000a1".to_string();
    assert!(add(
        &bucket.store,
        &bucket.scope,
        id,
        note("ui-9", ImageEvidence::None),
        None
    )
    .is_err());
    assert!(clear(&bucket.store, &bucket.scope, None).is_err());
    assert!(!file_path(&bucket).exists());
}

#[test]
fn an_oversized_v1_record_imports_clamped_and_the_bucket_stays_writable() {
    let bucket = bucket();
    let dir = bucket.root.to_string_lossy().into_owned();
    let mut long = v1(&format!("ui-{}", "z".repeat(300)), None);
    long.text = "x".repeat(er_core::browser_annotations::MAX_NOTE_BYTES + 1);
    long.element_context = Some("e".repeat(5000));
    write_v1_fixture(&dir, &[v1("ui-0", Some("screenshots/ui-0.png")), long]).unwrap();
    let shots = bucket.root.join(UI_SCREENSHOTS_DIR);
    std::fs::create_dir_all(&shots).unwrap();
    std::fs::write(shots.join("ui-0.png"), png(16, 16)).unwrap();

    let file = load_or_import(&bucket.store, &bucket.scope, &mut hexes()).unwrap();
    assert_eq!(file.annotations.len(), 2);
    let clamped = &file.annotations[1];
    assert_eq!((clamped.number, clamped.client_id.as_str()), (2, "ui-v1-2"));
    assert!(clamped
        .text
        .ends_with(er_core::browser_annotations::CUT_ON_IMPORT));
    assert!(clamped.target.description.is_none());
    assert_eq!(walk(&bucket.root.join(ASSETS_DIR)).len(), 1);

    let (file, added) = add(
        &bucket.store,
        &bucket.scope,
        "ba-00000000000000b1".to_string(),
        note("ui-new", ImageEvidence::None),
        None,
    )
    .unwrap();
    assert_eq!(added.row().number, 3);
    assert_eq!(file.annotations.len(), 3);
}

#[test]
fn an_import_whose_durable_write_fails_leaves_no_assets() {
    let bucket = bucket();
    let dir = bucket.root.to_string_lossy().into_owned();
    let mut records = vec![v1("ui-0", Some("screenshots/ui-0.png"))];
    records.extend((1..14_000).map(|n| {
        let mut record = v1(&format!("ui-{n}"), None);
        record.text = "n".repeat(100);
        record
    }));
    write_v1_fixture(&dir, &records).unwrap();
    let v1_len = std::fs::metadata(bucket.root.join("ui-annotations.json"))
        .unwrap()
        .len();
    assert!(v1_len <= crate::MAX_ARTIFACT_BYTES, "{v1_len}");
    let shots = bucket.root.join(UI_SCREENSHOTS_DIR);
    std::fs::create_dir_all(&shots).unwrap();
    std::fs::write(shots.join("ui-0.png"), png(16, 16)).unwrap();

    let error = load_or_import(&bucket.store, &bucket.scope, &mut hexes()).unwrap_err();
    assert!(
        matches!(
            &error,
            BrowserAnnotationsError::ImportWrite(inner)
                if matches!(**inner, BrowserAnnotationsError::Store(StoreError::TooLarge { .. }))
        ),
        "{error}"
    );
    assert!(!file_path(&bucket).exists());
    assert!(walk(&bucket.root.join(ASSETS_DIR)).is_empty());
}

#[test]
fn a_picture_drawn_with_a_number_another_save_took_is_dropped_under_the_lock() {
    let bucket = bucket();
    let captured = |n: u32| ImageEvidence::Captured {
        asset_id: asset_id(n),
        capture: None,
    };
    let changed = ImageEvidence::Unavailable {
        reason: "The note number changed".to_string(),
    };
    let first = PngAsset::validate(asset_id(1), png(4, 4)).unwrap();
    let second = PngAsset::validate(asset_id(2), png(4, 4)).unwrap();
    let (_, kept) = add_drawn(
        &bucket.store,
        &bucket.scope,
        "ba-00000000000000a1".to_string(),
        note("ui-1", captured(1)),
        &first,
        1,
        changed.clone(),
    )
    .unwrap();
    let (file, dropped) = add_drawn(
        &bucket.store,
        &bucket.scope,
        "ba-00000000000000a2".to_string(),
        note("ui-2", captured(2)),
        &second,
        1,
        changed.clone(),
    )
    .unwrap();
    assert_eq!(kept.into_row().image, captured(1));
    let dropped = dropped.into_row();
    assert_eq!((dropped.number, dropped.image), (2, changed));
    assert!(asset_path(&bucket, &asset_id(1)).exists());
    assert!(!asset_path(&bucket, &asset_id(2)).exists());
    assert_eq!(file.next_number, 3);
}
