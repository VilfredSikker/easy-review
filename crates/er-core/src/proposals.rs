use crate::agent_text;
use crate::knowledge::{self, KnowledgeDoc, PendingKind};
use crate::routes;
use serde::Serialize;
use serde_json::{Map, Value};
use std::collections::BTreeSet;
use std::fmt;

pub const PROPOSALS_FILE: &str = "proposals.json";
pub const MAX_FILE_BYTES: usize = 256 * 1024;
pub const MAX_MEMORY_ITEMS: usize = 5;
pub const MAX_KNOWLEDGE_ITEMS: usize = 5;
pub const MAX_EVIDENCE: usize = knowledge::MAX_FINDING_KEYS;
pub const MAX_SECTION_CHARS: usize = knowledge::MAX_TITLE_CHARS;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MemoryKind {
    Check,
    Skip,
    Fact,
}

impl MemoryKind {
    fn parse(raw: &str) -> Option<Self> {
        match raw {
            "check" => Some(Self::Check),
            "skip" => Some(Self::Skip),
            "fact" => Some(Self::Fact),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MemoryProposal {
    pub text: String,
    pub kind: Option<MemoryKind>,
    pub scope: Option<String>,
    pub evidence: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct KnowledgeChange {
    pub doc_id: Option<String>,
    pub section: Option<String>,
    pub body: String,
    pub reason: String,
    pub evidence: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum KnowledgeProposal {
    Verify { doc_id: String },
    Change(KnowledgeChange),
}

impl KnowledgeProposal {
    pub fn pending_kind(&self) -> PendingKind {
        match self {
            Self::Verify { .. } => PendingKind::Verify,
            Self::Change(change) if change.doc_id.is_some() => PendingKind::Content,
            Self::Change(_) => PendingKind::NewDoc,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Proposals {
    pub memory: Vec<MemoryProposal>,
    pub knowledge: Vec<KnowledgeProposal>,
    pub dropped: Vec<String>,
}

pub struct ProposalContext<'a> {
    pub doc_ids: &'a BTreeSet<String>,
    pub run_evidence: &'a BTreeSet<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProposalError {
    TooLarge(usize),
    NotJson(String),
    NotAnObject,
    NotAList(&'static str),
    TooMany {
        what: &'static str,
        count: usize,
        max: usize,
    },
}

impl fmt::Display for ProposalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLarge(bytes) => write!(
                f,
                "{PROPOSALS_FILE} is {bytes} bytes; the limit is {MAX_FILE_BYTES}"
            ),
            Self::NotJson(error) => write!(f, "{PROPOSALS_FILE} is not JSON: {error}"),
            Self::NotAnObject => write!(f, "{PROPOSALS_FILE} is not a JSON object"),
            Self::NotAList(field) => write!(f, "{PROPOSALS_FILE} field {field} is not a list"),
            Self::TooMany { what, count, max } => write!(
                f,
                "{PROPOSALS_FILE} holds {count} {what} proposals; the limit is {max}"
            ),
        }
    }
}

impl std::error::Error for ProposalError {}

pub fn validate(raw: &str, ctx: &ProposalContext<'_>) -> Result<Proposals, ProposalError> {
    if raw.len() > MAX_FILE_BYTES {
        return Err(ProposalError::TooLarge(raw.len()));
    }
    let value: Value =
        serde_json::from_str(raw).map_err(|error| ProposalError::NotJson(error.to_string()))?;
    let Value::Object(mut top) = value else {
        return Err(ProposalError::NotAnObject);
    };
    let memory = list(&mut top, "memory", MAX_MEMORY_ITEMS)?;
    let knowledge = list(&mut top, "knowledge", MAX_KNOWLEDGE_ITEMS)?;
    let mut out = Proposals::default();
    out.dropped.extend(
        top.keys()
            .map(|key| format!("unknown key {}", agent_text::shown(key))),
    );
    for (index, item) in memory.into_iter().enumerate() {
        match memory_item(item, format!("memory[{index}]"), ctx, &mut out.dropped) {
            Ok(proposal) if !out.memory.contains(&proposal) => out.memory.push(proposal),
            Ok(_) => out.dropped.push(format!("memory[{index}]: a repeat")),
            Err(reason) => out.dropped.push(format!("memory[{index}]: {reason}")),
        }
    }
    for (index, item) in knowledge.into_iter().enumerate() {
        match knowledge_item(item, format!("knowledge[{index}]"), ctx, &mut out.dropped) {
            Ok(proposal) if !out.knowledge.contains(&proposal) => out.knowledge.push(proposal),
            Ok(_) => out.dropped.push(format!("knowledge[{index}]: a repeat")),
            Err(reason) => out.dropped.push(format!("knowledge[{index}]: {reason}")),
        }
    }
    Ok(out)
}

fn list(
    top: &mut Map<String, Value>,
    field: &'static str,
    max: usize,
) -> Result<Vec<Value>, ProposalError> {
    match top.remove(field) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(items)) if items.len() > max => Err(ProposalError::TooMany {
            what: field,
            count: items.len(),
            max,
        }),
        Some(Value::Array(items)) => Ok(items),
        Some(_) => Err(ProposalError::NotAList(field)),
    }
}

struct Item {
    fields: Map<String, Value>,
    at: String,
}

impl Item {
    fn new(value: Value, at: String) -> Result<Self, String> {
        match value {
            Value::Object(fields) => Ok(Self { fields, at }),
            _ => Err("not an object".to_string()),
        }
    }

    fn string(&mut self, key: &str) -> Result<Option<String>, String> {
        match self.fields.remove(key) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(text)) => Ok(Some(text)),
            Some(_) => Err(format!("{key} is not a string")),
        }
    }

    fn required(&mut self, key: &str) -> Result<String, String> {
        self.string(key)?.ok_or_else(|| format!("{key} is missing"))
    }

    fn evidence(
        &mut self,
        ctx: &ProposalContext<'_>,
        dropped: &mut Vec<String>,
    ) -> Result<Vec<String>, String> {
        let items = match self.fields.remove("evidence") {
            None | Some(Value::Null) => return Ok(Vec::new()),
            Some(Value::Array(items)) => items,
            Some(_) => return Err("evidence is not a list".to_string()),
        };
        if items.len() > MAX_EVIDENCE {
            return Err(format!(
                "{} evidence items; the limit is {MAX_EVIDENCE}",
                items.len()
            ));
        }
        let mut kept: Vec<String> = Vec::new();
        for item in items {
            match item {
                Value::String(key) if ctx.run_evidence.contains(&key) => {
                    if !kept.contains(&key) {
                        kept.push(key);
                    }
                }
                Value::String(key) => dropped.push(format!(
                    "{}: evidence {} is not from this run",
                    self.at,
                    agent_text::shown(&key)
                )),
                _ => return Err("evidence holds an item that is not a string".to_string()),
            }
        }
        Ok(kept)
    }

    fn finish(self, dropped: &mut Vec<String>) {
        dropped.extend(
            self.fields
                .keys()
                .map(|key| format!("{}: unknown key {}", self.at, agent_text::shown(key))),
        );
    }
}

fn reason_of(error: impl fmt::Display) -> String {
    error.to_string()
}

fn memory_item(
    value: Value,
    at: String,
    ctx: &ProposalContext<'_>,
    dropped: &mut Vec<String>,
) -> Result<MemoryProposal, String> {
    let mut item = Item::new(value, at)?;
    let text = agent_text::memory_text(&item.required("text")?).map_err(reason_of)?;
    let kind = item
        .string("kind")?
        .map(|raw| {
            MemoryKind::parse(&raw).ok_or_else(|| {
                format!(
                    "kind {} is not check, skip or fact",
                    agent_text::shown(&raw)
                )
            })
        })
        .transpose()?;
    let scope = item.string("scope")?.map(|raw| scope(&raw)).transpose()?;
    let evidence = item.evidence(ctx, dropped)?;
    if evidence.is_empty() {
        return Err("no evidence from this run".to_string());
    }
    item.finish(dropped);
    Ok(MemoryProposal {
        text,
        kind,
        scope,
        evidence,
    })
}

fn scope(raw: &str) -> Result<String, String> {
    if !agent_text::is_plain_line(raw) {
        return Err(format!(
            "scope {} holds a hidden or control character",
            agent_text::shown(raw)
        ));
    }
    routes::validate(raw).map_err(|error| format!("scope {}: {error}", agent_text::shown(raw)))?;
    Ok(raw.to_string())
}

fn doc_id(raw: &str, ctx: &ProposalContext<'_>) -> Result<String, String> {
    let id = agent_text::item_id(raw).map_err(reason_of)?;
    if !ctx.doc_ids.contains(id) {
        return Err(format!("doc {} does not exist", agent_text::shown(id)));
    }
    Ok(id.to_string())
}

fn knowledge_item(
    value: Value,
    at: String,
    ctx: &ProposalContext<'_>,
    dropped: &mut Vec<String>,
) -> Result<KnowledgeProposal, String> {
    let mut item = Item::new(value, at)?;
    let proposal = match item.fields.remove("verify") {
        None | Some(Value::Null) => KnowledgeProposal::Change(change(&mut item, ctx, dropped)?),
        Some(Value::Bool(true)) => verification(&mut item, ctx)?,
        Some(_) => return Err("verify is not true".to_string()),
    };
    item.finish(dropped);
    Ok(proposal)
}

fn verification(item: &mut Item, ctx: &ProposalContext<'_>) -> Result<KnowledgeProposal, String> {
    let doc_id = doc_id(&item.required("doc_id")?, ctx)?;
    if ["body", "section", "reason", "evidence"]
        .iter()
        .any(|key| item.fields.contains_key(*key))
    {
        return Err("a verification carries no body, section, reason or evidence".to_string());
    }
    Ok(KnowledgeProposal::Verify { doc_id })
}

fn change(
    item: &mut Item,
    ctx: &ProposalContext<'_>,
    dropped: &mut Vec<String>,
) -> Result<KnowledgeChange, String> {
    let doc_id = item
        .string("doc_id")?
        .map(|raw| doc_id(&raw, ctx))
        .transpose()?;
    let section = item
        .string("section")?
        .map(|raw| agent_text::line_text(&raw, "section", MAX_SECTION_CHARS))
        .transpose()
        .map_err(reason_of)?;
    let body = agent_text::doc_text(&item.required("body")?).map_err(reason_of)?;
    let reason = agent_text::line_text(
        &item.required("reason")?,
        "reason",
        knowledge::MAX_REASON_CHARS,
    )
    .map_err(reason_of)?;
    let evidence = item.evidence(ctx, dropped)?;
    Ok(KnowledgeChange {
        doc_id,
        section,
        body,
        reason,
        evidence,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunTarget {
    Pr { authored_by_me: bool },
    LocalBranch,
}

pub struct VerifyContext<'a> {
    pub target: RunTarget,
    pub doc: &'a KnowledgeDoc,
    pub part_routes: Option<&'a [String]>,
    pub pr_paths: &'a [String],
    pub merge_base: Option<&'a str>,
    pub is_ancestor: &'a dyn Fn(&str, &str) -> anyhow::Result<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WaitReason {
    LocalBranch,
    NotOwnPr,
    NoRoutes,
    PartUnknown,
    BadRoute(String),
    TouchesRoute(String),
    NoStamp,
    NoMergeBase,
    StampNotAncestor,
    AncestryUnknown(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VerifyOutcome {
    Apply { restamp: String },
    Wait(WaitReason),
}

// ADR 0157
pub fn verify_applies(ctx: &VerifyContext<'_>) -> VerifyOutcome {
    match verify_check(ctx) {
        Ok(restamp) => VerifyOutcome::Apply { restamp },
        Err(reason) => VerifyOutcome::Wait(reason),
    }
}

fn verify_check(ctx: &VerifyContext<'_>) -> Result<String, WaitReason> {
    match ctx.target {
        RunTarget::LocalBranch => return Err(WaitReason::LocalBranch),
        RunTarget::Pr {
            authored_by_me: false,
        } => return Err(WaitReason::NotOwnPr),
        RunTarget::Pr {
            authored_by_me: true,
        } => {}
    }
    untouched(&covered_routes(ctx)?, ctx.pr_paths)?;
    let stamp = ctx.doc.commit.as_deref().ok_or(WaitReason::NoStamp)?;
    let merge_base = ctx
        .merge_base
        .filter(|oid| knowledge::is_commit(oid))
        .ok_or(WaitReason::NoMergeBase)?;
    match (ctx.is_ancestor)(stamp, merge_base) {
        Ok(true) => Ok(merge_base.to_string()),
        Ok(false) => Err(WaitReason::StampNotAncestor),
        Err(error) => Err(WaitReason::AncestryUnknown(format!("{error:#}"))),
    }
}

fn covered_routes(ctx: &VerifyContext<'_>) -> Result<Vec<String>, WaitReason> {
    let mut covered = ctx.doc.routes.clone();
    match (ctx.doc.follows_part, ctx.part_routes) {
        (true, None) => return Err(WaitReason::PartUnknown),
        (true, Some(part)) => covered.extend(part.iter().cloned()),
        (false, _) => {}
    }
    Ok(covered)
}

fn untouched(covered: &[String], pr_paths: &[String]) -> Result<(), WaitReason> {
    if covered.is_empty() {
        return Err(WaitReason::NoRoutes);
    }
    if let Some(bad) = covered
        .iter()
        .find(|route| routes::validate(route).is_err())
    {
        return Err(WaitReason::BadRoute(bad.clone()));
    }
    let table = [((), covered)];
    match pr_paths
        .iter()
        .find(|path| routes::owner_of(path, &table).is_some())
    {
        Some(path) => Err(WaitReason::TouchesRoute(path.clone())),
        None => Ok(()),
    }
}

pub fn restamp(doc: &mut KnowledgeDoc, commit: &str, checked_at: &str) {
    doc.commit = Some(commit.to_string());
    doc.checked_at = checked_at.to_string();
}

#[cfg(test)]
mod tests;
