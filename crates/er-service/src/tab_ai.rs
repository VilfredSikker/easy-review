use std::collections::HashSet;

use er_core::ai_state::AiState;
use er_core::annotations::{ErGithubComments, GithubComment};
use er_core::tab_identity::{ReviewBucket, TabIdentity};
use er_core::tour::ErTour;

use crate::tab_identity::{cross_tour_bucket_er_dir, pr_bucket_er_dir, tour_bucket_er_dir};

#[derive(Clone, Copy)]
pub struct TabAiLoad<'a> {
    pub identity: TabIdentity<'a>,
    pub git: &'a dyn er_git::Git,
    pub er_dir: &'a str,
    pub diff_hash: &'a str,
    pub branch_diff_hash: &'a str,
}

// ADR 0004
pub fn review_diff_hash<'a>(
    identity: &TabIdentity<'_>,
    diff_hash: &'a str,
    branch_diff_hash: &'a str,
) -> &'a str {
    match identity.review_bucket() {
        ReviewBucket::Staged | ReviewBucket::Unstaged => diff_hash,
        _ => branch_diff_hash,
    }
}

pub fn assemble_tab_ai(
    ai: &mut AiState,
    load: &TabAiLoad<'_>,
    prev_tour_stale: bool,
    prev_stale_files: HashSet<String>,
) {
    let identity = &load.identity;
    if identity.pr_number.is_some() {
        if matches!(
            identity.review_bucket(),
            ReviewBucket::Branch | ReviewBucket::Pr
        ) {
            let gh_dir =
                pr_bucket_er_dir(identity, load.git).unwrap_or_else(|| load.er_dir.to_string());
            if gh_dir != load.er_dir {
                let orphaned = ai.github_comments.take();
                ai.github_comments = adopt_pr_bucket_comments(orphaned, &gh_dir, load.er_dir);
                ai.rebuild_comment_index();
            }
        } else if ai.github_comments.take().is_some() {
            ai.rebuild_comment_index();
        }
    }

    let want_pr = identity.tour_context_is_pr();
    ai.tour = resolve_view_tour(
        tour_bucket_er_dir(identity, load.git).as_deref(),
        cross_tour_bucket_er_dir(identity, load.git).as_deref(),
        want_pr,
        load.diff_hash,
        load.branch_diff_hash,
    );
    ai.tour_stale = match ai.tour.as_ref() {
        None => false,
        Some(t) => tour_stale_for(
            &t.diff_hash,
            want_pr,
            load.diff_hash,
            load.branch_diff_hash,
            prev_tour_stale,
        ),
    };
    if ai.is_stale {
        ai.stale_files = prev_stale_files;
    }
}

pub fn tour_stale_for(
    tour_hash: &str,
    want_pr: bool,
    diff_hash: &str,
    branch_diff_hash: &str,
    prev: bool,
) -> bool {
    if !want_pr {
        return tour_hash != branch_diff_hash;
    }
    if diff_hash.len() == 64 {
        return tour_hash != diff_hash;
    }
    prev
}

fn load_tour_from_dir(dir: &str) -> Option<ErTour> {
    er_store::kinds::loader::load_tour_sidecar(dir, "tour.json")
}

pub fn resolve_view_tour(
    own_dir: Option<&str>,
    cross_dir: Option<&str>,
    want_pr: bool,
    diff_hash: &str,
    branch_diff_hash: &str,
) -> Option<ErTour> {
    let own = own_dir.and_then(load_tour_from_dir);
    let cross = match (own_dir, cross_dir) {
        (Some(o), Some(c)) if o == c => None,
        _ => cross_dir.and_then(load_tour_from_dir),
    };
    let is_fresh =
        |t: &ErTour| !tour_stale_for(&t.diff_hash, want_pr, diff_hash, branch_diff_hash, false);
    let own_fresh = own.as_ref().is_some_and(is_fresh);
    let cross_fresh = cross.as_ref().is_some_and(is_fresh);
    if own_fresh {
        own
    } else if cross_fresh {
        cross
    } else {
        own.or(cross)
    }
}

pub fn migrate_orphaned_github_comments(
    orphaned: Option<ErGithubComments>,
    pr_comments: &mut Option<ErGithubComments>,
) -> bool {
    let orphaned = match orphaned {
        Some(o) => o,
        None => return false,
    };
    let to_migrate: Vec<GithubComment> = orphaned
        .comments
        .into_iter()
        .filter(|c| c.source == "local")
        .collect();
    if to_migrate.is_empty() {
        return false;
    }

    let target = pr_comments.get_or_insert_with(|| ErGithubComments {
        version: 1,
        diff_hash: orphaned.diff_hash.clone(),
        github: None,
        comments: Vec::new(),
    });

    let mut migrated = false;
    for comment in to_migrate {
        if target.comments.iter().any(|c| c.id == comment.id) {
            continue;
        }
        target.comments.push(comment);
        migrated = true;
    }
    migrated
}

