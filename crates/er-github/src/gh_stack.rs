use anyhow::{anyhow, Result};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StackEntry {
    pub branch: String,
    pub pr_number: Option<u64>,
    pub pr_url: Option<String>,
    pub pr_state: Option<String>,
    pub is_current: bool,
    pub is_merged: bool,
    pub is_queued: bool,
    pub needs_rebase: bool,
}

impl StackEntry {
    pub fn is_openable(&self) -> bool {
        self.pr_number.is_some() && self.pr_url.as_deref().is_some_and(|u| !u.is_empty())
    }

    pub fn pr_label(&self) -> String {
        match self.pr_number {
            Some(n) => format!("#{n}"),
            None => String::new(),
        }
    }

    pub fn state_label(&self) -> String {
        let status = self.status_label();
        if self.is_current {
            format!("{status} · current")
        } else {
            status
        }
    }

    pub fn status_label(&self) -> String {
        if self.pr_number.is_none() {
            return "no PR yet".to_string();
        }

        let mut parts: Vec<String> = Vec::new();
        if self.is_merged || self.pr_state.as_deref() == Some("MERGED") {
            parts.push("merged".into());
        } else if self.is_queued || self.pr_state.as_deref() == Some("QUEUED") {
            parts.push("queued".into());
        } else {
            parts.push(match self.pr_state.as_deref() {
                Some(state) => state.to_ascii_lowercase(),
                None => "open".into(),
            });
        }
        if self.needs_rebase {
            parts.push("needs rebase".into());
        }
        parts.join(" · ")
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stack {
    pub trunk: String,
    pub current_branch: Option<String>,
    pub entries: Vec<StackEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StackInfo {
    Stack(Stack),
    Unavailable(String),
    Failed(String),
}

impl StackInfo {
    pub fn rows(&self) -> Vec<StackRow> {
        match self {
            Self::Unavailable(reason) | Self::Failed(reason) => vec![StackRow {
                label: "Stacked PRs".into(),
                hint: String::new(),
                description: reason.clone(),
                enabled: false,
                pr_number: None,
                pr_url: None,
            }],
            Self::Stack(stack) => stack.rows(),
        }
    }
}

impl Stack {
    pub fn rows(&self) -> Vec<StackRow> {
        let mut rows: Vec<StackRow> = self
            .entries
            .iter()
            .map(|entry| StackRow {
                label: entry.branch.clone(),
                hint: entry.pr_label(),
                description: entry.state_label(),
                enabled: entry.is_openable(),
                pr_number: entry.pr_number,
                pr_url: entry.pr_url.clone(),
            })
            .collect();

        if !self.trunk.is_empty() && !self.entries.iter().any(|e| e.branch == self.trunk) {
            rows.push(StackRow {
                label: self.trunk.clone(),
                hint: String::new(),
                description: "trunk".into(),
                enabled: false,
                pr_number: None,
                pr_url: None,
            });
        }

        rows
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StackRow {
    pub label: String,
    pub hint: String,
    pub description: String,
    pub enabled: bool,
    pub pr_number: Option<u64>,
    pub pr_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StackSource {
    Checkout(String),
    PrChain { repo: String, head: String },
}

impl StackSource {
    pub fn describe(&self) -> String {
        match self {
            Self::Checkout(root) => format!("gh stack view in {root}"),
            Self::PrChain { repo, head } => format!("PR chain {repo} @ {head}"),
        }
    }
}

pub fn load_from(source: &StackSource) -> StackInfo {
    load_from_with(&*crate::default_handle(), source)
}

pub fn load_from_with(github: &dyn crate::GitHub, source: &StackSource) -> StackInfo {
    match source {
        StackSource::Checkout(root) => load_with(github, root),
        StackSource::PrChain { repo, head } => match github.open_pr_refs_json(repo) {
            Ok(json) => match parse_pr_refs_json(&json) {
                Ok(prs) => match stack_from_pr_chain(&prs, head) {
                    Some(stack) => StackInfo::Stack(stack),
                    None => StackInfo::Unavailable(format!("{head} is not part of a stack")),
                },
                Err(e) => StackInfo::Failed(compact_reason(&format!("unexpected PR list: {e}"))),
            },
            Err(e) => StackInfo::Failed(compact_reason(&e.to_string())),
        },
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
pub struct ChainPr {
    pub number: u64,
    #[serde(default)]
    pub url: String,
    #[serde(rename = "headRefName")]
    pub head: String,
    #[serde(rename = "baseRefName")]
    pub base: String,
}

pub fn parse_pr_refs_json(json: &str) -> Result<Vec<ChainPr>> {
    serde_json::from_str(json).map_err(|e| anyhow!("invalid PR list JSON: {e}"))
}

// ADR 0180
const TRUNK_BRANCHES: [&str; 4] = ["main", "master", "develop", "dev"];

// ADR 0180
pub fn stack_from_pr_chain(prs: &[ChainPr], head: &str) -> Option<Stack> {
    let by_head = |branch: &str| {
        prs.iter()
            .filter(|p| p.head == branch && !TRUNK_BRANCHES.contains(&p.head.as_str()))
            .min_by_key(|p| p.number)
    };
    let current = by_head(head)?;

    let mut seen = vec![current.number];
    let mut below: Vec<&ChainPr> = Vec::new();
    let mut cursor = current;
    while let Some(parent) = by_head(&cursor.base).filter(|p| !seen.contains(&p.number)) {
        seen.push(parent.number);
        below.push(parent);
        cursor = parent;
    }
    let trunk = cursor.base.clone();

    let mut above: Vec<&ChainPr> = Vec::new();
    let mut cursor = current;
    while let Some(child) = prs
        .iter()
        .filter(|p| p.base == cursor.head && !seen.contains(&p.number))
        .min_by_key(|p| p.number)
    {
        seen.push(child.number);
        above.push(child);
        cursor = child;
    }

    if below.is_empty() && above.is_empty() {
        return None;
    }

    let entry = |pr: &ChainPr| StackEntry {
        branch: pr.head.clone(),
        pr_number: Some(pr.number),
        pr_url: Some(pr.url.clone()).filter(|u| !u.is_empty()),
        pr_state: Some("OPEN".into()),
        is_current: pr.number == current.number,
        is_merged: false,
        is_queued: false,
        needs_rebase: false,
    };
    let entries = above
        .iter()
        .rev()
        .copied()
        .chain(std::iter::once(current))
        .chain(below.iter().copied())
        .map(entry)
        .collect();

    Some(Stack {
        trunk,
        current_branch: Some(head.to_string()),
        entries,
    })
}

pub fn load_with(github: &dyn crate::GitHub, repo_root: &str) -> StackInfo {
    match github.stack_view_json(repo_root) {
        Ok(json) => match parse_view_json(&json) {
            Ok(stack) => StackInfo::Stack(stack),
            Err(e) => StackInfo::Failed(compact_reason(&format!("unexpected stack output: {e}"))),
        },
        Err(e) => {
            let raw = e.to_string();
            if is_expected_unavailable(&raw) {
                StackInfo::Unavailable(compact_reason(&raw))
            } else {
                StackInfo::Failed(compact_reason(&raw))
            }
        }
    }
}

fn is_expected_unavailable(raw: &str) -> bool {
    raw.contains("is not part of a stack") || raw.contains("gh extension install")
}

fn compact_reason(raw: &str) -> String {
    if raw.contains("gh extension install") {
        return "gh stack extension not installed".into();
    }

    let cleaned = raw
        .lines()
        .map(|l| l.trim().trim_start_matches('✗').trim())
        .find(|l| !l.is_empty())
        .unwrap_or("unavailable");

    if cleaned.chars().count() > 72 {
        let truncated: String = cleaned.chars().take(69).collect();
        format!("{}…", truncated)
    } else {
        cleaned.to_string()
    }
}

pub fn parse_view_json(json: &str) -> Result<Stack> {
    let view: ViewJson =
        serde_json::from_str(json).map_err(|e| anyhow!("invalid stack JSON: {e}"))?;
    if view.branches.is_empty() {
        return Err(anyhow!("stack has no branches"));
    }

    let mut entries: Vec<StackEntry> = view
        .branches
        .into_iter()
        .map(|b| {
            let pr = b.pr;
            StackEntry {
                is_current: b.is_current,
                is_merged: b.is_merged,
                is_queued: b.is_queued,
                needs_rebase: b.needs_rebase,
                pr_number: pr.as_ref().map(|p| p.number),
                pr_url: pr.as_ref().map(|p| p.url.clone()).filter(|u| !u.is_empty()),
                pr_state: pr.and_then(|p| p.state),
                branch: b.name,
            }
        })
        .collect();

    entries.reverse();

    Ok(Stack {
        trunk: view.trunk,
        current_branch: view.current_branch,
        entries,
    })
}

#[derive(Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct ViewJson {
    #[serde(default)]
    trunk: String,
    #[serde(default)]
    current_branch: Option<String>,
    #[serde(default)]
    branches: Vec<ViewBranch>,
}

#[derive(Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct ViewBranch {
    name: String,
    #[serde(default)]
    is_current: bool,
    #[serde(default)]
    is_merged: bool,
    #[serde(default)]
    is_queued: bool,
    #[serde(default)]
    needs_rebase: bool,
    #[serde(default)]
    pr: Option<ViewPr>,
}

#[derive(Debug, serde::Deserialize)]
struct ViewPr {
    number: u64,
    #[serde(default)]
    url: String,
    #[serde(default)]
    state: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> String {
        serde_json::json!({
            "trunk": "main",
            "currentBranch": "feat/api",
            "branches": [
                {
                    "name": "feat/auth",
                    "head": "aaa1111",
                    "base": "bbb2222",
                    "isCurrent": false,
                    "isMerged": true,
                    "isQueued": false,
                    "needsRebase": false,
                    "pr": { "number": 41, "url": "https://github.com/o/r/pull/41", "state": "MERGED" }
                },
                {
                    "name": "feat/api",
                    "head": "ccc3333",
                    "base": "ddd4444",
                    "isCurrent": true,
                    "isMerged": false,
                    "isQueued": false,
                    "needsRebase": true,
                    "pr": { "number": 42, "url": "https://github.com/o/r/pull/42", "state": "OPEN" }
                },
                {
                    "name": "feat/ui",
                    "head": "eee5555",
                    "base": "fff6666",
                    "isCurrent": false,
                    "isMerged": false,
                    "isQueued": true,
                    "needsRebase": false,
                    "pr": { "number": 43, "url": "https://github.com/o/r/pull/43", "state": "QUEUED" }
                }
            ]
        })
        .to_string()
    }

    #[test]
    fn parses_trunk_and_current_branch() {
        let stack = parse_view_json(&fixture()).unwrap();
        assert_eq!(stack.trunk, "main");
        assert_eq!(stack.current_branch.as_deref(), Some("feat/api"));
    }

    #[test]
    fn orders_top_of_stack_first() {
        let stack = parse_view_json(&fixture()).unwrap();
        let branches: Vec<&str> = stack.entries.iter().map(|e| e.branch.as_str()).collect();
        assert_eq!(branches, vec!["feat/ui", "feat/api", "feat/auth"]);
    }

    #[test]
    fn carries_pr_numbers_urls_and_flags() {
        let stack = parse_view_json(&fixture()).unwrap();
        let top = &stack.entries[0];
        assert_eq!(top.pr_number, Some(43));
        assert_eq!(
            top.pr_url.as_deref(),
            Some("https://github.com/o/r/pull/43")
        );
        assert!(top.is_queued);

        let middle = &stack.entries[1];
        assert!(middle.is_current);
        assert!(middle.needs_rebase);

        let bottom = &stack.entries[2];
        assert!(bottom.is_merged);
    }

    #[test]
    fn layer_without_a_pr_is_kept_but_not_openable() {
        let json = serde_json::json!({
            "trunk": "main",
            "currentBranch": "feat/auth",
            "branches": [
                { "name": "feat/auth", "isCurrent": true, "isMerged": false, "isQueued": false, "needsRebase": false }
            ]
        })
        .to_string();
        let stack = parse_view_json(&json).unwrap();
        let entry = &stack.entries[0];
        assert_eq!(entry.pr_number, None);
        assert_eq!(entry.pr_url, None);
        assert!(!entry.is_openable());

        let rows = stack.rows();
        assert_eq!(rows[0].hint, "");
        assert!(!rows[0].enabled);
        assert_eq!(rows[0].description, "no PR yet · current");
    }

    #[test]
    fn empty_pr_url_is_not_openable() {
        let json = serde_json::json!({
            "trunk": "main",
            "branches": [
                { "name": "feat/auth", "pr": { "number": 41, "url": "", "state": "OPEN" } }
            ]
        })
        .to_string();
        let stack = parse_view_json(&json).unwrap();
        assert_eq!(stack.entries[0].pr_number, Some(41));
        assert!(!stack.entries[0].is_openable());
    }

    #[test]
    fn rows_show_branch_and_pr_number_with_state() {
        let rows = parse_view_json(&fixture()).unwrap().rows();
        assert_eq!(rows[0].label, "feat/ui");
        assert_eq!(rows[0].hint, "#43");
        assert_eq!(rows[0].description, "queued");
        assert!(rows[0].enabled);

        assert_eq!(rows[1].label, "feat/api");
        assert_eq!(rows[1].hint, "#42");
        assert_eq!(rows[1].description, "open · needs rebase · current");

        assert_eq!(rows[2].description, "merged");
    }

    #[test]
    fn rows_append_the_trunk_last() {
        let rows = parse_view_json(&fixture()).unwrap().rows();
        assert_eq!(rows.len(), 4);
        let trunk = rows.last().unwrap();
        assert_eq!(trunk.label, "main");
        assert_eq!(trunk.description, "trunk");
        assert!(!trunk.enabled);
        assert_eq!(trunk.hint, "");
    }

    #[test]
    fn trunk_is_not_duplicated_when_the_extension_lists_it() {
        let json = serde_json::json!({
            "trunk": "main",
            "branches": [
                { "name": "main" },
                { "name": "feat/auth", "pr": { "number": 41, "url": "https://github.com/o/r/pull/41", "state": "OPEN" } }
            ]
        })
        .to_string();
        let rows = parse_view_json(&json).unwrap().rows();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].label, "feat/auth");
        assert_eq!(rows[1].label, "main");
    }

    #[test]
    fn tolerates_unknown_and_missing_fields() {
        let json = serde_json::json!({
            "trunk": "main",
            "somethingNew": true,
            "branches": [
                { "name": "feat/a", "pr": { "number": 7, "url": "https://github.com/o/r/pull/7", "state": "OPEN", "draft": false }, "extra": 1 }
            ]
        })
        .to_string();
        let stack = parse_view_json(&json).unwrap();
        assert_eq!(stack.entries[0].pr_number, Some(7));
        assert_eq!(stack.entries[0].pr_state.as_deref(), Some("OPEN"));
    }

    #[test]
    fn malformed_json_is_an_error() {
        assert!(parse_view_json("not json").is_err());
        assert!(parse_view_json("").is_err());
        assert!(parse_view_json("[]").is_err());
    }

    #[test]
    fn json_without_branches_is_an_error() {
        assert!(parse_view_json(r#"{"trunk":"main","branches":[]}"#).is_err());
    }

    #[test]
    fn unavailable_yields_one_disabled_row() {
        let info = StackInfo::Unavailable("current branch is not part of a stack".into());
        let rows = info.rows();
        assert_eq!(rows.len(), 1);
        assert!(!rows[0].enabled);
        assert_eq!(rows[0].description, "current branch is not part of a stack");
        assert!(matches!(info, StackInfo::Unavailable(_)));
    }

    #[test]
    fn failed_renders_like_unavailable() {
        let info = StackInfo::Failed("Failed to run `gh stack view`".into());
        let rows = info.rows();
        assert_eq!(rows.len(), 1);
        assert!(!rows[0].enabled);
        assert_eq!(rows[0].description, "Failed to run `gh stack view`");
    }

    #[test]
    fn only_the_documented_steady_states_are_expected() {
        assert!(is_expected_unavailable(
            "✗ current branch \"feat/x\" is not part of a stack"
        ));
        assert!(is_expected_unavailable(
            "To install it, run:\n  gh extension install github/gh-stack"
        ));
        assert!(!is_expected_unavailable("Failed to run `gh stack view`"));
        assert!(!is_expected_unavailable(
            "gh: Not logged in to any GitHub hosts"
        ));
        assert!(!is_expected_unavailable("HTTP 502 from api.github.com"));
    }

    #[test]
    fn missing_extension_reason_is_concise() {
        let raw = "gh stack is available as an official extension.\nTo install it, run:\n  gh extension install github/gh-stack";
        assert_eq!(compact_reason(raw), "gh stack extension not installed");
    }

    #[test]
    fn not_in_a_stack_reason_drops_the_diagnostic_prefix() {
        let raw = "✗ current branch \"gh-stack-support\" is not part of a stack";
        assert_eq!(
            compact_reason(raw),
            "current branch \"gh-stack-support\" is not part of a stack"
        );
    }

    #[test]
    fn long_reasons_are_truncated() {
        let raw = "x".repeat(200);
        let reason = compact_reason(&raw);
        assert!(reason.chars().count() <= 72);
        assert!(reason.ends_with('…'));
    }

    #[test]
    fn empty_reason_falls_back() {
        assert_eq!(compact_reason("   \n  "), "unavailable");
    }

    fn chain_pr(number: u64, head: &str, base: &str) -> ChainPr {
        ChainPr {
            number,
            url: format!("https://github.com/o/r/pull/{number}"),
            head: head.into(),
            base: base.into(),
        }
    }

    fn discovery_prs() -> Vec<ChainPr> {
        vec![
            chain_pr(1573, "data-export", "main"),
            chain_pr(1512, "plate-designer", "dev-7332"),
            chain_pr(1511, "dev-7332", "dev-7331"),
            chain_pr(1507, "dev-7331", "dev-7330"),
            chain_pr(1506, "dev-7330", "main"),
            chain_pr(1400, "main", "production"),
        ]
    }

    fn numbers(stack: &Stack) -> Vec<u64> {
        stack.entries.iter().filter_map(|e| e.pr_number).collect()
    }

    #[test]
    fn pr_chain_from_the_top_layer_walks_down_to_the_trunk() {
        let stack = stack_from_pr_chain(&discovery_prs(), "plate-designer").expect("stack");
        assert_eq!(numbers(&stack), vec![1512, 1511, 1507, 1506]);
        assert_eq!(stack.trunk, "main");
        assert!(stack.entries[0].is_current);
        assert!(stack.entries[1..].iter().all(|e| !e.is_current));
        assert!(stack.entries.iter().all(|e| e.is_openable()));
    }

    #[test]
    fn pr_chain_from_a_middle_layer_walks_both_ways() {
        let stack = stack_from_pr_chain(&discovery_prs(), "dev-7331").expect("stack");
        assert_eq!(numbers(&stack), vec![1512, 1511, 1507, 1506]);
        assert!(stack.entries[2].is_current);
    }

    #[test]
    fn pr_chain_for_a_lone_pr_is_not_a_stack() {
        assert!(stack_from_pr_chain(&discovery_prs(), "data-export").is_none());
        assert!(stack_from_pr_chain(&discovery_prs(), "no-such-branch").is_none());
    }

    #[test]
    fn pr_chain_follows_the_oldest_child_and_survives_cycles() {
        let prs = vec![
            chain_pr(1, "base", "main"),
            chain_pr(3, "right", "base"),
            chain_pr(2, "left", "base"),
        ];
        let stack = stack_from_pr_chain(&prs, "base").expect("stack");
        assert_eq!(numbers(&stack), vec![2, 1]);

        let cycle = vec![chain_pr(1, "a", "b"), chain_pr(2, "b", "a")];
        let stack = stack_from_pr_chain(&cycle, "a").expect("stack");
        assert_eq!(numbers(&stack).len(), 2);
    }

    #[test]
    fn parse_pr_refs_reads_gh_json() {
        let json = r#"[{"number":1506,"url":"https://x/1506","headRefName":"dev-7330","baseRefName":"main"}]"#;
        let prs = parse_pr_refs_json(json).expect("parses");
        assert_eq!(
            prs,
            vec![ChainPr {
                number: 1506,
                url: "https://x/1506".into(),
                head: "dev-7330".into(),
                base: "main".into()
            }]
        );
        assert!(parse_pr_refs_json("nope").is_err());
    }
}
