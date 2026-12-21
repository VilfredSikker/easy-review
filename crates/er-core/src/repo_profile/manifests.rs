use std::collections::BTreeSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ManifestKind {
    Cargo,
    PackageJson,
    Justfile,
    Makefile,
    PyProject,
    GoMod,
    Gemfile,
}

impl ManifestKind {
    pub(super) fn of(name: &str) -> Option<Self> {
        Some(match name {
            "Cargo.toml" => Self::Cargo,
            "package.json" => Self::PackageJson,
            "justfile" | "Justfile" | ".justfile" => Self::Justfile,
            "Makefile" | "makefile" | "GNUmakefile" => Self::Makefile,
            "pyproject.toml" => Self::PyProject,
            "go.mod" => Self::GoMod,
            "Gemfile" => Self::Gemfile,
            _ => return None,
        })
    }
}

#[derive(Debug, Default)]
pub(super) struct Facts {
    pub(super) languages: Vec<&'static str>,
    pub(super) frameworks: Vec<&'static str>,
    pub(super) build: Vec<String>,
    pub(super) test: Vec<String>,
}

pub(super) struct Context<'a> {
    pub(super) present: &'a BTreeSet<&'a str>,
}

const PACKAGE_FRAMEWORKS: &[(&str, &str)] = &[
    ("react", "React"),
    ("next", "Next.js"),
    ("vue", "Vue"),
    ("nuxt", "Nuxt"),
    ("svelte", "Svelte"),
    ("@sveltejs/kit", "SvelteKit"),
    ("@angular/core", "Angular"),
    ("solid-js", "Solid"),
    ("astro", "Astro"),
    ("@remix-run/react", "Remix"),
    ("express", "Express"),
    ("electron", "Electron"),
    ("@tauri-apps/api", "Tauri"),
    ("vite", "Vite"),
    ("tailwindcss", "Tailwind CSS"),
    ("vitest", "Vitest"),
    ("jest", "Jest"),
    ("@playwright/test", "Playwright"),
];

const CARGO_FRAMEWORKS: &[(&str, &str)] = &[
    ("tauri", "Tauri"),
    ("axum", "Axum"),
    ("actix-web", "Actix Web"),
    ("rocket", "Rocket"),
    ("warp", "Warp"),
    ("tokio", "Tokio"),
    ("ratatui", "Ratatui"),
    ("bevy", "Bevy"),
    ("leptos", "Leptos"),
];

const PYTHON_FRAMEWORKS: &[(&str, &str)] = &[
    ("django", "Django"),
    ("flask", "Flask"),
    ("fastapi", "FastAPI"),
    ("pytest", "pytest"),
];

const RUBY_FRAMEWORKS: &[(&str, &str)] = &[("rails", "Rails"), ("rspec", "RSpec")];

const GO_FRAMEWORKS: &[(&str, &str)] = &[
    ("github.com/gin-gonic/gin", "Gin"),
    ("github.com/labstack/echo", "Echo"),
    ("github.com/gofiber/fiber", "Fiber"),
];

const LOCKFILES: &[(&str, &str)] = &[
    ("bun.lock", "bun"),
    ("bun.lockb", "bun"),
    ("pnpm-lock.yaml", "pnpm"),
    ("yarn.lock", "yarn"),
    ("package-lock.json", "npm"),
];

pub(super) const LOCKFILE_NAMES: &[&str] = &[
    "bun.lock",
    "bun.lockb",
    "pnpm-lock.yaml",
    "yarn.lock",
    "package-lock.json",
];

pub(super) fn read(kind: ManifestKind, path: &str, text: &str, cx: &Context<'_>) -> Facts {
    match kind {
        ManifestKind::Cargo => cargo(path, text, cx),
        ManifestKind::PackageJson => package_json(path, text, cx),
        ManifestKind::Justfile => runner_facts(&justfile_recipes(text), "just"),
        ManifestKind::Makefile => runner_facts(&make_targets(text), "make"),
        ManifestKind::PyProject => python(text),
        ManifestKind::GoMod => go_mod(path, text, cx),
        ManifestKind::Gemfile => Facts {
            languages: vec!["Ruby"],
            frameworks: matched(RUBY_FRAMEWORKS, &gem_names(text)),
            ..Facts::default()
        },
    }
}

fn runner_facts(names: &[String], runner: &str) -> Facts {
    Facts {
        build: named_targets(names, "build", runner, false),
        test: named_targets(names, "test", runner, false),
        ..Facts::default()
    }
}

fn dir_of(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(dir, _)| dir)
}

