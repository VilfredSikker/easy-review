use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct FilePreview {
    pub path: String,
    pub text: String,
    pub preview_context_key: String,
    pub preview_key: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct ImagePreview {
    pub path: String,
    pub before: Option<String>,
    pub after: Option<String>,
    pub preview_context_key: String,
    pub preview_key: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct DiffPaths {
    pub paths: Vec<String>,
}
