//! The PR a tab's GitHub status belongs to, read from the PR-list cache. The
//! status resource and the diff sync both resolve it.

use std::collections::HashMap;

use er_service::app_records::sidebar::PrInfo;

/// [`resolve_github_status_key`] over a tab's identity, which the desktop
/// reads from the tab's published content.
pub fn resolve_github_status_key_for(
    tab: &er_service::front_end::tab_identity::TabIdentity<'_>,
    pr_cache: &HashMap<String, Vec<PrInfo>>,
) -> Option<(String, String, u64)> {
    // 1. Remote PR: slug + number directly.
    if let (Some(slug), Some(number)) = (tab.remote_repo, tab.pr_number) {
        return slug
            .split_once('/')
            .map(|(o, r)| (o.to_string(), r.to_string(), number));
    }

    let branch = tab.local_branch_view.unwrap_or(tab.current_branch);

    // 2. Local PR tab: trust the tab's own pr_number; only resolve the slug.
    //    When the tab knows its own remote (local PR tabs resolve it from the
    //    repo's git remote), restrict the slug search to that repo — otherwise
    //    a PR number that exists in several repos (e.g. #73 in both easy-review
    //    and design-system) matches an arbitrary repo's PR.
    if let Some(number) = tab.pr_number {
        let matches = |slug: &str, prs: &[PrInfo]| {
            let in_repo = tab
                .remote_repo
                .map(|r| r.eq_ignore_ascii_case(slug))
                .unwrap_or(true);
            in_repo && prs.iter().any(|p| p.number == number)
        };
        return pr_cache
            .iter()
            .find(|(slug, prs)| matches(slug, prs))
            .or_else(|| {
                pr_cache
                    .iter()
                    .filter(|(slug, _)| {
                        tab.remote_repo
                            .map(|r| r.eq_ignore_ascii_case(slug))
                            .unwrap_or(true)
                    })
                    .find(|(_, prs)| prs.iter().any(|p| p.head_ref == branch))
            })
            .and_then(|(slug, _)| {
                slug.split_once('/')
                    .map(|(o, r)| (o.to_string(), r.to_string(), number))
            });
    }

    // 3. Plain branch / working tab: match by head_ref, preferring an OPEN PR.
    //    When the tab knows its own remote (branch tabs resolve it from the
    //    repo's git remote), restrict the match to that repo — otherwise a
    //    branch name that exists in several repos matches an arbitrary PR in
    //    the wrong one.
    pr_cache
        .iter()
        .filter(|(slug, _)| {
            tab.remote_repo
                .map(|r| r.eq_ignore_ascii_case(slug))
                .unwrap_or(true)
        })
        .find_map(|(slug, prs)| {
            prs.iter()
                .filter(|p| p.head_ref == branch)
                .min_by_key(|p| if p.state == "OPEN" { 0 } else { 1 })
                .and_then(|p| {
                    slug.split_once('/')
                        .map(|(o, r)| (o.to_string(), r.to_string(), p.number))
                })
        })
}
