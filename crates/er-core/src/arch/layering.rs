use super::graph::{Direction, Graph, Reference};

const MIN_REFERENCES: u64 = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayeringStatus {
    Holds,
    Partly,
    Against,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Layering {
    pub status: LayeringStatus,
    pub declared: bool,
    pub references: u64,
    pub down_share: f64,
    pub side_share: f64,
    pub up_share: f64,
}

pub(super) fn count(n: u64) -> f64 {
    f64::from(u32::try_from(n).unwrap_or(u32::MAX))
}

pub(super) fn share(part: u64, whole: u64) -> f64 {
    if whole == 0 {
        0.0
    } else {
        count(part) / count(whole)
    }
}

pub(super) fn judge(graph: &Graph) -> Option<Layering> {
    let code: Vec<&Reference> = graph.references.iter().filter(|r| !r.request).collect();
    let total: u64 = code.iter().map(|r| r.weight).sum();
    if total < MIN_REFERENCES {
        return None;
    }
    let along = |directions: &[Direction]| {
        let weight = code
            .iter()
            .filter(|r| !r.on_purpose && directions.contains(&r.direction))
            .map(|r| r.weight)
            .sum();
        share(weight, total)
    };
    let (up_share, side_share) = (along(&[Direction::Up]), along(&[Direction::Side]));
    let status = if up_share > 0.1 {
        LayeringStatus::Against
    } else if up_share > 0.02 || side_share > 0.3 {
        LayeringStatus::Partly
    } else {
        LayeringStatus::Holds
    };
    Some(Layering {
        status,
        declared: !graph.facts.declared_layers.is_empty(),
        references: total,
        down_share: along(&[Direction::Down, Direction::Skip]),
        side_share,
        up_share,
    })
}
