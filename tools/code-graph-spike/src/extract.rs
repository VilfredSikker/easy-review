use std::fs;
use std::path::Path;
use tree_sitter::{Language, Node, Parser};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    Rust,
    Ts,
    Tsx,
}

impl Lang {
    pub fn from_path(p: &Path) -> Option<Lang> {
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
pub struct Def {
    pub name: String,
    pub kind: String,
    pub file: String,
    pub line: usize, // 1-based start line of the def node
}

#[derive(Debug, Clone)]
pub struct Ref {
    pub name: String,
    pub file: String,
    pub line: usize,
}

pub struct Extraction {
    pub defs: Vec<Def>,
    pub refs: Vec<Ref>,
    pub files: usize,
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

pub fn extract(root: &Path) -> Extraction {
    let mut defs: Vec<Def> = Vec::new();
    let mut refs: Vec<Ref> = Vec::new();
    let mut files = 0usize;

    visit(root, &mut |p| {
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
            .strip_prefix(root)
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

    Extraction { defs, refs, files }
}
