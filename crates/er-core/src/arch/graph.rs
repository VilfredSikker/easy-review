use super::facts::{ArchFacts, Edge, Exception, Part, Target};
use super::glob;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Direction {
    Down,
    Skip,
    Side,
    Up,
}

pub(super) struct PartEdge {
    pub from: String,
    pub to: String,
    pub weight: u64,
    pub kind: &'static str,
    pub on_purpose: bool,
    pub files: BTreeSet<String>,
    pub sites: BTreeMap<String, FileSites>,
}

#[derive(Default)]
pub(super) struct FileSites {
    pub weight: u64,
    pub lines: BTreeSet<u64>,
}

pub(super) struct Reference {
    pub from: String,
    pub to: String,
    pub weight: u64,
    pub direction: Direction,
    pub on_purpose: bool,
    pub answers_a_command: bool,
    pub request: bool,
}

pub(super) struct Node {
    pub layer: usize,
    pub external: bool,
    pub lines: u64,
}

pub(super) struct Graph<'a> {
    pub facts: &'a ArchFacts,
    pub full_ids: HashMap<&'a str, String>,
    pub nodes: BTreeMap<String, Node>,
    pub part_edges: Vec<PartEdge>,
    pub references: Vec<Reference>,
}

#[derive(Default)]
struct Tally {
    weight: u64,
    idle: u64,
    files: BTreeSet<String>,
    sites: BTreeMap<String, FileSites>,
}

pub(super) fn top(id: &str) -> &str {
    id.split('/').next().unwrap_or_default()
}

