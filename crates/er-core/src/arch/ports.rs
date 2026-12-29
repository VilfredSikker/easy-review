use super::graph::{external_id, top, under, Graph};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortBypass {
    pub from: String,
    pub to: String,
    pub port: String,
    pub references: u64,
    pub files: Vec<String>,
}

fn guarded(external: &str) -> bool {
    matches!(external, "x-proc-git" | "x-disk") || external.starts_with("x-svc-")
}

pub(super) fn owners(graph: &Graph) -> BTreeMap<String, String> {
    graph
        .facts
        .ports
        .iter()
        .filter_map(|(name, owner)| {
            let external = external_id(name).unwrap_or_else(|| name.clone());
            guarded(&external).then(|| (external, graph.resolve(owner)))
        })
        .collect()
}

pub(super) fn skipped<'a>(
    graph: &Graph,
    owners: &'a BTreeMap<String, String>,
    from: &str,
    to: &str,
) -> Option<&'a str> {
    let port = owners.get(to)?;
    let tool = top(from) == from && graph.part(from).is_some_and(|p| p.tool);
    (!tool && !under(from, port)).then_some(port.as_str())
}

pub(super) fn find(graph: &Graph) -> Vec<PortBypass> {
    let ports = owners(graph);
    let mut found: BTreeMap<(&str, &str), (&str, u64, BTreeSet<&str>)> = BTreeMap::new();
    for edge in graph.part_edges.iter().filter(|e| !e.on_purpose) {
        let Some(port) = skipped(graph, &ports, &edge.from, &edge.to) else {
            continue;
        };
        let (_, references, files) =
            found
                .entry((&edge.from, &edge.to))
                .or_insert((port, 0, BTreeSet::new()));
        *references += edge.weight;
        files.extend(edge.files.iter().map(String::as_str));
    }
    found
        .into_iter()
        .map(|((from, to), (port, references, files))| PortBypass {
            from: from.to_string(),
            to: to.to_string(),
            port: port.to_string(),
            references,
            files: files.into_iter().map(str::to_string).collect(),
        })
        .collect()
}
