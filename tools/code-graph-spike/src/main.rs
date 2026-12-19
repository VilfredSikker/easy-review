use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use tree_sitter::{Language, Node, Parser};

#[derive(Clone, Copy, PartialEq)]
enum Lang {
    Rust,
    Ts,
    Tsx,
}

impl Lang {
    fn from_path(p: &Path) -> Option<Lang> {
        match p.extension()?.to_str()? {
            "rs" => Some(Lang::Rust),
            "ts" => Some(Lang::Ts),
            "tsx" => Some(Lang::Tsx),
            _ => None,
        }
    }

    fn language(self) -> Language {
        match self {
            Lang::Rust => tree_sitter_rust::LANGUAGE.into(),
            Lang::Ts => tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
            Lang::Tsx => tree_sitter_typescript::LANGUAGE_TSX.into(),
        }
    }
}

#[derive(Debug, Clone)]
struct Def {
    name: String,
    kind: String,
    file: String,
    line: usize,
}

#[derive(Debug, Clone)]
struct Ref {
    name: String,
    file: String,
    line: usize,
}

fn text<'a>(node: Node<'a>, source: &'a [u8]) -> Option<&'a str> {
    node.utf8_text(source).ok()
}

fn is_def_kind(kind: &str, lang: Lang) -> bool {
    match lang {
        Lang::Rust => matches!(
            kind,
            "function_item" | "struct_item" | "enum_item" | "trait_item" | "type_item"
        ),
        Lang::Ts | Lang::Tsx => matches!(
            kind,
            "function_declaration"
                | "generator_function_declaration"
                | "class_declaration"
                | "method_definition"
                | "interface_declaration"
        ),
    }
}

fn last_named_text<'a>(node: Node<'a>, source: &'a [u8]) -> Option<&'a str> {
    let n = node.named_child_count();
    if n == 0 {
        return None;
    }
    node.named_child(n - 1).and_then(|c| text(c, source))
}

fn call_target_name<'a>(node: Node<'a>, source: &'a [u8]) -> Option<&'a str> {
    match node.kind() {
        "identifier" => text(node, source),
        "scoped_identifier" | "field_expression" | "member_expression" => {
            last_named_text(node, source)
        }
        "call_expression" => node
            .child_by_field_name("function")
            .and_then(|f| call_target_name(f, source)),
        _ => None,
    }
}

fn walk<'a>(
    node: Node<'a>,
    source: &'a [u8],
    lang: Lang,
    file: &str,
    defs: &mut Vec<Def>,
    refs: &mut Vec<Ref>,
) {
    let kind = node.kind();
    if is_def_kind(kind, lang) {
        if let Some(name) = node.child_by_field_name("name").and_then(|n| text(n, source)) {
            defs.push(Def {
                name: name.to_string(),
                kind: kind.to_string(),
                file: file.to_string(),
                line: node.start_position().row + 1,
            });
        }
    }
    if kind == "call_expression" {
        if let Some(target) = node
            .child_by_field_name("function")
            .and_then(|f| call_target_name(f, source))
        {
            refs.push(Ref {
                name: target.to_string(),
                file: file.to_string(),
                line: node.start_position().row + 1,
            });
        }
    }
    for i in 0..node.named_child_count() {
        if let Some(child) = node.named_child(i) {
            walk(child, source, lang, file, defs, refs);
        }
    }
}

fn visit(dir: &Path, f: &mut impl FnMut(&Path)) {
    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(_) => return,
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if matches!(name, "target" | "node_modules" | ".git" | "dist") {
                continue;
            }
            visit(&p, f);
        } else {
            f(&p);
        }
    }
}

fn main() {
    let root = std::env::args()
        .nth(1)
        .expect("usage: code-graph-spike <repo-root>");
    let root_path = Path::new(&root);

    let mut defs: Vec<Def> = Vec::new();
    let mut refs: Vec<Ref> = Vec::new();
    let mut files = 0usize;

    visit(root_path, &mut |p| {
        let lang = match Lang::from_path(p) {
            Some(l) => l,
            None => return,
        };
        let src = match fs::read(p) {
            Ok(s) => s,
            Err(_) => return,
        };
        let text_str = match std::str::from_utf8(&src) {
            Ok(s) => s,
            Err(_) => return,
        };
        let mut parser = Parser::new();
        if parser.set_language(&lang.language()).is_err() {
            return;
        }
        let tree = match parser.parse(text_str, None) {
            Some(t) => t,
            None => return,
        };
        let rel = p
            .strip_prefix(root_path)
            .unwrap_or(p)
            .to_string_lossy()
            .to_string();
        files += 1;
        walk(
            tree.root_node(),
            text_str.as_bytes(),
            lang,
            &rel,
            &mut defs,
            &mut refs,
        );
    });

    let mut by_name: BTreeMap<&str, Vec<&Def>> = BTreeMap::new();
    for d in &defs {
        by_name.entry(d.name.as_str()).or_default().push(d);
    }

    println!("files indexed: {files}");
    println!("defs: {}  refs: {}", defs.len(), refs.len());
    println!();

    let mut emitted = 0usize;
    for (name, ds) in &by_name {
        if ds.len() != 1 {
            continue;
        }
        let d = ds[0];
        let mut callers: Vec<&Ref> = refs
            .iter()
            .filter(|r| r.name == *name && r.file != d.file)
            .collect();
        if callers.is_empty() {
            continue;
        }
        emitted += 1;
        println!("{} ({}, {}:{})", name, d.kind, d.file, d.line);
        callers.sort_by_key(|r| (&r.file, r.line));
        for c in callers {
            println!("    {}:{}", c.file, c.line);
        }
    }
    println!();
    println!("{} uniquely-named defs with out-of-file callers", emitted);
}
