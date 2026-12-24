use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct BrowserAnnotationList {
    pub rows: Vec<BrowserAnnotationRow>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct BrowserAnnotationRow {
    pub id: String,
    pub number: u32,
    pub client_id: String,
    pub created_at: String,
    pub author: String,
    pub text: String,
    pub page_url: String,
    pub page: BrowserAnnotationPage,
    pub locator: Option<BrowserAnnotationLocator>,
    pub target: BrowserAnnotationTarget,
    pub captured: BrowserAnnotationGeometry,
    pub dom_context: Option<String>,
    pub resolution: BrowserAnnotationResolution,
    pub image: BrowserAnnotationImage,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct BrowserAnnotationPage {
    pub origin: String,
    pub path: String,
    pub query: Option<String>,
    pub hash_route: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct BrowserAnnotationLocator {
    pub selector: String,
    pub frame_chain: Vec<String>,
    pub shadow_chain: Vec<String>,
    pub fingerprint: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum BrowserAnnotationTargetKind {
    Element,
    Region,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum BrowserAnnotationLimitation {
    CrossOriginFrame,
    ClosedShadowRoot,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct BrowserAnnotationTarget {
    pub kind: BrowserAnnotationTargetKind,
    pub description: Option<String>,
    pub limitation: Option<BrowserAnnotationLimitation>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct BrowserAnnotationRect {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct BrowserAnnotationGeometry {
    pub rect: BrowserAnnotationRect,
    pub viewport_width: f64,
    pub viewport_height: f64,
    pub scroll_x: f64,
    pub scroll_y: f64,
    pub device_scale: f64,
    pub zoom: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum BrowserAnnotationStatus {
    Resolved,
    Missing,
    Ambiguous,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct BrowserAnnotationResolution {
    pub status: BrowserAnnotationStatus,
    pub current_rect: Option<BrowserAnnotationRect>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum BrowserAnnotationImage {
    None,
    Captured {
        #[serde(rename = "assetId")]
        asset_id: String,
    },
    Unavailable {
        reason: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct BrowserAnnotationAnchor {
    pub id: String,
    pub status: BrowserAnnotationStatus,
    pub current_rect: Option<BrowserAnnotationRect>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct BrowserAsset {
    pub data_url: String,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::{Command, PaintedView, Resource, ResourceKey, TabKey};

    fn row() -> BrowserAnnotationRow {
        BrowserAnnotationRow {
            id: "ba-0123456789abcdef".to_string(),
            number: 3,
            client_id: "ui-7".to_string(),
            created_at: "2026-12-24T10:00:00Z".to_string(),
            author: "You".to_string(),
            text: "Total wraps".to_string(),
            page_url: "https://ledger.northwind.test/invoices?open=1".to_string(),
            page: BrowserAnnotationPage {
                origin: "https://ledger.northwind.test".to_string(),
                path: "/invoices".to_string(),
                query: Some("open=1".to_string()),
                hash_route: None,
            },
            locator: Some(BrowserAnnotationLocator {
                selector: "td.total".to_string(),
                frame_chain: vec!["iframe#main".to_string()],
                shadow_chain: Vec::new(),
                fingerprint: "td".to_string(),
            }),
            target: BrowserAnnotationTarget {
                kind: BrowserAnnotationTargetKind::Element,
                description: Some("cell".to_string()),
                limitation: Some(BrowserAnnotationLimitation::CrossOriginFrame),
            },
            captured: BrowserAnnotationGeometry {
                rect: BrowserAnnotationRect {
                    left: 1.0,
                    top: 2.0,
                    width: 3.0,
                    height: 4.0,
                },
                viewport_width: 800.0,
                viewport_height: 600.0,
                scroll_x: 0.0,
                scroll_y: 10.0,
                device_scale: 2.0,
                zoom: 1.0,
            },
            dom_context: None,
            resolution: BrowserAnnotationResolution {
                status: BrowserAnnotationStatus::Missing,
                current_rect: None,
            },
            image: BrowserAnnotationImage::Captured {
                asset_id: "ba-asset-0123456789abcdef".to_string(),
            },
        }
    }

    #[test]
    fn the_resource_carries_rows_or_the_load_error() {
        let resource = Resource::BrowserAnnotations(BrowserAnnotationList {
            rows: vec![row()],
            error: None,
        });
        let expected = json!({
            "kind": "browser_annotations",
            "rows": [{
                "id": "ba-0123456789abcdef",
                "number": 3,
                "clientId": "ui-7",
                "createdAt": "2026-12-24T10:00:00Z",
                "author": "You",
                "text": "Total wraps",
                "pageUrl": "https://ledger.northwind.test/invoices?open=1",
                "page": {
                    "origin": "https://ledger.northwind.test",
                    "path": "/invoices",
                    "query": "open=1",
                    "hashRoute": null
                },
                "locator": {
                    "selector": "td.total",
                    "frameChain": ["iframe#main"],
                    "shadowChain": [],
                    "fingerprint": "td"
                },
                "target": {
                    "kind": "element",
                    "description": "cell",
                    "limitation": "cross_origin_frame"
                },
                "captured": {
                    "rect": {"left": 1.0, "top": 2.0, "width": 3.0, "height": 4.0},
                    "viewportWidth": 800.0,
                    "viewportHeight": 600.0,
                    "scrollX": 0.0,
                    "scrollY": 10.0,
                    "deviceScale": 2.0,
                    "zoom": 1.0
                },
                "domContext": null,
                "resolution": {"status": "missing", "currentRect": null},
                "image": {"status": "captured", "assetId": "ba-asset-0123456789abcdef"}
            }],
            "error": null
        });
        assert_eq!(serde_json::to_value(&resource).unwrap(), expected);
        assert_eq!(
            serde_json::from_value::<Resource>(expected).unwrap(),
            resource
        );

        let failed = Resource::BrowserAnnotations(BrowserAnnotationList {
            rows: Vec::new(),
            error: Some("browser-annotations.json is damaged".to_string()),
        });
        assert_eq!(
            serde_json::to_value(&failed).unwrap(),
            json!({
                "kind": "browser_annotations",
                "rows": [],
                "error": "browser-annotations.json is damaged"
            })
        );
    }

    #[test]
    fn the_keys_name_the_tab_and_an_asset_by_id() {
        assert_eq!(
            serde_json::to_value(ResourceKey::BrowserAnnotations { tab: TabKey(4) }).unwrap(),
            json!({"kind": "browser_annotations", "tab": 4})
        );
        let asset = ResourceKey::BrowserAsset {
            tab: TabKey(4),
            asset_id: "ba-asset-0123456789abcdef".to_string(),
        };
        let wire =
            json!({"kind": "browser_asset", "tab": 4, "asset_id": "ba-asset-0123456789abcdef"});
        assert_eq!(serde_json::to_value(&asset).unwrap(), wire);
        assert_eq!(serde_json::from_value::<ResourceKey>(wire).unwrap(), asset);
        assert_eq!(
            serde_json::to_value(Resource::BrowserAsset(BrowserAsset {
                data_url: "data:image/png;base64,AA==".to_string()
            }))
            .unwrap(),
            json!({"kind": "browser_asset", "dataUrl": "data:image/png;base64,AA=="})
        );
    }

    fn painted() -> serde_json::Value {
        serde_json::to_value(PaintedView::default()).unwrap()
    }

    #[test]
    fn the_commands_name_their_tab_and_painted_view() {
        let view = painted();
        let delete = json!({
            "kind": "delete_browser_annotation", "tab": 2, "view": view, "id": "ba-0123456789abcdef"
        });
        assert!(matches!(
            serde_json::from_value::<Command>(delete).unwrap(),
            Command::DeleteBrowserAnnotation { tab: TabKey(2), ref id, .. } if id == "ba-0123456789abcdef"
        ));

        let clear = json!({
            "kind": "clear_browser_annotations", "tab": 2, "view": view,
            "page": {"origin": "https://ledger.northwind.test", "path": "/", "query": null, "hashRoute": null}
        });
        let Command::ClearBrowserAnnotations { page, .. } =
            serde_json::from_value::<Command>(clear).unwrap()
        else {
            panic!("not a clear");
        };
        assert_eq!(page.unwrap().path, "/");
        let all =
            json!({"kind": "clear_browser_annotations", "tab": 2, "view": view, "page": null});
        assert!(matches!(
            serde_json::from_value::<Command>(all).unwrap(),
            Command::ClearBrowserAnnotations { page: None, .. }
        ));

        let anchors = json!({
            "kind": "update_browser_annotation_anchors", "tab": 2, "view": view,
            "updates": [
                {"id": "ba-0123456789abcdef", "status": "resolved",
                 "currentRect": {"left": 0.0, "top": 1.0, "width": 2.0, "height": 3.0}},
                {"id": "ba-0123456789abcdee", "status": "ambiguous", "currentRect": null}
            ]
        });
        let Command::UpdateBrowserAnnotationAnchors { updates, .. } =
            serde_json::from_value::<Command>(anchors).unwrap()
        else {
            panic!("not an anchor update");
        };
        assert_eq!(updates.len(), 2);
        assert_eq!(updates[1].status, BrowserAnnotationStatus::Ambiguous);
    }
}