pub(super) fn under(id: &str, ancestor: &str) -> bool {
    ancestor.is_empty()
        || id
            .strip_prefix(ancestor)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

pub(super) fn external_id(name: &str) -> Option<String> {
    Some(match name {
        "network" => "x-net".to_string(),
        "disk" => "x-disk".to_string(),
        "ipc" => "x-ipc".to_string(),
        _ => {
            if let Some(command) = name.strip_prefix("process:") {
                let safe: String = command
                    .chars()
                    .map(|c| match c {
                        c if c.is_ascii_alphanumeric() || "_.-".contains(c) => c,
                        _ => '_',
                    })
                    .collect();
                format!("x-proc-{safe}")
            } else {
                format!("x-svc-{}", name.strip_prefix("service:")?)
            }
        }
    })
}

fn slug(name: &str) -> String {
    let grouped = name
        .split('/')
        .enumerate()
        .map(
            |(i, segment)| match segment.strip_prefix('(').and_then(|s| s.strip_suffix(')')) {
                Some(inner) if i > 0 && !inner.contains(['(', ')']) => format!("{inner}-group"),
                _ => segment.to_string(),
            },
        )
        .collect::<Vec<_>>()
        .join("/");
    let trimmed = grouped.strip_prefix('(').unwrap_or(&grouped);
    let trimmed = trimmed.strip_suffix(')').unwrap_or(trimmed);
    let out = trimmed
        .split(|c: char| !(c.is_ascii_alphanumeric() || "_.-".contains(c)))
        .filter(|run| !run.is_empty())
        .collect::<Vec<_>>()
        .join("·");
    let out = out.trim_matches('·');
    if out.is_empty() {
        "root".to_string()
    } else {
        out.to_string()
    }
}

pub(super) fn gone(lines: u64, non_functional: u64) -> bool {
    lines > 0 && non_functional >= lines
}

impl<'a> Graph<'a> {
    pub fn new(facts: &'a ArchFacts) -> Self {
        let full_ids: HashMap<&str, String> = facts
            .parts
            .iter()
            .map(|part| (part.id.as_str(), full_id(facts, part)))
            .collect();
        let mut graph = Self {
            facts,
            full_ids,
            nodes: BTreeMap::new(),
            part_edges: Vec::new(),
            references: Vec::new(),
        };
        graph.nodes = graph.build_nodes();
        graph.part_edges = graph.build_part_edges();
        graph.references = graph.build_references();
        graph
    }

    pub fn part(&self, full_id: &str) -> Option<&'a Part> {
        self.facts
            .parts
            .iter()
            .find(|part| self.full_ids.get(part.id.as_str()).map(String::as_str) == Some(full_id))
    }

    pub fn resolve(&self, name: &str) -> String {
        let id = slug(name);
        if let Some(full) = self.full_ids.get(id.as_str()) {
            return full.clone();
        }
        if self.facts.groups.iter().any(|g| g.id == id) {
            return group_path(self.facts, &id);
        }
        id
    }

    pub(super) fn part_of_file(&self, file: usize) -> Option<String> {
        let part = self.facts.files.get(file)?.part.as_str();
        Some(
            self.full_ids
                .get(part)
                .cloned()
                .unwrap_or_else(|| part.to_string()),
        )
    }

    fn build_nodes(&self) -> BTreeMap<String, Node> {
        let mut lines: HashMap<&str, u64> = HashMap::new();
        for file in &self.facts.files {
            if !gone(file.lines, file.non_functional) {
                *lines.entry(file.part.as_str()).or_default() +=
                    file.lines.saturating_sub(file.non_functional);
            }
        }
        let mut nodes: BTreeMap<String, Node> = BTreeMap::new();
        for part in &self.facts.parts {
            let (Some(&size), Some(full)) = (
                lines.get(part.id.as_str()),
                self.full_ids.get(part.id.as_str()),
            ) else {
                continue;
            };
            let id = top(full).to_string();
            let layer = match self.facts.groups.iter().find(|g| g.id == id) {
                Some(group) => self.declared_index(&group.layer).unwrap_or(0),
                None if self.facts.declared_layers.is_empty() => part.inferred_layer,
                None => self.declared_index(&part.layer).unwrap_or(0),
            };
            nodes
                .entry(id)
                .or_insert(Node {
                    layer,
                    external: false,
                    lines: 0,
                })
                .lines += size;
        }
        let outside = match self.facts.declared_layers.len() {
            0 => self.facts.inferred_layers.len().max(1),
            declared => declared,
        };
        for id in &self.facts.externals {
            nodes.insert(
                id.clone(),
                Node {
                    layer: outside,
                    external: true,
                    lines: 0,
                },
            );
        }
        nodes
    }

    fn declared_index(&self, layer: &str) -> Option<usize> {
        self.facts.declared_layers.iter().position(|l| l == layer)
    }

    fn present_ids(&self) -> HashSet<String> {
        let files = self
            .facts
            .files
            .iter()
            .filter(|file| !gone(file.lines, file.non_functional))
            .filter_map(|file| self.full_ids.get(file.part.as_str()).cloned());
        files.chain(self.facts.externals.iter().cloned()).collect()
    }

    fn covers(&self, exception: &Exception, from: &str, to: &str, kind: &str) -> bool {
        let target = external_id(&exception.to).unwrap_or_else(|| self.resolve(&exception.to));
        under(from, &self.resolve(&exception.from))
            && under(to, &target)
            && exception.kind.as_deref().is_none_or(|k| k == kind)
    }

    fn path_exception(&self, edge: &Edge, path: &str, from: &str, to: &str) -> Option<usize> {
        self.facts.exceptions.iter().position(|exception| {
            exception
                .path
                .as_ref()
                .is_some_and(|pattern| glob::matches(pattern, path))
                && self.covers(exception, from, to, edge.kind)
        })
    }

    pub fn on_purpose(&self, edge: &Edge, path: &str, from: &str, to: &str) -> bool {
        self.path_exception(edge, path, from, to).is_some()
            || self.facts.exceptions.iter().any(|exception| {
                exception.path.is_none() && self.covers(exception, from, to, edge.kind)
            })
    }

    fn build_part_edges(&self) -> Vec<PartEdge> {
        type Key = (String, String, &'static str, Option<usize>);
        let mut grouped: BTreeMap<Key, Tally> = BTreeMap::new();
        for edge in &self.facts.edges {
            let (Some(from), Some(file)) = (
                self.part_of_file(edge.from),
                self.facts.files.get(edge.from),
            ) else {
                continue;
            };
            let to = match &edge.to {
                Target::File(i) => self.part_of_file(*i),
                Target::External(id) => Some(id.clone()),
            };
            let Some(to) = to.filter(|to| *to != from) else {
                continue;
            };
            let by_path = self.path_exception(edge, &file.path, &from, &to);
            let tally = grouped.entry((from, to, edge.kind, by_path)).or_default();
            tally.weight += edge.weight;
            if edge.non_functional {
                tally.idle += edge.weight;
            } else {
                tally.files.insert(file.path.clone());
                let sites = tally.sites.entry(file.path.clone()).or_default();
                sites.weight += edge.weight;
                sites.lines.extend(edge.lines.iter().copied());
            }
        }
        let present = self.present_ids();
        grouped
            .into_iter()
            .filter(|((from, to, ..), tally)| {
                tally.weight > tally.idle && present.contains(from) && present.contains(to)
            })
            .map(|((from, to, kind, by_path), tally)| {
                let on_purpose = by_path.is_some()
                    || self.facts.exceptions.iter().any(|exception| {
                        exception.path.is_none() && self.covers(exception, &from, &to, kind)
                    });
                PartEdge {
                    from,
                    to,
                    weight: tally.weight - tally.idle,
                    kind,
                    on_purpose,
                    files: tally.files,
                    sites: tally.sites,
                }
            })
            .collect()
    }

    fn build_references(&self) -> Vec<Reference> {
        let mut grouped: BTreeMap<(&str, &str), Vec<&PartEdge>> = BTreeMap::new();
        for edge in &self.part_edges {
            let (from, to) = (top(&edge.from), top(&edge.to));
            if from != to {
                grouped.entry((from, to)).or_default().push(edge);
            }
        }
        grouped
            .iter()
            .filter_map(|(&(from, to), leaves)| {
                let (a, b) = (self.nodes.get(from)?, self.nodes.get(to)?);
                let direction = match b.layer.checked_sub(a.layer) {
                    None => Direction::Up,
                    Some(0) => Direction::Side,
                    Some(1) => Direction::Down,
                    Some(_) => Direction::Skip,
                };
                let answers_a_command = leaves.iter().all(|l| l.kind == "event")
                    && grouped
                        .get(&(to, from))
                        .is_some_and(|other| other.iter().any(|l| l.kind == "ipc"));
                let loud: Vec<&&PartEdge> = leaves.iter().filter(|l| !l.on_purpose).collect();
                Some(Reference {
                    from: from.to_string(),
                    to: to.to_string(),
                    weight: leaves.iter().map(|l| l.weight).sum(),
                    direction,
                    on_purpose: loud.is_empty() || answers_a_command,
                    answers_a_command,
                    request: direction == Direction::Up
                        && !loud.is_empty()
                        && loud.iter().all(|l| l.kind == "ipc"),
                })
            })
            .collect()
    }
}

fn group_path(facts: &ArchFacts, id: &str) -> String {
    let mut chain = vec![id];
    let mut current = id;
    while let Some(parent) = facts
        .groups
        .iter()
        .find(|g| g.id == current)
        .map(|g| g.parent.as_str())
        .filter(|p| !chain.contains(p) && facts.groups.iter().any(|g| g.id == *p))
    {
        chain.push(parent);
        current = parent;
    }
    chain.reverse();
    chain.join("/")
}

pub(super) fn full_id(facts: &ArchFacts, part: &Part) -> String {
    if facts.groups.iter().any(|g| g.id == part.group) {
        format!("{}/{}", group_path(facts, &part.group), part.id)
    } else {
        part.id.clone()
    }
}
