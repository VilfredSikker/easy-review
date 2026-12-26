#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct BackgroundTaskTarget {
    pub repo_root: String,
    pub er_dir: String,
    pub branch_label: String,
    pub base_branch: String,
    pub scope: String,
    pub pr_number: Option<u64>,
    pub remote_repo: Option<String>,
    pub managed_local: bool,
}

impl BackgroundTaskTarget {
    pub fn key(&self) -> String {
        format!(
            "{}|{}|{}|{}|{}|{}",
            self.repo_root,
            self.branch_label,
            self.base_branch,
            self.scope,
            self.pr_number.map(|n| n.to_string()).unwrap_or_default(),
            self.remote_repo.clone().unwrap_or_default(),
        )
    }

    pub fn display_label(&self) -> String {
        if let (Some(slug), Some(n)) = (&self.remote_repo, self.pr_number) {
            return format!("{}#{}", slug, n);
        }
        if self.branch_label.is_empty() {
            self.repo_root.clone()
        } else {
            self.branch_label.clone()
        }
    }
}

pub fn kind_label(kind: &str) -> String {
    match kind {
        "" | "review" | "general" => "Review".to_string(),
        "tour" => "Guide".to_string(),
        "setup" => "Setup".to_string(),
        other if other.starts_with("diagram:") => {
            let sub = other.trim_start_matches("diagram:");
            format!("Diagram ({})", crate::diagram::diagram_kind_label(sub))
        }
        other => {
            let id = other.strip_prefix("expert:").unwrap_or(other);
            crate::experts::agent_label_for_id(id).to_string()
        }
    }
}
