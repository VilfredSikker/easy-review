use std::collections::BTreeMap;

use syn::spanned::Spanned;
use syn::visit::{self, Visit};
use syn::{ExprPath, Item};

use crate::attrs::{is_test_item, item_attrs};
use crate::diagnostics::Diagnostic;

pub const CODE: &str = "er::disk_access";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub line: usize,
    pub message: String,
}

struct FsFinder {
    findings: Vec<Finding>,
}

impl<'ast> Visit<'ast> for FsFinder {
    fn visit_item(&mut self, item: &'ast Item) {
        if item_attrs(item).is_some_and(is_test_item) {
            return;
        }
        visit::visit_item(self, item);
    }

    fn visit_expr_path(&mut self, path: &'ast ExprPath) {
        if let Some(found) = fs_path(path) {
            self.findings.push(Finding {
                line: path.span().start().line,
                message: format!("`{found}` reaches the filesystem directly"),
            });
        }
        visit::visit_expr_path(self, path);
    }
}

fn fs_path(path: &ExprPath) -> Option<String> {
    let segments: Vec<String> = path
        .path
        .segments
        .iter()
        .map(|s| s.ident.to_string())
        .collect();
    let root = segments.first()?;
    let rooted = match root.as_str() {
        "std" => segments.get(1).is_some_and(|s| s == "fs") && segments.len() >= 3,
        "fs" | "File" | "OpenOptions" => segments.len() >= 2,
        _ => false,
    };
    rooted.then(|| segments.join("::"))
}

pub fn findings(source: &str) -> Vec<Finding> {
    let Ok(file) = syn::parse_file(source) else {
        return Vec::new();
    };
    let mut finder = FsFinder {
        findings: Vec::new(),
    };
    finder.visit_file(&file);
    finder.findings
}

pub fn evaluate(
    findings_by_file: &BTreeMap<String, Vec<Finding>>,
    allow: &[String],
    code: &str,
) -> Vec<Diagnostic> {
    let mut out = Vec::new();
    for (file, findings) in findings_by_file {
        if allow.iter().any(|entry| entry == file) {
            continue;
        }
        for finding in findings {
            let message = format!(
                "{} in a file off the disk allow-list: go through `er_store`, or a module that already reaches the disk",
                finding.message
            );
            out.push(error(file, finding.line, code, &message));
        }
    }
    for entry in allow {
        let found = findings_by_file
            .get(entry)
            .is_some_and(|findings| !findings.is_empty());
        if !found {
            out.push(error(
                entry,
                1,
                code,
                &format!("stale allow-list entry: remove {entry}"),
            ));
        }
    }
    out
}

fn error(file: &str, line: usize, code: &str, message: &str) -> Diagnostic {
    Diagnostic {
        level: "error".into(),
        code: Some(code.into()),
        file: Some(file.into()),
        line,
        column: 1,
        rendered: format!("error[{code}]: {message}\n  --> {file}:{line}\n\n"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LISTED: &str = "crates/er-store/src/atomic.rs";
    const UNLISTED: &str = "crates/er-service/src/runs.rs";
    const WRITE: &str = "fn f() { std::fs::write(\"x\", \"y\").unwrap(); }";

    fn by_file(entries: &[(&str, &str)]) -> BTreeMap<String, Vec<Finding>> {
        let mut map = BTreeMap::new();
        for (file, source) in entries {
            let found = findings(source);
            if !found.is_empty() {
                map.insert(file.to_string(), found);
            }
        }
        map
    }

    #[test]
    fn std_fs_call_in_a_file_off_the_list_fails() {
        let map = by_file(&[(UNLISTED, WRITE)]);
        let diags = evaluate(&map, &[], CODE);
        assert_eq!(diags.len(), 1);
        assert_eq!(diags[0].level, "error");
        assert_eq!(diags[0].code.as_deref(), Some(CODE));
        assert_eq!(diags[0].file.as_deref(), Some(UNLISTED));
        assert!(diags[0].rendered.contains("`std::fs::write`"), "{diags:?}");
    }

    #[test]
    fn std_fs_call_in_a_listed_file_passes() {
        let map = by_file(&[(LISTED, WRITE)]);
        assert!(evaluate(&map, &[LISTED.to_string()], CODE).is_empty());
    }

    #[test]
    fn a_listed_file_with_no_findings_is_stale() {
        let diags = evaluate(&BTreeMap::new(), &[LISTED.to_string()], CODE);
        assert_eq!(diags.len(), 1, "{diags:?}");
        assert_eq!(diags[0].file.as_deref(), Some(LISTED));
        assert!(
            diags[0].rendered.contains("stale allow-list entry"),
            "{diags:?}"
        );
    }

    #[test]
    fn a_listed_file_that_does_not_exist_is_stale() {
        let missing = "crates/er-service/src/diagram_upload.rs";
        let map = by_file(&[(LISTED, WRITE)]);
        let diags = evaluate(&map, &[LISTED.to_string(), missing.to_string()], CODE);
        assert_eq!(diags.len(), 1, "{diags:?}");
        assert_eq!(diags[0].file.as_deref(), Some(missing));
    }

    #[test]
    fn fs_call_in_a_cfg_test_module_is_ignored() {
        for source in [
            "#[cfg(test)] mod tests { fn f() { std::fs::write(\"x\", \"y\"); } }",
            "#[cfg(test)] fn f() { std::fs::read_to_string(\"x\"); }",
            "#[test] fn f() { std::fs::write(\"x\", \"y\"); }",
        ] {
            assert!(findings(source).is_empty(), "{source}");
        }
    }

    #[test]
    fn a_test_support_module_is_production_code() {
        let source = "#[cfg(any(test, feature = \"test-support\"))] fn f() { std::fs::write(\"x\", \"y\"); }";
        assert_eq!(findings(source).len(), 1);
    }

    #[test]
    fn a_use_fs_import_does_not_hide_the_call() {
        let source = "use std::fs;\nfn f() { fs::write(\"x\", \"y\").unwrap(); }";
        let found = findings(source);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].line, 2);
    }

    #[test]
    fn file_and_open_options_calls_are_flagged() {
        for source in [
            "fn f() { let _ = File::open(\"x\"); }",
            "fn f() { let _ = OpenOptions::new().write(true).open(\"x\"); }",
        ] {
            assert_eq!(findings(source).len(), 1, "{source}");
        }
    }

    #[test]
    fn a_plain_path_or_use_statement_is_not_flagged() {
        for source in [
            "use std::fs;",
            "use std::fs::write;",
            "fn f(path: &str) { let _ = path; }",
        ] {
            assert!(findings(source).is_empty(), "{source}");
        }
    }
}
