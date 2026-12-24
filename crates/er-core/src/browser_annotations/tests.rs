use super::*;

fn id(n: u32) -> String {
    format!("ba-{n:016x}")
}

fn asset(n: u32) -> AssetId {
    AssetId::from_hex(&format!("{n:016x}")).unwrap()
}

fn page() -> PageIdentity {
    PageIdentity::from_url("https://ledger.northwind.test/invoices?state=open#row-4")
}

fn new_note(client: &str) -> NewBrowserAnnotation {
    NewBrowserAnnotation {
        client_id: client.to_string(),
        created_at: "2026-12-24T10:00:00Z".to_string(),
        author: "You".to_string(),
        text: "The total wraps onto two lines".to_string(),
        page: page(),
        locator: Some(Locator {
            selector: "td.total".to_string(),
            frame_chain: Vec::new(),
            shadow_chain: Vec::new(),
            fingerprint: "td|cell|Total".to_string(),
        }),
        target: TargetDescription {
            kind: TargetKind::Element,
            description: Some("cell \"Total\"".to_string()),
            limitation: None,
        },
        captured: CapturedGeometry {
            rect: Rect {
                left: 10.0,
                top: 20.0,
                width: 120.0,
                height: 24.0,
            },
            viewport: Size {
                width: 1280.0,
                height: 800.0,
            },
            scroll: Point { x: 0.0, y: 300.0 },
            device_scale: 2.0,
            zoom: 1.25,
        },
        dom_context: Some("{\"tag\":\"td\"}".to_string()),
        resolution: Resolution::resolved(),
        image: ImageEvidence::None,
    }
}

fn png(width: u32, height: u32) -> Vec<u8> {
    let mut bytes = PNG_SIGNATURE.to_vec();
    bytes.extend_from_slice(&[0, 0, 0, 13]);
    bytes.extend_from_slice(b"IHDR");
    bytes.extend_from_slice(&width.to_be_bytes());
    bytes.extend_from_slice(&height.to_be_bytes());
    bytes.extend_from_slice(&[8, 6, 0, 0, 0]);
    bytes.extend_from_slice(&[0, 0, 0, 0]);
    bytes
}

#[test]
fn a_file_round_trips_through_json() {
    let mut file = BrowserAnnotations::default();
    let mut new = new_note("ui-a");
    new.image = ImageEvidence::Captured {
        asset_id: asset(1),
        capture: Some(ImageCapture {
            crop: Rect {
                left: 0.0,
                top: 0.0,
                width: 300.0,
                height: 120.0,
            },
            marker: Rect {
                left: 4.0,
                top: 4.0,
                width: 20.0,
                height: 20.0,
            },
            scale: 2.0,
            captured_at: "2026-12-24T10:00:01Z".to_string(),
        }),
    };
    file.add(id(1), new).unwrap();
    let mut region = new_note("ui-b");
    region.locator = None;
    region.target.kind = TargetKind::Region;
    region.target.limitation = Some(TargetLimitation::CrossOriginFrame);
    region.image = ImageEvidence::Unavailable {
        reason: "page changed".to_string(),
    };
    file.add(id(2), region).unwrap();

    let json = serde_json::to_value(&file).unwrap();
    assert_eq!(json["annotations"][0]["image"]["status"], "captured");
    assert_eq!(
        json["annotations"][1]["target"]["limitation"],
        "cross_origin_frame"
    );
    let back: BrowserAnnotations = serde_json::from_value(json).unwrap();
    assert_eq!(back, file);
    back.validate().unwrap();
}

#[test]
fn numbers_rise_and_are_never_reused_after_a_delete() {
    let mut file = BrowserAnnotations::default();
    for n in 1..=3 {
        let row = file.add(id(n), new_note(&format!("ui-{n}"))).unwrap();
        assert_eq!(row.row().number, n);
    }
    assert_eq!(file.delete(&id(2)).map(|row| row.number), Some(2));
    let row = file.add(id(4), new_note("ui-4")).unwrap();
    assert_eq!(row.row().number, 4);
    let numbers: Vec<u32> = file.annotations.iter().map(|row| row.number).collect();
    assert_eq!(numbers, [1, 3, 4]);
    assert_eq!(file.next_number, 5);
}

