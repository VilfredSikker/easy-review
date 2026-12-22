use std::collections::BTreeMap;

use proc_macro2::{Delimiter, TokenStream, TokenTree};
use syn::spanned::Spanned;
use syn::visit::{self, Visit};
use syn::{ExprMethodCall, ExprPath, Item, ItemUse, Macro, UseTree};

use crate::attrs::{is_test_item, item_attrs};
use crate::diagnostics::Diagnostic;

pub const CODE: &str = "er::disk_access";

const MODULES: &[&[&str]] = &[&["std", "fs"], &["tokio", "fs"], &["fs_err"]];
const BARE_ROOTS: &[&str] = &["fs", "File", "OpenOptions", "DirBuilder"];
const PATH_TYPES: &[&str] = &["Path", "PathBuf"];
const PATH_METHODS: &[&str] = &[
    "canonicalize",
    "exists",
    "is_dir",
    "is_file",
    "is_symlink",
    "metadata",
    "read_dir",
    "read_link",
    "symlink_metadata",
    "try_exists",
];

type Aliases = BTreeMap<String, Vec<String>>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub line: usize,
    pub message: String,
}

#[derive(Default)]
struct Imports {
    aliases: Aliases,
    globs: Vec<Finding>,
}

impl Imports {
    fn collect(&mut self, tree: &UseTree, prefix: &mut Vec<String>) {
        match tree {
            UseTree::Path(path) => {
                prefix.push(path.ident.to_string());
                self.collect(&path.tree, prefix);
                prefix.pop();
            }
            UseTree::Name(name) => self.bind(&name.ident, &name.ident, prefix),
            UseTree::Rename(rename) => self.bind(&rename.ident, &rename.rename, prefix),
            UseTree::Glob(glob) => {
                if in_fs_module(prefix) {
                    self.globs.push(finding(
                        glob.span().start().line,
                        &format!("{}::*", prefix.join("::")),
                    ));
                }
            }
            UseTree::Group(group) => {
                for item in &group.items {
                    self.collect(item, prefix);
                }
            }
        }
    }

    fn bind(&mut self, name: &syn::Ident, local: &syn::Ident, prefix: &[String]) {
        let mut full = prefix.to_vec();
        if name != "self" {
            full.push(name.to_string());
        }
        let local = if local == "self" {
            full.last().cloned().unwrap_or_default()
        } else {
            local.to_string()
        };
        if in_fs_module(&full) {
            self.aliases.insert(local, full);
        }
    }
}

impl<'ast> Visit<'ast> for Imports {
    fn visit_item(&mut self, item: &'ast Item) {
        if !item_attrs(item).is_some_and(is_test_item) {
            visit::visit_item(self, item);
        }
    }

    fn visit_item_use(&mut self, item: &'ast ItemUse) {
        self.collect(&item.tree, &mut Vec::new());
    }
}

struct FsFinder<'a> {
    aliases: &'a Aliases,
    findings: Vec<Finding>,
}

impl FsFinder<'_> {
    fn scan_tokens(&mut self, tokens: TokenStream) {
        let tokens: Vec<TokenTree> = tokens.into_iter().collect();
        let mut at = 0;
        while at < tokens.len() {
            match &tokens[at] {
                TokenTree::Group(group) => self.scan_tokens(group.stream()),
                TokenTree::Ident(ident) => {
                    let line = ident.span().start().line;
                    let after_dot = at > 0 && is_punct(tokens.get(at - 1), '.');
                    let (segments, last) = path_at(&tokens, at);
                    let call = call_arguments(tokens.get(last + 1));
                    if after_dot {
                        let name = ident.to_string();
                        if last == at && call.is_some_and(|args| args.is_empty()) {
                            self.method(&name, line);
                        }
                    } else if segments.len() > 1 || call.is_some() {
                        self.path(&segments, line);
                    }
                    at = last;
                }
                _ => {}
            }
            at += 1;
        }
    }

    fn path(&mut self, segments: &[String], line: usize) {
        if let Some(found) = fs_path(segments, self.aliases) {
            self.findings.push(finding(line, &found));
        }
    }

    fn method(&mut self, name: &str, line: usize) {
        if PATH_METHODS.contains(&name) {
            self.findings.push(finding(line, &format!(".{name}()")));
        }
    }
}

impl<'ast> Visit<'ast> for FsFinder<'_> {
    fn visit_item(&mut self, item: &'ast Item) {
        if item_attrs(item).is_some_and(is_test_item) {
            return;
        }
        visit::visit_item(self, item);
    }

    fn visit_expr_path(&mut self, path: &'ast ExprPath) {
        let segments: Vec<String> = path
            .path
            .segments
            .iter()
            .map(|s| s.ident.to_string())
            .collect();
        self.path(&segments, path.span().start().line);
        visit::visit_expr_path(self, path);
    }

    fn visit_expr_method_call(&mut self, call: &'ast ExprMethodCall) {
        if call.args.is_empty() {
            self.method(&call.method.to_string(), call.method.span().start().line);
        }
        visit::visit_expr_method_call(self, call);
    }

    fn visit_macro(&mut self, mac: &'ast Macro) {
        self.scan_tokens(mac.tokens.clone());
        visit::visit_macro(self, mac);
    }
}

fn finding(line: usize, found: &str) -> Finding {
    Finding {
        line,
        message: format!("`{found}` reaches the filesystem directly"),
    }
}

