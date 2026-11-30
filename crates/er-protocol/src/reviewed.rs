use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct TabReviewed {
    pub paths: Vec<String>,
    #[ts(type = "number")]
    pub reviewed_count: u64,
    #[ts(type = "number")]
    pub total_count: u64,
    /// The view these marks were read in. A write that paints from them sends
    /// it back, and the backend refuses it once the tab shows another view.
    pub view: PaintedView,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PaintedView {
    pub repo_root: String,
    #[ts(type = "number | null")]
    pub pr_number: Option<u64>,
    pub branch: String,
    pub mode: String,
}