#[test]
fn a_second_add_with_a_stored_client_id_returns_the_stored_row() {
    let mut file = BrowserAnnotations::default();
    let first = file.add(id(1), new_note("ui-same")).unwrap();
    let mut retry = new_note("ui-same");
    retry.text = "a different text".to_string();
    let second = file.add(id(2), retry).unwrap();
    assert!(matches!(first, Added::New(_)));
    assert_eq!(second, Added::Stored(first.row().clone()));
    assert_eq!(file.annotations.len(), 1);
    assert_eq!(file.next_number, 2);
}

#[test]
fn an_invalid_record_is_refused_and_leaves_the_file_unchanged() {
    let mut file = BrowserAnnotations::default();
    file.add(id(1), new_note("ui-a")).unwrap();
    let before = file.clone();

    let mut long = new_note("ui-long");
    long.text = "x".repeat(MAX_NOTE_BYTES + 1);
    assert!(matches!(
        file.add(id(2), long),
        Err(RuleError::InvalidRecord { .. })
    ));
    let mut no_locator = new_note("ui-region");
    no_locator.locator = None;
    assert!(file.add(id(3), no_locator).is_err());
    assert!(file
        .add("ui-not-a-host-id".to_string(), new_note("ui-c"))
        .is_err());
    assert!(file.add(id(1), new_note("ui-dup-id")).is_err());
    let mut scale = new_note("ui-scale");
    scale.captured.zoom = 0.0;
    assert!(file.add(id(4), scale).is_err());
    assert_eq!(file, before);
}

#[test]
fn a_damaged_file_fails_validation() {
    let mut file = BrowserAnnotations::default();
    file.add(id(1), new_note("ui-a")).unwrap();
    file.add(id(2), new_note("ui-b")).unwrap();

    let mut duplicate_client = file.clone();
    duplicate_client.annotations[1].client_id = "ui-a".to_string();
    assert!(duplicate_client.validate().is_err());

    let mut duplicate_number = file.clone();
    duplicate_number.annotations[1].number = 1;
    assert!(duplicate_number.validate().is_err());

    let mut behind = file.clone();
    behind.next_number = 2;
    assert!(behind.validate().is_err());

    let mut zero = file.clone();
    zero.next_number = 0;
    assert!(zero.checked().is_err());

    let mut shared_asset = file;
    for row in &mut shared_asset.annotations {
        row.image = ImageEvidence::Captured {
            asset_id: asset(9),
            capture: None,
        };
    }
    assert!(shared_asset.validate().is_err());
}

#[test]
fn an_asset_id_with_a_path_in_it_does_not_parse() {
    assert!(AssetId::new("ba-asset-0123456789abcdef").is_ok());
    for bad in [
        "../ba-asset-0123456789abcdef",
        "ba-asset-0123456789abcdef/../x",
        "ba-asset-0123456789ABCDEF",
        "ba-asset-0123",
        "ba-0123456789abcdef",
        "",
    ] {
        assert_eq!(AssetId::new(bad), Err(AssetError::InvalidId), "{bad}");
    }
    let parsed: Result<AssetId, _> = serde_json::from_str("\"ba-asset-../../etc\"");
    assert!(parsed.is_err());
}

#[test]
fn only_a_bounded_png_becomes_an_asset() {
    let ok = PngAsset::validate(asset(1), png(640, 480)).unwrap();
    assert_eq!((ok.width(), ok.height()), (640, 480));
    assert_eq!(
        PngAsset::validate(asset(1), b"GIF89a....".to_vec()),
        Err(AssetError::NotPng)
    );
    assert_eq!(
        PngAsset::validate(asset(1), PNG_SIGNATURE.to_vec()),
        Err(AssetError::BadHeader)
    );
    assert_eq!(
        PngAsset::validate(asset(1), png(4097, 10)),
        Err(AssetError::TooWide {
            width: 4097,
            height: 10
        })
    );
    assert_eq!(
        PngAsset::validate(asset(1), png(0, 10)),
        Err(AssetError::BadHeader)
    );
    let mut big = png(10, 10);
    big.resize(MAX_PNG_BYTES + 1, 0);
    assert_eq!(
        PngAsset::validate(asset(1), big),
        Err(AssetError::TooLarge {
            bytes: MAX_PNG_BYTES + 1
        })
    );
}

