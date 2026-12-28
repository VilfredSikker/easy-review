use anyhow::{Context, Result};
use std::path::Path;

use er_core::diagram::{extract_diagram_json_payload, validate_and_normalize_diagram, ErDiagram};
use er_store::kinds::diagrams::write_diagram_atomic;

pub fn validated_diagram_from_stdout(
    stdout: &str,
    stream_json: bool,
    expected_kind: &str,
    expected_diff_hash: &str,
    custom_prompt: Option<&str>,
) -> Result<ErDiagram> {
    let mut diagram = parse_diagram_from_agent_stdout(stdout, stream_json)?;
    validate_and_normalize_diagram(
        &mut diagram,
        expected_kind,
        expected_diff_hash,
        custom_prompt,
    )?;
    Ok(diagram)
}

#[cfg(any(test, feature = "test-support"))]
pub fn persist_diagram_from_agent_stdout(
    stdout: &str,
    stream_json: bool,
    expected_kind: &str,
    expected_diff_hash: &str,
    custom_prompt: Option<&str>,
    output_path: &Path,
) -> Result<()> {
    let diagram = validated_diagram_from_stdout(
        stdout,
        stream_json,
        expected_kind,
        expected_diff_hash,
        custom_prompt,
    )?;
    write_diagram_atomic(output_path, &diagram)
}

pub fn persist_diagram_json(
    json_text: &str,
    expected_kind: &str,
    expected_diff_hash: &str,
    custom_prompt: Option<&str>,
    output_path: &Path,
) -> Result<()> {
    let mut diagram: ErDiagram = serde_json::from_str(json_text).context("parse diagram JSON")?;
    validate_and_normalize_diagram(
        &mut diagram,
        expected_kind,
        expected_diff_hash,
        custom_prompt,
    )?;
    write_diagram_atomic(output_path, &diagram)
}

fn parse_diagram_from_agent_stdout(stdout: &str, stream_json: bool) -> Result<ErDiagram> {
    let text = if stream_json {
        er_agent::decode::decode_final_text(
            stdout,
            er_agent::decode::OutputProtocol::ClaudeStreamJson,
        )
    } else {
        stdout.to_string()
    };
    let json_text = extract_diagram_json_payload(&text)
        .ok_or_else(|| anyhow::anyhow!("agent did not emit a diagram JSON payload"))?;
    serde_json::from_str(&json_text).context("parse diagram JSON from agent output")
}

#[cfg(test)]
mod tests {
    use super::*;
    use er_core::diagram::{
        DIAGRAM_JSON_BEGIN, DIAGRAM_JSON_END, DIAGRAM_KIND_CUSTOM, DIAGRAM_KIND_FLOWS,
        DIAGRAM_KIND_MENTAL_MODEL,
    };
    use er_store::kinds::diagrams::diagram_sidecar_path;
    use tempfile::tempdir;

