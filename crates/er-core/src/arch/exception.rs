use super::facts::ArchFacts;
use super::graph::Graph;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExceptionNames {
    pub from: String,
    pub to: String,
    pub path: Option<String>,
}

#[must_use]
pub fn exception_names(facts: &ArchFacts, from: &str, to: &str) -> Option<ExceptionNames> {
    let graph = Graph::new(facts);
    if graph
        .part_edges
        .iter()
        .any(|edge| edge.from == from && edge.to == to)
    {
        return Some(ExceptionNames {
            from: model_name(&graph, from)?,
            to: model_name(&graph, to)?,
            path: None,
        });
    }
    let mut parts: Vec<&str> = Vec::new();
    for part in [from, to]
        .into_iter()
        .flat_map(|id| {
            [
                id.rsplit_once('/').map(|(part, _)| part),
                id.split_once('/').map(|(part, _)| part),
            ]
        })
        .flatten()
    {
        if !parts.contains(&part) {
            parts.push(part);
        }
    }
    let opened = parts.into_iter().find_map(|part| {
        super::inside::inside(facts, part).filter(|inside| {
            inside
                .links
                .iter()
                .any(|link| link.from == from && link.to == to)
        })
    })?;
    let child = |id: &str| opened.parts.iter().find(|child| child.id == id);
    if child(from).is_some() && child(to).is_some() {
        return None;
    }
    let name = |id: &str| match child(id) {
        Some(_) => model_name(&graph, &opened.part),
        None => model_name(&graph, id),
    };
    Some(ExceptionNames {
        from: name(from)?,
        to: name(to)?,
        path: child(from).map(|child| child.path.clone()),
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
