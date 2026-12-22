use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct Log {
    pub entries: Vec<LogEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "entry", rename_all = "snake_case")]
pub enum LogEntry {
    Item(LogItem),
    Commit(LogCommit),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct LogItem {
    pub id: String,
    pub kind: LogItemKind,
    pub file: String,
    #[ts(type = "number | null")]
    pub line: Option<u64>,
    #[ts(type = "number | null")]
    pub line_end: Option<u64>,
    pub side: String,
    pub author: String,
    pub at: String,
    pub title: String,
    pub body_markdown: String,
    pub severity: Option<String>,
    pub status: LogStatus,
    pub commit: Option<String>,
    pub code_at_the_time: Vec<CodeLine>,
    pub events: Vec<LogEvent>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum LogItemKind {
    Comment,
    Question,
    Note,
    Finding,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum LogStatus {
    Open,
    ChangedSince,
    Resolved,
    Dismissed,
    Detached,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct CodeLine {
    pub text: String,
    pub own: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct LogEvent {
    pub kind: LogEventKind,
    pub at: String,
    pub author: String,
    pub body_markdown: String,
    pub id: Option<String>,
    pub disposition: Option<String>,
    pub commit: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum LogEventKind {
    Reply,
    LinesChanged,
    Resolved,
    Dismissed,
    LinkedCommit,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct LogCommit {
    pub sha: String,
    pub short_sha: String,
    pub subject: String,
    pub author: String,
    pub at: String,
    pub items: Vec<String>,
}