pub fn adopt_pr_bucket_comments(
    orphaned: Option<ErGithubComments>,
    gh_dir: &str,
    er_dir: &str,
) -> Option<ErGithubComments> {
    let store = er_store::layout::store();
    let scope = er_store::Scope::dir(gh_dir).ok()?;
    let has_local_orphans = orphaned
        .as_ref()
        .is_some_and(|gc| gc.comments.iter().any(|c| c.source == "local"));
    let mut migrated = false;
    let mut adopted = None;
    if has_local_orphans {
        if let Ok(updated) =
            er_store::kinds::annotation_store::update_github_comments(&store, &scope, |current| {
                let mut pr_comments = current;
                migrated = migrate_orphaned_github_comments(orphaned, &mut pr_comments);
                Ok::<_, std::convert::Infallible>(pr_comments.unwrap_or_else(|| ErGithubComments {
                    version: 1,
                    diff_hash: String::new(),
                    github: None,
                    comments: Vec::new(),
                }))
            })
        {
            adopted = Some(updated.value);
        }
        if adopted.is_some() && migrated {
            if let Ok(orphan_scope) = er_store::Scope::dir(er_dir) {
                let _ = er_store::kinds::annotation_store::delete::<ErGithubComments>(
                    &store,
                    &orphan_scope,
                );
            }
        }
    }
    adopted.or_else(|| {
        match er_store::kinds::annotation_store::load_github_comments(&store, &scope) {
            Ok(er_store::Loaded::Found(stored)) => Some(stored.value),
            _ => None,
        }
    })
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use serde_json::json;

    use super::*;

    const FULL: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const FAST: &str = "bbbbbbbbbbbbbbbb";

    fn comment(id: &str, body: &str, source: &str) -> serde_json::Value {
        json!({
            "id": id, "file": "f.txt", "hunk_index": 0, "line_start": 2, "line_end": null,
            "comment": body, "source": source
        })
    }

    fn local_comment(id: &str, body: &str) -> serde_json::Value {
        comment(id, body, "local")
    }

    fn comments(list: &[serde_json::Value]) -> ErGithubComments {
        serde_json::from_value(json!({"version": 1, "diff_hash": "hash", "comments": list}))
            .unwrap()
    }

    fn write_comments(bucket: &Path, list: &[serde_json::Value]) {
        er_store::sidecar_fixtures::write_sidecar_json::<ErGithubComments>(
            bucket,
            json!({"version": 1, "diff_hash": "hash", "comments": list}),
        );
    }

    fn stored(bucket: &Path) -> Option<ErGithubComments> {
        let scope = er_store::Scope::dir(bucket).ok()?;
        match er_store::kinds::annotation_store::load_github_comments(
            &er_store::layout::store(),
            &scope,
        )
        .ok()?
        {
            er_store::Loaded::Found(stored) => Some(stored.value),
            _ => None,
        }
    }

    fn bodies(list: Option<&ErGithubComments>) -> Vec<String> {
        list.map(|gc| gc.comments.iter().map(|c| c.comment.clone()).collect())
            .unwrap_or_default()
    }

    #[test]
    fn a_branch_tour_baselines_against_the_branch_diff_in_every_mode() {
        assert!(!tour_stale_for(
            "branch",
            false,
            "other-scope",
            "branch",
            true
        ));
        assert!(tour_stale_for("old", false, FULL, "branch", false));
    }

    #[test]
    fn a_pr_tour_compares_a_full_hash_and_keeps_its_staleness_on_a_fast_hash() {
        assert!(!tour_stale_for(FULL, true, FULL, "branch", true));
        assert!(tour_stale_for("old", true, FULL, "branch", false));
        assert!(tour_stale_for("old", true, FAST, "branch", true));
        assert!(!tour_stale_for("old", true, FAST, "branch", false));
    }

    #[test]
    fn only_local_orphans_migrate_and_an_id_already_in_the_pr_bucket_is_kept() {
        let orphaned = comments(&[
            local_comment("c1", "new local"),
            local_comment("c2", "orphan copy"),
            comment("g1", "from github", "github"),
        ]);
        let mut pr = Some(comments(&[local_comment("c2", "pr copy")]));
        assert!(migrate_orphaned_github_comments(Some(orphaned), &mut pr));
        assert_eq!(bodies(pr.as_ref()), ["pr copy", "new local"]);

        let github_only = comments(&[comment("g2", "from github", "github")]);
        let mut pr = None;
        assert!(!migrate_orphaned_github_comments(
            Some(github_only),
            &mut pr
        ));
        assert!(pr.is_none());
    }

    #[test]
    fn local_comments_survive_late_pr_number_assignment() {
        let base = tempfile::tempdir().unwrap();
        let branch = base.path().join("branch");
        let pr = base.path().join("pr");
        std::fs::create_dir_all(&branch).unwrap();
        std::fs::create_dir_all(&pr).unwrap();
        let (branch_dir, pr_dir) = (
            branch.to_string_lossy().into_owned(),
            pr.to_string_lossy().into_owned(),
        );

        er_store::root::with_test_storage_root(base.path(), || {
            write_comments(
                &branch,
                &[
                    local_comment("c1", "comment one"),
                    local_comment("c2", "comment two"),
                ],
            );

            let adopted = adopt_pr_bucket_comments(stored(&branch), &pr_dir, &branch_dir);
            let after = bodies(adopted.as_ref());
            assert_eq!(
                after.len(),
                2,
                "local comments must survive late pr_number assignment (found {after:?})"
            );
            assert!(after.iter().any(|c| c == "comment one"));
            assert!(after.iter().any(|c| c == "comment two"));
            assert_eq!(
                bodies(stored(&pr).as_ref()),
                after,
                "the PR bucket holds them"
            );
            assert!(stored(&branch).is_none(), "the orphan file is removed");

            write_comments(&branch, &[local_comment("c3", "comment three")]);
            let adopted = adopt_pr_bucket_comments(stored(&branch), &pr_dir, &branch_dir);
            assert_eq!(
                bodies(adopted.as_ref()).len(),
                3,
                "all three local comments should be visible"
            );
        });
    }
}