fn ancestors(dir: &str) -> impl Iterator<Item = &str> {
    let mut next = Some(dir);
    std::iter::from_fn(move || {
        let current = next?;
        next = if current.is_empty() {
            None
        } else {
            Some(dir_of(current))
        };
        Some(current)
    })
}

fn joined(dir: &str, name: &str) -> String {
    if dir.is_empty() {
        name.to_string()
    } else {
        format!("{dir}/{name}")
    }
}

fn has_outer(path: &str, name: &str, cx: &Context<'_>) -> bool {
    let dir = dir_of(path);
    !dir.is_empty()
        && ancestors(dir_of(dir)).any(|outer| cx.present.contains(joined(outer, name).as_str()))
}

fn matched(table: &[(&str, &'static str)], names: &BTreeSet<String>) -> Vec<&'static str> {
    table
        .iter()
        .filter(|(key, _)| names.contains(*key))
        .map(|(_, label)| *label)
        .collect()
}

fn cargo(path: &str, text: &str, cx: &Context<'_>) -> Facts {
    let outer = has_outer(path, "Cargo.toml", cx);
    Facts {
        languages: vec!["Rust"],
        frameworks: matched(CARGO_FRAMEWORKS, &cargo_dependencies(text)),
        build: if outer {
            Vec::new()
        } else {
            vec!["cargo build".to_string()]
        },
        test: if outer {
            Vec::new()
        } else {
            vec!["cargo test".to_string()]
        },
    }
}

fn cargo_dependencies(text: &str) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    let mut in_deps = false;
    let mut in_dep_table = false;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            let header = line.trim_start_matches('[');
            let header = header.split(']').next().unwrap_or_default().trim();
            in_deps = header.ends_with("dependencies");
            in_dep_table = false;
            if let Some((_, name)) = header.split_once("dependencies.") {
                names.insert(name.trim_matches(['"', '\'']).to_string());
                in_dep_table = true;
            }
            continue;
        }
        if line.starts_with('#') {
            continue;
        }
        if in_dep_table || in_deps {
            if let Some(renamed) = package_rename(line) {
                names.insert(renamed);
            }
        }
        if !in_deps {
            continue;
        }
        let Some((key, _)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        let key = key.split_once('.').map_or(key, |(head, _)| head);
        let key = key.trim().trim_matches(['"', '\'']);
        if !key.is_empty() {
            names.insert(key.to_string());
        }
    }
    names
}

fn package_rename(line: &str) -> Option<String> {
    let mut rest = line;
    while let Some(at) = rest.find("package") {
        let before = rest.get(..at)?.chars().next_back();
        let after = rest.get(at + "package".len()..)?;
        rest = after;
        if before.is_some_and(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '"')) {
            continue;
        }
        let Some(value) = after.trim_start().strip_prefix('=') else {
            continue;
        };
        if let Some(name) = quoted_strings(value).into_iter().next() {
            return Some(name.to_string());
        }
    }
    None
}

fn string_end(after: &str, quote: char) -> Option<usize> {
    let mut escaped = false;
    for (index, c) in after.char_indices() {
        if escaped {
            escaped = false;
        } else if c == '\\' && quote == '"' {
            escaped = true;
        } else if c == quote {
            return Some(index);
        }
    }
    None
}

fn quoted_strings(line: &str) -> Vec<&str> {
    let mut found = Vec::new();
    let mut rest = line;
    while let Some(open) = rest.find(['"', '\'']) {
        let Some(quote) = rest.get(open..=open).and_then(|q| q.chars().next()) else {
            break;
        };
        let Some(after) = rest.get(open + 1..) else {
            break;
        };
        let Some(close) = string_end(after, quote) else {
            break;
        };
        found.extend(after.get(..close));
        rest = after.get(close + 1..).unwrap_or_default();
    }
    found
}

fn bracket_counts(line: &str) -> (usize, usize) {
    let mut quote: Option<char> = None;
    let mut escaped = false;
    let (mut opened, mut closed) = (0, 0);
    for c in line.chars() {
        match (quote, c) {
            (Some(_), _) if escaped => escaped = false,
            (Some('"'), '\\') => escaped = true,
            (Some(open), c) if c == open => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '[') => opened += 1,
            (None, ']') => closed += 1,
            _ => {}
        }
    }
    (opened, closed)
}

