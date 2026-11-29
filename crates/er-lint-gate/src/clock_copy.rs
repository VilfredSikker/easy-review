//! `er::clock_copy` — a second wall-clock helper.
//!
//! `er_core::clock` holds the one `now_epoch_ms` and the one `now_epoch_secs`.
//! A crate that wants the time calls them, so the pre-epoch fallback and the
//! integer width are decided once. This rule fails a function with one of the
//! helper names and no parameters beyond `self` anywhere else, tests included: a
//! test that needs the time calls `er_core::clock` too. A converter that takes a
//! `SystemTime` is not a clock read and is not flagged.
//!
//! It reads names, not bodies. A formatter that renders the time, an id built
//! from the milliseconds and a monotonic `Instant` counter are not helpers
//! and keep their own names.

use std::collections::BTreeMap;

use syn::visit::{self, Visit};

use crate::diagnostics::Diagnostic;

/// The code the gate reports these findings under.
pub const CODE: &str = "er::clock_copy";

/// The one file that may define the helpers, workspace-relative.
pub const HOME: &str = "crates/er-core/src/clock.rs";

/// The names the helpers have had in this workspace.
const NAMES: &[&str] = &[
    "now_epoch_ms",
    "now_epoch_secs",
    "now_ms",
    "now_secs",
    "unix_now",
    "epoch_ms",
    "epoch_secs",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub line: usize,
    pub message: String,
}

struct CopyFinder {
    findings: Vec<Finding>,
}

impl CopyFinder {
    fn check(&mut self, sig: &syn::Signature) {
        let ident = &sig.ident;
        let name = ident.to_string();
        if sig
            .inputs
            .iter()
            .all(|arg| matches!(arg, syn::FnArg::Receiver(_)))
            && NAMES.contains(&name.as_str())
        {
            self.findings.push(Finding {
                line: ident.span().start().line,
                message: format!("`fn {name}` is a second clock helper; call `er_core::clock`"),
            });
        }
    }
}

impl<'ast> Visit<'ast> for CopyFinder {
    fn visit_item_fn(&mut self, item: &'ast syn::ItemFn) {
        self.check(&item.sig);
        visit::visit_item_fn(self, item);
    }

    fn visit_impl_item_fn(&mut self, item: &'ast syn::ImplItemFn) {
        self.check(&item.sig);
        visit::visit_impl_item_fn(self, item);
    }

    fn visit_trait_item_fn(&mut self, item: &'ast syn::TraitItemFn) {
        self.check(&item.sig);
        visit::visit_trait_item_fn(self, item);
    }
}

/// Findings for one source file. A file that does not parse yields none.
pub fn findings(source: &str) -> Vec<Finding> {
    let Ok(file) = syn::parse_file(source) else {
        return Vec::new();
    };
    let mut finder = CopyFinder {
        findings: Vec::new(),
    };
    finder.visit_file(&file);
    finder.findings
}

/// Turn findings into gate diagnostics; every finding is an error.
pub fn evaluate(findings_by_file: &BTreeMap<String, Vec<Finding>>) -> Vec<Diagnostic> {
    let mut out = Vec::new();
    for (file, findings) in findings_by_file {
        for finding in findings {
            out.push(Diagnostic {
                level: "error".into(),
                code: Some(CODE.into()),
                file: Some(file.clone()),
                line: finding.line,
                column: 1,
                rendered: format!(
                    "error[{CODE}]: {}\n  --> {file}:{}\n\n",
                    finding.message, finding.line
                ),
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_function_with_a_helper_name_is_flagged() {
        for name in NAMES {
            let found = findings(&format!("fn {name}() -> u64 {{ 0 }}"));
            assert_eq!(found.len(), 1, "{name}: {found:?}");
            assert!(found[0].message.contains(name), "{found:?}");
        }
    }

    #[test]
    fn a_public_method_a_nested_fn_and_a_test_helper_are_flagged() {
        for source in [
            "impl Clock { pub fn now_epoch_ms(&self) -> u64 { 0 } }",
            "fn outer() { fn unix_now() -> u64 { 0 } }",
            "#[cfg(test)] mod tests { fn now_ms() -> u64 { 0 } }",
        ] {
            assert_eq!(findings(source).len(), 1, "{source}");
        }
    }

    #[test]
    fn a_caller_a_formatter_and_a_longer_name_are_fine() {
        for source in [
            "fn f() { let _ = er_core::clock::now_epoch_ms(); }",
            "fn chrono_now() -> String { String::new() }",
            "fn now_epoch_secs_or_max() -> u64 { 0 }",
            "fn started_at_ms() -> u64 { 0 }",
            "fn epoch_secs(at: SystemTime) -> u64 { 0 }",
        ] {
            assert!(findings(source).is_empty(), "{source}");
        }
    }
}
