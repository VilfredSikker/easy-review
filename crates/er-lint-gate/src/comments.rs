//! ADR 0076

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use anyhow::Context;

use crate::ratchet::{Baseline, Count};

pub const CODE: &str = "comment";

pub const BUDGET_FILE: &str = "comment-budget.json";

const ROOTS: &[&str] = &[
    "crates",
    "desktop-ui",
    "scripts",
    "npm",
    "tools",
    "tests",
    "install.sh",
    ".github",
    "action.yml",
    "Cargo.toml",
    "justfile",
];

const SKIP_DIRS: &[&str] = &[
    ".git",
    "node_modules",
    "target",
    "dist",
    "fixtures",
    "generated",
    "storybook-static",
    "test-results",
    ".svelte-kit",
];

const SCRIPT_DIRECTIVES: &[&str] = &[
    "eslint-disable",
    "eslint-enable",
    "@ts-expect-error",
    "@ts-ignore",
    "@ts-nocheck",
    "@ts-check",
    "prettier-ignore",
    "svelte-ignore",
    "@vite-ignore",
    "global ",
    "globals ",
    "c8 ignore",
    "istanbul ignore",
    "biome-ignore",
    "# sourceMappingURL",
    "<reference ",
    "@type ",
    "@type {",
    "@satisfies",
    "@typedef",
    "@import",
];

const CSS_DIRECTIVES: &[&str] = &["prettier-ignore", "biome-ignore", "# sourceMappingURL"];

const SHELL_DIRECTIVES: &[&str] = &["shellcheck "];

const PYTHON_DIRECTIVES: &[&str] = &["noqa", "type: ignore"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    Rust,
    Script,
    Svelte,
    Css,
    Shell,
    Python,
    Html,
    Yaml,
    Toml,
    Just,
}

impl Lang {
    pub fn from_path(path: &Path) -> Option<Self> {
        if path.file_name()?.to_str()?.eq_ignore_ascii_case("justfile") {
            return Some(Self::Just);
        }
        match path.extension()?.to_str()? {
            "rs" => Some(Self::Rust),
            "ts" | "mts" | "cts" | "js" | "mjs" | "cjs" => Some(Self::Script),
            "svelte" => Some(Self::Svelte),
            "html" => Some(Self::Html),
            "css" => Some(Self::Css),
            "sh" | "bash" => Some(Self::Shell),
            "py" => Some(Self::Python),
            "yml" | "yaml" => Some(Self::Yaml),
            "toml" => Some(Self::Toml),
            _ => None,
        }
    }