fn multiline_close(text: &str, delimiter: &str) -> Option<usize> {
    let mut escaped = false;
    for (index, c) in text.char_indices() {
        if escaped {
            escaped = false;
        } else if c == '\\' && delimiter.starts_with('"') {
            escaped = true;
        } else if text.get(index..).is_some_and(|t| t.starts_with(delimiter)) {
            return Some(index);
        }
    }
    None
}

fn open_multiline_string(line: &str) -> Option<&'static str> {
    let mut rest = line;
    while let Some(index) = rest.find(['"', '\'', '#']) {
        let tail = rest.get(index..)?;
        if tail.starts_with('#') {
            return None;
        }
        let triple = ["'''", "\"\"\""]
            .into_iter()
            .find(|delimiter| tail.starts_with(delimiter));
        if let Some(delimiter) = triple {
            let body = tail.get(delimiter.len()..)?;
            match multiline_close(body, delimiter) {
                Some(close) => rest = body.get(close + delimiter.len()..)?,
                None => return Some(delimiter),
            }
            continue;
        }
        let quote = tail.chars().next()?;
        let body = tail.get(1..)?;
        let close = string_end(body, quote)?;
        rest = body.get(close + 1..)?;
    }
    None
}

fn package_json(path: &str, text: &str, cx: &Context<'_>) -> Facts {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(text) else {
        return Facts {
            languages: vec!["JavaScript"],
            ..Facts::default()
        };
    };
    let mut deps = BTreeSet::new();
    for section in ["dependencies", "devDependencies", "peerDependencies"] {
        if let Some(map) = value.get(section).and_then(serde_json::Value::as_object) {
            deps.extend(map.keys().cloned());
        }
    }
    let mut languages = vec!["JavaScript"];
    if deps.contains("typescript") {
        languages.push("TypeScript");
    }
    let manager = package_manager(path, &value, cx);
    let scripts: Vec<String> = value
        .get("scripts")
        .and_then(serde_json::Value::as_object)
        .map(|map| map.keys().cloned().collect())
        .unwrap_or_default();
    let run = format!("{manager} run");
    Facts {
        languages,
        frameworks: matched(PACKAGE_FRAMEWORKS, &deps),
        build: named_targets(&scripts, "build", &run, true),
        test: named_targets(&scripts, "test", &run, true),
    }
}

fn package_manager(path: &str, value: &serde_json::Value, cx: &Context<'_>) -> &'static str {
    if let Some(declared) = value
        .get("packageManager")
        .and_then(serde_json::Value::as_str)
    {
        let name = declared.split('@').next().unwrap_or_default();
        if let Some((_, manager)) = LOCKFILES.iter().find(|(_, manager)| *manager == name) {
            return manager;
        }
    }
    for dir in ancestors(dir_of(path)) {
        for (lockfile, manager) in LOCKFILES {
            if cx.present.contains(joined(dir, lockfile).as_str()) {
                return manager;
            }
        }
    }
    "npm"
}

const MAX_TARGET_NAME: usize = 64;

fn safe_target(name: &str, allow_colon: bool) -> bool {
    !name.is_empty()
        && name.len() <= MAX_TARGET_NAME
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || (allow_colon && c == ':'))
}

fn named_targets(names: &[String], wanted: &str, runner: &str, allow_colon: bool) -> Vec<String> {
    names
        .iter()
        .filter(|name| safe_target(name, allow_colon))
        .filter(|name| {
            name.as_str() == wanted
                || name
                    .strip_prefix(wanted)
                    .is_some_and(|rest| rest.starts_with(['-', '_', ':']))
        })
        .map(|name| format!("{runner} {name}"))
        .collect()
}

fn justfile_recipes(text: &str) -> Vec<String> {
    let mut recipes = Vec::new();
    let mut open_string: Option<&str> = None;
    let mut private_next = false;
    for line in text.lines() {
        if let Some(delimiter) = open_string {
            if let Some(close) = multiline_close(line, delimiter) {
                open_string = line
                    .get(close + delimiter.len()..)
                    .and_then(open_multiline_string);
            }
            continue;
        }
        if line.trim_start().starts_with('#') {
            continue;
        }
        open_string = open_multiline_string(line);
        if line.starts_with([' ', '\t']) || line.trim().is_empty() {
            continue;
        }
        if line.starts_with('[') {
            private_next |= line
                .trim()
                .trim_start_matches('[')
                .trim_end_matches(']')
                .split(',')
                .any(|token| token.trim() == "private");
            continue;
        }
        let private = std::mem::take(&mut private_next);
        if line.contains(":=") {
            continue;
        }
        let Some((head, _)) = line.split_once(':') else {
            continue;
        };
        let Some(name) = head.split_whitespace().next() else {
            continue;
        };
        let name = name.trim_start_matches('@');
        if private
            || name.starts_with('_')
            || matches!(name, "set" | "alias" | "import" | "mod" | "export")
        {
            continue;
        }
        if safe_target(name, false) {
            recipes.push(name.to_string());
        }
    }
    recipes
}

