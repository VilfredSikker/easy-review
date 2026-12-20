use super::manifests::{self, Context, ManifestKind, LOCKFILE_NAMES};
use super::{
    InstructionFile, InstructionKind, ProfileCommand, RepoProfile, MAX_COMMANDS, MAX_DEPTH,
    MAX_FILE_BYTES, MAX_INSTRUCTION_FILES, MAX_MANIFESTS,
};
use std::collections::{BTreeMap, BTreeSet};

const SKIPPED_DIRS: &[&str] = &[
    ".git",
    "target",
    "node_modules",
    "vendor",
    ".venv",
    "venv",
    "dist",
    "__pycache__",
];

const MARKERS: &[(&str, &str)] = &[
    ("tsconfig.json", "TypeScript"),
    ("deno.json", "TypeScript"),
    ("requirements.txt", "Python"),
    ("setup.py", "Python"),
    ("pom.xml", "Java"),
    ("build.gradle", "Java"),
    ("build.gradle.kts", "Kotlin"),
    ("composer.json", "PHP"),
    ("mix.exs", "Elixir"),
    ("Package.swift", "Swift"),
    ("CMakeLists.txt", "C++"),
    ("pubspec.yaml", "Dart"),
];

const MARKER_EXTENSIONS: &[(&str, &str)] = &[(".csproj", "C#")];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProfileFile {
    Manifest(ManifestKind),
    Marker,
    Instruction(InstructionKind),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScanPlan {
    pub manifests: Vec<(String, ManifestKind)>,
    pub instructions: Vec<(String, InstructionKind)>,
    pub present: BTreeSet<String>,
}

pub fn classify(path: &str) -> Option<ProfileFile> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() > MAX_DEPTH || parts.iter().any(|part| part.is_empty()) {
        return None;
    }
    let (name, dirs) = parts.split_last()?;
    if dirs.iter().any(|dir| SKIPPED_DIRS.contains(dir)) {
        return None;
    }
    if let Some(kind) = instruction_kind(path, name) {
        return Some(ProfileFile::Instruction(kind));
    }
    if let Some(kind) = ManifestKind::of(name) {
        return Some(ProfileFile::Manifest(kind));
    }
    if marker_language(name).is_some() || LOCKFILE_NAMES.contains(name) {
        return Some(ProfileFile::Marker);
    }
    None
}

fn instruction_kind(path: &str, name: &str) -> Option<InstructionKind> {
    Some(match name {
        "REVIEW.md" => InstructionKind::Review,
        "CLAUDE.md" => InstructionKind::Claude,
        "AGENTS.md" => InstructionKind::Agents,
        "CONTEXT.md" => InstructionKind::Context,
        ".cursorrules" => InstructionKind::CursorRule,
        _ if path.starts_with("docs/adr/") && is_adr_name(name) => InstructionKind::Adr,
        _ if path.starts_with(".cursor/rules/") || path.contains("/.cursor/rules/") => {
            InstructionKind::CursorRule
        }
        _ => return None,
    })
}

fn is_adr_name(name: &str) -> bool {
    name.strip_suffix(".md").is_some_and(|stem| {
        let stem = stem.to_lowercase();
        stem != "readme" && stem != "template" && stem != "0000-template"
    })
}

fn marker_language(name: &str) -> Option<&'static str> {
    MARKERS
        .iter()
        .find(|(marker, _)| *marker == name)
        .or_else(|| {
            MARKER_EXTENSIONS
                .iter()
                .find(|(ext, _)| name.len() > ext.len() && name.ends_with(ext))
        })
        .map(|(_, language)| *language)
}

fn depth_then_path(path: &str) -> (usize, &str) {
    (path.matches('/').count(), path)
}

pub fn plan_scan<'a>(files: impl IntoIterator<Item = (&'a str, u64)>) -> ScanPlan {
    let mut plan = ScanPlan::default();
    let mut files: Vec<(&str, u64)> = files.into_iter().collect();
    files.sort_by(|a, b| depth_then_path(a.0).cmp(&depth_then_path(b.0)));
    for (path, size) in files {
        let Some(kind) = classify(path) else {
            continue;
        };
        plan.present.insert(path.to_string());
        if size > MAX_FILE_BYTES {
            continue;
        }
        match kind {
            ProfileFile::Manifest(kind) if plan.manifests.len() < MAX_MANIFESTS => {
                plan.manifests.push((path.to_string(), kind));
            }
            ProfileFile::Instruction(kind) if plan.instructions.len() < MAX_INSTRUCTION_FILES => {
                plan.instructions.push((path.to_string(), kind));
            }
            _ => {}
        }
    }
    plan
}

pub fn assemble(
    repo: String,
    plan: &ScanPlan,
    manifest_texts: &BTreeMap<String, String>,
    mut instruction_files: Vec<InstructionFile>,
) -> RepoProfile {
    let present: BTreeSet<&str> = plan.present.iter().map(String::as_str).collect();
    let cx = Context { present: &present };
    let mut languages: BTreeSet<&str> = present
        .iter()
        .filter_map(|path| marker_language(path.rsplit('/').next().unwrap_or(path)))
        .collect();
    let mut frameworks = BTreeSet::new();
    let mut build_commands = Vec::new();
    let mut test_commands = Vec::new();
    for (path, kind) in &plan.manifests {
        let Some(text) = manifest_texts.get(path) else {
            continue;
        };
        let facts = manifests::read(*kind, path, text, &cx);
        languages.extend(facts.languages);
        frameworks.extend(facts.frameworks);
        push_commands(&mut build_commands, facts.build, path);
        push_commands(&mut test_commands, facts.test, path);
    }
    instruction_files.sort_by(|a, b| a.path.cmp(&b.path));
    instruction_files.dedup_by(|a, b| a.path == b.path);
    RepoProfile {
        repo,
        languages: languages.into_iter().map(str::to_string).collect(),
        frameworks: frameworks.into_iter().map(str::to_string).collect(),
        build_commands,
        test_commands,
        instruction_files,
        extra: serde_json::Map::new(),
    }
}

fn push_commands(into: &mut Vec<ProfileCommand>, commands: Vec<String>, source: &str) {
    for command in commands {
        if into.len() >= MAX_COMMANDS {
            return;
        }
        let next = ProfileCommand::new(command, source);
        if !into.iter().any(|held| held.same(&next)) {
            into.push(next);
        }
    }
}
