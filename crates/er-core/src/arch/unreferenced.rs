use super::facts::{SourceFile, Target};
use super::graph::Graph;
use std::collections::{BTreeMap, HashMap, HashSet};

const CONVENTION_FOLDERS: [&str; 10] = [
    "routes",
    "pages",
    "plugins",
    "migrations",
    "commands",
    "middleware",
    "jobs",
    "locales",
    "seed",
    "seeds",
];
const CONVENTION_NAMES: [&str; 9] = [
    "page",
    "layout",
    "route",
    "loading",
    "error",
    "not-found",
    "template",
    "default",
    "middleware",
];
const CONVENTION_ENTRIES: [&str; 2] = ["index", "main"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnreferencedFile {
    pub path: String,
    pub part: String,
    pub lines: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnreferencedFolder {
    pub folder: String,
    pub files: Vec<UnreferencedFile>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Unreferenced {
    pub dead: Vec<UnreferencedFolder>,
    pub check_first: Vec<UnreferencedFolder>,
}

fn folder_of(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(folder, _)| folder)
}

fn named_by_convention(path: &str) -> bool {
    let in_folder = folder_of(path)
        .split('/')
        .any(|s| CONVENTION_FOLDERS.contains(&s.to_ascii_lowercase().as_str()));
    let name = path
        .rsplit('/')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    in_folder
        || name.starts_with(['+', '_'])
        || name.split_once('.').is_some_and(|(stem, _)| {
            CONVENTION_NAMES.contains(&stem) || CONVENTION_ENTRIES.contains(&stem)
        })
}

pub(super) fn find(graph: &Graph) -> Unreferenced {
    let facts = graph.facts;
    let Some(entries) = &facts.entries else {
        return Unreferenced::default();
    };
    let entries: HashSet<usize> = entries.iter().copied().collect();
    let listed = |file: &SourceFile| graph.full_ids.contains_key(file.part.as_str());
    let present =
        |file: &SourceFile| listed(file) && !(file.lines > 0 && file.non_functional >= file.lines);
    let used: HashSet<usize> = facts
        .edges
        .iter()
        .filter(|edge| edge.weight > 0 && facts.files.get(edge.from).is_some_and(listed))
        .filter_map(|edge| match edge.to {
            Target::File(to) if to != edge.from => Some(to),
            _ => None,
        })
        .collect();
    let kept = |i: &usize| entries.contains(i) || used.contains(i);
    let live: HashSet<&str> = facts
        .files
        .iter()
        .enumerate()
        .filter(|(i, file)| present(file) && kept(i))
        .map(|(_, file)| folder_of(&file.path))
        .collect();
    let unused: Vec<&SourceFile> = facts
        .files
        .iter()
        .enumerate()
        .filter(|(i, file)| {
            present(file)
                && !kept(i)
                && !file.language.is_empty()
                && file.language != "rust"
                && file.lines > file.non_functional
        })
        .map(|(_, file)| file)
        .collect();
    let mut per_folder: HashMap<&str, usize> = HashMap::new();
    for file in &unused {
        *per_folder.entry(folder_of(&file.path)).or_default() += 1;
    }
    let (check_first, dead): (Vec<&SourceFile>, Vec<&SourceFile>) =
        unused.into_iter().partition(|file| {
            let folder = folder_of(&file.path);
            !live.contains(folder)
                || per_folder.get(folder).is_some_and(|&n| n >= 2)
                || named_by_convention(&file.path)
        });
    Unreferenced {
        dead: by_folder(graph, &dead),
        check_first: by_folder(graph, &check_first),
    }
}

fn by_folder(graph: &Graph, files: &[&SourceFile]) -> Vec<UnreferencedFolder> {
    let mut folders: BTreeMap<&str, Vec<UnreferencedFile>> = BTreeMap::new();
    for file in files {
        folders
            .entry(folder_of(&file.path))
            .or_default()
            .push(UnreferencedFile {
                path: file.path.clone(),
                part: graph.resolve(&file.part),
                lines: file.lines.saturating_sub(file.non_functional),
            });
    }
    folders
        .into_iter()
        .map(|(folder, mut files)| {
            files.sort_by(|a, b| a.path.cmp(&b.path));
            UnreferencedFolder {
                folder: folder.to_string(),
                files,
            }
        })
        .collect()
}