fn is_punct(token: Option<&TokenTree>, wanted: char) -> bool {
    matches!(token, Some(TokenTree::Punct(punct)) if punct.as_char() == wanted)
}

fn call_arguments(token: Option<&TokenTree>) -> Option<TokenStream> {
    match token {
        Some(TokenTree::Group(group)) if group.delimiter() == Delimiter::Parenthesis => {
            Some(group.stream())
        }
        _ => None,
    }
}

fn path_at(tokens: &[TokenTree], at: usize) -> (Vec<String>, usize) {
    let mut segments = Vec::new();
    let mut last = at;
    while let Some(TokenTree::Ident(ident)) = tokens.get(last) {
        segments.push(ident.to_string());
        let more = is_punct(tokens.get(last + 1), ':')
            && is_punct(tokens.get(last + 2), ':')
            && matches!(tokens.get(last + 3), Some(TokenTree::Ident(_)));
        if !more {
            break;
        }
        last += 3;
    }
    (segments, last)
}

fn in_fs_module(segments: &[String]) -> bool {
    MODULES.iter().any(|module| {
        segments.len() >= module.len() && segments.iter().zip(*module).all(|(a, b)| a == b)
    })
}

fn fs_path(segments: &[String], aliases: &Aliases) -> Option<String> {
    let root = segments.first()?;
    if let Some(imported) = aliases.get(root) {
        let full = [imported.as_slice(), &segments[1..]].concat();
        let is_module = MODULES.iter().any(|module| full == *module);
        return (!is_module).then(|| full.join("::"));
    }
    let direct = MODULES
        .iter()
        .any(|module| segments.len() > module.len() && in_fs_module(segments));
    let bare = segments.len() >= 2 && BARE_ROOTS.contains(&root.as_str());
    let on_path = segments.len() >= 2
        && PATH_TYPES.contains(&segments[segments.len() - 2].as_str())
        && PATH_METHODS.contains(&segments[segments.len() - 1].as_str());
    (direct || bare || on_path).then(|| segments.join("::"))
}

pub fn findings(source: &str) -> Vec<Finding> {
    let Ok(file) = syn::parse_file(source) else {
        return Vec::new();
    };
    let mut imports = Imports::default();
    imports.visit_file(&file);
    let mut finder = FsFinder {
        aliases: &imports.aliases,
        findings: imports.globs,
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

    #[test]
    fn a_renamed_import_is_followed() {
        for (source, named) in [
            (
                "use std::fs as f; fn g() { f::write(\"x\", \"y\"); }",
                "`std::fs::write`",
            ),
            (
                "use std::{fs::{self as f}}; fn g() { f::read(\"x\"); }",
                "`std::fs::read`",
            ),
            (
                "use std::fs::write as w; fn g() { w(\"x\", \"y\"); }",
                "`std::fs::write`",
            ),
            (
                "use std::fs::read; fn g() { read(\"x\"); }",
                "`std::fs::read`",
            ),
            (
                "use std::fs::File as F; fn g() { F::open(\"x\"); }",
                "`std::fs::File::open`",
            ),
            (
                "fn g() { use std::fs as f; f::read(\"x\"); }",
                "`std::fs::read`",
            ),
        ] {
            let found = findings(source);
            assert_eq!(found.len(), 1, "{source}: {found:?}");
            assert!(found[0].message.contains(named), "{source}: {found:?}");
        }
    }

    #[test]
    fn other_filesystem_modules_are_flagged() {
        for source in [
            "async fn g() { tokio::fs::read(\"x\").await; }",
            "use tokio::fs as t; async fn g() { t::read(\"x\").await; }",
            "fn g() { fs_err::read(\"x\"); }",
            "use fs_err as disk; fn g() { disk::read(\"x\"); }",
            "use std::fs::*;",
        ] {
            assert_eq!(findings(source).len(), 1, "{source}");
        }
    }

    #[test]
    fn path_methods_that_ask_the_disk_are_flagged() {
        for source in [
            "fn g(p: &Path) -> bool { p.exists() }",
            "fn g(p: &Path) { for _ in p.join(\"x\").read_dir() {} }",
            "fn g(p: &Path) { let _ = p.metadata(); }",
            "fn g(p: &Path) -> bool { Path::exists(p) }",
            "fn g(p: &Path) -> bool { p.ancestors().any(std::path::Path::is_dir) }",
        ] {
            assert_eq!(findings(source).len(), 1, "{source}");
        }
        for source in [
            "fn g(ids: &Ids) -> bool { ids.exists(\"x\") }",
            "fn g(entry: &Entry) -> bool { entry.exists }",
        ] {
            assert!(findings(source).is_empty(), "{source}");
        }
    }

    #[test]
    fn calls_inside_macro_arguments_are_flagged() {
        for source in [
            "fn g() { println!(\"{}\", std::fs::read_to_string(\"x\").unwrap()); }",
            "use std::fs::read as r; fn g() { dbg!(r(\"x\")); }",
            "fn g(p: &Path) { assert!(p.join(\"x\").exists()); }",
        ] {
            assert_eq!(findings(source).len(), 1, "{source}");
        }
        for source in [
            "use std::fs::write; fn g() { println!(\"{}\", write!(s, \"x\")); }",
            "fn g(e: &E) { println!(\"{}\", e.exists); }",
            "#[cfg(test)] mod tests { use std::fs::write; } fn g() { write(\"x\"); }",
        ] {
            assert!(findings(source).is_empty(), "{source}");
        }
    }
}
