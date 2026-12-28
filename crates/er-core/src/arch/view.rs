use super::facts::{ArchFacts, Part, Target};
use super::graph::{full_id, top, Direction, FileSites, Graph, Reference};
use std::collections::{BTreeMap, BTreeSet};

pub const MAX_SITES: usize = 5;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PartView {
    pub id: String,
    pub name: String,
    pub layer: String,
    pub rank: usize,
    pub files: u64,
    pub paths: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Site {
    pub path: String,
    pub line: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct PartLink {
    pub from: String,
    pub to: String,
    pub references: u64,
    pub direction: Option<Direction>,
    pub allowed: bool,
    pub sites: Vec<Site>,
}

impl PartLink {
    #[must_use]
    pub fn bare(from: &str, to: &str, references: u64) -> Self {
        Self {
            from: from.to_string(),
            to: to.to_string(),
            references,
            direction: None,
            allowed: false,
            sites: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PrChange {
    pub merge_base: String,
    pub touched: Vec<String>,
    pub importing: Vec<String>,
    pub new_links: Vec<PartLink>,
    pub new_bypasses: Vec<PartLink>,
    pub changed: BTreeMap<String, Vec<String>>,
}

#[must_use]
pub fn parts(facts: &ArchFacts) -> Vec<PartView> {
    parts_of(facts, &Graph::new(facts))
}

fn parts_of(facts: &ArchFacts, graph: &Graph) -> Vec<PartView> {
    let mut files: BTreeMap<&str, u64> = BTreeMap::new();
    for file in &facts.files {
        *files.entry(file.part.as_str()).or_default() += 1;
    }
    let mut parts: Vec<PartView> = facts
        .parts
        .iter()
        .map(|part| {
            let (rank, layer) = layer_of(facts, graph, part);
            PartView {
                id: graph
                    .full_ids
                    .get(part.id.as_str())
                    .cloned()
                    .unwrap_or_else(|| part.id.clone()),
                name: Some(part.name.clone())
                    .filter(|name| !name.is_empty())
                    .unwrap_or_else(|| part.id.clone()),
                layer,
                rank,
                files: files.get(part.id.as_str()).copied().unwrap_or(0),
                paths: part.paths.clone(),
            }
        })
        .collect();
    parts.sort_by(|a, b| a.rank.cmp(&b.rank).then_with(|| a.id.cmp(&b.id)));
    parts
}

fn layer_of(facts: &ArchFacts, graph: &Graph, part: &Part) -> (usize, String) {
    let declared = |layer: &str| {
        facts
            .declared_layers
            .iter()
            .position(|l| l == layer)
            .unwrap_or(0)
    };
    let full = graph
        .full_ids
        .get(part.id.as_str())
        .map_or(part.id.as_str(), String::as_str);
    if let Some(group) = facts.groups.iter().find(|g| g.id == top(full)) {
        return (declared(&group.layer), group.layer.clone());
    }
    if facts.declared_layers.is_empty() {
        let rank = part.inferred_layer;
        let name = facts
            .inferred_layers
            .get(rank)
            .cloned()
            .unwrap_or_else(|| format!("Layer {}", rank + 1));
        return (rank, name);
    }
    (declared(&part.layer), part.layer.clone())
}

#[must_use]
pub fn part_paths(facts: &ArchFacts) -> BTreeMap<String, Vec<String>> {
    facts
        .parts
        .iter()
        .map(|part| (full_id(facts, part), part.paths.clone()))
        .collect()
}

#[must_use]
pub fn links(facts: &ArchFacts) -> Vec<PartLink> {
    links_of(&Graph::new(facts))
}

#[derive(Default)]
struct Grouped<'a> {
    references: u64,
    loud: bool,
    sites: BTreeMap<&'a str, (u64, BTreeSet<u64>)>,
}

fn links_of(graph: &Graph) -> Vec<PartLink> {
    let mut grouped: BTreeMap<(&str, &str), Grouped> = BTreeMap::new();
    for edge in &graph.part_edges {
        let held = grouped.entry((&edge.from, &edge.to)).or_default();
        held.references += edge.weight;
        held.loud |= !edge.on_purpose;
        for (path, FileSites { weight, lines }) in &edge.sites {
            let site = held.sites.entry(path).or_default();
            site.0 += weight;
            site.1.extend(lines.iter().copied());
        }
    }
    let references: BTreeMap<(&str, &str), &Reference> = graph
        .references
        .iter()
        .map(|r| ((r.from.as_str(), r.to.as_str()), r))
        .collect();
    grouped
        .into_iter()
        .map(|((from, to), held)| {
            let reference = references.get(&(top(from), top(to))).copied();
            PartLink {
                from: from.to_string(),
                to: to.to_string(),
                references: held.references,
                direction: reference.map(|r| r.direction),
                allowed: !held.loud || reference.is_some_and(|r| r.answers_a_command || r.request),
                sites: capped_sites(held.sites),
            }
        })
        .collect()
}

pub(super) fn capped_sites(files: BTreeMap<&str, (u64, BTreeSet<u64>)>) -> Vec<Site> {
    let mut files: Vec<(&str, u64, Vec<u64>)> = files
        .into_iter()
        .map(|(path, (weight, lines))| (path, weight, lines.into_iter().collect()))
        .collect();
    files.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
    let deepest = files.iter().map(|file| file.2.len()).max().unwrap_or(0);
    (0..deepest)
        .flat_map(|round| {
            files.iter().filter_map(move |(path, _, lines)| {
                lines.get(round).map(|&line| Site {
                    path: (*path).to_string(),
                    line,
                })
            })
        })
        .take(MAX_SITES)
        .collect()
}

pub(super) fn dependents(links: &[PartLink], touched: &BTreeSet<String>) -> BTreeSet<String> {
    let mut reached: BTreeSet<String> = BTreeSet::new();
    let mut frontier: Vec<&str> = touched.iter().map(String::as_str).collect();
    while let Some(part) = frontier.pop() {
        for link in links.iter().filter(|link| link.to == part) {
            if !touched.contains(&link.from) && reached.insert(link.from.clone()) {
                frontier.push(&link.from);
            }
        }
    }
    reached
}

#[must_use]
pub fn pr_change(facts: &ArchFacts) -> Option<PrChange> {
    let change = facts.change.as_ref()?;
    let graph = Graph::new(facts);
    let mut changed: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for file in &change.files {
        let part = match file.file {
            Some(i) => graph.part_of_file(i),
            None => facts.owner_of(&file.path).map(|id| {
                graph
                    .full_ids
                    .get(id)
                    .cloned()
                    .unwrap_or_else(|| id.to_string())
            }),
        };
        if let Some(part) = part {
            changed.entry(part).or_default().push(file.path.clone());
        }
    }
    for paths in changed.values_mut() {
        paths.sort();
        paths.dedup();
    }
    let touched: BTreeSet<String> = changed.keys().cloned().collect();
    let links = links_of(&graph);
    let importing = dependents(&links, &touched);
    let mut delta: BTreeMap<(String, String), i64> = BTreeMap::new();
    for dep in change.deps.iter().filter(|dep| !dep.non_functional) {
        let Some(from) = graph.part_of_file(dep.from) else {
            continue;
        };
        let to = match &dep.to {
            Target::File(i) => graph.part_of_file(*i),
            Target::External(id) => Some(id.clone()),
        };
        if let Some(to) = to.filter(|to| *to != from) {
            *delta.entry((from, to)).or_default() += dep.delta;
        }
    }
    let new_links: Vec<PartLink> = links
        .into_iter()
        .filter(|link| {
            delta
                .get(&(link.from.clone(), link.to.clone()))
                .is_some_and(|&added| {
                    added > 0 && added >= i64::try_from(link.references).unwrap_or(i64::MAX)
                })
        })
        .collect();
    let new_bypasses = super::findings(facts)
        .port_bypasses
        .into_iter()
        .filter_map(|bypass| {
            new_links
                .iter()
                .find(|link| link.from == bypass.from && link.to == bypass.to)
                .cloned()
        })
        .collect();
    Some(PrChange {
        merge_base: change.merge_base.clone(),
        touched: touched.into_iter().collect(),
        importing: importing.into_iter().collect(),
        new_links,
        new_bypasses,
        changed,
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TouchedPart {
    pub part: PartView,
    pub paths: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PathParts {
    pub touched: Vec<TouchedPart>,
    pub importing: Vec<PartView>,
    pub unowned: usize,
}

#[must_use]
pub fn parts_for_paths(facts: &ArchFacts, paths: &[String]) -> PathParts {
    let graph = Graph::new(facts);
    let file_index: BTreeMap<&str, usize> = facts
        .files
        .iter()
        .enumerate()
        .map(|(i, file)| (file.path.as_str(), i))
        .collect();
    let mut owned: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut unowned = 0;
    for path in paths {
        let part = match file_index.get(path.as_str()) {
            Some(&i) => graph.part_of_file(i),
            None => facts.owner_of(path).map(|id| {
                graph
                    .full_ids
                    .get(id)
                    .cloned()
                    .unwrap_or_else(|| id.to_string())
            }),
        };
        match part {
            Some(part) => owned.entry(part).or_default().push(path.clone()),
            None => unowned += 1,
        }
    }
    let views: BTreeMap<String, PartView> = parts_of(facts, &graph)
        .into_iter()
        .map(|view| (view.id.clone(), view))
        .collect();
    let touched_ids: BTreeSet<String> = owned
        .keys()
        .filter(|id| views.contains_key(*id))
        .cloned()
        .collect();
    let mut touched: Vec<TouchedPart> = owned
        .into_iter()
        .filter_map(|(id, mut paths)| {
            paths.sort();
            paths.dedup();
            views.get(&id).map(|part| TouchedPart {
                part: part.clone(),
                paths,
            })
        })
        .collect();
    touched.sort_by(|a, b| {
        b.paths
            .len()
            .cmp(&a.paths.len())
            .then_with(|| a.part.rank.cmp(&b.part.rank))
            .then_with(|| a.part.id.cmp(&b.part.id))
    });
    let mut importing: Vec<PartView> = dependents(&links_of(&graph), &touched_ids)
        .into_iter()
        .filter_map(|id| views.get(&id).cloned())
        .collect();
    importing.sort_by(|a, b| a.rank.cmp(&b.rank).then_with(|| a.id.cmp(&b.id)));
    PathParts {
        touched,
        importing,
        unowned,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeclaredPort {
    pub system: String,
    pub part: String,
}

#[must_use]
pub fn declared_ports(facts: &ArchFacts) -> Vec<DeclaredPort> {
    let graph = Graph::new(facts);
    let mut ports: Vec<DeclaredPort> = facts
        .ports
        .iter()
        .map(|(name, owner)| DeclaredPort {
            system: super::graph::external_id(name).unwrap_or_else(|| name.clone()),
            part: graph.resolve(owner),
        })
        .collect();
    ports.sort_by(|a, b| a.system.cmp(&b.system).then_with(|| a.part.cmp(&b.part)));
    ports.dedup();
    ports
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutsideSystem {
    pub id: String,
    pub name: String,
}

#[must_use]
pub fn outside_systems(facts: &ArchFacts) -> Vec<OutsideSystem> {
    let mut systems: Vec<OutsideSystem> = facts
        .external_names
        .iter()
        .map(|(id, name)| OutsideSystem {
            id: id.clone(),
            name: name.clone(),
        })
        .collect();
    systems.sort_by(|a, b| a.id.cmp(&b.id));
    systems.dedup_by(|a, b| a.id == b.id);
    systems
}

#[must_use]
pub fn layers_declared(facts: &ArchFacts) -> bool {
    !facts.declared_layers.is_empty()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileHit {
    pub path: String,
    pub part: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FileHits {
    pub files: Vec<FileHit>,
    pub more: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct IndexedFile {
    path: String,
    lower: String,
    name_at: usize,
    part: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FileIndex {
    files: Vec<IndexedFile>,
}

impl FileIndex {
    #[must_use]
    pub fn new(facts: &ArchFacts) -> Self {
        let graph = Graph::new(facts);
        let files = facts
            .files
            .iter()
            .enumerate()
            .filter(|(_, file)| !file.path.is_empty() && !file.part.is_empty())
            .filter_map(|(i, file)| {
                let lower = file.path.to_lowercase();
                Some(IndexedFile {
                    path: file.path.clone(),
                    name_at: lower.rfind('/').map_or(0, |slash| slash + 1),
                    lower,
                    part: graph.part_of_file(i)?,
                })
            })
            .collect();
        Self { files }
    }

    #[must_use]
    pub fn find(&self, query: &str, limit: usize) -> FileHits {
        let needle = query.trim().to_lowercase();
        if needle.is_empty() || limit == 0 {
            return FileHits::default();
        }
        let mut found: Vec<(u8, usize, &str, usize)> = self
            .files
            .iter()
            .enumerate()
            .filter_map(|(i, file)| {
                let at = file.lower.find(&needle)?;
                let rank = match at.cmp(&file.name_at) {
                    std::cmp::Ordering::Equal => 0,
                    std::cmp::Ordering::Greater => 1,
                    std::cmp::Ordering::Less => 2,
                };
                Some((rank, file.path.len(), file.path.as_str(), i))
            })
            .collect();
        found.sort_unstable();
        let more = found.len() > limit;
        FileHits {
            files: found
                .into_iter()
                .take(limit)
                .map(|(.., i)| FileHit {
                    path: self.files[i].path.clone(),
                    part: self.files[i].part.clone(),
                })
                .collect(),
            more,
        }
    }
}

#[cfg(test)]
mod tests;
