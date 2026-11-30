/// Metadata for a single commit (used in History mode)
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct CommitInfo {
    pub hash: String,
    pub short_hash: String,
    pub subject: String,
    pub author: String,
    pub date: String,
    pub relative_date: String,
    pub file_count: usize,
    pub adds: usize,
    pub dels: usize,
    pub is_merge: bool,
    /// Whether `file_count`/`adds`/`dels` came from a real diffstat. `git log
    /// --shortstat` always gives one; `gh pr view --json commits` never does,
    /// and its zeros mean unknown, not an empty commit.
    #[serde(default)]
    pub diffstat_known: bool,
}
