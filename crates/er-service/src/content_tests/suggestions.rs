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
    Arc::new(github_at(post_head))
}

fn github_at(post_head: &str) -> FakeGitHub {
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
        }))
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
            post.contains(
                r#"body: "```suggestion\nb-fixed\n```\n\nMerge them\n\nd\n\n<!-- er-finding:v2:"#
            ),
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

fn remote_content(mode: DiffMode, er_dir: &Path) -> anyhow::Result<Arc<crate::TabContent>> {
    let mut loaded = loaded_tab("");
    let slug = Some("acme/widgets".to_string());
    loaded.tab.mode = mode;
    loaded.tab.remote_repo = slug.clone();
    loaded.tab.pr_number = Some(7);
    loaded.context.is_remote = true;
    loaded.context.remote_repo = slug;
    loaded.context.pr_number = Some(7);
    loaded.context.er_dir = er_dir.to_string_lossy().into_owned();
    loaded.context.comments_dir = er_dir.join("comments").to_string_lossy().into_owned();
    loaded.context.diff_hash = "shown".to_string();
    loaded.context.branch_diff_hash = "shown".to_string();
    loaded
        .diff
        .set_files(er_core::diff::parse::parse_diff(MOVED));
    loaded.diff.meta_mut().raw = MOVED.to_string();
    loaded.diff.meta_mut().diff_hash = "shown".to_string();
    loaded.diff.meta_mut().preview_head_oid = Some("h1".to_string());
    let mut state = crate::workspace::WorkspaceState::new();
    let key = TabKey::next();
    state
        .apply_patch(ContentPatch::Loaded {
            key,
            since: None,
            loaded,
        })
        .map_err(|refused| anyhow::anyhow!("{refused}"))?;
    content_of(state.view(), key)
}

fn promote_shown(mode: DiffMode, body: Option<&str>) -> anyhow::Result<Promoted> {
    let mut promoted = None;
    with_root(|repo| {
        let er_dir = Path::new(repo).join("er");
        std::fs::create_dir_all(er_dir.join("comments"))?;
        write_fix(&er_dir, "shown");
        let content = remote_content(mode, &er_dir)?;
        let github = github("h1");
        let deps = WorkspaceDeps::new(Ports {
            git: git(MOVED),
            github: github.clone(),
        });
        let outcome = crate::github_comments::promote_finding_to_comment(
            &deps,
            &content.context,
            Some(&content),
            "f",
            body.map(str::to_string),
        )
        .map(|(id, _)| Reply::CommentPromoted { id });
        let posts = github
            .calls()
            .into_iter()
            .filter(|call| call.starts_with("post_line_comment("))
            .collect();
        let kept = std::fs::read_to_string(er_dir.join("review.json"))?.contains("\"f\"");
        promoted = Some(Promoted {
            outcome,
            posts,
            kept,
        });
        Ok(())
    })?;
    promoted.ok_or_else(|| anyhow::anyhow!("nothing promoted"))
}

#[test]
fn a_view_that_is_not_the_pr_diff_posts_prose_though_it_carries_the_head() -> anyhow::Result<()> {
    let pr = promote_shown(DiffMode::PrDiff, None)?;
    assert!(pr.outcome.is_ok(), "{:?}", pr.outcome);
    assert!(pr.posts[0].contains("```suggestion"), "{:?}", pr.posts);
    for mode in [DiffMode::History, DiffMode::Tour, DiffMode::Conflicts] {
        let prose = promote_shown(mode, None)?;
        assert!(prose.outcome.is_ok(), "{mode:?}: {:?}", prose.outcome);
        assert_eq!(prose.posts.len(), 1, "{mode:?}");
        assert!(
            !prose.posts[0].contains("suggestion"),
            "{mode:?}: {:?}",
            prose.posts
        );
        assert!(
            prose.posts[0].contains("line_end: Some(2)"),
            "{mode:?}: {:?}",
            prose.posts
        );

        let fenced = promote_shown(mode, Some("x\n```suggestion\nb-fixed\n```"))?;
        let error = fenced.outcome.err().map(|error| error.to_string());
        assert!(
            error
                .as_deref()
                .is_some_and(|error| error.contains("only from the PR's own view")),
            "{mode:?}: {error:?}"
        );
        assert!(fenced.posts.is_empty(), "{mode:?}");
        assert!(fenced.kept, "{mode:?}");
    }
    Ok(())
}

