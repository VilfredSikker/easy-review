#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct PrOverviewData {
    pub number: u64,
    pub title: String,
    pub body: String,
    pub state: String,
    pub author: String,
    pub url: String,
    pub base_branch: String,
    pub head_branch: String,
    pub checks: Vec<CiCheck>,
    pub reviewers: Vec<ReviewerStatus>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checks_error: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct CiCheck {
    pub name: String,
    pub status: String,
    pub conclusion: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ReviewerStatus {
    pub login: String,
    pub state: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit_oid: Option<String>,
}
