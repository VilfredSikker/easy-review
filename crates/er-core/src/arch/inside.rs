use super::facts::{ArchFacts, Target};
use super::graph::{gone, top, under, Direction, Graph};
use super::ports;
use super::view::{capped_sites, PartLink};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

pub const INSIDE_LAYERS: [&str; 5] = [
    "Called from",
    "Entry",
    "Used by the entry",
    "Deeper inside",
    "Calls into",
];

const CALLED_FROM: usize = 0;
const ENTRY: usize = 1;
const DEEPER: usize = 3;
const CALLS_INTO: usize = 4;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InsidePart {
    pub id: String,
    pub name: String,
    pub path: String,
    pub files: u64,
    pub rank: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Door {
    pub id: String,
    pub rank: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InsideRule {
    PortBypass { port: String },
    Upward { declared: bool },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InsideFinding {
    pub from: String,
    pub to: String,
    pub rule: InsideRule,
    pub files: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Inside {
    pub part: String,
    pub folder: String,
    pub parts: Vec<InsidePart>,
    pub doors: Vec<Door>,
    pub links: Vec<PartLink>,
    pub findings: Vec<InsideFinding>,
}

#[derive(Default)]
struct Tally<'a> {
    references: u64,
    sites: BTreeMap<&'a str, (u64, BTreeSet<u64>)>,
    loud: BTreeSet<&'a str>,
    port: Option<&'a str>,
    tops: Option<(&'a str, &'a str)>,
}

fn folder_of(paths: &[&str]) -> String {
    let mut common: Option<Vec<&str>> = None;
    for path in paths {
        let dirs: Vec<&str> = path.split('/').collect();
        let dirs = &dirs[..dirs.len().saturating_sub(1)];
        common = Some(match common {
            None => dirs.to_vec(),
            Some(held) => held
                .iter()
                .zip(dirs)
                .take_while(|(a, b)| a == b)
                .map(|(a, _)| *a)
                .collect(),
        });
    }
    common.unwrap_or_default().join("/")
}

fn child_of<'a>(path: &'a str, folder: &str) -> (&'a str, bool) {
    let rest = if folder.is_empty() {
        path
    } else {
        path.get(folder.len() + 1..).unwrap_or(path)
    };
    match rest.split_once('/') {
        Some((segment, _)) => (segment, true),
        None => (rest, false),
    }
}

#[must_use]
pub fn inside(facts: &ArchFacts, part: &str) -> Option<Inside> {
    let graph = Graph::new(facts);
    let owner: Vec<Option<String>> = (0..facts.files.len())
        .map(|i| graph.part_of_file(i))
        .collect();
    let own: BTreeSet<usize> = facts
        .files
        .iter()
        .enumerate()
        .filter(|(i, file)| {
            !gone(file.lines, file.non_functional)
                && owner[*i].as_deref().is_some_and(|id| under(id, part))
        })
        .map(|(i, _)| i)
        .collect();
    if own.is_empty() {
        return None;
    }
    let paths: Vec<&str> = own.iter().map(|&i| facts.files[i].path.as_str()).collect();
    let folder = folder_of(&paths);
    let mut children: BTreeMap<String, InsidePart> = BTreeMap::new();
    let mut child_at: BTreeMap<usize, String> = BTreeMap::new();
    for &i in &own {
        let (segment, is_dir) = child_of(&facts.files[i].path, &folder);
        let id = format!("{part}/{segment}");
        let prefix = if folder.is_empty() {
            segment.to_string()
        } else {
            format!("{folder}/{segment}")
        };
        let child = children.entry(id.clone()).or_insert_with(|| InsidePart {
            id: id.clone(),
            name: segment.to_string(),
            path: if is_dir {
                format!("{prefix}/**")
            } else {
                prefix
            },
            files: 0,
            rank: DEEPER,
        });
        child.files += 1;
        child_at.insert(i, id);
    }
    let node_of = |file: usize| -> Option<(String, bool)> {
        if let Some(child) = child_at.get(&file) {
            return Some((child.clone(), true));
        }
        let id = owner.get(file)?.clone()?;
        let present = facts
            .files
            .get(file)
            .is_some_and(|f| !gone(f.lines, f.non_functional));
        (present && !under(&id, part)).then_some((id, false))
    };
    let owners = ports::owners(&graph);
    let mut tallies: BTreeMap<(String, String), Tally> = BTreeMap::new();
    for edge in facts.edges.iter().filter(|edge| !edge.non_functional) {
        let Some((from, from_inside)) = node_of(edge.from) else {
            continue;
        };
        let (to, to_inside, to_part) = match &edge.to {
            Target::File(i) => match node_of(*i) {
                Some((id, inside)) => (id, inside, owner[*i].as_deref()),
                None => continue,
            },
            Target::External(id) => (id.clone(), false, Some(id.as_str())),
        };
        if from == to || (!from_inside && !to_inside) {
            continue;
        }
        let (Some(from_part), Some(to_part)) = (owner[edge.from].as_deref(), to_part) else {
            continue;
        };
        let path = facts.files[edge.from].path.as_str();
        let tally = tallies.entry((from, to)).or_default();
        tally.references += edge.weight;
        let site = tally.sites.entry(path).or_default();
        site.0 += edge.weight;
        site.1.extend(edge.lines.iter().copied());
        if !(from_inside && to_inside) {
            tally.tops = Some((top(from_part), top(to_part)));
        }
        if graph.on_purpose(edge, path, from_part, to_part) {
            continue;
        }
        tally.loud.insert(path);
        if from_inside && !to_inside {
            if let Some(port) = ports::skipped(&graph, &owners, from_part, to_part) {
                tally.port = Some(port);
            }
        }
    }
    let mut doors: BTreeMap<String, usize> = BTreeMap::new();
    for ((from, to), tally) in &tallies {
        if tally.references == 0 {
            continue;
        }
        if !children.contains_key(from) {
            doors.insert(from.clone(), CALLED_FROM);
        } else if !children.contains_key(to) {
            doors.entry(to.clone()).or_insert(CALLS_INTO);
        }
    }
    let ends: Vec<(String, String)> = tallies
        .iter()
        .filter(|(_, tally)| tally.references > 0)
        .map(|(key, _)| key.clone())
        .collect();
    rank_children(&mut children, &ends);
    let declared = !facts.declared_layers.is_empty();
    let mut links = Vec::new();
    let mut findings = Vec::new();
    for ((from, to), tally) in tallies.into_iter().filter(|(_, t)| t.references > 0) {
        let (direction, answered) = match tally.tops {
            Some((a, b)) => graph
                .references
                .iter()
                .find(|r| r.from == a && r.to == b)
                .map_or((None, false), |r| {
                    (Some(r.direction), r.answers_a_command || r.request)
                }),
            None => (
                Some(between(children[&from].rank, children[&to].rank)),
                false,
            ),
        };
        let allowed = tally.loud.is_empty() || answered;
        let files: Vec<String> = tally.loud.iter().map(|path| (*path).to_string()).collect();
        if let Some(port) = tally.port {
            findings.push(InsideFinding {
                from: from.clone(),
                to: to.clone(),
                rule: InsideRule::PortBypass {
                    port: port.to_string(),
                },
                files: files.clone(),
            });
        }
        if direction == Some(Direction::Up) && !allowed {
            findings.push(InsideFinding {
                from: from.clone(),
                to: to.clone(),
                rule: InsideRule::Upward {
                    declared: declared && tally.tops.is_some(),
                },
                files,
            });
        }
        links.push(PartLink {
            references: tally.references,
            direction,
            allowed,
            sites: capped_sites(tally.sites),
            ..PartLink::bare(&from, &to, 0)
        });
    }
    Some(Inside {
        part: part.to_string(),
        folder,
        parts: children.into_values().collect(),
        doors: doors
            .into_iter()
            .map(|(id, rank)| Door { id, rank })
            .collect(),
        links,
        findings,
    })
}

fn between(from: usize, to: usize) -> Direction {
    match to.checked_sub(from) {
        None => Direction::Up,
        Some(0) => Direction::Side,
        Some(1) => Direction::Down,
        Some(_) => Direction::Skip,
    }
}

fn rank_children(children: &mut BTreeMap<String, InsidePart>, links: &[(String, String)]) {
    let inner: Vec<(&str, &str)> = links
        .iter()
        .filter(|(from, to)| children.contains_key(from) && children.contains_key(to))
        .map(|(from, to)| (from.as_str(), to.as_str()))
        .collect();
    let called_in: BTreeSet<&str> = links
        .iter()
        .filter(|(from, _)| !children.contains_key(from))
        .map(|(_, to)| to.as_str())
        .collect();
    let reached: BTreeSet<&str> = inner.iter().map(|(_, to)| *to).collect();
    let ids: Vec<&str> = children.keys().map(String::as_str).collect();
    let tries: [&dyn Fn(&str) -> bool; 3] = [
        &|id| called_in.contains(id) && !reached.contains(id),
        &|id| called_in.contains(id),
        &|id| !reached.contains(id),
    ];
    let entries: Vec<&str> = tries
        .iter()
        .map(|test| {
            ids.iter()
                .copied()
                .filter(|id| test(id))
                .collect::<Vec<_>>()
        })
        .find(|found| !found.is_empty())
        .unwrap_or_else(|| ids.clone());
    let mut depth: BTreeMap<&str, usize> = entries.iter().map(|id| (*id, 0)).collect();
    let mut queue: VecDeque<&str> = entries.into_iter().collect();
    while let Some(at) = queue.pop_front() {
        let next = depth[at] + 1;
        for (_, to) in inner.iter().filter(|(from, _)| *from == at) {
            if !depth.contains_key(to) {
                depth.insert(*to, next);
                queue.push_back(*to);
            }
        }
    }
    let ranks: Vec<(String, usize)> = depth
        .into_iter()
        .map(|(id, d)| (id.to_string(), (ENTRY + d).min(DEEPER)))
        .collect();
    for (id, rank) in ranks {
        if let Some(child) = children.get_mut(&id) {
            child.rank = rank;
        }
    }
}
