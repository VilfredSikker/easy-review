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
        ManifestKind::Justfile => Facts {
            build: named_targets(&justfile_recipes(text), "build", "just"),
            test: named_targets(&justfile_recipes(text), "test", "just"),
            ..Facts::default()
        },
        ManifestKind::Makefile => Facts {
            build: named_targets(&make_targets(text), "build", "make"),
            test: named_targets(&make_targets(text), "test", "make"),
            ..Facts::default()
        },
        ManifestKind::PyProject => python(text),
        ManifestKind::GoMod => go_mod(path, text, cx),
        ManifestKind::Gemfile => Facts {
            languages: vec!["Ruby"],
            frameworks: matched(RUBY_FRAMEWORKS, &gem_names(text)),
            ..Facts::default()
        },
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
    for line in text.lines().map(str::trim) {
        if let Some(header) = line.strip_prefix('[') {
            let header = header.trim_start_matches('[').trim_end_matches(']').trim();
            in_deps = header.ends_with("dependencies");
            if let Some(name) = header
                .split_once("dependencies.")
                .map(|(_, name)| name.trim_matches('"'))
            {
                names.insert(name.to_string());
            }
            continue;
        }
        if !in_deps || line.starts_with('#') {
            continue;
        }
        let Some((key, _)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        let key = key.split_once('.').map_or(key, |(head, _)| head);
        let key = key.trim().trim_matches('"');
        if !key.is_empty() {
            names.insert(key.to_string());
        }
    }
    names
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
        build: named_targets(&scripts, "build", &run),
        test: named_targets(&scripts, "test", &run),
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

fn named_targets(names: &[String], wanted: &str, runner: &str) -> Vec<String> {
    names
        .iter()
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
    for line in text.lines() {
        if line.starts_with([' ', '\t', '#', '[']) || line.contains(":=") {
            continue;
        }
        let Some((head, _)) = line.split_once(':') else {
            continue;
        };
        let Some(name) = head.split_whitespace().next() else {
            continue;
        };
        let name = name.trim_start_matches('@');
        if matches!(name, "set" | "alias" | "import" | "mod" | "export") || name.starts_with('_') {
            continue;
        }
        if name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
            && !name.is_empty()
        {
            recipes.push(name.to_string());
        }
    }
    recipes
}

fn make_targets(text: &str) -> Vec<String> {
    let mut targets = Vec::new();
    for line in text.lines() {
        if line.starts_with([' ', '\t', '#', '.']) || line.contains(":=") || line.contains("::") {
            continue;
        }
        let Some((head, _)) = line.split_once(':') else {
            continue;
        };
        if head.contains(['=', '%', '$']) {
            continue;
        }
        targets.extend(head.split_whitespace().map(str::to_string));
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
    let mut in_deps = false;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            in_deps = line.contains("dependencies");
            continue;
        }
        for quoted in line.split('"').skip(1).step_by(2) {
            names.insert(leading_name(quoted));
        }
        if in_deps {
            if let Some((key, _)) = line.split_once('=') {
                names.insert(leading_name(key.trim()));
            }
        }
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