#[test]
fn the_wire_previews_the_body_a_null_promote_posts() -> anyhow::Result<()> {
    with_root(|repo| {
        for (tab, suggested) in [(remote_tab(), true), (working_tab(repo), false)] {
            let handle = spawn(WorkspaceDeps::new(Ports {
                git: git(MOVED),
                github: github("h1"),
            }));
            let key = TabKey::next();
            let mode = None;
            handle.send_and_wait_with(Command::LoadTab { key, tab, mode }, WAIT)?;
            let loaded = content_of(&handle.view(), key)?;
            let er_dir = Path::new(&loaded.context.er_dir);
            std::fs::create_dir_all(er_dir)?;
            write_fix(er_dir, &loaded.context.branch_diff_hash);
            handle.send_and_wait_with(Command::ReloadSidecars { key }, WAIT)?;

            let content = content_of(&handle.view(), key)?;
            let config = er_core::config::ErConfig::default();
            let ai = crate::annotations_resource(&content, &config).ai;
            let body = ai
                .findings
                .iter()
                .find(|f| f.id == "f")
                .and_then(|f| f.promote_body.clone());

            let body = body.ok_or_else(|| anyhow::anyhow!("no promote body"))?;
            assert_eq!(
                body.starts_with("```suggestion\nb-fixed\n```"),
                suggested,
                "{body}"
            );
            assert!(body.contains("Merge them\n\nd"), "{body}");
        }
        Ok(())
    })
}

#[test]
fn a_null_promote_posts_the_previewed_body_with_its_marker() -> anyhow::Result<()> {
    with_root(|_| {
        let synced = er_github::CreatedComment {
            id: 77,
            created_at: "2026-01-01T00:00:00Z".to_string(),
            author: "You".to_string(),
        };
        let github = Arc::new(
            github_at("h1")
                .with_post_line_comment(Ok(synced))
                .with_update_review_comment(Ok(())),
        );
        let handle = spawn(WorkspaceDeps::new(Ports {
            git: git(MOVED),
            github: github.clone(),
        }));
        let key = TabKey::next();
        let (tab, mode) = (remote_tab(), None);
        handle.send_and_wait_with(Command::LoadTab { key, tab, mode }, WAIT)?;
        let loaded = content_of(&handle.view(), key)?;
        let er_dir = Path::new(&loaded.context.er_dir);
        std::fs::create_dir_all(er_dir)?;
        write_fix(er_dir, &loaded.context.branch_diff_hash);
        handle.send_and_wait_with(Command::ReloadSidecars { key }, WAIT)?;
        let content = content_of(&handle.view(), key)?;
        let config = er_core::config::ErConfig::default();
        let previewed = crate::annotations_resource(&content, &config)
            .ai
            .findings
            .into_iter()
            .find(|f| f.id == "f")
            .and_then(|f| f.promote_body)
            .ok_or_else(|| anyhow::anyhow!("no promote body"))?;

        let promote = Command::PromoteFindingToComment {
            context: content.context.clone(),
            finding_id: "f".to_string(),
            body: None,
        };
        handle.send_and_wait_with(promote, WAIT)?;

        let posts: Vec<String> = github
            .calls()
            .into_iter()
            .filter(|call| call.starts_with("post_line_comment("))
            .collect();
        assert_eq!(posts.len(), 1, "{posts:?}");
        let marker = format!(
            "<!-- er-finding:v2:{}:general: -->",
            er_core::identity::no_repeat_key("src/b.rs", "Merge them")
        );
        let sent = format!("{previewed}\n\n{marker}");
        assert!(
            posts[0].contains(&format!("body: {sent:?}")),
            "{previewed:?} not in {}",
            posts[0]
        );

        handle.send_and_wait_with(Command::ReloadSidecars { key }, WAIT)?;
        let content = content_of(&handle.view(), key)?;
        let root = crate::annotations_resource(&content, &config)
            .ai
            .threads
            .into_iter()
            .find(|t| t.kind == "comment")
            .ok_or_else(|| anyhow::anyhow!("no comment thread"))?
            .root;
        assert_eq!(root.body_markdown, previewed);

        let path = Path::new(&content.context.comments_dir).join("github-comments.json");
        let mut sidecar: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path)?)?;
        sidecar["payload"]["github"] =
            json!({ "pr_number": 7, "owner": "acme", "repo": "widgets" });
        std::fs::write(&path, sidecar.to_string())?;

        let edit = crate::edit_message(content.context.clone(), root.id, "Reworded".to_string());
        handle.send_and_wait_with(edit, WAIT)?;
        let edited = format!("Reworded\n\n{marker}");
        let calls = github.calls();
        let patched = calls
            .iter()
            .find(|call| call.starts_with("update_review_comment("))
            .ok_or_else(|| anyhow::anyhow!("GitHub was not edited: {calls:?}"))?;
        assert!(patched.contains(&format!("{edited:?}")), "{patched}");

        handle.send_and_wait_with(Command::ReloadSidecars { key }, WAIT)?;
        let content = content_of(&handle.view(), key)?;
        let comments = content.ai.state.github_comments.as_ref();
        let stored = comments.and_then(|c| c.comments.first());
        assert_eq!(stored.map(|c| c.comment.as_str()), Some(edited.as_str()));
        assert_eq!(
            stored.map(er_core::annotations::GithubComment::shown_text),
            Some("Reworded")
        );
        Ok(())
    })
}