#[test]
fn delete_clear_and_anchor_updates_change_only_their_rows() {
    let mut file = BrowserAnnotations::default();
    file.add(id(1), new_note("ui-a")).unwrap();
    let mut other = new_note("ui-b");
    other.page = PageIdentity::from_url("https://ledger.northwind.test/settings");
    file.add(id(2), other).unwrap();
    file.add(id(3), new_note("ui-c")).unwrap();

    let moved = Resolution {
        status: ResolutionStatus::Resolved,
        current_rect: Some(Rect {
            left: 1.0,
            top: 2.0,
            width: 3.0,
            height: 4.0,
        }),
    };
    let missing = Resolution {
        status: ResolutionStatus::Missing,
        current_rect: None,
    };
    let changed = file
        .update_anchors(&[
            AnchorUpdate {
                id: id(1),
                resolution: moved,
            },
            AnchorUpdate {
                id: id(3),
                resolution: missing,
            },
            AnchorUpdate {
                id: id(9),
                resolution: missing,
            },
        ])
        .unwrap();
    assert_eq!(changed, 2);
    assert_eq!(file.by_id(&id(1)).unwrap().resolution, moved);
    assert_eq!(file.by_id(&id(3)).unwrap().resolution, missing);

    let missing_with_rect = Resolution {
        status: ResolutionStatus::Missing,
        current_rect: moved.current_rect,
    };
    let before = file.clone();
    assert!(file
        .update_anchors(&[
            AnchorUpdate {
                id: id(2),
                resolution: missing,
            },
            AnchorUpdate {
                id: id(1),
                resolution: missing_with_rect,
            },
        ])
        .is_err());
    assert_eq!(file, before);

    let removed = file.clear(Some(&page()));
    assert_eq!(removed.len(), 2);
    assert_eq!(file.annotations.len(), 1);
    assert_eq!(file.clear(None).len(), 1);
    assert!(file.annotations.is_empty());
    assert_eq!(file.next_number, 4);
}

#[test]
fn a_url_splits_into_its_page_identity_and_back() {
    let page = PageIdentity::from_url("http://localhost:5173/a/b?x=1&y=2#/route");
    assert_eq!(page.origin, "http://localhost:5173");
    assert_eq!(page.path, "/a/b");
    assert_eq!(page.query.as_deref(), Some("x=1&y=2"));
    assert_eq!(page.hash_route.as_deref(), Some("/route"));
    assert_eq!(page.url(), "http://localhost:5173/a/b?x=1&y=2#/route");

    let bare = PageIdentity::from_url("https://northwind.test");
    assert_eq!(
        (bare.origin.as_str(), bare.path.as_str()),
        ("https://northwind.test", "")
    );

    let relative = PageIdentity::from_url("/dashboard");
    assert_eq!(
        (relative.origin.as_str(), relative.path.as_str()),
        ("", "/dashboard")
    );
}

fn legacy(n: u32) -> LegacyUiAnnotation {
    LegacyUiAnnotation {
        id: format!("ui-{n}"),
        url: "https://ledger.northwind.test/invoices?page=2".to_string(),
        selector: Some("button.primary".to_string()),
        bbox: [12.5, 30.0, 100.0, 28.0],
        viewport: [1280, 800],
        text: format!("note {n}"),
        timestamp: "1766570400".to_string(),
        author: "Dana".to_string(),
        stale: false,
        element_context: Some("button: Save".to_string()),
        dom_context: Some(serde_json::json!({"tag": "button"})),
    }
}

#[test]
fn a_v1_record_maps_field_by_field() {
    let image = ImageEvidence::Captured {
        asset_id: asset(7),
        capture: None,
    };
    let mapped = from_legacy(legacy(1), image.clone());
    assert_eq!(mapped.client_id, "ui-1");
    assert_eq!(mapped.created_at, "2025-12-24T10:00:00Z");
    assert_eq!(mapped.author, "Dana");
    assert_eq!(mapped.text, "note 1");
    assert_eq!(mapped.page.origin, "https://ledger.northwind.test");
    assert_eq!(mapped.page.path, "/invoices");
    assert_eq!(mapped.page.query.as_deref(), Some("page=2"));
    assert_eq!(mapped.locator.as_ref().unwrap().selector, "button.primary");
    assert_eq!(mapped.target.kind, TargetKind::Element);
    assert_eq!(mapped.target.description.as_deref(), Some("button: Save"));
    assert_eq!(
        mapped.captured.rect,
        Rect {
            left: 12.5,
            top: 30.0,
            width: 100.0,
            height: 28.0
        }
    );
    assert_eq!(
        mapped.captured.viewport,
        Size {
            width: 1280.0,
            height: 800.0
        }
    );
    assert!((mapped.captured.device_scale - 1.0).abs() < f64::EPSILON);
    assert_eq!(mapped.dom_context.as_deref(), Some("{\"tag\":\"button\"}"));
    assert_eq!(mapped.resolution, Resolution::resolved());
    assert_eq!(mapped.image, image);

    let mut region = legacy(2);
    region.selector = Some(String::new());
    region.stale = true;
    region.timestamp = "yesterday".to_string();
    region.dom_context = Some(serde_json::Value::Null);
    let mapped = from_legacy(region, ImageEvidence::None);
    assert_eq!(mapped.target.kind, TargetKind::Region);
    assert!(mapped.locator.is_none());
    assert_eq!(mapped.resolution.status, ResolutionStatus::Missing);
    assert_eq!(mapped.created_at, "yesterday");
    assert!(mapped.dom_context.is_none());
}

