//! `er::front_end_deps` — a front end names the service and the wire types only.
//!
//! er-tui, er-desktop and er-mcp reach the engine, the store, git and GitHub
//! through er-service, so a new effectful call has to pass a reviewed service
//! function (ADR 0073). This rule fails a front end whose normal or build
//! dependencies, in any target table, name a workspace crate other than
//! er-service and er-protocol. A renamed key names the package it renames, not
//! its own key. Dev-dependencies are exempt: a test builds fixtures with the
//! engine's `test-support` half.
//!
//! It reads `cargo metadata --no-deps`, which already folds `[target.*]`
//! tables, renames and `workspace = true` entries into one list. The rule has
//! no allow list and no budget; clippy's baseline cannot reach it.

use std::collections::BTreeSet;

use serde_json::Value;

use crate::diagnostics::Diagnostic;

/// The code the gate reports these findings under.
pub const CODE: &str = "er::front_end_deps";

/// The crates that are front ends.
pub const FRONT_ENDS: &[&str] = &["er-tui", "er-desktop", "er-mcp"];

/// The workspace crates a front end may depend on outside tests.
pub const ALLOWED: &[&str] = &["er-service", "er-protocol"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    /// Workspace-relative manifest of the front end.
    pub manifest: String,
    pub line: usize,
    pub message: String,
}

/// The line of a dependency's key in the manifest text, or 1.
fn line_of(manifest: &str, key: &str) -> usize {
    let table = format!(".{key}]");
    manifest
        .lines()
        .position(|line| {
            let line = line.trim_start();
            line.starts_with('[') && line.contains(&table)
                || line
                    .strip_prefix(key)
                    .is_some_and(|rest| rest.trim_start().starts_with('=') || rest.starts_with('.'))
        })
        .map_or(1, |at| at + 1)
}

/// Findings for one `cargo metadata --no-deps` document. `read` returns a
/// manifest's text by its workspace-relative path, for the line numbers.
pub fn findings(
    metadata: &Value,
    root: &str,
    read: &dyn Fn(&str) -> Option<String>,
) -> Vec<Finding> {
    let packages = metadata["packages"]
        .as_array()
        .map_or(&[][..], Vec::as_slice);
    let members: BTreeSet<&str> = packages.iter().filter_map(|p| p["name"].as_str()).collect();
    let mut out = Vec::new();
    for front_end in FRONT_ENDS {
        let Some(package) = packages
            .iter()
            .find(|p| p["name"].as_str() == Some(front_end))
        else {
            out.push(Finding {
                manifest: "Cargo.toml".into(),
                line: 1,
                message: format!("`{front_end}` is not a workspace package; update FRONT_ENDS"),
            });
            continue;
        };
        let absolute = package["manifest_path"].as_str().unwrap_or_default();
        let manifest = absolute
            .strip_prefix(root)
            .unwrap_or(absolute)
            .trim_start_matches('/')
            .to_string();
        let text = read(&manifest).unwrap_or_default();
        let deps = package["dependencies"]
            .as_array()
            .map_or(&[][..], Vec::as_slice);
        for dep in deps {
            let kind = dep["kind"].as_str();
            let name = dep["name"].as_str().unwrap_or_default();
            if kind == Some("dev") || !members.contains(name) || ALLOWED.contains(&name) {
                continue;
            }
            let key = dep["rename"].as_str().unwrap_or(name);
            let table = kind.unwrap_or("normal");
            let target = dep["target"]
                .as_str()
                .map_or(String::new(), |t| format!(" for `{t}`"));
            let renamed = if key == name {
                String::new()
            } else {
                format!(" (as `{key}`)")
            };
            out.push(Finding {
                manifest: manifest.clone(),
                line: line_of(&text, key),
                message: format!(
                    "`{front_end}` has a {table} dependency{target} on `{name}`{renamed}; \
                     reach it through `er-service` (or move it to dev-dependencies for a test)"
                ),
            });
        }
    }
    out
}

