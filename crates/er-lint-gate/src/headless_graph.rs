//! `er::headless_graph` — er-service's own graph stays headless.
//!
//! `build-service-headless` cannot see a front-end effect turned on in
//! er-service's own graph: an extra feature still compiles. The front ends
//! turn `watch` and `highlight` on through er-service's features, so no normal
//! dependency of er-service may. This check asks cargo whether `notify` (the
//! watcher) or `syntect` (the highlighter) is reachable from er-service
//! through normal dependencies, and fails when either is.
//!
//! `cargo tree -i <package>` answers "did not match any packages" when the
//! package is not in the selected graph, which is the passing case.

use crate::diagnostics::Diagnostic;

/// The code the gate reports these findings under.
pub const CODE: &str = "er::headless_graph";

/// The manifest the finding points at.
pub const MANIFEST: &str = "crates/er-service/Cargo.toml";

/// The crate each front-end effect pulls in, and the er-engine feature that does it.
pub const LEAKS: &[(&str, &str)] = &[
    ("notify", "er-engine/watch"),
    ("syntect", "er-engine/highlight"),
];

/// What `cargo tree -p er-service -e normal -i <package>` showed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Absent,
    /// The package is in the graph: the tree cargo printed.
    Present(String),
    /// Cargo failed for another reason.
    Failed(String),
}

/// Read one finished `cargo tree` run.
pub fn classify(package: &str, success: bool, stdout: &str, stderr: &str) -> Outcome {
    if success {
        return if stdout.trim().is_empty() {
            Outcome::Absent
        } else {
            Outcome::Present(stdout.trim().to_string())
        };
    }
    if stderr.contains(&format!("`{package}` did not match any packages")) {
        Outcome::Absent
    } else {
        Outcome::Failed(stderr.trim().to_string())
    }
}

/// Turn the outcomes, one per entry of `LEAKS`, into gate diagnostics.
pub fn evaluate(outcomes: &[(&str, &str, Outcome)]) -> Vec<Diagnostic> {
    let mut out = Vec::new();
    for (package, feature, outcome) in outcomes {
        let message = match outcome {
            Outcome::Absent => continue,
            Outcome::Present(tree) => format!(
                "`{package}` is in er-service's normal dependencies, so something turns on \
                 `{feature}` there; only a front end's own features may\n{tree}"
            ),
            Outcome::Failed(why) => {
                format!("`cargo tree -p er-service -e normal -i {package}` failed: {why}")
            }
        };
        out.push(Diagnostic {
            level: "error".into(),
            code: Some(CODE.into()),
            file: Some(MANIFEST.into()),
            line: 1,
            column: 1,
            rendered: format!("error[{CODE}]: {message}\n  --> {MANIFEST}:1\n\n"),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_package_outside_the_graph_is_absent() {
        let stderr = "error: package ID specification `notify` did not match any packages\n";
        assert_eq!(classify("notify", false, "", stderr), Outcome::Absent);
        assert_eq!(classify("notify", true, "\n", ""), Outcome::Absent);
    }

    #[test]
    fn a_printed_tree_is_present() {
        let found = classify("notify", true, "notify v8\n└── er-engine\n", "");
        assert!(matches!(found, Outcome::Present(ref t) if t.starts_with("notify")));
    }

    #[test]
    fn another_failure_is_not_read_as_absent() {
        for stderr in [
            "error: no matching package named `x` found",
            "error: package ID specification `syntect` did not match any packages",
        ] {
            assert!(matches!(
                classify("notify", false, "", stderr),
                Outcome::Failed(_)
            ));
        }
    }

    #[test]
    fn a_present_or_failed_package_is_an_error() {
        let diags = evaluate(&[
            (
                "notify",
                "er-engine/watch",
                Outcome::Present("notify v8".into()),
            ),
            (
                "syntect",
                "er-engine/highlight",
                Outcome::Failed("boom".into()),
            ),
            ("other", "x", Outcome::Absent),
        ]);
        assert_eq!(diags.len(), 2);
        assert!(diags.iter().all(|d| d.level == "error"));
        assert!(diags[0].rendered.contains("er-engine/watch"));
    }
}
