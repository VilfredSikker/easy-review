use super::facts::ArchFacts;
use super::view::{links, parts, PartLink};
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

#[must_use]
pub fn compare(base: &ArchFacts, head: &ArchFacts) -> Comparison {
    let layers = |facts: &ArchFacts| -> BTreeMap<String, String> {
        parts(facts)
            .into_iter()
            .map(|part| (part.id, part.layer))
            .collect()
    };
    let (before, after) = (layers(base), layers(head));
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
    Comparison {
        parts_added: after_ids.difference(&before_ids).cloned().collect(),
        parts_removed: before_ids.difference(&after_ids).cloned().collect(),
        layer_moves,
        new_links: only_in(&head_links, &base_links),
        gone_links: only_in(&base_links, &head_links),
        new_bypasses: only_in(&head_bypasses, &base_bypasses),
        gone_bypasses: only_in(&base_bypasses, &head_bypasses),
    }
}
