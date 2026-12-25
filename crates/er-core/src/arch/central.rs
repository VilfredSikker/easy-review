use super::graph::{Graph, Reference};
use super::layering::{count, share};
use std::collections::BTreeSet;

const MIN_PARTS: usize = 5;
const MIN_REACH: f64 = 4.0;
const REACH_SHARE: f64 = 0.6;
const REFERENCE_SHARE: f64 = 0.25;
const CODE_SHARE: f64 = 0.25;

#[derive(Debug, Clone, PartialEq)]
pub struct CentralPart {
    pub part: String,
    pub reaches: usize,
    pub other_parts: usize,
    pub reference_share: f64,
    pub code_share: f64,
    pub too_big: bool,
}

pub(super) fn find(graph: &Graph) -> Vec<CentralPart> {
    let inside = graph.nodes.values().filter(|n| !n.external).count();
    if inside < MIN_PARTS {
        return Vec::new();
    }
    let others = inside - 1;
    let needed = (REACH_SHARE * count(others as u64)).ceil().max(MIN_REACH);
    let total: u64 = graph.references.iter().map(|r| r.weight).sum();
    let lines: u64 = graph.nodes.values().map(|n| n.lines).sum();
    graph
        .nodes
        .iter()
        .filter_map(|(id, node)| {
            let out: Vec<&Reference> = graph.references.iter().filter(|r| r.from == *id).collect();
            let reaches = out
                .iter()
                .filter(|r| graph.nodes.get(&r.to).is_some_and(|n| !n.external))
                .map(|r| r.to.as_str())
                .collect::<BTreeSet<_>>()
                .len();
            let reference_share = share(out.iter().map(|r| r.weight).sum(), total);
            if count(reaches as u64) < needed || reference_share < REFERENCE_SHARE {
                return None;
            }
            let code_share = share(node.lines, lines);
            Some(CentralPart {
                part: id.clone(),
                reaches,
                other_parts: others,
                reference_share,
                code_share,
                too_big: code_share >= CODE_SHARE,
            })
        })
        .collect()
}
