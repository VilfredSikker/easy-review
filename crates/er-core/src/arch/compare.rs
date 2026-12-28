use super::facts::ArchFacts;
use super::graph::Direction;
use super::unreferenced::UnreferencedFolder;
use super::view::{links, parts, PartLink, PartView};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayerMove {
    pub part: String,
    pub from: String,
    pub to: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Comparison {
    pub parts_added: Vec<String>,
    pub parts_removed: Vec<String>,
    pub layer_moves: Vec<LayerMove>,
    pub new_links: Vec<PartLink>,
    pub gone_links: Vec<PartLink>,
    pub new_bypasses: Vec<PartLink>,
    pub gone_bypasses: Vec<PartLink>,
    pub new_parts: Vec<PartView>,
    pub gone_parts: Vec<PartView>,
    pub new_upward: Vec<PartLink>,
    pub gone_upward: Vec<PartLink>,
    pub new_sideways: Vec<PartLink>,
    pub new_unreferenced: Vec<NewUnreferenced>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewUnreferenced {
    pub folder: UnreferencedFolder,
    pub check_first: bool,
}

impl Comparison {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

type Keyed = BTreeMap<(String, String), PartLink>;

fn keyed(list: Vec<PartLink>) -> Keyed {
    list.into_iter()
        .map(|link| ((link.from.clone(), link.to.clone()), link))
        .collect()
}

fn only_in(side: &Keyed, other: &Keyed) -> Vec<PartLink> {
    side.iter()
        .filter(|(key, _)| !other.contains_key(*key))
        .map(|(_, link)| link.clone())
        .collect()
}

fn bypasses(facts: &ArchFacts, links: &Keyed) -> Keyed {
    keyed(
        super::findings(facts)
            .port_bypasses
            .into_iter()
            .map(|bypass| {
                links
                    .get(&(bypass.from.clone(), bypass.to.clone()))
                    .cloned()
                    .unwrap_or_else(|| PartLink::bare(&bypass.from, &bypass.to, bypass.references))
            })
            .collect(),
    )
}

fn against(links: &Keyed, direction: Direction) -> Keyed {
    links
        .iter()
        .filter(|(_, link)| link.direction == Some(direction) && !link.allowed)
        .map(|(key, link)| (key.clone(), link.clone()))
        .collect()
}

fn unreferenced(facts: &ArchFacts) -> BTreeMap<String, NewUnreferenced> {
    let found = super::findings(facts).unreferenced;
    let dead = found.dead.into_iter().map(|folder| (folder, false));
    let check_first = found.check_first.into_iter().map(|folder| (folder, true));
    dead.chain(check_first)
        .map(|(folder, check_first)| {
            (
                folder.folder.clone(),
                NewUnreferenced {
                    folder,
                    check_first,
                },
            )
        })
        .collect()
}

#[must_use]
pub fn compare(base: &ArchFacts, head: &ArchFacts) -> Comparison {
    let views = |facts: &ArchFacts| -> BTreeMap<String, PartView> {
        parts(facts)
            .into_iter()
            .map(|part| (part.id.clone(), part))
            .collect()
    };
    let (before_views, after_views) = (views(base), views(head));
    let layers = |views: &BTreeMap<String, PartView>| -> BTreeMap<String, String> {
        views
            .iter()
            .map(|(id, part)| (id.clone(), part.layer.clone()))
            .collect()
    };
    let (before, after) = (layers(&before_views), layers(&after_views));
    let ids = |map: &BTreeMap<String, String>| map.keys().cloned().collect::<BTreeSet<_>>();
    let (before_ids, after_ids) = (ids(&before), ids(&after));
    let layer_moves = before
        .iter()
        .filter_map(|(part, from)| {
            let to = after.get(part)?;
            (to != from).then(|| LayerMove {
                part: part.clone(),
                from: from.clone(),
                to: to.clone(),
            })
        })
        .collect();
    let (base_links, head_links) = (keyed(links(base)), keyed(links(head)));
    let (base_bypasses, head_bypasses) = (bypasses(base, &base_links), bypasses(head, &head_links));
    let (base_up, head_up) = (
        against(&base_links, Direction::Up),
        against(&head_links, Direction::Up),
    );
    let (base_side, head_side) = (
        against(&base_links, Direction::Side),
        against(&head_links, Direction::Side),
    );
    let base_unreferenced = unreferenced(base);
    let parts_added: Vec<String> = after_ids.difference(&before_ids).cloned().collect();
    let parts_removed: Vec<String> = before_ids.difference(&after_ids).cloned().collect();
    let pick = |ids: &[String], views: &BTreeMap<String, PartView>| -> Vec<PartView> {
        ids.iter().filter_map(|id| views.get(id).cloned()).collect()
    };
    Comparison {
        new_parts: pick(&parts_added, &after_views),
        gone_parts: pick(&parts_removed, &before_views),
        new_upward: only_in(&head_up, &base_up),
        gone_upward: only_in(&base_up, &head_up),
        new_sideways: only_in(&head_side, &base_side),
        new_unreferenced: unreferenced(head)
            .into_iter()
            .filter(|(folder, _)| !base_unreferenced.contains_key(folder))
            .map(|(_, found)| found)
            .collect(),
        parts_added,
        parts_removed,
        layer_moves,
        new_links: only_in(&head_links, &base_links),
        gone_links: only_in(&base_links, &head_links),
        new_bypasses: only_in(&head_bypasses, &base_bypasses),
        gone_bypasses: only_in(&base_bypasses, &head_bypasses),
    }
}
