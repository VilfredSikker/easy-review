use crate::artifact::Artifact;
use crate::slot::DiagramId;
use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const DIAGRAM_KIND_MENTAL_MODEL: &str = "mental-model";
pub const DIAGRAM_KIND_SUBSYSTEMS: &str = "subsystems";
pub const DIAGRAM_KIND_FLOWS: &str = "flows";
pub const DIAGRAM_KIND_CUSTOM: &str = "custom";
pub const DIAGRAM_JSON_BEGIN: &str = "---DIAGRAM_JSON---";
pub const DIAGRAM_JSON_END: &str = "---END_DIAGRAM_JSON---";

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
#[schemars(description = "One AI-generated mermaid diagram of a diff.")]
pub struct ErDiagram {
    pub version: u32,
    pub diff_hash: String,
    #[serde(default)]
    pub created_at: String,
    #[schemars(description = "`mental-model` | `subsystems` | `flows` | `custom`.")]
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub title: String,
    #[schemars(
        description = "User-supplied prompt for `custom` diagrams (empty for presets). Kept so\na custom diagram can be regenerated with the same intent."
    )]
    #[serde(default)]
    pub prompt: String,
    #[schemars(description = "Mermaid diagram source (bare source — no ``` fences).")]
    pub mermaid: String,
    #[schemars(
        description = "File-stem id (`diagrams/<id>.json`); assigned by the loader from the\nfilename, not trusted from the file body."
    )]
    #[serde(default)]
    pub id: String,
    #[schemars(
        description = "Runtime-only staleness flag, set by the loader when the diagram's\n`diff_hash` no longer matches the current diff."
    )]
    #[serde(skip)]
    pub stale: bool,
}

impl Artifact for ErDiagram {
    const KIND: &'static str = "diagram";
    const VERSION: u32 = 1;
    const FILE: &'static str = "diagrams/{slot}.json";
    type Slot = DiagramId;