    fn directives(self) -> &'static [&'static str] {
        match self {
            Self::Script | Self::Svelte | Self::Html => SCRIPT_DIRECTIVES,
            Self::Css => CSS_DIRECTIVES,
            Self::Shell | Self::Yaml | Self::Just => SHELL_DIRECTIVES,
            Self::Python => PYTHON_DIRECTIVES,
            Self::Rust | Self::Toml => &[],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Comment {
    pub start_line: usize,
    pub end_line: usize,
    pub own_line: bool,
    pub text: String,
}

pub fn comments(source: &str, lang: Lang) -> Vec<Comment> {
    match lang {
        Lang::Shell | Lang::Just => hash_comments(source, HashDialect::Shell),
        Lang::Yaml => hash_comments(source, HashDialect::Yaml),
        Lang::Python | Lang::Toml => hash_comments(source, HashDialect::Python),
        Lang::Rust | Lang::Script | Lang::Svelte | Lang::Html | Lang::Css => {
            let mut lexer = Lexer::new(source);
            match lang {
                Lang::Rust => lexer.rust(),
                Lang::Script => lexer.script(false),
                Lang::Svelte | Lang::Html => lexer.svelte(),
                _ => lexer.css(),
            }
            lexer.comments
        }
    }
}

pub fn counted_lines(source: &str, lang: Lang) -> BTreeSet<usize> {
    let found = comments(source, lang);
    let mut lines = BTreeSet::new();
    let mut safety_until = 0;
    for comment in &found {
        let text = directive_text(&comment.text);
        let continues_safety = comment.own_line && comment.start_line == safety_until + 1;
        if text.starts_with("SAFETY:") || (continues_safety && safety_until > 0) {
            safety_until = comment.end_line;
            continue;
        }
        safety_until = 0;
        if is_exempt(&comment.text, lang) {
            continue;
        }
        lines.extend(comment.start_line..=comment.end_line);
    }
    lines
}

pub fn is_exempt(text: &str, lang: Lang) -> bool {
    let text = directive_text(text);
    lang.directives().iter().any(|d| text.starts_with(d))
        || is_adr_pointer(text)
        || (lang == Lang::Yaml && is_pin_note(text))
}

fn is_pin_note(text: &str) -> bool {
    let version = text.strip_prefix('v').unwrap_or(text);
    version.starts_with(|c: char| c.is_ascii_digit())
        && version.chars().all(|c| c.is_ascii_digit() || c == '.')
}

fn directive_text(text: &str) -> &str {
    text.trim_start_matches(['/', '*', '!', ' ', '\t', '\n'])
        .trim_end()
}

pub fn is_adr_pointer(text: &str) -> bool {
    let Some(rest) = text.strip_prefix("ADR ") else {
        return false;
    };
    let rest = rest.strip_suffix('.').unwrap_or(rest);
    rest.split(',').all(|n| {
        let n = n.trim();
        n.len() == 4 && n.chars().all(|c| c.is_ascii_digit())
    })
}

struct Lexer {
    chars: Vec<char>,
    pos: usize,
    end: usize,
    line: usize,
    line_has_code: bool,
    comments: Vec<Comment>,
}

impl Lexer {
    fn new(source: &str) -> Self {
        let chars: Vec<char> = source.chars().collect();
        let end = chars.len();
        Self {
            chars,
            pos: 0,
            end,
            line: 1,
            line_has_code: false,
            comments: Vec::new(),
        }
    }

    fn peek(&self, n: usize) -> Option<char> {
        let at = self.pos + n;
        if at < self.end {
            self.chars.get(at).copied()
        } else {
            None
        }
    }

    fn at(&self, s: &str) -> bool {
        s.chars().enumerate().all(|(i, c)| self.peek(i) == Some(c))
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.peek(0)?;
        self.pos += 1;
        if c == '\n' {
            self.line += 1;
            self.line_has_code = false;
        } else if !c.is_whitespace() {
            self.line_has_code = true;
        }
        Some(c)
    }

    fn bump_n(&mut self, n: usize) {
        for _ in 0..n {
            self.bump();
        }
    }

    fn line_comment(&mut self, marker: usize) {
        let start_line = self.line;
        let own_line = !self.line_has_code;
        self.bump_n(marker);
        let mut text = String::new();
        while let Some(c) = self.peek(0) {
            if c == '\n' {
                break;
            }
            text.push(c);
            self.pos += 1;
        }
        self.push(start_line, own_line, text);
    }

    fn block_comment(&mut self, open: &str, close: &str, nested: bool) {
        let start_line = self.line;
        let own_line = !self.line_has_code;
        self.bump_n(open.chars().count());
        let mut depth = 1;
        let mut text = String::new();
        while self.peek(0).is_some() {
            if nested && self.at(open) {
                depth += 1;
            } else if self.at(close) {
                depth -= 1;
                if depth == 0 {
                    self.bump_n(close.chars().count());
                    break;
                }
            }
            if let Some(c) = self.bump() {
                text.push(c);
            }
        }
        let has_code = self.line_has_code;
        self.push(start_line, own_line, text);
        self.line_has_code = has_code;
    }

    fn push(&mut self, start_line: usize, own_line: bool, text: String) {
        self.comments.push(Comment {
            start_line,
            end_line: self.line,
            own_line,
            text,
        });
    }

    fn quoted(&mut self, quote: char, stop_at_newline: bool) {
        self.bump();
        while let Some(c) = self.peek(0) {
            if c == '\\' {
                self.bump_n(2);
            } else if c == quote {
                self.bump();
                return;
            } else if c == '\n' && stop_at_newline {
                return;
            } else {
                self.bump();
            }
        }
    }

    fn rust(&mut self) {
        while let Some(c) = self.peek(0) {
            if self.at("//") {
                self.line_comment(2);
            } else if self.at("/*") {
                self.block_comment("/*", "*/", true);
            } else if c == '"' {
                self.quoted('"', false);
            } else if c == '\'' {
                self.rust_quote();
            } else if c.is_alphanumeric() || c == '_' {
                self.rust_ident();
            } else {
                self.bump();
            }
        }
    }

    fn rust_quote(&mut self) {
        if self.peek(1) == Some('\\') {
            self.quoted('\'', true);
        } else if self.peek(2) == Some('\'') {
            self.bump_n(3);
        } else {
            self.bump();
        }
    }

    fn rust_ident(&mut self) {
        let mut ident = String::new();
        while let Some(c) = self.peek(0) {
            if !(c.is_alphanumeric() || c == '_') {
                break;
            }
            ident.push(c);
            self.bump();
        }
        let raw = matches!(ident.as_str(), "r" | "br" | "cr");
        let plain = matches!(ident.as_str(), "b" | "c");
        if raw && matches!(self.peek(0), Some('"' | '#')) {
            self.rust_raw_string();
        } else if plain && self.peek(0) == Some('"') {
            self.quoted('"', false);
        } else if ident == "b" && self.peek(0) == Some('\'') {
            self.rust_quote();
        }
    }

    fn rust_raw_string(&mut self) {
        let mut hashes = 0;
        while self.peek(hashes) == Some('#') {
            hashes += 1;
        }
        if self.peek(hashes) != Some('"') {
            return;
        }
        self.bump_n(hashes + 1);
        let close: String = std::iter::once('"')
            .chain(std::iter::repeat_n('#', hashes))
            .collect();
        while self.peek(0).is_some() {
            if self.at(&close) {
                self.bump_n(hashes + 1);
                return;
            }
            self.bump();
        }
    }

    fn script(&mut self, in_template: bool) {
        let mut depth = 0usize;
        let mut regex_ok = true;
        while let Some(c) = self.peek(0) {
            if self.at("//") {
                self.line_comment(2);
                continue;
            }
            if self.at("/*") {
                self.block_comment("/*", "*/", false);
                continue;
            }
            match c {
                '"' | '\'' => {
                    self.quoted(c, true);
                    regex_ok = false;
                }
                '`' => {
                    self.template();
                    regex_ok = false;
                }
                '/' if regex_ok => {
                    self.regex();
                    regex_ok = false;
                }
                '{' => {
                    depth += 1;
                    self.bump();
                    regex_ok = true;
                }
                '}' => {
                    if in_template && depth == 0 {
                        self.bump();
                        return;
                    }
                    depth = depth.saturating_sub(1);
                    self.bump();
                    regex_ok = true;
                }
                _ if c.is_alphanumeric() || c == '_' || c == '$' => {
                    let word = self.word();
                    regex_ok = matches!(
                        word.as_str(),
                        "return"
                            | "typeof"
                            | "case"
                            | "do"
                            | "else"
                            | "in"
                            | "of"
                            | "new"
                            | "delete"
                            | "void"
                            | "throw"
                            | "yield"
                            | "await"
                            | "instanceof"
                    );
                }
                _ if c.is_whitespace() => {
                    self.bump();
                }
                ')' | ']' => {
                    self.bump();
                    regex_ok = false;
                }
                _ => {
                    self.bump();
                    regex_ok = true;
                }
            }
        }
    }

    fn word(&mut self) -> String {
        let mut word = String::new();
        while let Some(c) = self.peek(0) {
            if !(c.is_alphanumeric() || c == '_' || c == '$') {
                break;
            }
            word.push(c);
            self.bump();
        }
        word
    }

    fn template(&mut self) {
        self.bump();
        while let Some(c) = self.peek(0) {
            if c == '\\' {
                self.bump_n(2);
            } else if c == '`' {
                self.bump();
                return;
            } else if self.at("${") {
                self.bump_n(2);
                self.script(true);
            } else {
                self.bump();
            }
        }
    }

    fn regex(&mut self) {
        self.bump();
        let mut in_class = false;
        while let Some(c) = self.peek(0) {
            match c {
                '\\' => self.bump_n(2),
                '[' => {
                    in_class = true;
                    self.bump();
                }
                ']' => {
                    in_class = false;
                    self.bump();
                }
                '/' if !in_class => {
                    self.bump();
                    return;
                }
                '\n' => return,
                _ => {
                    self.bump();
                }
            }
        }
    }

    fn css(&mut self) {
        while let Some(c) = self.peek(0) {
            if self.at("/*") {
                self.block_comment("/*", "*/", false);
            } else if c == '"' || c == '\'' {
                self.quoted(c, true);
            } else {
                self.bump();
            }
        }
    }

    fn svelte(&mut self) {
        while self.peek(0).is_some() {
            if self.at("<!--") {
                self.block_comment("<!--", "-->", false);
            } else if self.at("<script") {
                self.embedded("</script", Self::script_top);
            } else if self.at("<style") {
                self.embedded("</style", Self::css);
            } else {
                self.bump();
            }
        }
    }

    fn script_top(&mut self) {
        self.script(false);
    }

    fn embedded(&mut self, close: &str, lex: fn(&mut Self)) {
        while let Some(c) = self.bump() {
            if c == '>' {
                break;
            }
        }
        let outer_end = self.end;
        let close: Vec<char> = close.chars().collect();
        let body_end = (self.pos..outer_end)
            .find(|&i| self.chars.get(i..i + close.len()) == Some(close.as_slice()))
            .unwrap_or(outer_end);
        self.end = body_end;
        lex(self);
        while self.pos < body_end {
            self.bump();
        }
        self.end = outer_end;
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum HashDialect {
    Shell,
    Yaml,
    Python,
}

fn hash_comments(source: &str, dialect: HashDialect) -> Vec<Comment> {
    let python = dialect == HashDialect::Python;
    let mut out = Vec::new();
    let mut quote: Option<&str> = None;
    let mut heredoc: Option<(String, bool)> = None;
    for (index, line) in source.lines().enumerate() {
        let number = index + 1;
        if number == 1 && line.starts_with("#!") {
            continue;
        }
        if let Some((delim, strip)) = &heredoc {
            let candidate = if *strip { line.trim_start() } else { line };
            if candidate == delim {
                heredoc = None;
            }
            continue;
        }
        let chars: Vec<char> = line.chars().collect();
        let mut i = 0;
        let mut arithmetic = 0usize;
        let mut pending_heredoc = None;
        while let Some(&c) = chars.get(i) {
            if let Some(q) = quote {
                let q_chars: Vec<char> = q.chars().collect();
                if c == '\\' && q != "'" {
                    i += 2;
                    continue;
                }
                if chars.get(i..i + q_chars.len()) == Some(q_chars.as_slice()) {
                    quote = None;
                    i += q_chars.len();
                    continue;
                }
                i += 1;
                continue;
            }
            match c {
                '\\' => i += 2,
                '(' if !python && chars.get(i + 1) == Some(&'(') => {
                    arithmetic += 1;
                    i += 2;
                }
                ')' if arithmetic > 0 && chars.get(i + 1) == Some(&')') => {
                    arithmetic -= 1;
                    i += 2;
                }
                '#' => {
                    let prev = if i == 0 {
                        None
                    } else {
                        chars.get(i - 1).copied()
                    };
                    let starts_word =
                        python || prev.is_none_or(|p| p.is_whitespace() || ";|&(".contains(p));
                    if starts_word {
                        let text: String = chars.get(i + 1..).unwrap_or_default().iter().collect();
                        let own_line = chars
                            .get(..i)
                            .unwrap_or_default()
                            .iter()
                            .all(|c| c.is_whitespace());
                        out.push(Comment {
                            start_line: number,
                            end_line: number,
                            own_line,
                            text,
                        });
                        break;
                    }
                    i += 1;
                }
                '"' | '\''
                    if dialect == HashDialect::Yaml
                        && i > 0
                        && chars.get(i - 1).is_some_and(|p| p.is_alphanumeric()) =>
                {
                    i += 1;
                }
                '"' | '\'' => {
                    let triple =
                        python && chars.get(i + 1) == Some(&c) && chars.get(i + 2) == Some(&c);
                    quote = Some(match (c, triple) {
                        ('"', true) => "\"\"\"",
                        ('\'', true) => "'''",
                        ('"', false) => "\"",
                        _ => "'",
                    });
                    i += if triple { 3 } else { 1 };
                }
                '<' if !python
                    && arithmetic == 0
                    && chars.get(i + 1) == Some(&'<')
                    && chars.get(i + 2) != Some(&'<') =>
                {
                    let rest: String = chars.get(i + 2..).unwrap_or_default().iter().collect();
                    let strip = rest.starts_with('-');
                    let rest = rest.trim_start_matches('-').trim_start();
                    let opens_word = rest
                        .chars()
                        .next()
                        .is_some_and(|c| c.is_alphabetic() || "_'\"\\".contains(c));
                    let delim: String = rest
                        .trim_start_matches(['\'', '"', '\\'])
                        .chars()
                        .take_while(|c| c.is_alphanumeric() || *c == '_')
                        .collect();
                    if opens_word && !delim.is_empty() {
                        pending_heredoc = Some((delim, strip));
                    }
                    i += 2;
                }
                _ => i += 1,
            }
        }
        if pending_heredoc.is_some() {
            heredoc = pending_heredoc;
        }
    }
    out
}

pub fn source_files(root: &Path) -> anyhow::Result<Vec<PathBuf>> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) -> anyhow::Result<()> {
        for entry in std::fs::read_dir(dir)? {
            let path = entry?.path();
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if path.is_dir() {
                if !SKIP_DIRS.contains(&name) {
                    walk(&path, out)?;
                }
            } else if Lang::from_path(&path).is_some() {
                out.push(path);
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    for top in ROOTS {
        let path = root.join(top);
        if path.is_dir() {
            walk(&path, &mut out)?;
        } else if path.is_file() {
            out.push(path);
        }
    }
    out.sort();
    Ok(out)
}

pub type FileLines = Vec<(String, BTreeSet<usize>)>;

pub fn count(root: &Path) -> anyhow::Result<(Baseline, FileLines)> {
    let mut counts = Baseline::new();
    let mut lines = Vec::new();
    for path in source_files(root)? {
        let Some(lang) = Lang::from_path(&path) else {
            continue;
        };
        let bytes = match std::fs::read(&path) {
            Ok(bytes) => bytes,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => continue,
            Err(err) => return Err(err).with_context(|| format!("reading {}", path.display())),
        };
        let found = counted_lines(&String::from_utf8_lossy(&bytes), lang);
        if found.is_empty() {
            continue;
        }
        let rel = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        counts
            .entry(rel.clone())
            .or_default()
            .insert(CODE.to_string(), Count { count: found.len() });
        lines.push((rel, found));
    }
    Ok((counts, lines))
}
