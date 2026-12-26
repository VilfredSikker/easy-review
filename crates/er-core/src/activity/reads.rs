use crate::agent_text;
use crate::clock;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

pub const MAX_READS: usize = 500;
pub const MAX_READ_IDS: usize = 50;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DocRead {
    pub id: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub out_of_date: bool,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl DocRead {
    pub fn new(id: impl Into<String>, out_of_date: bool) -> Self {
        Self {
            id: id.into(),
            out_of_date,
            extra: Map::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ReadTally {
    pub at: String,
    pub run: String,
    #[serde(default)]
    pub pr: Option<u64>,
    pub flow: String,
    #[serde(default)]
    pub docs: Vec<DocRead>,
    #[serde(default)]
    pub memory: Vec<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl ReadTally {
    pub fn new(
        run: impl Into<String>,
        pr: Option<u64>,
        flow: impl Into<String>,
        docs: Vec<DocRead>,
        memory: Vec<String>,
    ) -> Self {
        Self {
            at: clock::now_rfc3339(),
            run: run.into(),
            pr,
            flow: flow.into(),
            docs,
            memory,
            extra: Map::new(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.docs.is_empty() && self.memory.is_empty()
    }
}

fn label(raw: &str) -> anyhow::Result<String> {
    agent_text::item_id(raw).map(str::to_string)
}

pub fn clean_read(tally: ReadTally) -> anyhow::Result<ReadTally> {
    if tally.at.trim() != tally.at || clock::parse_rfc3339_secs(&tally.at).is_none() {
        anyhow::bail!(
            "at {} is not an RFC 3339 time",
            agent_text::shown(&tally.at)
        );
    }
    let mut docs: Vec<DocRead> = Vec::new();
    for doc in tally.docs {
        let id = label(&doc.id)?;
        if docs.len() < MAX_READ_IDS && !docs.iter().any(|held| held.id == id) {
            docs.push(DocRead { id, ..doc });
        }
    }
    let mut memory: Vec<String> = Vec::new();
    for id in &tally.memory {
        let id = label(id)?;
        if memory.len() < MAX_READ_IDS && !memory.contains(&id) {
            memory.push(id);
        }
    }
    Ok(ReadTally {
        run: label(&tally.run)?,
        flow: label(&tally.flow)?,
        docs,
        memory,
        ..tally
    })
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(untagged)]
pub enum ReadRow {
    Tally(ReadTally),
    Unread(Value),
}

impl ReadRow {
    pub const fn tally(&self) -> Option<&ReadTally> {
        match self {
            Self::Tally(tally) => Some(tally),
            Self::Unread(_) => None,
        }
    }
}

pub fn read_rows(raw: Vec<Value>) -> Vec<ReadRow> {
    let mut rows: Vec<ReadRow> = raw
        .into_iter()
        .map(|value| {
            serde_json::from_value::<ReadTally>(value.clone())
                .ok()
                .filter(|tally| clean_read(tally.clone()).is_ok_and(|clean| clean == *tally))
                .map_or(ReadRow::Unread(value), ReadRow::Tally)
        })
        .collect();
    let over = rows.len().saturating_sub(MAX_READS);
    rows.drain(..over);
    rows
}
