use std::sync::Arc;
use std::time::Duration;

use er_core::browser_annotations::{
    BrowserAnnotations, CapturedGeometry, ImageEvidence, Locator, NewBrowserAnnotation,
    PageIdentity, PngAsset, Point, Rect, Resolution, Size, TargetDescription, TargetKind,
};
use er_core::browser_prompt::{HEADING, LOAD_ERROR};
use er_core::tabs_record::{TabDescriptor, TabKind};
use er_github::ports::Ports;
use er_github::FakeGitHub;
use er_store::kinds::browser_annotations as browser_store;
use er_store::kinds::ui_annotations::{write_v1_fixture, UiAnnotation};

use super::*;
use crate::browser_annotations::{BrowserAnnotationWrite, BrowserState};
use crate::headless::pr_resolve::{resolve_pr_ref, ResolvePrRefInput};
use crate::protocol::{Command, Reply, TabContext};

fn png(pad: usize) -> Vec<u8> {
    let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
    bytes.extend_from_slice(&[0, 0, 0, 13]);
    bytes.extend_from_slice(b"IHDR");
    bytes.extend_from_slice(&16_u32.to_be_bytes());
    bytes.extend_from_slice(&9_u32.to_be_bytes());
    bytes.extend_from_slice(&[8, 6, 0, 0, 0, 0, 0, 0, 0]);
    bytes.resize(bytes.len() + pad, 0);
    bytes
}

