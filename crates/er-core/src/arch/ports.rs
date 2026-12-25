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

pub(super) fn find(graph: &Graph) -> Vec<PortBypass> {
    let ports: BTreeMap<String, String> = graph
        .facts
        .ports
        .iter()
        .filter_map(|(name, owner)| {
            let external = external_id(name).unwrap_or_else(|| name.clone());
            guarded(&external).then(|| (external, graph.resolve(owner)))
        })
        .collect();
    let mut found: BTreeMap<(&str, &str), (&str, u64, BTreeSet<&str>)> = BTreeMap::new();
    for edge in graph.part_edges.iter().filter(|e| !e.on_purpose) {
        let Some(port) = ports.get(&edge.to) else {
            continue;
        };
        let tool = top(&edge.from) == edge.from && graph.part(&edge.from).is_some_and(|p| p.tool);
        if tool || under(&edge.from, port) {
            continue;
        }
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
