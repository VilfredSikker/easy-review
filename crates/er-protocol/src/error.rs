use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ErError {
    pub kind: ErErrorKind,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum ErErrorKind {
    NotFound,
    Moved,
    Stale,
    Refused,
    CostLimit,
    Timeout,
    Disconnected,
    Github,
    Invalid,
    Unsupported,
    Internal,
}
