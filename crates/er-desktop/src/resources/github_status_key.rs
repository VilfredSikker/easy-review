//! The PR a tab's GitHub status belongs to, read from the PR-list cache. The
//! status resource and the diff sync both resolve it.

use std::collections::HashMap;

use er_service::app_records::sidebar::PrInfo;

pub fn resolve_github_status_key_for(
    tab: &er_service::front_end::tab_identity::TabIdentity<'_>,
    origin: Option<&str>,
    pr_cache: &HashMap<String, Vec<PrInfo>>,
) -> Option<(String, String, u64)> {
    // 1. Remote PR: slug + number directly.
    if let (Some(slug), Some(number)) = (tab.remote_repo, tab.pr_number) {
        return slug
            .split_once('/')
            .map(|(o, r)| (o.to_string(), r.to_string(), number));
    }

    let branch = tab.local_branch_view.unwrap_or(tab.current_branch);

    // ADR 0040
    if let Some(number) = tab.pr_number {
        let numbered_view = tab.local_branch_view.is_some();
        let lists: Vec<_> = pr_cache
            .iter()
            .filter(|(slug, _)| {
                !numbered_view || origin.is_some_and(|own| own.eq_ignore_ascii_case(slug))
            })
            .collect();
        return lists
            .iter()
            .find(|(_, prs)| prs.iter().any(|p| p.number == number))
            .or_else(|| {
                lists
                    .iter()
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