#[test]
fn an_import_numbers_v1_records_in_file_order() {
    let mut n = 0;
    let file = import_legacy(
        vec![
            (legacy(1), ImageEvidence::None),
            (legacy(2), ImageEvidence::None),
            (legacy(1), ImageEvidence::None),
        ],
        || {
            n += 1;
            id(n)
        },
    )
    .unwrap();
    let numbers: Vec<(u32, &str)> = file
        .annotations
        .iter()
        .map(|row| (row.number, row.client_id.as_str()))
        .collect();
    assert_eq!(numbers, [(1, "ui-1"), (2, "ui-2"), (3, "ui-v1-3")]);
    assert_eq!(file.next_number, 4);
    file.validate().unwrap();
}

#[test]
fn a_v1_record_over_a_v2_bound_is_clamped_into_a_valid_record() {
    let mut big = legacy(1);
    big.id = format!("ui-{}", "a".repeat(400));
    big.text = format!("{}é", "x".repeat(MAX_NOTE_BYTES));
    big.url = format!(
        "https://ledger.northwind.test/{}?{}",
        "p".repeat(9000),
        "q".repeat(9000)
    );
    big.element_context = Some("e".repeat(MAX_STRING_BYTES + 1));
    big.selector = Some("s".repeat(MAX_STRING_BYTES + 1));
    big.dom_context = Some(serde_json::json!({"html": "d".repeat(MAX_DOM_CONTEXT_BYTES)}));
    big.author = "Da\0na".to_string();
    big.bbox = [-2.0e9, 3.0e9, -5.0, 4.0e9];
    let mut origin = legacy(3);
    origin.url = format!(
        "https://user:{}é{}@ledger.northwind.test/a",
        "o".repeat(MAX_URL_BYTES - 14),
        "o".repeat(1024)
    );
    let mut nul = legacy(2);
    nul.text = "a\0b".to_string();

    let mut n = 0;
    let file = import_legacy(
        vec![
            (big, ImageEvidence::None),
            (nul, ImageEvidence::None),
            (origin, ImageEvidence::None),
        ],
        || {
            n += 1;
            id(n)
        },
    )
    .unwrap();
    file.validate().unwrap();
    let first = &file.annotations[0];
    assert_eq!(first.number, 1);
    assert_eq!(first.client_id, "ui-v1-1");
    assert!(first.text.ends_with(CUT_ON_IMPORT), "{}", first.text);
    assert!(first.text.len() <= MAX_NOTE_BYTES);
    assert!(first.page.path.ends_with(CUT_ON_IMPORT));
    assert!(first
        .page
        .query
        .as_deref()
        .unwrap()
        .ends_with(CUT_ON_IMPORT));
    assert!(first.target.description.is_none());
    assert!(first.dom_context.is_none());
    assert!(first.locator.is_none());
    assert_eq!(first.target.kind, TargetKind::Region);
    assert_eq!(first.author, "Dana");
    assert_eq!(
        first.captured.rect,
        Rect {
            left: -MAX_COORDINATE,
            top: MAX_COORDINATE,
            width: 0.0,
            height: MAX_COORDINATE
        }
    );
    let second = &file.annotations[1];
    assert_eq!((second.number, second.text.as_str()), (2, "ab"));
    let third = &file.annotations[2];
    assert_eq!(third.number, 3);
    assert_eq!(third.page.origin.len(), MAX_URL_BYTES - 1);
    assert!(!third.page.origin.contains(char::is_whitespace));
    assert!(third.page.origin.starts_with("https://user:ooo"));
}

#[test]
fn a_derived_asset_id_is_always_valid() {
    for seed in ["", "northwind", "ledger-1"] {
        let id = AssetId::derived(seed);
        assert_eq!(AssetId::new(id.as_str()).unwrap(), id);
    }
}
