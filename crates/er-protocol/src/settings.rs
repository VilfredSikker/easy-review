use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub settings: SettingsRows,
    pub providers: Vec<AiProvider>,
    pub review_models: ReviewModelGroups,
    pub active_effort: Option<String>,
    pub family_options: Vec<String>,
    pub uninstall_preview: Option<UninstallPreview>,
    pub theme: String,
    pub features: FeatureFlags,
    pub display: DisplayConfig,
    pub arena_enabled: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct FeatureFlags {
    pub view_branch: bool,
    pub view_unstaged: bool,
    pub view_staged: bool,
    pub view_history: bool,
    pub view_conflicts: bool,
    pub view_hidden: bool,
    pub view_tour: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct DisplayConfig {
    pub line_numbers: bool,
    pub wrap_lines: bool,
    pub split_diff: bool,
    pub tab_width: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct SettingsRows {
    pub general: Vec<ConfigHubField>,
    pub app: Vec<ConfigHubField>,
    pub terminal: Vec<ConfigHubField>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ConfigHubField {
    Section {
        title: String,
    },
    Bool {
        key: String,
        label: String,
        description: String,
        value: bool,
    },
    Cycle {
        key: String,
        label: String,
        description: String,
        options: Vec<String>,
        value: String,
    },
    Text {
        key: String,
        label: String,
        description: String,
        placeholder: String,
        value: String,
        strict: bool,
    },
    ListEntry {
        key: String,
        label: String,
        index: usize,
    },
    ListAdd {
        key: String,
        label: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct AiProvider {
    pub id: String,
    pub label: String,
    pub models: Vec<AiModel>,
    pub is_selected: bool,
    pub family: Option<String>,
    pub has_models_command: bool,
    pub command: Option<String>,
    pub args: Option<String>,
    pub models_command: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct AiModel {
    pub id: String,
    pub label: String,
    pub is_selected: bool,
    pub description: Option<String>,
    pub cost_per_1k_in: Option<f32>,
    pub cost_per_1k_out: Option<f32>,
    pub avg_latency_ms: Option<u32>,
    pub effort_levels: Vec<String>,
    pub discovered: bool,
    pub args: Option<String>,
}

/// The provider and model pairs each review-flow stage may run, in the order
/// assignment rotates through them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct ReviewModelGroups {
    pub fast: Vec<ReviewModelRef>,
    pub standard: Vec<ReviewModelRef>,
    pub advanced: Vec<ReviewModelRef>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct ReviewModelRef {
    pub provider_id: String,
    pub model_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct UninstallPreview {
    pub targets: Vec<UninstallTarget>,
    pub existing_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct UninstallTarget {
    pub kind: String,
    pub path: String,
    pub exists: bool,
    pub description: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(untagged)]
pub enum ConfigFieldValue {
    Bool(bool),
    String(String),
    // JSON over IPC delivers a number, never a BigInt; config numbers are small.
    Number(#[ts(type = "number")] u64),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ProviderUpsert {
    pub id: String,
    pub original_id: Option<String>,
    pub label: Option<String>,
    pub command: String,
    pub args: String,
    pub family: Option<String>,
    pub models_command: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ModelUpsert {
    pub id: String,
    pub original_id: Option<String>,
    pub label: Option<String>,
    pub description: Option<String>,
    pub args: String,
    pub effort_levels: Vec<String>,
    pub cost_per_1k_in: Option<f32>,
    pub cost_per_1k_out: Option<f32>,
    pub avg_latency_ms: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct UninstallOptions {
    pub remove_config: bool,
    pub remove_data: bool,
    pub remove_cache: bool,
    pub remove_binaries: bool,
    pub remove_desktop_app: bool,
}
