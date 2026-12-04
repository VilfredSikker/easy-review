//! The freshness key an opened or synced PR is cached under, built from the
//! sidebar's hint or from a fetched `PrInfo`. The tab-open routes and the diff
//! sync both build it, so the two builders sit together.

use er_service::app_records::sidebar::PrInfo;
use er_service::front_end::pr_open_entry::PrOpenFreshness;

/// Hint passed from the frontend sidebar when opening or prefetching a PR.
/// Carries the freshness fields the sidebar already has from `gh pr list`,
/// so we can skip a `gh pr view` round-trip.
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

/// Build the freshness key from a freshly-fetched `PrInfo` (the same metadata the
/// sidebar carries). `sync_pr` uses this to persist the refreshed diff so the next
/// open is a cache hit. It must agree field-for-field with `freshness_from_hint`
/// (sidebar-hint open) and `run_gh_pr_view_for_open` (no-hint open) — otherwise a
/// freshness mismatch makes every post-sync open a (safe) miss. `diff_head_oid` is
/// the oid the cached diff was actually computed against (`tab.last_diff_head_oid`,
/// set in `refetch_and_refresh_diff`); it falls back to the PR head oid. Pinning the
/// diff's own oid keeps the post-Sync reopen a clean hit — the persisted oid matches
/// the diff it was built against, so the staleness pill stays dark until the head
/// actually moves again.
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

/// The open hint an inbox PR open takes from its cached PR.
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
        // `sync_pr` persists the refreshed diff under `freshness_from_pr_info`. The
        // hint open (base-only gate) renders it from cache and seeds the staleness
        // pill with the entry's `head_oid`, so that oid must equal what the open path
        // computes — `freshness_from_hint` (sidebar) and the equivalent `gh pr view`
        // (no-hint). This test pins that field-for-field contract: divergence would
        // falsely light the pill on a clean post-sync reopen.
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

        // Same head → identical freshness → the post-sync reopen renders from cache
        // with the staleness pill dark.
        assert_eq!(
            freshness_from_pr_info(&pr, Some(&pr.head_oid)),
            freshness_from_hint(&hint),
            "post-sync freshness must match the sidebar-hint open freshness"
        );

        // The diff's own oid wins (the cached diff was computed against it); an
        // empty/whitespace oid falls back to the PR head oid.
        assert_eq!(
            freshness_from_pr_info(&pr, Some("diffoid999")).head_oid,
            "diffoid999"
        );
        assert_eq!(freshness_from_pr_info(&pr, None).head_oid, "headoid123");
        assert_eq!(
            freshness_from_pr_info(&pr, Some("   ")).head_oid,
            "headoid123"
        );

        // Negative (timestamp): an advanced `updated_at` must be reflected in the
        // freshness value. (The head is unchanged, so the cached diff is identical —
        // a benign clean hit; the pill, which watches head_oid, stays dark.)
        let mut moved = pr.clone();
        moved.updated_at = "2026-05-17T11:00:00Z".into();
        assert_ne!(
            freshness_from_pr_info(&moved, Some(&moved.head_oid)),
            freshness_from_hint(&hint),
            "an advanced updated_at must change the freshness value"
        );

        // Negative (oid): a moved head with the SAME timestamp must still change the
        // freshness — it pins `head_oid`, so a post-sync entry carries the new oid and
        // a reopen lights the stale pill if the head moves again. Guards against a
        // regression that only compared `updated_at`.
        assert_ne!(
            freshness_from_pr_info(&pr, Some("newheadoid456")),
            freshness_from_hint(&hint),
            "a changed head_oid alone must change the freshness"
        );
    }
}