fn note(client: &str, text: &str, image: ImageEvidence) -> NewBrowserAnnotation {
    NewBrowserAnnotation {
        client_id: client.to_string(),
        created_at: "2026-12-24T10:00:00Z".to_string(),
        author: "You".to_string(),
        text: text.to_string(),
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

fn captured(asset: &PngAsset) -> ImageEvidence {
    ImageEvidence::Captured {
        asset_id: asset.id().clone(),
        capture: None,
    }
}

fn asset(seed: &str, pad: usize) -> PngAsset {
    PngAsset::validate(AssetId::derived(seed), png(pad)).unwrap()
}

fn add(bucket: &str, client: &str, text: &str, with: Option<&PngAsset>) {
    let store = er_store::ArtifactStore::new(bucket);
    let scope = er_store::Scope::dir(bucket).unwrap();
    let image = with.map_or(ImageEvidence::None, captured);
    browser_store::add(
        &store,
        &scope,
        crate::browser_annotations::new_annotation_id(),
        note(client, text, image),
        with,
    )
    .unwrap();
}

fn resolved(bucket: &str) -> ResolvedPrRef {
    ResolvedPrRef {
        owner: "northwind".to_string(),
        repo: "ledger".to_string(),
        number: 7,
        pr_url: "https://github.com/northwind/ledger/pull/7".to_string(),
        bucket_path: bucket.to_string(),
        branch: None,
        project_name: None,
        resolved_via: "repo".to_string(),
    }
}

fn texts(blocks: &[Block]) -> Vec<&str> {
    blocks
        .iter()
        .filter_map(|block| match block {
            Block::Text(text) => Some(text.as_str()),
            Block::Png(_) => None,
        })
        .collect()
}

fn pngs(blocks: &[Block]) -> Vec<&[u8]> {
    blocks
        .iter()
        .filter_map(|block| match block {
            Block::Png(bytes) => Some(bytes.as_slice()),
            Block::Text(_) => None,
        })
        .collect()
}

fn records(blocks: &[Block]) -> serde_json::Value {
    let Some(Block::Text(last)) = blocks.last() else {
        panic!("the last block is not the records: {blocks:?}");
    };
    serde_json::from_str(last).unwrap()
}

fn in_storage<R>(f: impl FnOnce(&str, &std::path::Path) -> R) -> R {
    let root = tempfile::tempdir().unwrap();
    er_store::root::with_test_storage_root(root.path().join("storage"), || {
        let bucket = root.path().join("storage/prs/northwind-ledger/7");
        std::fs::create_dir_all(&bucket).unwrap();
        f(&bucket.to_string_lossy(), root.path())
    })
}

#[test]
fn blocks_are_the_prompt_then_caption_and_png_then_the_records() {
    in_storage(|bucket, root| {
        let shot = asset("northwind-badge", 0);
        add(bucket, "ui-1", "The total is misaligned", None);
        add(bucket, "ui-2", "The badge is cut off", Some(&shot));

        let blocks = browser_annotations(&resolved(bucket), true).unwrap();

        assert_eq!(blocks.len(), 4, "{blocks:?}");
        let Block::Text(prompt) = &blocks[0] else {
            panic!("{blocks:?}");
        };
        assert!(prompt.starts_with(HEADING), "{prompt}");
        assert!(prompt.contains("## Comment 1"), "{prompt}");
        assert!(
            prompt.contains("attached as image for Comment 2"),
            "{prompt}"
        );
        let Block::Text(caption) = &blocks[1] else {
            panic!("{blocks:?}");
        };
        assert!(caption.contains("for Comment 2"), "{caption}");
        assert_eq!(blocks[2], Block::Png(shot.bytes().to_vec()));
        let rows = records(&blocks);
        assert_eq!(rows["annotations"].as_array().unwrap().len(), 2);
        assert_eq!(rows["annotations"][1]["text"], "The badge is cut off");
        let root = root.to_string_lossy();
        for text in texts(&blocks) {
            assert!(!text.contains(root.as_ref()), "{text}");
            assert!(!text.contains(bucket), "{text}");
        }
    });
}

#[test]
fn include_images_false_reads_no_image_and_says_so() {
    in_storage(|bucket, _| {
        let shot = asset("northwind-off", 0);
        add(bucket, "ui-1", "The badge is cut off", Some(&shot));

        let blocks = browser_annotations(&resolved(bucket), false).unwrap();

        assert!(pngs(&blocks).is_empty(), "{blocks:?}");
        assert_eq!(blocks.len(), 2, "{blocks:?}");
        assert!(texts(&blocks)[0].contains("omitted (include_images=false)"));
    });
}

#[test]
fn images_past_sixteen_mib_on_the_wire_are_named_and_omitted() {
    in_storage(|bucket, _| {
        let big = er_core::browser_annotations::MAX_PNG_BYTES - png(0).len();
        for n in 1..=5 {
            let shot = asset(&format!("northwind-big-{n}"), big);
            add(bucket, &format!("ui-{n}"), "Too wide", Some(&shot));
        }

        let blocks = browser_annotations(&resolved(bucket), true).unwrap();

        let wire: usize = pngs(&blocks)
            .iter()
            .map(|bytes| png_base64(bytes).len())
            .sum();
        assert!(wire <= MAX_IMAGE_BYTES, "{wire}");
        assert_eq!(pngs(&blocks).len(), 2);
        let texts = texts(&blocks);
        assert!(
            texts[0].contains("omitted (response size limit)"),
            "{}",
            texts[0]
        );
        let omitted: Vec<usize> = texts
            .iter()
            .enumerate()
            .filter(|(_, text)| **text == "image omitted: response size limit")
            .map(|(at, _)| at)
            .collect();
        assert_eq!(omitted.len(), 3);
        assert!(texts[omitted[0] - 1].contains("for Comment 3"));
    });
}

#[test]
fn no_asset_is_read_once_the_budget_is_spent() {
    in_storage(|bucket, _| {
        for n in 1..=4 {
            let shot = asset(&format!("northwind-small-{n}"), 30);
            add(bucket, &format!("ui-{n}"), "Small", Some(&shot));
        }
        let rows = crate::browser_annotations::stored_rows(bucket).unwrap();
        let mut reads = 0;
        let budget = wire_size(&png(30)) + 1;
        let blocks = blocks_of(&rows, Some(budget), |_| {
            reads += 1;
            Ok(Some(png(30)))
        })
        .unwrap();
        assert_eq!(reads, 2);
        assert_eq!(pngs(&blocks).len(), 1);
        assert_eq!(
            texts(&blocks)
                .iter()
                .filter(|text| **text == "image omitted: response size limit")
                .count(),
            3
        );
    });
}

#[cfg(unix)]
#[test]
fn a_symlinked_root_and_assets_dir_show_no_path_in_any_block() {
    let real = tempfile::tempdir().unwrap();
    let links = tempfile::tempdir().unwrap();
    let root = links.path().join("storage");
    std::os::unix::fs::symlink(real.path(), &root).unwrap();
    let canonical = std::fs::canonicalize(real.path()).unwrap();
    er_store::root::with_test_storage_root(&root, || {
        let bucket = root.join("prs/northwind-ledger/7");
        std::fs::create_dir_all(&bucket).unwrap();
        let bucket = bucket.to_string_lossy().into_owned();
        let shot = asset("northwind-linked", 0);
        add(&bucket, "ui-1", "The badge is cut off", Some(&shot));
        let assets = std::path::Path::new(&bucket).join(er_core::browser_annotations::ASSETS_DIR);
        let moved = real.path().join("elsewhere");
        std::fs::rename(&assets, &moved).unwrap();
        std::os::unix::fs::symlink(&moved, &assets).unwrap();

        let blocks = browser_annotations(&resolved(&bucket), true).unwrap();

        assert!(pngs(&blocks).is_empty(), "{blocks:?}");
        let texts = texts(&blocks);
        assert!(
            texts[0].contains("unavailable (the screenshot path is a symlink)"),
            "{}",
            texts[0]
        );
        for text in texts {
            for path in [root.as_path(), real.path(), canonical.as_path()] {
                assert!(!text.contains(path.to_string_lossy().as_ref()), "{text}");
            }
        }
    });
}

#[test]
fn a_missing_screenshot_keeps_the_note_without_an_image() {
    in_storage(|bucket, _| {
        let shot = asset("northwind-gone", 0);
        add(bucket, "ui-1", "The badge is cut off", Some(&shot));
        let store = er_store::ArtifactStore::new(bucket);
        let scope = er_store::Scope::dir(bucket).unwrap();
        browser_store::delete_asset(&store, &scope, shot.id()).unwrap();

        let blocks = browser_annotations(&resolved(bucket), true).unwrap();

        assert!(pngs(&blocks).is_empty());
        assert!(texts(&blocks)[0].contains("unavailable (the screenshot file is missing)"));
        assert_eq!(records(&blocks)["annotations"][0]["number"], 1);
    });
}

#[test]
fn a_damaged_file_is_a_load_error_without_the_bucket_path() {
    in_storage(|bucket, root| {
        let file = std::path::Path::new(bucket)
            .join(<BrowserAnnotations as er_core::artifact::Artifact>::FILE);
        std::fs::write(&file, "{ damaged").unwrap();
        let error = browser_annotations(&resolved(bucket), true).unwrap_err();
        assert!(error.contains(LOAD_ERROR), "{error}");
        assert!(error.contains("damaged"), "{error}");

        std::fs::remove_file(&file).unwrap();
        std::fs::create_dir(&file).unwrap();
        let error = browser_annotations(&resolved(bucket), true).unwrap_err();
        assert!(error.contains(LOAD_ERROR), "{error}");
        assert!(!error.contains(root.to_string_lossy().as_ref()), "{error}");
    });
}

#[test]
fn the_bucket_path_is_named_not_shown() {
    let text = "/data/prs/northwind-ledger/7/browser-annotations.json is locked";
    assert_eq!(
        without_paths(text, "/data/prs/northwind-ledger/7/"),
        "<bucket>/browser-annotations.json is locked"
    );
    assert_eq!(without_paths(text, ""), text);
}

#[test]
fn an_empty_bucket_says_there_is_nothing() {
    in_storage(|bucket, _| {
        let blocks = browser_annotations(&resolved(bucket), true).unwrap();
        assert_eq!(texts(&blocks)[0], NO_ANNOTATIONS);
        assert_eq!(records(&blocks)["annotations"], serde_json::json!([]));
    });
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
fn v1_rows_read_through_the_legacy_mapping_with_no_image() {
    in_storage(|bucket, _| {
        write_v1_fixture(bucket, &[v1("ui-a"), v1("ui-b")]).unwrap();

        let blocks = browser_annotations(&resolved(bucket), true).unwrap();

        assert_eq!(blocks.len(), 2, "{blocks:?}");
        assert!(texts(&blocks)[0].contains("unavailable (the screenshot is not imported yet)"));
        let rows = records(&blocks);
        assert_eq!(rows["annotations"][1]["text"], "old note ui-b");
        assert_eq!(
            rows["annotations"],
            serde_json::to_value(crate::browser_annotations::stored_rows(bucket).unwrap()).unwrap()
        );
        assert!(
            !std::path::Path::new(bucket)
                .join("browser-annotations.json")
                .exists(),
            "a read imported the old notes"
        );
    });
}

#[test]
fn a_pr_tab_and_mcp_read_the_same_rows() {
    let root = tempfile::tempdir().unwrap();
    er_store::root::with_process_test_storage_root(root.path().join("storage"), || {
        let ports = Ports::with_github(Arc::new(FakeGitHub::default()));
        let tab = TabDescriptor {
            kind: TabKind::RemotePr,
            repo_root: root.path().to_string_lossy().into_owned(),
            branch: None,
            pr_owner: Some("northwind".to_string()),
            pr_repo: Some("ledger".to_string()),
            pr_number: Some(7),
            pr_head_ref: None,
            base_ref: None,
            extra: serde_json::Map::new(),
        };
        let er_dir = crate::descriptor_bucket(&*ports.git, &tab).unwrap();
        let handle = crate::spawn(crate::deps::WorkspaceDeps::new(ports.clone()));
        let shot = asset("northwind-tab", 0);
        let reply = handle
            .send_and_wait_with(
                Command::WriteBrowserAnnotations {
                    context: TabContext {
                        er_dir: er_dir.clone(),
                        comments_dir: er_dir.clone(),
                        is_remote: true,
                        repo_root: tab.repo_root.clone(),
                        base_branch: String::new(),
                        scope: "branch".to_string(),
                        remote_repo: Some("northwind/ledger".to_string()),
                        pr_number: Some(7),
                        pr_head_ref: None,
                        local_branch_view: None,
                        checkout_root: None,
                        branch_diff_hash: String::new(),
                        diff_hash: String::new(),
                        head_oid: None,
                    },
                    write: BrowserAnnotationWrite::Add {
                        new: Box::new(note("ui-tab", "The badge is cut off", captured(&shot))),
                        asset: Some(shot.clone()),
                    },
                },
                Duration::from_secs(10),
            )
            .unwrap();
        assert!(matches!(
            reply,
            Reply::BrowserAnnotationsWritten { row: Some(_) }
        ));

        let pr = resolve_pr_ref(
            &ports,
            &ResolvePrRefInput {
                ref_str: None,
                pr_url: None,
                repo: Some("northwind/ledger"),
                project_id: None,
                number: Some(7),
                projects: &[],
                active_project_id: None,
            },
        )
        .unwrap();
        assert_eq!(pr.bucket_path, er_dir);
        let blocks = browser_annotations(&pr, true).unwrap();

        let deps = crate::deps::WorkspaceDeps::new(ports);
        let BrowserState::Rows(tab_rows) = crate::browser_annotations::read(&deps, &er_dir).state
        else {
            panic!("the tab's rows did not load");
        };
        assert_eq!(
            records(&blocks)["annotations"],
            serde_json::to_value(&tab_rows.annotations).unwrap()
        );
        assert_eq!(pngs(&blocks), [shot.bytes()]);
    });
}
