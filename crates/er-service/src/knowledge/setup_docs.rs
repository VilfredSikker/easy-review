use std::collections::BTreeSet;

use er_core::agent_text;
use er_core::knowledge::{
    clean_doc, KnowledgeArtifact, KnowledgeDoc, KnowledgeSource, MAX_DOCS, MAX_TITLE_CHARS,
};
use er_core::repo_profile::{content_hash, RepoProfile};
use er_core::setup_digest::{
    digest_object, MAX_SETUP_DOC_BYTES, MAX_SETUP_PART_DOCS, SETUP_DOC_TOPICS, SETUP_PART_TOPIC,
};
use serde_json::Value;

use super::parts::{routes_of, PartRoutes};

const DOC_FIELDS: [&str; 5] = ["topic", "part", "title", "body", "routes"];
const PART_ID_HASH_CHARS: usize = 16;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SetupDocs {
    pub docs: Vec<KnowledgeDoc>,
    pub offered: usize,
    pub dropped: usize,
}

pub fn setup_doc_id(topic: &str) -> String {
    format!("setup-{topic}")
}

pub fn setup_part_doc_id(part: &str) -> String {
    let hash = content_hash(part.as_bytes());
    format!(
        "setup-part-{}",
        hash.get(..PART_ID_HASH_CHARS).unwrap_or(&hash)
    )
}

pub fn listed_parts(parts: &PartRoutes) -> Vec<(String, Vec<String>)> {
    parts
        .iter()
        .filter(|(part, _)| agent_text::item_id(part).is_ok_and(|id| id == part.as_str()))
        .filter_map(|(part, paths)| {
            let routes = routes_of(paths);
            (!routes.is_empty()).then(|| (part.clone(), routes))
        })
        .take(MAX_SETUP_PART_DOCS)
        .collect()
}

pub fn profile_facts(profile: &RepoProfile) -> Vec<String> {
    let listed = |label: &str, values: &[String]| {
        (!values.is_empty()).then(|| format!("{label}: {}", values.join(", ")))
    };
    let mut facts: Vec<String> = [
        listed("Languages", &profile.languages),
        listed("Frameworks", &profile.frameworks),
    ]
    .into_iter()
    .flatten()
    .collect();
    for (label, commands) in [
        ("Build command", &profile.build_commands),
        ("Test command", &profile.test_commands),
    ] {
        facts.extend(
            commands
                .iter()
                .map(|command| format!("{label}: {} (from {})", command.command, command.source)),
        );
    }
    facts
}

pub fn parse_setup_docs(
    reply: &str,
    parts: &[(String, Vec<String>)],
    commit: &str,
    now: &str,
) -> SetupDocs {
    let Ok(object) = digest_object(reply) else {
        return SetupDocs::default();
    };
    let offered = match object.get("docs") {
        Some(Value::Array(offered)) => offered,
        _ => return SetupDocs::default(),
    };
    let mut seen = BTreeSet::new();
    let mut docs = Vec::new();
    for raw in offered {
        let Some(doc) = drafted(raw, parts, commit, now) else {
            continue;
        };
        if seen.insert(doc.id.clone()) {
            docs.push(doc);
        }
    }
    SetupDocs {
        offered: offered.len(),
        dropped: offered.len() - docs.len(),
        docs,
    }
}

fn drafted(
    raw: &Value,
    parts: &[(String, Vec<String>)],
    commit: &str,
    now: &str,
) -> Option<KnowledgeDoc> {
    let object = raw.as_object()?;
    if object.keys().any(|key| !DOC_FIELDS.contains(&key.as_str())) {
        return None;
    }
    let field = |name: &str| object.get(name).and_then(Value::as_str);
    let topic = field("topic")?;
    let (id, part, routes) = if topic == SETUP_PART_TOPIC {
        if object.contains_key("routes") {
            return None;
        }
        let (part, routes) = parts
            .iter()
            .find(|(part, _)| Some(part.as_str()) == field("part"))?;
        (setup_part_doc_id(part), Some(part.clone()), routes.clone())
    } else {
        if !SETUP_DOC_TOPICS.contains(&topic) || object.contains_key("part") {
            return None;
        }
        let offered: Vec<String> = object
            .get("routes")?
            .as_array()?
            .iter()
            .map(|route| route.as_str().map(str::to_string))
            .collect::<Option<_>>()?;
        (setup_doc_id(topic), None, routes_of(&offered))
    };
    if routes.is_empty() {
        return None;
    }
    let title = agent_text::line_text(field("title")?, "doc title", MAX_TITLE_CHARS).ok()?;
    let body = agent_text::doc_text(field("body")?).ok()?;
    if body.len() > MAX_SETUP_DOC_BYTES {
        return None;
    }
    clean_doc(KnowledgeDoc {
        id,
        title,
        body,
        routes,
        follows_part: part.is_some(),
        part,
        commit: Some(commit.to_string()),
        checked_at: now.to_string(),
        source: KnowledgeSource::Setup,
        edited: false,
        extra: serde_json::Map::new(),
    })
    .ok()
}

fn replaceable(doc: &KnowledgeDoc) -> bool {
    doc.source == KnowledgeSource::Setup && !doc.edited
}

pub fn holds_replaceable(artifact: &KnowledgeArtifact) -> bool {
    artifact.docs.iter().any(replaceable)
}

pub fn replace_setup_docs(artifact: &mut KnowledgeArtifact, incoming: Vec<KnowledgeDoc>) {
    let kept: BTreeSet<String> = artifact
        .docs
        .iter()
        .filter(|doc| !replaceable(doc))
        .map(|doc| doc.id.clone())
        .collect();
    let gone: BTreeSet<String> = artifact
        .docs
        .iter()
        .filter(|doc| replaceable(doc))
        .map(|doc| doc.id.clone())
        .collect();
    let mut docs: Vec<KnowledgeDoc> = Vec::with_capacity(artifact.docs.len());
    let mut incoming: Vec<KnowledgeDoc> = incoming
        .into_iter()
        .filter(|doc| !kept.contains(&doc.id))
        .collect();
    for held in std::mem::take(&mut artifact.docs) {
        if !replaceable(&held) {
            docs.push(held);
        } else if let Some(at) = incoming.iter().position(|doc| doc.id == held.id) {
            docs.push(incoming.remove(at));
        }
    }
    let room = MAX_DOCS.saturating_sub(docs.len());
    docs.extend(incoming.into_iter().take(room));
    let now: BTreeSet<&str> = docs.iter().map(|doc| doc.id.as_str()).collect();
    artifact.pending.retain(|item| {
        item.doc_id
            .as_deref()
            .is_none_or(|id| !gone.contains(id) || now.contains(id))
    });
    artifact.docs = docs;
}

#[cfg(test)]
mod tests;
