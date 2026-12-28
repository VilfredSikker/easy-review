use super::facts::ArchFacts;
use super::graph::Graph;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExceptionNames {
    pub from: String,
    pub to: String,
}

#[must_use]
pub fn exception_names(facts: &ArchFacts, from: &str, to: &str) -> Option<ExceptionNames> {
    let graph = Graph::new(facts);
    if !a_call(&graph, facts, from, to) {
        return None;
    }
    Some(ExceptionNames {
        from: model_name(&graph, from)?,
        to: model_name(&graph, to)?,
    })
}

fn a_call(graph: &Graph, facts: &ArchFacts, from: &str, to: &str) -> bool {
    if graph
        .part_edges
        .iter()
        .any(|edge| edge.from == from && edge.to == to)
    {
        return true;
    }
    [from, to]
        .into_iter()
        .find(|id| id.contains('/'))
        .and_then(|id| id.split('/').next())
        .and_then(|part| super::inside::inside(facts, part))
        .is_some_and(|inside| {
            inside
                .links
                .iter()
                .any(|link| link.from == from && link.to == to)
        })
}

fn model_name(graph: &Graph, id: &str) -> Option<String> {
    let named = match id {
        "x-net" => Some("network".to_string()),
        "x-disk" => Some("disk".to_string()),
        "x-ipc" => Some("ipc".to_string()),
        _ => id
            .strip_prefix("x-svc-")
            .map(|name| format!("service:{name}")),
    };
    if named.is_some() {
        return named;
    }
    if id.starts_with("x-") {
        return graph
            .facts
            .externals
            .iter()
            .any(|e| e == id)
            .then(|| id.to_string());
    }
    if let Some(part) = graph.part(id) {
        return Some(part.id.clone());
    }
    let last = id.rsplit('/').next().unwrap_or(id);
    graph
        .facts
        .groups
        .iter()
        .any(|group| group.id == last)
        .then(|| last.to_string())
}
