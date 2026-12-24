use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct UiAnnotation {
    pub id: String,
    pub url: String,
    #[serde(default)]
    pub selector: Option<String>,
    pub box_x: f64,
    pub box_y: f64,
    pub box_w: f64,
    pub box_h: f64,
    pub viewport_w: u32,
    pub viewport_h: u32,
    pub text: String,
    #[serde(default)]
    pub timestamp: String,
    #[serde(default = "default_author")]
    pub author: String,
    #[serde(default)]
    pub screenshot_path: Option<String>,
    #[serde(default)]
    pub stale: bool,
    #[serde(default)]
    pub element_context: Option<String>,
    #[serde(default)]
    pub dom_context: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ErUiAnnotations {
    #[serde(default = "default_ui_version")]
    pub version: u32,
    #[serde(default)]
    pub annotations: Vec<UiAnnotation>,
}

const fn default_ui_version() -> u32 {
    1
}

fn default_author() -> String {
    "You".to_string()
}

pub fn load_ui_annotations(comments_dir: &str) -> Vec<UiAnnotation> {
    let path = format!("{comments_dir}/ui-annotations.json");
    let Ok(content) = std::fs::read_to_string(&path) else {
        return Vec::new();
    };
    serde_json::from_str::<ErUiAnnotations>(&content)
        .map(|f| f.annotations)
        .unwrap_or_default()
}

pub const UI_ANNOTATIONS_FILE: &str = "ui-annotations.json";
pub const UI_SCREENSHOTS_DIR: &str = "screenshots";

pub fn is_v1_id(id: &str) -> bool {
    id.starts_with("ui-") && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

pub fn ui_annotations_present(comments_dir: &std::path::Path) -> bool {
    std::fs::symlink_metadata(comments_dir.join(UI_ANNOTATIONS_FILE)).is_ok()
}

pub fn load_ui_annotations_strict(
    comments_dir: &std::path::Path,
) -> Result<Option<Vec<UiAnnotation>>, String> {
    let path = comments_dir.join(UI_ANNOTATIONS_FILE);
    let metadata = match std::fs::symlink_metadata(&path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("{UI_ANNOTATIONS_FILE} cannot be read: {error}")),
    };
    if !metadata.is_file() {
        return Err(format!("{UI_ANNOTATIONS_FILE} is not a regular file"));
    }
    if metadata.len() > crate::MAX_ARTIFACT_BYTES {
        return Err(format!(
            "{UI_ANNOTATIONS_FILE} is {} bytes, over the {} byte limit",
            metadata.len(),
            crate::MAX_ARTIFACT_BYTES
        ));
    }
    let content = std::fs::read_to_string(&path)
        .map_err(|error| format!("{UI_ANNOTATIONS_FILE} cannot be read: {error}"))?;
    serde_json::from_str::<ErUiAnnotations>(&content)
        .map(|file| Some(file.annotations))
        .map_err(|error| format!("{UI_ANNOTATIONS_FILE} is damaged: {error}"))
}

impl From<UiAnnotation> for er_core::browser_annotations::LegacyUiAnnotation {
    fn from(value: UiAnnotation) -> Self {
        Self {
            id: value.id,
            url: value.url,
            selector: value.selector,
            bbox: [value.box_x, value.box_y, value.box_w, value.box_h],
            viewport: [value.viewport_w, value.viewport_h],
            text: value.text,
            timestamp: value.timestamp,
            author: value.author,
            stale: value.stale,
            element_context: value.element_context,
            dom_context: value.dom_context,
        }
    }
}

pub fn save_ui_annotations(
    comments_dir: &str,
    annotations: &[UiAnnotation],
) -> std::io::Result<()> {
    let path = format!("{comments_dir}/ui-annotations.json");
    let file = ErUiAnnotations {
        version: 1,
        annotations: annotations.to_vec(),
    };
    let json = serde_json::to_string_pretty(&file).map_err(std::io::Error::other)?;
    crate::atomic::write_atomic(std::path::Path::new(&path), json.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ui_annotation_roundtrips_via_serde() {
        let ann = UiAnnotation {
            id: "ann-1".into(),
            url: "/dashboard".into(),
            selector: Some("button.primary:nth-child(2)".into()),
            box_x: 12.5,
            box_y: 30.0,
            box_w: 100.0,
            box_h: 28.0,
            viewport_w: 1280,
            viewport_h: 800,
            text: "This button looks off".into(),
            timestamp: "2026-05-13T10:00:00Z".into(),
            author: "You".into(),
            screenshot_path: None,
            stale: false,
            element_context: Some("button: Save".into()),
            dom_context: Some(serde_json::json!({
                "tag": "button",
                "text": "Save",
                "role": "button"
            })),
        };
        let json = serde_json::to_string(&ann).unwrap();
        let back: UiAnnotation = serde_json::from_str(&json).unwrap();
        assert_eq!(back, ann);
    }

    #[test]
    fn ui_annotation_file_load_missing_returns_empty() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().to_string_lossy().to_string();
        let v = load_ui_annotations(&dir);
        assert!(v.is_empty());
    }

    #[test]
    fn the_strict_load_refuses_a_damaged_file_the_plain_load_hides() {
        let tmp = tempfile::tempdir().unwrap();
        assert_eq!(load_ui_annotations_strict(tmp.path()), Ok(None));
        std::fs::write(tmp.path().join(UI_ANNOTATIONS_FILE), "{ damaged").unwrap();
        assert!(load_ui_annotations(&tmp.path().to_string_lossy()).is_empty());
        let error = load_ui_annotations_strict(tmp.path()).unwrap_err();
        assert!(error.contains("damaged"), "{error}");
        std::fs::write(
            tmp.path().join(UI_ANNOTATIONS_FILE),
            r#"{"version":1,"annotations":[]}"#,
        )
        .unwrap();
        assert_eq!(load_ui_annotations_strict(tmp.path()), Ok(Some(Vec::new())));
    }

    #[test]
    fn ui_annotation_save_then_load_roundtrip() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().to_string_lossy().to_string();
        let anns = vec![UiAnnotation {
            id: "a".into(),
            url: "/x".into(),
            selector: None,
            box_x: 0.0,
            box_y: 0.0,
            box_w: 10.0,
            box_h: 10.0,
            viewport_w: 800,
            viewport_h: 600,
            text: "hi".into(),
            timestamp: "t".into(),
            author: "You".into(),
            screenshot_path: None,
            stale: false,
            element_context: None,
            dom_context: None,
        }];
        save_ui_annotations(&dir, &anns).unwrap();
        let back = load_ui_annotations(&dir);
        assert_eq!(back, anns);
    }
}
