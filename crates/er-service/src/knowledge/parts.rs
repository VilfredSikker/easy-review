use std::collections::BTreeMap;

use er_core::activity::{
    ActivityArea, ActivityChange, ActivityEntry, ActivityResult, ActivityTrigger,
};
use er_core::agent_text;
use er_core::arch::{part_paths, ArchFacts};
use er_core::knowledge::{KnowledgeArtifact, MAX_ROUTES_PER_DOC};
use er_core::routes;
use er_store::kinds::repo_txn::RepoTxn;

use crate::activity::journal_in;

pub const ROUTES_FOLLOWED: &str = "knowledge_routes_followed";
pub const PART_FOLLOWED: &str = "knowledge_part_followed";

pub type PartRoutes = BTreeMap<String, Vec<String>>;

pub fn part_routes(map: &str) -> Option<PartRoutes> {
    ArchFacts::parse(map).ok().map(|facts| part_paths(&facts))
}

pub fn routes_of(paths: &[String]) -> Vec<String> {
    let mut routes: Vec<String> = Vec::new();
    for path in paths {
        let usable = agent_text::is_plain_line(path) && routes::validate(path).is_ok();
        if usable && !routes.contains(path) {
            routes.push(path.clone());
        }
    }
    routes.truncate(MAX_ROUTES_PER_DOC);
    routes
}

pub fn part_route(parts: &PartRoutes, part: &str) -> Option<Vec<String>> {
    parts
        .get(part)
        .map(|paths| routes_of(paths))
        .filter(|routes| !routes.is_empty())
}

pub fn follow_parts(artifact: &mut KnowledgeArtifact, parts: &PartRoutes) -> Vec<String> {
    let mut moved = Vec::new();
    for doc in &mut artifact.docs {
        if !doc.follows_part || doc.edited {
            continue;
        }
        let Some(routes) = doc.part.as_deref().and_then(|part| part_route(parts, part)) else {
            continue;
        };
        if doc.routes != routes {
            doc.routes = routes;
            moved.push(doc.id.clone());
        }
    }
    moved
}

pub(crate) fn follow_in(
    txn: &RepoTxn<'_>,
    parts: &PartRoutes,
    trigger: ActivityTrigger,
) -> Option<String> {
    let mut artifact = match txn.read_knowledge() {
        Ok(Some(artifact)) => artifact,
        Ok(None) => return None,
        Err(error) => {
            log::warn!("Knowledge docs did not follow the new map: {error}");
            return None;
        }
    };
    let moved = follow_parts(&mut artifact, parts);
    if moved.is_empty() {
        return None;
    }
    match txn.write_knowledge(artifact) {
        Ok(true) => journal_in(
            txn,
            ActivityEntry::new(
                ActivityArea::Knowledge,
                ActivityChange::new(ROUTES_FOLLOWED, moved),
                trigger,
                ActivityResult::Applied,
            ),
        ),
        Ok(false) => None,
        Err(error) => {
            log::warn!("Knowledge docs did not follow the new map: {error}");
            None
        }
    }
}

#[cfg(test)]
mod tests;