fn make_targets(text: &str) -> Vec<String> {
    let mut targets = Vec::new();
    let mut in_define = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if in_define {
            in_define = !trimmed.starts_with("endef");
            continue;
        }
        if !line.starts_with('\t') && (trimmed == "define" || trimmed.starts_with("define ")) {
            in_define = true;
            continue;
        }
        if line.starts_with([' ', '\t', '#', '.']) || line.contains(":=") || line.contains("::") {
            continue;
        }
        let Some((head, _)) = line.split_once(':') else {
            continue;
        };
        if head.contains(['=', '%', '$']) {
            continue;
        }
        targets.extend(
            head.split_whitespace()
                .filter(|name| safe_target(name, false))
                .map(str::to_string),
        );
    }
    targets
}

fn python(text: &str) -> Facts {
    let names = python_names(text);
    let frameworks = matched(PYTHON_FRAMEWORKS, &names);
    Facts {
        languages: vec!["Python"],
        test: if names.contains("pytest") {
            vec!["pytest".to_string()]
        } else {
            Vec::new()
        },
        frameworks,
        ..Facts::default()
    }
}

fn python_names(text: &str) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    let mut section = String::new();
    let mut array_depth = 0usize;
    let mut open_string: Option<&str> = None;
    for line in text.lines().map(str::trim) {
        if let Some(delimiter) = open_string {
            if let Some(close) = multiline_close(line, delimiter) {
                open_string = line
                    .get(close + delimiter.len()..)
                    .and_then(open_multiline_string);
            }
            continue;
        }
        if line.starts_with('#') {
            continue;
        }
        open_string = open_multiline_string(line);
        if array_depth == 0 && line.starts_with('[') {
            section = line
                .trim_start_matches('[')
                .split(']')
                .next()
                .unwrap_or_default()
                .trim()
                .to_string();
            if section == "tool.pytest" || section.starts_with("tool.pytest.") {
                names.insert("pytest".to_string());
            }
            continue;
        }
        let dep_section = section.contains("dependencies") || section == "dependency-groups";
        let key = line
            .split_once('=')
            .map(|(key, _)| key.trim().trim_matches(['"', '\'']));
        let opens_array = array_depth == 0
            && (dep_section || (section == "project" && key == Some("dependencies")));
        if array_depth == 0 && !opens_array {
            continue;
        }
        if dep_section && array_depth == 0 {
            if let Some(key) = key {
                names.insert(leading_name(key));
            }
        }
        let value = if array_depth == 0 {
            line.split_once('=').map_or(line, |(_, value)| value)
        } else {
            line
        };
        for quoted in quoted_strings(value) {
            names.insert(leading_name(quoted));
        }
        let (opened, closed) = bracket_counts(value);
        array_depth = (array_depth + opened).saturating_sub(closed);
    }
    names.remove("");
    names
}

fn leading_name(raw: &str) -> String {
    raw.chars()
        .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        .collect::<String>()
        .to_lowercase()
}

fn gem_names(text: &str) -> BTreeSet<String> {
    text.lines()
        .filter_map(|line| line.trim().strip_prefix("gem "))
        .filter_map(|rest| {
            let rest = rest.trim_start();
            let quote = rest.chars().next().filter(|c| matches!(c, '"' | '\''))?;
            rest.get(1..)?.split(quote).next().map(str::to_string)
        })
        .collect()
}

fn go_mod(path: &str, text: &str, cx: &Context<'_>) -> Facts {
    let modules: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter_map(|line| {
            line.strip_prefix("require ")
                .unwrap_or(line)
                .split_whitespace()
                .next()
        })
        .collect();
    let frameworks = GO_FRAMEWORKS
        .iter()
        .filter(|(key, _)| {
            modules.iter().any(|module| {
                module
                    .strip_prefix(key)
                    .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
            })
        })
        .map(|(_, label)| *label)
        .collect();
    let outer = has_outer(path, "go.mod", cx);
    Facts {
        languages: vec!["Go"],
        frameworks,
        build: if outer {
            Vec::new()
        } else {
            vec!["go build ./...".to_string()]
        },
        test: if outer {
            Vec::new()
        } else {
            vec!["go test ./...".to_string()]
        },
    }
}