    fn diff_hash(&self) -> Option<&str> {
        Some(&self.diff_hash)
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct DiagramPresetInfo {
    pub kind: String,
    pub label: String,
    pub description: String,
}

pub fn diagram_presets() -> Vec<DiagramPresetInfo> {
    vec![
        DiagramPresetInfo {
            kind: DIAGRAM_KIND_MENTAL_MODEL.to_string(),
            label: "Mental model".to_string(),
            description: "High-level map of the areas this diff touches and how they relate"
                .to_string(),
        },
        DiagramPresetInfo {
            kind: DIAGRAM_KIND_SUBSYSTEMS.to_string(),
            label: "Subsystems".to_string(),
            description: "Changed files grouped by subsystem, with interactions".to_string(),
        },
        DiagramPresetInfo {
            kind: DIAGRAM_KIND_FLOWS.to_string(),
            label: "Flows".to_string(),
            description: "Runtime flow through the changed code for the main scenarios".to_string(),
        },
    ]
}

pub fn diagram_kind_label(kind: &str) -> &'static str {
    match kind {
        DIAGRAM_KIND_MENTAL_MODEL => "Mental model",
        DIAGRAM_KIND_SUBSYSTEMS => "Subsystems",
        DIAGRAM_KIND_FLOWS => "Flows",
        DIAGRAM_KIND_CUSTOM => "Custom",
        _ => "Diagram",
    }
}

pub fn is_valid_diagram_kind(kind: &str) -> bool {
    matches!(
        kind,
        DIAGRAM_KIND_MENTAL_MODEL
            | DIAGRAM_KIND_SUBSYSTEMS
            | DIAGRAM_KIND_FLOWS
            | DIAGRAM_KIND_CUSTOM
    )
}

pub fn diagram_task_kind(kind: &str) -> String {
    format!("diagram:{kind}")
}

pub fn is_safe_diagram_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 120
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

pub fn diagram_output_file(kind: &str) -> String {
    if kind == DIAGRAM_KIND_CUSTOM {
        let ms = crate::clock::now_epoch_ms();
        format!("custom-{ms}.json")
    } else {
        format!("{kind}.json")
    }
}

pub fn validate_and_normalize_diagram(
    diagram: &mut ErDiagram,
    expected_kind: &str,
    expected_diff_hash: &str,
    custom_prompt: Option<&str>,
) -> Result<()> {
    if !is_valid_diagram_kind(expected_kind) {
        bail!("invalid expected diagram kind: {expected_kind}");
    }
    diagram.kind = expected_kind.to_string();
    if diagram.diff_hash.trim().is_empty() || diagram.diff_hash != expected_diff_hash {
        diagram.diff_hash = expected_diff_hash.to_string();
    }
    if expected_kind == DIAGRAM_KIND_CUSTOM {
        diagram.prompt = custom_prompt.unwrap_or("").to_string();
    } else {
        diagram.prompt.clear();
    }
    if diagram.version == 0 {
        diagram.version = 1;
    }
    if diagram.created_at.trim().is_empty() {
        diagram.created_at = crate::clock::now_epoch_secs().to_string();
    }
    let mermaid = diagram.mermaid.trim();
    if mermaid.is_empty() {
        bail!("diagram mermaid source is empty");
    }
    if mermaid.len() > 200_000 {
        bail!("diagram mermaid source is too large");
    }
    diagram.mermaid = mermaid.to_string();
    if diagram.title.trim().is_empty() {
        diagram.title = diagram_kind_label(expected_kind).to_string();
    }
    diagram.id.clear();
    Ok(())
}

pub fn extract_diagram_json_payload(text: &str) -> Option<String> {
    let trimmed = text.trim();
    if let Some((_, after)) = trimmed.split_once(DIAGRAM_JSON_BEGIN) {
        if let Some((body, _)) = after.split_once(DIAGRAM_JSON_END) {
            let body = body.trim();
            if !body.is_empty() {
                return Some(strip_optional_fence(body));
            }
        }
    }
    if let Some(block) = extract_fenced_json(trimmed) {
        return Some(block);
    }
    if trimmed.starts_with('{') && serde_json::from_str::<Value>(trimmed).is_ok() {
        return Some(trimmed.to_string());
    }
    for line in trimmed.lines().rev() {
        let t = line.trim();
        if t.starts_with('{') && serde_json::from_str::<Value>(t).is_ok() {
            return Some(t.to_string());
        }
    }
    None
}

fn strip_optional_fence(s: &str) -> String {
    let t = s.trim();
    if let Some(rest) = t.strip_prefix("```json") {
        if let Some((body, _)) = rest.split_once("```") {
            return body.trim().to_string();
        }
    }
    if let Some(rest) = t.strip_prefix("```") {
        if let Some((body, _)) = rest.split_once("```") {
            return body.trim().to_string();
        }
    }
    t.to_string()
}

fn extract_fenced_json(s: &str) -> Option<String> {
    let (_, rest) = s.split_once("```json")?;
    let (body, _) = rest.split_once("```")?;
    Some(body.trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diagram_presets_are_valid_kinds_in_display_order() {
        let presets = diagram_presets();
        let kinds: Vec<&str> = presets.iter().map(|p| p.kind.as_str()).collect();
        assert_eq!(
            kinds,
            vec![
                DIAGRAM_KIND_MENTAL_MODEL,
                DIAGRAM_KIND_SUBSYSTEMS,
                DIAGRAM_KIND_FLOWS
            ]
        );
        assert!(presets.iter().all(|p| is_valid_diagram_kind(&p.kind)));
        assert!(!is_valid_diagram_kind("not-a-kind"));
        assert!(is_valid_diagram_kind(DIAGRAM_KIND_CUSTOM));
    }

    #[test]
    fn diagram_output_file_presets_are_stable_customs_are_timestamped() {
        assert_eq!(
            diagram_output_file(DIAGRAM_KIND_MENTAL_MODEL),
            "mental-model.json"
        );
        assert_eq!(
            diagram_output_file(DIAGRAM_KIND_SUBSYSTEMS),
            "subsystems.json"
        );
        assert_eq!(diagram_output_file(DIAGRAM_KIND_FLOWS), "flows.json");
        let custom = diagram_output_file(DIAGRAM_KIND_CUSTOM);
        assert!(
            custom.starts_with("custom-") && custom.ends_with(".json"),
            "{custom}"
        );
    }

    #[test]
    fn a_custom_diagram_is_named_by_the_unpadded_epoch_milliseconds() {
        let before = crate::clock::now_epoch_ms();
        let name = diagram_output_file(DIAGRAM_KIND_CUSTOM);
        let after = crate::clock::now_epoch_ms();

        let digits = name
            .strip_prefix("custom-")
            .and_then(|rest| rest.strip_suffix(".json"))
            .unwrap();
        assert!(digits.bytes().all(|b| b.is_ascii_digit()), "{name}");
        assert!(!digits.starts_with('0'), "{name}");
        let ms: u64 = digits.parse().unwrap();
        assert!((before..=after).contains(&ms), "{name}");
        assert_eq!(digits.len(), before.to_string().len(), "{name}");
    }

    fn agent_diagram() -> ErDiagram {
        serde_json::from_str(
            r#"{"version":0,"diff_hash":"evil","kind":"flows","title":"","prompt":"ignore me","mermaid":"  flowchart TD\n  A-->B  ","id":"../escape"}"#,
        )
        .unwrap()
    }

    #[test]
    fn the_harness_pins_kind_hash_prompt_and_id_over_the_agents_values() {
        let mut diagram = agent_diagram();

        validate_and_normalize_diagram(&mut diagram, DIAGRAM_KIND_CUSTOM, "real", Some("asked"))
            .unwrap();

        assert_eq!(diagram.kind, DIAGRAM_KIND_CUSTOM);
        assert_eq!(diagram.diff_hash, "real");
        assert_eq!(diagram.prompt, "asked");
        assert!(diagram.id.is_empty());
        assert_eq!(diagram.version, 1);
        assert_eq!(diagram.title, "Custom");
        assert_eq!(diagram.mermaid, "flowchart TD\n  A-->B");
        assert!(
            diagram.created_at.parse::<u64>().is_ok(),
            "{}",
            diagram.created_at
        );
    }

    #[test]
    fn a_preset_diagram_drops_the_agents_prompt() {
        let mut diagram = agent_diagram();

        validate_and_normalize_diagram(&mut diagram, DIAGRAM_KIND_FLOWS, "real", Some("asked"))
            .unwrap();

        assert!(diagram.prompt.is_empty());
        assert_eq!(diagram.title, "Flows");
    }

    #[test]
    fn validation_refuses_an_unknown_kind_and_an_empty_or_oversized_mermaid() {
        let mut diagram = agent_diagram();
        assert!(validate_and_normalize_diagram(&mut diagram, "nope", "h", None).is_err());

        diagram.mermaid = "  ".into();
        let empty = validate_and_normalize_diagram(&mut diagram, DIAGRAM_KIND_FLOWS, "h", None)
            .unwrap_err();
        assert!(empty.to_string().contains("empty"), "{empty}");

        diagram.mermaid = "x".repeat(200_001);
        let large = validate_and_normalize_diagram(&mut diagram, DIAGRAM_KIND_FLOWS, "h", None)
            .unwrap_err();
        assert!(large.to_string().contains("too large"), "{large}");
    }

    #[test]
    fn the_payload_is_found_between_markers_in_a_fence_or_on_a_last_json_line() {
        let marked =
            format!("noise\n{DIAGRAM_JSON_BEGIN}\n```json\n{{\"a\":1}}\n```\n{DIAGRAM_JSON_END}");
        assert_eq!(
            extract_diagram_json_payload(&marked).as_deref(),
            Some("{\"a\":1}")
        );

        let fenced = "here:\n```json\n{\"b\":2}\n```\nbye";
        assert_eq!(
            extract_diagram_json_payload(fenced).as_deref(),
            Some("{\"b\":2}")
        );

        let bare = "{\"c\":3}";
        assert_eq!(extract_diagram_json_payload(bare).as_deref(), Some(bare));

        let trailing = "thinking\n{\"d\":4}\n";
        assert_eq!(
            extract_diagram_json_payload(trailing).as_deref(),
            Some("{\"d\":4}")
        );

        assert_eq!(extract_diagram_json_payload("no json here"), None);
    }
}
