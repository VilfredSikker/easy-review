use std::path::Path;

use er_core::review::ErReview;
use er_github::PrLookup;
use er_store::sidecar_fixtures::write_sidecar_json;
use serde_json::json;

use super::*;

const MOVED: &str = "\
diff --git a/src/b.rs b/src/b.rs
--- a/src/b.rs
+++ b/src/b.rs
@@ -1,3 +1,4 @@
 b-one
+b-inserted
-b-old
+b-new
 b-three
";

fn write_fix(er_dir: &Path, hash: &str) {
    write_sidecar_json::<ErReview>(
        er_dir,
        json!({
            "version": 1, "diff_hash": hash, "created_at": "t0",
            "files": { "src/b.rs": { "risk": "medium", "findings": [{
                "id": "f", "severity": "medium", "title": "Merge them", "description": "d",
                "line_start": 2, "line_content": "b-inserted",
                "existing_code": "b-inserted\nb-new", "improved_code": "b-fixed"
            }] } }
        }),
    );
}

fn github(post_head: &str) -> Arc<FakeGitHub> {
    Arc::new(
        FakeGitHub::default()
            .with_pr_diff_remote(Ok(MOVED.to_string()))
            .with_pr_head_oid_remote(Ok("h1".to_string()))
            .with_overview_remote(Ok(None))
            .with_commits_remote(Ok(Vec::new()))
            .with_viewer_login(Ok("you".to_string()))
            .with_lookup_pr_for_current_branch(Ok(PrLookup::Present {
                owner: "acme".to_string(),
                repo: "widgets".to_string(),
                number: 7,
            }))
            .with_pr_head_oid(Ok(post_head.to_string()))
            .with_post_line_comment(Ok(er_github::CreatedComment {
                id: 77,
                created_at: "2026-01-01T00:00:00Z".to_string(),
                author: "you".to_string(),
            })),
    )
}

fn remote_tab() -> TabDescriptor {
    TabDescriptor {
        kind: TabKind::RemotePr,
        repo_root: String::new(),
        pr_owner: Some("acme".to_string()),
        pr_repo: Some("widgets".to_string()),
        pr_number: Some(7),
        ..working_tab("")
    }
}

struct Promoted {
    outcome: Result<Reply, WorkspaceError>,
    posts: Vec<String>,
    kept: bool,
}

fn promote_in(tab: TabDescriptor, post_head: &str) -> anyhow::Result<Promoted> {
    let github = github(post_head);
    let handle = spawn(WorkspaceDeps::new(Ports {
        git: git(MOVED),
        github: github.clone(),
    }));
    let key = TabKey::next();
    handle.send_and_wait_with(
        Command::LoadTab {
            key,
            tab,
            mode: None,
        },
        WAIT,
    )?;
    let loaded = content_of(&handle.view(), key)?;
    let er_dir = Path::new(&loaded.context.er_dir);
    std::fs::create_dir_all(er_dir)?;
    write_fix(er_dir, &loaded.context.branch_diff_hash);
    handle.send_and_wait_with(Command::ReloadSidecars { key }, WAIT)?;
    let promote = Command::PromoteFindingToComment {
        context: content_of(&handle.view(), key)?.context.clone(),
        finding_id: "f".to_string(),
        body: None,
    };
    let outcome = handle.send_and_wait_with(promote, WAIT);
    let posts = github
        .calls()
        .into_iter()
        .filter(|call| call.starts_with("post_line_comment("))
        .collect();
    let kept = std::fs::read_to_string(er_dir.join("review.json"))?.contains("\"f\"");
    Ok(Promoted {
        outcome,
        posts,
        kept,
    })
}

#[test]
fn suggest_only_from_a_pr_view_at_the_pinned_head() -> anyhow::Result<()> {
    let pr = with_root(|_| {
        let pr = promote_in(remote_tab(), "h1")?;
        assert!(pr.outcome.is_ok(), "{:?}", pr.outcome);
        assert_eq!(pr.posts.len(), 1, "{:?}", pr.posts);
        let post = &pr.posts[0];
        assert!(post.contains("line_start: 2, line_end: Some(3)"), "{post}");
        assert!(
            post.contains(r#"d\n\n```suggestion\nb-fixed\n```""#),
            "{post}"
        );
        assert!(post.contains(r#"commit_id="h1""#), "{post}");
        Ok(())
    });
    let local = with_root(|repo| {
        let local = promote_in(working_tab(repo), "h1")?;
        assert!(local.outcome.is_ok(), "{:?}", local.outcome);
        assert_eq!(local.posts.len(), 1, "{:?}", local.posts);
        let post = &local.posts[0];
        assert!(!post.contains("suggestion"), "{post}");
        assert!(post.contains("line_start: 2, line_end: Some(2)"), "{post}");
        Ok(())
    });
    pr.and(local)
}

#[test]
fn suggest_post_is_refused_when_the_head_moved() -> anyhow::Result<()> {
    with_root(|_| {
        let moved = promote_in(remote_tab(), "h2")?;
        let error = moved.outcome.err().map(|error| error.to_string());
        assert!(
            error
                .as_deref()
                .is_some_and(|error| error.contains(er_core::promote::SUGGESTION_HEAD_MOVED)),
            "{error:?}"
        );
        assert!(moved.posts.is_empty(), "{:?}", moved.posts);
        assert!(moved.kept, "the finding stays when the post is refused");
        Ok(())
    })
}
