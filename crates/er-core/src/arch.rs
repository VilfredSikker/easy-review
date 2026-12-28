mod central;
mod compare;
mod exception;
mod facts;
pub(crate) mod glob;
mod graph;
mod inside;
mod layering;
mod ports;
pub mod prompt;
mod unreferenced;
mod view;

#[cfg(test)]
mod tests;

pub use central::CentralPart;
pub use compare::{compare, Comparison, LayerMove, NewUnreferenced};
pub use exception::{exception_names, ExceptionNames};
pub use facts::{ArchError, ArchFacts, FORMAT};
pub use graph::Direction;
pub use inside::{inside, Door, Inside, InsideFinding, InsidePart, InsideRule, INSIDE_LAYERS};
pub use layering::{Layering, LayeringStatus};
pub use ports::PortBypass;
pub use unreferenced::{Unreferenced, UnreferencedFile, UnreferencedFolder};
pub use view::{
    declared_ports, layers_declared, links, outside_systems, part_paths, parts, parts_for_paths,
    pr_change, DeclaredPort, FileHit, FileHits, FileIndex, OutsideSystem, PartLink, PartView,
    PathParts, PrChange, Site, TouchedPart, MAX_SITES,
};

use graph::Graph;

// ADR 0130
#[derive(Debug, Clone, PartialEq)]
pub struct Findings {
    pub layering: Option<Layering>,
    pub central_parts: Vec<CentralPart>,
    pub port_bypasses: Vec<PortBypass>,
    pub unreferenced: Unreferenced,
}

#[must_use]
pub fn findings(facts: &ArchFacts) -> Findings {
    let graph = Graph::new(facts);
    Findings {
        layering: layering::judge(&graph),
        central_parts: central::find(&graph),
        port_bypasses: ports::find(&graph),
        unreferenced: unreferenced::find(&graph),
    }
}