/// Turn findings into gate diagnostics; every finding is an error.
pub fn evaluate(findings: &[Finding]) -> Vec<Diagnostic> {
    findings
        .iter()
        .map(|f| Diagnostic {
            level: "error".into(),
            code: Some(CODE.into()),
            file: Some(f.manifest.clone()),
            line: f.line,
            column: 1,
            rendered: format!(
                "error[{CODE}]: {}\n  --> {}:{}\n\n",
                f.message, f.manifest, f.line
            ),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn package(name: &str, deps: Value) -> Value {
        json!({"name": name, "manifest_path": format!("/w/crates/{name}/Cargo.toml"), "dependencies": deps})
    }

    fn dep(name: &str, kind: Value, target: Value, rename: Value) -> Value {
        json!({"name": name, "kind": kind, "target": target, "rename": rename})
    }

    fn metadata(tui_deps: Value) -> Value {
        json!({"packages": [
            package("er-tui", tui_deps),
            package("er-desktop", json!([])),
            package("er-mcp", json!([])),
            package("er-service", json!([])),
            package("er-protocol", json!([])),
            package("er-engine", json!([])),
            package("er-git", json!([])),
        ]})
    }

    fn run(tui_deps: Value) -> Vec<Finding> {
        findings(&metadata(tui_deps), "/w", &|_| None)
    }

    #[test]
    fn the_service_and_the_wire_types_are_allowed() {
        let deps = json!([
            dep("er-service", Value::Null, Value::Null, Value::Null),
            dep("er-protocol", json!("build"), Value::Null, Value::Null),
            dep("serde", Value::Null, Value::Null, Value::Null),
        ]);
        assert!(run(deps).is_empty());
    }

    #[test]
    fn a_normal_dependency_on_another_workspace_crate_is_flagged() {
        let found = run(json!([dep(
            "er-engine",
            Value::Null,
            Value::Null,
            Value::Null
        )]));
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].manifest, "crates/er-tui/Cargo.toml");
        assert!(found[0].message.contains("normal dependency"), "{found:?}");
    }

    #[test]
    fn a_build_dependency_and_a_target_table_are_flagged() {
        let found = run(json!([
            dep("er-engine", json!("build"), Value::Null, Value::Null),
            dep(
                "er-git",
                Value::Null,
                json!("cfg(target_os = \"macos\")"),
                Value::Null
            ),
        ]));
        assert_eq!(found.len(), 2, "{found:?}");
        assert!(found[0].message.contains("build dependency"), "{found:?}");
        assert!(found[1].message.contains("macos"), "{found:?}");
    }

    #[test]
    fn a_renamed_key_is_judged_by_its_package() {
        let found = run(json!([dep(
            "er-git",
            Value::Null,
            Value::Null,
            json!("git")
        )]));
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(
            found[0].message.contains("`er-git` (as `git`)"),
            "{found:?}"
        );
    }

    #[test]
    fn a_dev_dependency_is_exempt() {
        let deps = json!([
            dep("er-engine", json!("dev"), Value::Null, Value::Null),
            dep("er-git", json!("dev"), json!("cfg(unix)"), json!("git")),
        ]);
        assert!(run(deps).is_empty());
    }

    #[test]
    fn a_missing_front_end_is_flagged() {
        let found = findings(&json!({"packages": []}), "/w", &|_| None);
        assert_eq!(found.len(), FRONT_ENDS.len(), "{found:?}");
    }

    #[test]
    fn the_line_is_the_key_or_its_table() {
        let text = "[dependencies]\ner-service = {}\ngit = { package = \"er-git\" }\n\n\
                    [target.'cfg(unix)'.dependencies]\ner-store.workspace = true\n";
        assert_eq!(line_of(text, "git"), 3);
        assert_eq!(line_of(text, "er-store"), 6);
        assert_eq!(
            line_of("[dependencies.er-store]\npath = \"x\"\n", "er-store"),
            1
        );
        assert_eq!(line_of(text, "absent"), 1);
    }

    #[test]
    fn a_finding_is_an_error_under_the_rule_code() {
        let diags = evaluate(&run(json!([dep(
            "er-engine",
            Value::Null,
            Value::Null,
            Value::Null
        )])));
        assert_eq!(diags.len(), 1);
        assert_eq!(diags[0].level, "error");
        assert_eq!(diags[0].code.as_deref(), Some(CODE));
    }
}
