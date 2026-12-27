//! ADR 0181
use er_service::app_records::sidebar::PrInfo;
use er_service::front_end::pr_open_entry::PrOpenFreshness;

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrOpenHint {
    pub base_ref: String,
    pub head_ref: String,
    pub head_oid: String,
    pub updated_at: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub author: String,
}

pub(super) fn freshness_from_hint(hint: &PrOpenHint) -> PrOpenFreshness {
    PrOpenFreshness {
        base_branch: hint.base_ref.clone(),
        head_branch: hint.head_ref.clone(),
        head_oid: hint.head_oid.clone(),
        updated_at: hint.updated_at.clone(),
    }
}

pub(crate) fn freshness_from_pr_info(pr: &PrInfo, diff_head_oid: Option<&str>) -> PrOpenFreshness {
    PrOpenFreshness {
        base_branch: pr.base_ref.clone(),
        head_branch: pr.head_ref.clone(),
        head_oid: diff_head_oid
            .filter(|oid| !oid.trim().is_empty())
            .map(|oid| oid.to_string())
            .unwrap_or_else(|| pr.head_oid.clone()),
        updated_at: pr.updated_at.clone(),
    }
}

pub(super) fn open_hint(pr: &PrInfo) -> PrOpenHint {
    PrOpenHint {
        base_ref: pr.base_ref.clone(),
        head_ref: pr.head_ref.clone(),
        head_oid: pr.head_oid.clone(),
        updated_at: pr.updated_at.clone(),
        title: pr.title.clone(),
        author: pr.author.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn freshness_from_pr_info_matches_hint_open() {
        let pr = PrInfo {
            number: 1112,
            title: "Add feature".into(),
            head_ref: "feature".into(),
            state: "OPEN".into(),
            is_draft: false,
            author: "alice".into(),
            assignees: vec![],
            reviewers: vec![],
            checks_state: None,
            review_decision: None,
            merged_at: None,
            approved_by_me: false,
            base_ref: "main".into(),
            head_oid: "headoid123".into(),
            updated_at: "2026-05-17T10:00:00Z".into(),
            latest_reviewer_states: vec![],
        };
        let hint = PrOpenHint {
            base_ref: pr.base_ref.clone(),
            head_ref: pr.head_ref.clone(),
            head_oid: pr.head_oid.clone(),
            updated_at: pr.updated_at.clone(),
            title: pr.title.clone(),
            author: String::new(),
        };

        assert_eq!(
            freshness_from_pr_info(&pr, Some(&pr.head_oid)),
            freshness_from_hint(&hint),
            "post-sync freshness must match the sidebar-hint open freshness"
        );

        assert_eq!(
            freshness_from_pr_info(&pr, Some("diffoid999")).head_oid,
            "diffoid999"
        );
        assert_eq!(freshness_from_pr_info(&pr, None).head_oid, "headoid123");
        assert_eq!(
            freshness_from_pr_info(&pr, Some("   ")).head_oid,
            "headoid123"
        );

        let mut moved = pr.clone();
        moved.updated_at = "2026-05-17T11:00:00Z".into();
        assert_ne!(
            freshness_from_pr_info(&moved, Some(&moved.head_oid)),
            freshness_from_hint(&hint),
            "an advanced updated_at must change the freshness value"
        );

        assert_ne!(
            freshness_from_pr_info(&pr, Some("newheadoid456")),
            freshness_from_hint(&hint),
            "a changed head_oid alone must change the freshness"
        );
    }
}