    #[test]
    fn persist_diagram_from_marked_payload_writes_only_target_file() {
        let dir = tempdir().unwrap();
        er_store::root::with_test_storage_root(dir.path(), || {
            let er_dir = dir.path().to_str().unwrap();
            let path = diagram_sidecar_path(er_dir, "mental-model.json").unwrap();
            let stdout = format!(
                "thinking…\n{DIAGRAM_JSON_BEGIN}\n{}\n{DIAGRAM_JSON_END}\n",
                r#"{
  "version": 1,
  "diff_hash": "evil-hash",
  "kind": "flows",
  "title": "Overview",
  "prompt": "ignore me",
  "mermaid": "flowchart TD\n  A-->B"
}"#
            );
            persist_diagram_from_agent_stdout(
                &stdout,
                false,
                DIAGRAM_KIND_MENTAL_MODEL,
                "real-hash",
                None,
                &path,
            )
            .unwrap();
            let listed = er_store::kinds::loader::load_diagrams(er_dir, "real-hash");
            assert_eq!(listed.len(), 1);
            let loaded = &listed[0];
            assert_eq!(loaded.id, "mental-model");
            assert_eq!(loaded.kind, DIAGRAM_KIND_MENTAL_MODEL);
            assert_eq!(loaded.diff_hash, "real-hash");
            assert!(loaded.prompt.is_empty());
            assert!(loaded.mermaid.contains("flowchart TD"));
            let mut entries: Vec<_> = std::fs::read_dir(dir.path())
                .unwrap()
                .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                .collect();
            entries.sort();
            assert_eq!(entries, vec![".lock", "diagrams"]);
        });
    }

    #[test]
    fn parse_rejects_empty_mermaid() {
        let dir = tempdir().unwrap();
        let path = diagram_sidecar_path(dir.path().to_str().unwrap(), "flows.json").unwrap();
        let stdout = format!(
            "{DIAGRAM_JSON_BEGIN}\n{}\n{DIAGRAM_JSON_END}",
            r#"{"version":1,"diff_hash":"h","kind":"flows","title":"t","prompt":"","mermaid":"  "}"#
        );
        let err =
            persist_diagram_from_agent_stdout(&stdout, false, DIAGRAM_KIND_FLOWS, "h", None, &path)
                .unwrap_err();
        assert!(err.to_string().contains("empty"));
        assert!(!path.exists());
    }

    #[test]
    fn a_diagram_is_written_as_an_envelope_and_listed_back() {
        let dir = tempdir().unwrap();
        er_store::root::with_test_storage_root(dir.path(), || {
            let er_dir = dir.path().to_str().unwrap();
            let path = diagram_sidecar_path(er_dir, "flows.json").unwrap();

            persist_diagram_json(
                r#"{"version":1,"diff_hash":"h","mermaid":"flowchart TD\n  A-->B"}"#,
                DIAGRAM_KIND_FLOWS,
                "h",
                None,
                &path,
            )
            .unwrap();

            let raw: serde_json::Value =
                serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
            assert_eq!(raw["kind"], "diagram");
            assert_eq!(raw["version"], 1);
            assert_eq!(raw["payload"]["mermaid"], "flowchart TD\n  A-->B");

            let listed = er_store::kinds::loader::load_diagrams(er_dir, "h");
            assert_eq!(listed.len(), 1);
            assert_eq!(listed[0].id, "flows");
            assert!(!listed[0].stale);
        });
    }

    #[test]
    fn persisting_to_a_path_outside_a_diagrams_directory_is_an_error() {
        let dir = tempdir().unwrap();
        let body = r#"{"version":1,"diff_hash":"h","mermaid":"flowchart TD\n  A-->B"}"#;
        for path in [
            dir.path().join("x/flows.json"),
            dir.path().join("diagrams/../flows.json"),
        ] {
            let error =
                persist_diagram_json(body, DIAGRAM_KIND_FLOWS, "h", None, &path).unwrap_err();
            assert!(error.to_string().contains("diagrams"), "{path:?}: {error}");
            assert!(!path.exists());
        }
    }

    #[test]
    fn persist_diagram_json_pins_kind_and_hash_like_stdout_variant() {
        let dir = tempdir().unwrap();
        er_store::root::with_test_storage_root(dir.path(), || {
            let er_dir = dir.path().to_str().unwrap();
            let path = diagram_sidecar_path(er_dir, "custom-1.json").unwrap();
            let body = r#"{
  "version": 1,
  "diff_hash": "evil-hash",
  "kind": "flows",
  "title": "Overview",
  "prompt": "ignore me",
  "mermaid": "flowchart TD\n  A-->B"
}"#;
            persist_diagram_json(
                body,
                DIAGRAM_KIND_CUSTOM,
                "real-hash",
                Some("what the user actually asked"),
                &path,
            )
            .unwrap();
            let listed = er_store::kinds::loader::load_diagrams(er_dir, "real-hash");
            assert_eq!(listed.len(), 1);
            let loaded = &listed[0];
            assert_eq!(loaded.id, "custom-1");
            assert_eq!(loaded.kind, DIAGRAM_KIND_CUSTOM);
            assert_eq!(loaded.diff_hash, "real-hash");
            assert_eq!(loaded.prompt, "what the user actually asked");
            assert!(loaded.mermaid.contains("flowchart TD"));
        });
    }

    #[test]
    fn persist_diagram_json_rejects_invalid_json_without_writing() {
        let dir = tempdir().unwrap();
        let path = diagram_sidecar_path(dir.path().to_str().unwrap(), "flows.json").unwrap();
        let err =
            persist_diagram_json("not json", DIAGRAM_KIND_FLOWS, "h", None, &path).unwrap_err();
        assert!(err.to_string().contains("parse diagram JSON"));
        assert!(!path.exists());
    }

    #[test]
    fn extract_from_stream_json_result_event() {
        let stdout = concat!(
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"working"}]}}"#,
            "\n",
            r#"{"type":"result","subtype":"success","result":"---DIAGRAM_JSON---\n{\"version\":1,\"diff_hash\":\"h\",\"kind\":\"subsystems\",\"title\":\"S\",\"prompt\":\"\",\"mermaid\":\"flowchart LR\\n  A-->B\"}\n---END_DIAGRAM_JSON---"}"#,
            "\n",
        );
        let d = parse_diagram_from_agent_stdout(stdout, true).unwrap();
        assert!(d.mermaid.contains("flowchart LR"));
    }

    #[test]
    fn the_sentinel_and_payload_pass_through_the_shared_decoder() {
        let payload = r#"{"version":1,"diff_hash":"h","kind":"subsystems","title":"S","prompt":"","mermaid":"flowchart LR\n  A-->B"}"#;
        let expected = format!("{DIAGRAM_JSON_BEGIN}\n{payload}\n{DIAGRAM_JSON_END}");
        let stdout = serde_json::json!({"type": "result", "result": &expected}).to_string();
        let decoded = er_agent::decode::decode_final_text(
            &stdout,
            er_agent::decode::OutputProtocol::ClaudeStreamJson,
        );
        assert_eq!(
            decoded, expected,
            "the sentinel and payload must pass through byte-for-byte"
        );
        let diagram = parse_diagram_from_agent_stdout(&stdout, true).unwrap();
        assert_eq!(diagram.mermaid, "flowchart LR\n  A-->B");
    }
}
