#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RemoteTips {
    pub base_tip: Option<String>,
    pub pr_head: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BaseBehind {
    pub built_from_oid: String,
    pub latest_oid: String,
    pub commits_behind: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Divergence {
    pub pr_head_oid: String,
    pub ahead: Option<usize>,
    pub unstaged_files: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Freshness {
    pub tips: RemoteTips,
    pub base: Option<BaseBehind>,
    pub divergence: Option<Divergence>,
}
