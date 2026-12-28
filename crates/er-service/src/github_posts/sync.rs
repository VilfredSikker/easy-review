use std::collections::HashSet;

use anyhow::Result;

use er_core::annotations::{GithubComment, LOCAL_AUTHOR};
use er_core::github_feedback::{Authors, Vote};
use er_core::memory_feedback::viewer_down_roots;

use er_github as github;
use er_github::PrOverviewData;
use er_github::ReviewThreadState;

const NAMESAKE_SUFFIX: &str = " (GitHub)";

pub struct CommentSyncContext {
    pub owner: String,
    pub repo_name: String,
    pub pr_number: u64,
    pub is_remote: bool,
    pub repo_root: String,
    pub comments_path: String,
    pub diff_hash: String,
    pub anchor_hash: String,
    pub files: Vec<er_core::diff::DiffFile>,
    pub pr_number_for_overview: Option<u64>,
    pub github: std::sync::Arc<dyn er_github::GitHub>,
}

pub struct CommentSyncResult {
    pub gc: er_core::annotations::ErGithubComments,
    pub pr_data: Option<PrOverviewData>,
    pub github_count: usize,
    pub local_count: usize,
    pub new_viewer_down: bool,
    pub is_remote: bool,
    pub comments_path: String,
    pub tab_key: (String, Option<u64>, bool),
}

pub fn parse_iso8601_secs(value: &str) -> Option<u64> {
    let value = value.trim();
    let (date, rest) = value.split_once('T')?;
    let time = rest
        .strip_suffix('Z')
        .or_else(|| rest.split_once('+').map(|(time, _)| time))
        .unwrap_or(rest);
    let time = time.split('.').next()?;

    let mut date_parts = date.split('-');
    let year: i64 = date_parts.next()?.parse().ok()?;
    let month: i64 = date_parts.next()?.parse().ok()?;
    let day: i64 = date_parts.next()?.parse().ok()?;
    if date_parts.next().is_some() || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }

    let mut time_parts = time.split(':');
    let hour: u64 = time_parts.next()?.parse().ok()?;
    let minute: u64 = time_parts.next()?.parse().ok()?;
    let second: u64 = time_parts.next()?.parse().ok()?;
    if time_parts.next().is_some() || hour > 23 || minute > 59 || second > 60 {
        return None;
    }

    let days = days_from_civil(year, month, day);
    if days < 0 {
        return None;
    }
    u64::try_from(days)
        .ok()?
        .checked_mul(86_400)?
        .checked_add(hour * 3_600 + minute * 60 + second)
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let year_of_era = year - era * 400;
    let day_of_year = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

pub fn keep_on_pull(c: &er_core::annotations::GithubComment) -> bool {
    c.source == "local" && c.github_id.is_none()
}

pub fn rebuild_comment_store(
    ctx: &CommentSyncContext,
    mut gc: er_core::annotations::ErGithubComments,
    gh_comments: &[github::GitHubComment],
    thread_state: &std::collections::HashMap<u64, github::ReviewThreadState>,
) -> er_core::annotations::ErGithubComments {
    gc.github = Some(er_core::annotations::GitHubSyncState {
        pr_number: Some(ctx.pr_number),
        owner: ctx.owner.clone(),
        repo: ctx.repo_name.clone(),
        last_synced: er_core::clock::now_rfc3339(),
    });

    let last_known: std::collections::HashMap<u64, ReviewThreadState> = gc
        .comments
        .iter()
        .filter_map(|comment| {
            let state = ReviewThreadState {
                resolved: comment.resolved,
                outdated: comment.outdated,
                viewer_up: comment.viewer_vote == Some(Vote::Up),
                viewer_down: comment.viewer_vote == Some(Vote::Down),
            };
            Some((comment.github_id?, state))
        })
        .collect();
    let mut at_the_time: std::collections::HashMap<String, (Option<String>, Vec<String>)> =
        std::collections::HashMap::new();
    let mut local_kept = Vec::new();
    for comment in gc.comments {
        if keep_on_pull(&comment) {
            local_kept.push(comment);
        } else if comment.commit.is_some() || !comment.line_text.is_empty() {
            at_the_time.insert(comment.id, (comment.commit, comment.line_text));
        }
    }

    let mut github_entries = Vec::new();
    for gh in gh_comments {
        let file_path = gh.path.clone().unwrap_or_default();
        let stable_line = gh.original_line.or(gh.line);
        let line_end = match (gh.start_line, gh.line) {
            (Some(start), Some(end)) if end > start => Some(end),
            _ => None,
        };
        let resolved_line: Option<usize> = if let (Some(diff_hunk), Some(f)) = (
            &gh.diff_hunk,
            ctx.files.iter().find(|f| f.path == file_path),
        ) {
            find_local_line_for_diff_hunk(diff_hunk, f)
                .map(|(_, ln)| ln)
                .or(stable_line)
        } else {
            stable_line
        };

        let (
            hunk_index,
            anchor_line_content,
            anchor_ctx_before,
            anchor_ctx_after,
            anchor_old_line,
            anchor_hunk_header,
        ) = resolve_anchor(
            resolved_line,
            &file_path,
            &ctx.files,
            gh.diff_hunk.as_deref(),
        );

        let id = format!("gh-{}", gh.id);
        let (commit, line_text) = at_the_time.remove(&id).unwrap_or_default();
        let in_reply_to = gh.in_reply_to_id.map(|pid| format!("gh-{}", pid));
        let state = thread_state
            .get(&gh.id)
            .or_else(|| last_known.get(&gh.id))
            .copied()
            .unwrap_or_default();
        let outdated = merged_outdated_state(state, gh.outdated);
        github_entries.push(er_core::annotations::GithubComment {
            votes_up: gh.reactions.map(|votes| votes.plus_one),
            votes_down: gh.reactions.map(|votes| votes.minus_one),
            viewer_vote: viewer_vote(state),
            author_association: gh.author_association.clone(),
            id,
            timestamp: gh.created_at.clone(),
            file: file_path,
            hunk_index,
            line_start: gh.start_line.or(resolved_line),
            line_end,
            line_content: anchor_line_content,
            commit,
            line_text,
            comment: gh.body.clone(),
            in_reply_to,
            resolved: state.resolved,
            source: "github".to_string(),
            github_id: Some(gh.id),
            author: gh.user.login.clone(),
            outdated,
            stale: false,
            context_before: anchor_ctx_before,
            context_after: anchor_ctx_after,
            old_line_start: anchor_old_line,
            hunk_header: anchor_hunk_header,
            anchor_status: "original".to_string(),
            relocated_at_hash: if outdated {
                String::new()
            } else {
                ctx.anchor_hash.clone()
            },
            finding_ref: None,
            side: gh.side.clone().unwrap_or_else(|| "RIGHT".to_string()),
        });
    }

    gc.comments = local_kept;
    gc.comments.extend(github_entries);
    gc
}

fn viewer_vote(state: ReviewThreadState) -> Option<Vote> {
    if state.viewer_down {
        Some(Vote::Down)
    } else {
        state.viewer_up.then_some(Vote::Up)
    }
}

pub fn write_pulled_comments(
    ctx: &CommentSyncContext,
    gh_comments: &[github::GitHubComment],
    thread_state: &std::collections::HashMap<u64, ReviewThreadState>,
) -> Result<er_core::annotations::ErGithubComments> {
    write_pulled_comments_in(&er_store::layout::store(), ctx, gh_comments, thread_state)
}

pub fn write_pulled_comments_in(
    store: &er_store::ArtifactStore,
    ctx: &CommentSyncContext,
    gh_comments: &[github::GitHubComment],
    thread_state: &std::collections::HashMap<u64, ReviewThreadState>,
) -> Result<er_core::annotations::ErGithubComments> {
    Ok(store_pulled_comments(store, ctx, gh_comments, thread_state)?.stored)
}

struct PulledComments {
    stored: er_core::annotations::ErGithubComments,
    down_before: Vec<GithubComment>,
}

fn voted_down(comments: &[GithubComment]) -> Vec<GithubComment> {
    comments
        .iter()
        .filter(|comment| comment.viewer_vote == Some(Vote::Down))
        .cloned()
        .collect()
}

fn newly_voted_down(pulled: &PulledComments) -> bool {
    let unchanged = voted_down(&pulled.stored.comments).iter().all(|now| {
        pulled.down_before.iter().any(|held| {
            held.id == now.id && held.author == now.author && held.comment == now.comment
        })
    });
    if unchanged {
        return false;
    }
    let authors = crate::agent_jobs::memory_condense::feedback_authors();
    !down_root_ids(&pulled.stored.comments, &authors)
        .is_subset(&down_root_ids(&pulled.down_before, &authors))
}

fn down_root_ids(comments: &[GithubComment], authors: &Authors) -> HashSet<String> {
    viewer_down_roots(comments, authors)
        .map(|(root, _)| root.id.clone())
        .collect()
}

fn store_pulled_comments(
    store: &er_store::ArtifactStore,
    ctx: &CommentSyncContext,
    gh_comments: &[github::GitHubComment],
    thread_state: &std::collections::HashMap<u64, ReviewThreadState>,
) -> Result<PulledComments> {
    let comments_path = std::path::Path::new(&ctx.comments_path);
    let comments_dir = comments_path
        .parent()
        .ok_or_else(|| anyhow::anyhow!("invalid comments path: {}", ctx.comments_path))?;
    #[cfg(any(test, feature = "test-support"))]
    write_recorder::record(&ctx.comments_path);
    let scope = er_store::Scope::dir(comments_dir)?;
    let mut down_before = Vec::new();
    let updated =
        er_store::kinds::annotation_store::update_github_comments(store, &scope, |current| {
            down_before = current
                .as_ref()
                .map(|held| voted_down(&held.comments))
                .unwrap_or_default();
            Ok::<_, std::convert::Infallible>(rebuild_comment_store(
                ctx,
                current.unwrap_or_else(|| er_core::annotations::ErGithubComments {
                    version: 1,
                    diff_hash: ctx.diff_hash.clone(),
                    github: None,
                    comments: Vec::new(),
                }),
                gh_comments,
                thread_state,
            ))
        })
        .map_err(|error| anyhow::anyhow!("{error}"))?;
    Ok(PulledComments {
        stored: updated.value,
        down_before,
    })
}

pub(crate) const fn merged_outdated_state(
    thread_state: ReviewThreadState,
    rest_outdated: bool,
) -> bool {
    thread_state.outdated || rest_outdated
}

pub fn fetch_comment_sync_data(ctx: &CommentSyncContext) -> Result<CommentSyncResult> {
    fetch_comment_sync_data_with(ctx, false)
}

pub fn fetch_comment_sync_data_cached(ctx: &CommentSyncContext) -> Result<CommentSyncResult> {
    fetch_comment_sync_data_with(ctx, true)
}

fn fetch_comment_sync_data_with(
    ctx: &CommentSyncContext,
    use_cache: bool,
) -> Result<CommentSyncResult> {
    let fetched = fetch_comment_sync(ctx, use_cache)?;
    apply_comment_sync(&er_store::layout::store(), ctx, fetched)
}

pub struct FetchedCommentSync {
    pub gh_comments: Vec<github::GitHubComment>,
    pub thread_state: std::collections::HashMap<u64, ReviewThreadState>,
    pub pr_data: Option<PrOverviewData>,
}

pub fn fetch_comment_sync(
    ctx: &CommentSyncContext,
    use_cache: bool,
) -> Result<FetchedCommentSync, er_github::GhError> {
    let repo_root = if ctx.is_remote {
        None
    } else {
        Some(ctx.repo_root.as_str())
    };
    let overview_pr = ctx.pr_number_for_overview.unwrap_or(ctx.pr_number);

    let (bundle, pr_data) = std::thread::scope(|s| {
        let bundle_h = s.spawn(|| {
            if use_cache {
                ctx.github
                    .pr_comment_bundle_cached(&ctx.owner, &ctx.repo_name, ctx.pr_number, repo_root)
                    .map(|b| (b.comments.clone(), b.threads.clone()))
            } else {
                ctx.github
                    .fetch_pr_comment_bundle(&ctx.owner, &ctx.repo_name, ctx.pr_number, repo_root)
                    .map(|b| (b.comments.clone(), b.threads.clone()))
            }
        });
        let overview_h = s.spawn(|| {
            if ctx.is_remote {
                ctx.github
                    .overview_remote(&ctx.owner, &ctx.repo_name, overview_pr)
                    .ok()
                    .flatten()
            } else {
                ctx.github
                    .overview_no_checks(&ctx.repo_root, ctx.pr_number_for_overview)
                    .ok()
                    .flatten()
            }
        });
        let bundle = bundle_h.join().unwrap_or_else(|_| {
            Err(er_github::GhError::Local {
                message: "comment bundle fetch panicked".to_string(),
            })
        });
        let pr_data = overview_h.join().ok().flatten();
        (bundle, pr_data)
    });
    let (mut gh_comments, thread_state) = bundle?;
    if !gh_comments.is_empty() {
        let viewer = ctx.github.viewer_login(repo_root).ok();
        mark_own_comments(&mut gh_comments, viewer.as_deref());
    }
    Ok(FetchedCommentSync {
        gh_comments,
        thread_state,
        pr_data,
    })
}

fn mark_own_comments(comments: &mut [github::GitHubComment], viewer: Option<&str>) {
    for comment in comments {
        let login = &mut comment.user.login;
        if viewer.is_some_and(|viewer| login.eq_ignore_ascii_case(viewer)) {
            *login = LOCAL_AUTHOR.to_string();
        } else if login.eq_ignore_ascii_case(LOCAL_AUTHOR) {
            login.push_str(NAMESAKE_SUFFIX);
        }
    }
}

pub fn apply_comment_sync(
    store: &er_store::ArtifactStore,
    ctx: &CommentSyncContext,
    fetched: FetchedCommentSync,
) -> Result<CommentSyncResult> {
    let pulled = store_pulled_comments(store, ctx, &fetched.gh_comments, &fetched.thread_state)?;
    let new_viewer_down = newly_voted_down(&pulled);
    let gc = pulled.stored;
    let github_count = gc.comments.iter().filter(|c| c.source == "github").count();
    let local_count = gc.comments.iter().filter(|c| keep_on_pull(c)).count();

    Ok(CommentSyncResult {
        gc,
        pr_data: fetched.pr_data,
        github_count,
        local_count,
        new_viewer_down,
        is_remote: ctx.is_remote,
        comments_path: ctx.comments_path.clone(),
        tab_key: (
            ctx.repo_root.clone(),
            ctx.pr_number_for_overview,
            ctx.is_remote,
        ),
    })
}

pub fn resolve_anchor(
    resolved_line: Option<usize>,
    file_path: &str,
    files: &[er_core::diff::DiffFile],
    diff_hunk: Option<&str>,
) -> (
    Option<usize>,
    String,
    Vec<String>,
    Vec<String>,
    Option<usize>,
    String,
) {
    if let Some(line) = resolved_line {
        if let Some(f) = files.iter().find(|f| f.path == file_path) {
            if let Some((i, hunk)) = f
                .hunks
                .iter()
                .enumerate()
                .find(|(_, h)| line >= h.new_start && line < h.new_start + h.new_count)
            {
                let target_idx = hunk.lines.iter().position(|l| l.new_num == Some(line));
                let (lc, old_ln, ctx_before, ctx_after) = if let Some(idx) = target_idx {
                    let start = idx.saturating_sub(3);
                    let end = (idx + 4).min(hunk.lines.len());
                    (
                        hunk.lines[idx].content.clone(),
                        hunk.lines[idx].old_num,
                        hunk.lines[start..idx]
                            .iter()
                            .map(|l| l.content.clone())
                            .collect(),
                        hunk.lines[(idx + 1)..end]
                            .iter()
                            .map(|l| l.content.clone())
                            .collect(),
                    )
                } else if let Some(dh) = diff_hunk {
                    let (fallback_lc, fallback_ctx) = extract_anchor_from_diff_hunk(dh);
                    (fallback_lc, None, fallback_ctx, Vec::new())
                } else {
                    let nearest = hunk
                        .lines
                        .iter()
                        .filter_map(|l| l.new_num.map(|n| (n, l)))
                        .min_by_key(|(n, _)| (*n as isize - line as isize).unsigned_abs());
                    let (lc, old_ln) = nearest
                        .map(|(_, l)| (l.content.clone(), l.old_num))
                        .unwrap_or_default();
                    (lc, old_ln, Vec::new(), Vec::new())
                };
                return (
                    Some(i),
                    lc,
                    ctx_before,
                    ctx_after,
                    old_ln,
                    hunk.header.clone(),
                );
            }
        }
    }
    (
        None,
        String::new(),
        Vec::new(),
        Vec::new(),
        None,
        String::new(),
    )
}

fn extract_anchor_from_diff_hunk(diff_hunk: &str) -> (String, Vec<String>) {
    let new_side: Vec<&str> = diff_hunk
        .lines()
        .skip(1)
        .filter(|l| !l.starts_with('-'))
        .map(|l| l.strip_prefix(['+', ' ']).unwrap_or(l))
        .collect();
    let line_content = new_side.last().copied().unwrap_or("").to_string();
    let ctx_start = new_side.len().saturating_sub(4);
    let context_before: Vec<String> = if new_side.len() > 1 {
        new_side[ctx_start..new_side.len() - 1]
            .iter()
            .map(|s| s.to_string())
            .collect()
    } else {
        Vec::new()
    };
    (line_content, context_before)
}

pub fn find_local_line_for_diff_hunk(
    diff_hunk: &str,
    file: &er_core::diff::DiffFile,
) -> Option<(usize, usize)> {
    let hunk_lines: Vec<&str> = diff_hunk.lines().collect();
    let content_lines: Vec<&str> = hunk_lines.iter().skip(1).copied().collect();
    if content_lines.is_empty() {
        return None;
    }

    let stripped: Vec<&str> = content_lines
        .iter()
        .map(|l| l.strip_prefix(['+', '-', ' ']).unwrap_or(l))
        .collect();

    let new_side_stripped: Vec<&str> = content_lines
        .iter()
        .zip(stripped.iter())
        .filter(|(raw, _)| !raw.starts_with('-'))
        .map(|(_, s)| *s)
        .collect();

    if new_side_stripped.is_empty() {
        return None;
    }

    let window_size = new_side_stripped.len().min(4);
    let window: Vec<&str> = new_side_stripped[new_side_stripped.len() - window_size..].to_vec();

    let mut unique_match: Option<(usize, usize)> = None;
    for (hunk_idx, hunk) in file.hunks.iter().enumerate() {
        let new_side_lines: Vec<(&str, Option<usize>)> = hunk
            .lines
            .iter()
            .filter(|l| !matches!(l.line_type, er_core::diff::LineType::Delete))
            .map(|l| (l.content.as_str(), l.new_num))
            .collect();

        if new_side_lines.len() < window_size {
            continue;
        }

        for i in 0..=(new_side_lines.len() - window_size) {
            let candidate: Vec<&str> = new_side_lines[i..i + window_size]
                .iter()
                .map(|(c, _)| *c)
                .collect();
            if candidate == window {
                let (_, local_new_num) = new_side_lines[i + window_size - 1];
                if let Some(line_num) = local_new_num {
                    if unique_match.is_some() {
                        return None;
                    }
                    unique_match = Some((hunk_idx, line_num));
                }
            }
        }
    }
    if let Some(m) = unique_match {
        return Some(m);
    }

    None
}

#[cfg(any(test, feature = "test-support"))]
pub mod write_recorder {
    use std::sync::Mutex;

    static WRITES: Mutex<Vec<(Option<String>, String)>> = Mutex::new(Vec::new());

    pub(crate) fn record(comments_path: &str) {
        let thread = std::thread::current().name().map(str::to_string);
        WRITES
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push((thread, comments_path.to_string()));
    }

    pub fn writers_of(comments_path: &str) -> Vec<Option<String>> {
        WRITES
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .filter(|(_, path)| path == comments_path)
            .map(|(thread, _)| thread.clone())
            .collect()
    }
}

pub fn local_pr_target(
    git: &dyn er_git::Git,
    repo_root: &str,
    explicit_pr_number: Option<u64>,
) -> Result<(String, String, u64)> {
    if let Some(n) = explicit_pr_number {
        let (owner, repo_name) = github::get_repo_info(git, repo_root)?;
        return Ok((owner, repo_name, n));
    }
    github::get_pr_info(git, repo_root)
}

#[cfg(test)]
mod tests {
    use super::*;

    mod tests_io {
        use std::path::Path;

        pub fn write_sidecar<T: er_store::Artifact<Slot = ()>>(dir: &Path, value: &T) {
            let store = er_store::ArtifactStore::new(dir);
            let scope = er_store::Scope::dir(dir).unwrap();
            let key = er_store::ArtifactKey::<T>::new(scope, ()).unwrap();
            store.write(&key, value).unwrap();
        }

        pub fn read_sidecar<T: er_store::Artifact<Slot = ()>>(dir: &Path) -> T {
            let store = er_store::ArtifactStore::new(dir);
            let scope = er_store::Scope::dir(dir).unwrap();
            let key = er_store::ArtifactKey::<T>::new(scope, ()).unwrap();
            match store.read(&key).unwrap() {
                er_store::Loaded::Found(stored) => stored.value,
                _ => panic!("expected a stored fixture"),
            }
        }
    }

    #[test]
    fn merged_outdated_state_preserves_graphql_thread_outdated() {
        let state = ReviewThreadState {
            resolved: false,
            outdated: true,
            ..Default::default()
        };

        assert!(merged_outdated_state(state, false));
    }

    #[test]
    fn merged_outdated_state_preserves_rest_comment_outdated() {
        let state = ReviewThreadState {
            resolved: false,
            outdated: false,
            ..Default::default()
        };

        assert!(merged_outdated_state(state, true));
    }

    #[test]
    fn merged_outdated_state_false_when_neither_outdated() {
        let state = ReviewThreadState {
            resolved: true,
            outdated: false,
            ..Default::default()
        };

        assert!(!merged_outdated_state(state, false));
    }

    #[test]
    fn extract_anchor_single_line_has_no_context() {
        let hunk = "@@ -1,1 +1,1 @@\n only";
        let (content, before) = extract_anchor_from_diff_hunk(hunk);
        assert_eq!(content, "only");
        assert!(before.is_empty());
    }

    #[test]
    fn extract_anchor_filters_deleted_lines() {
        let hunk = "@@ -1,4 +1,3 @@\n keep1\n-removed\n keep2\n+added3";
        let (content, before) = extract_anchor_from_diff_hunk(hunk);
        assert_eq!(content, "added3");
        assert_eq!(before, vec!["keep1".to_string(), "keep2".to_string()]);
    }

    #[test]
    fn extract_anchor_caps_context_at_three_lines() {
        let hunk = "@@ -1,5 +1,5 @@\n a\n b\n c\n d\n e";
        let (content, before) = extract_anchor_from_diff_hunk(hunk);
        assert_eq!(content, "e");
        assert_eq!(
            before,
            vec!["b".to_string(), "c".to_string(), "d".to_string()]
        );
    }

    fn parse_one(raw: &str) -> er_core::diff::DiffFile {
        let mut files = er_core::diff::parse_diff(raw);
        assert_eq!(files.len(), 1, "fixture should parse to exactly one file");
        files.remove(0)
    }

    #[test]
    fn find_local_line_unique_match() {
        let file = parse_one(
            "diff --git a/src/lib.rs b/src/lib.rs\n\
             --- a/src/lib.rs\n\
             +++ b/src/lib.rs\n\
             @@ -1,4 +1,5 @@\n\
             \x20alpha\n\
             \x20beta\n\
             +gamma\n\
             \x20delta\n\
             \x20epsilon\n",
        );
        let diff_hunk = "@@ -1,2 +1,3 @@\n alpha\n beta\n+gamma";
        assert_eq!(
            find_local_line_for_diff_hunk(diff_hunk, &file),
            Some((0, 3))
        );
    }

    #[test]
    fn find_local_line_header_only_hunk_is_none() {
        let file =
            parse_one("diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n@@ -1,1 +1,1 @@\n+x\n");
        assert_eq!(
            find_local_line_for_diff_hunk("@@ -1,1 +1,1 @@", &file),
            None
        );
    }

    #[test]
    fn find_local_line_all_deleted_window_is_none() {
        let file =
            parse_one("diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n@@ -1,1 +1,1 @@\n+x\n");
        let diff_hunk = "@@ -1,2 +0,0 @@\n-gone1\n-gone2";
        assert_eq!(find_local_line_for_diff_hunk(diff_hunk, &file), None);
    }

    #[test]
    fn find_local_line_ambiguous_match_is_none() {
        let file = parse_one(
            "diff --git a/a.rs b/a.rs\n\
             --- a/a.rs\n\
             +++ b/a.rs\n\
             @@ -1,3 +1,3 @@\n\
             \x20repeat\n\
             \x20middle\n\
             \x20repeat\n",
        );
        let diff_hunk = "@@ -1,1 +1,1 @@\n repeat";
        assert_eq!(find_local_line_for_diff_hunk(diff_hunk, &file), None);
    }

    #[test]
    fn find_local_line_skips_deleted_lines_on_both_sides() {
        let file = parse_one(
            "diff --git a/a.rs b/a.rs\n\
             --- a/a.rs\n\
             +++ b/a.rs\n\
             @@ -1,4 +1,4 @@\n\
             \x20keep1\n\
             -oldline\n\
             +newline\n\
             \x20keep2\n",
        );
        let diff_hunk = "@@ -1,4 +1,3 @@\n keep1\n-removed\n+newline\n keep2";
        assert_eq!(
            find_local_line_for_diff_hunk(diff_hunk, &file),
            Some((0, 3))
        );
    }

    #[test]
    fn find_local_line_reports_correct_hunk_index() {
        let file = parse_one(
            "diff --git a/a.rs b/a.rs\n\
             --- a/a.rs\n\
             +++ b/a.rs\n\
             @@ -1,2 +1,2 @@\n\
             \x20a1\n\
             \x20a2\n\
             @@ -10,2 +10,3 @@\n\
             \x20b1\n\
             +b2\n\
             \x20b3\n",
        );
        let diff_hunk = "@@ -10,1 +10,2 @@\n b1\n+b2";
        assert_eq!(
            find_local_line_for_diff_hunk(diff_hunk, &file),
            Some((1, 11))
        );
    }

    fn empty_anchor() -> (
        Option<usize>,
        String,
        Vec<String>,
        Vec<String>,
        Option<usize>,
        String,
    ) {
        (
            None,
            String::new(),
            Vec::new(),
            Vec::new(),
            None,
            String::new(),
        )
    }

    #[test]
    fn resolve_anchor_none_line_returns_empty() {
        let files: Vec<er_core::diff::DiffFile> = Vec::new();
        assert_eq!(resolve_anchor(None, "a.rs", &files, None), empty_anchor());
    }

    #[test]
    fn resolve_anchor_missing_file_returns_empty() {
        let file =
            parse_one("diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n@@ -1,1 +1,1 @@\n+x\n");
        let files = vec![file];
        assert_eq!(
            resolve_anchor(Some(1), "other.rs", &files, None),
            empty_anchor()
        );
    }

    #[test]
    fn resolve_anchor_line_outside_hunks_returns_empty() {
        let file = parse_one(
            "diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n@@ -1,2 +1,3 @@\n+x\n y\n z\n",
        );
        let files = vec![file];
        assert_eq!(
            resolve_anchor(Some(100), "a.rs", &files, None),
            empty_anchor()
        );
    }

    #[test]
    fn resolve_anchor_exact_match_collects_context() {
        let file = parse_one(
            "diff --git a/a.rs b/a.rs\n\
             --- a/a.rs\n\
             +++ b/a.rs\n\
             @@ -1,5 +1,6 @@\n\
             \x20ctxA\n\
             \x20ctxB\n\
             +added\n\
             \x20ctxC\n\
             \x20ctxD\n\
             \x20ctxE\n",
        );
        let files = vec![file];
        let (hunk_idx, lc, before, after, old_ln, header) =
            resolve_anchor(Some(4), "a.rs", &files, None);
        assert_eq!(hunk_idx, Some(0));
        assert_eq!(lc, "ctxC");
        assert_eq!(
            before,
            vec!["ctxA".to_string(), "ctxB".to_string(), "added".to_string()]
        );
        assert_eq!(after, vec!["ctxD".to_string(), "ctxE".to_string()]);
        assert_eq!(old_ln, Some(3));
        assert_eq!(header, "@@ -1,5 +1,6 @@");
    }

    fn folded_file() -> Vec<er_core::diff::DiffFile> {
        let mut raw = String::from(
            "diff --git a/f.txt b/f.txt\n--- a/f.txt\n+++ b/f.txt\n@@ -1,25 +1,26 @@\n+line1\n",
        );
        for n in 2..=26 {
            raw.push_str(&format!(" line{n}\n"));
        }
        let files = er_core::diff::parse_diff(&raw);
        let has_line_14 = files[0]
            .hunks
            .iter()
            .flat_map(|h| h.lines.iter())
            .any(|l| l.new_num == Some(14));
        assert!(!has_line_14, "fixture must fold out the middle context run");
        files
    }

    #[test]
    fn resolve_anchor_falls_back_to_nearest_line_without_diff_hunk() {
        let files = folded_file();
        let (hunk_idx, lc, before, after, old_ln, header) =
            resolve_anchor(Some(13), "f.txt", &files, None);
        assert_eq!(hunk_idx, Some(0));
        assert_eq!(lc, "line11");
        assert!(before.is_empty());
        assert!(after.is_empty());
        assert_eq!(old_ln, Some(10));
        assert_eq!(header, "@@ -1,25 +1,26 @@");
    }

    #[test]
    fn resolve_anchor_falls_back_to_diff_hunk_when_provided() {
        let files = folded_file();
        let diff_hunk = "@@ -1,3 +1,3 @@\n foo\n bar\n baz";
        let (hunk_idx, lc, before, after, old_ln, header) =
            resolve_anchor(Some(13), "f.txt", &files, Some(diff_hunk));
        assert_eq!(hunk_idx, Some(0));
        assert_eq!(lc, "baz");
        assert_eq!(before, vec!["foo".to_string(), "bar".to_string()]);
        assert!(after.is_empty());
        assert_eq!(old_ln, None);
        assert_eq!(header, "@@ -1,25 +1,26 @@");
    }

    fn stored_comment(
        id: &str,
        source: &str,
        github_id: Option<u64>,
    ) -> er_core::annotations::GithubComment {
        serde_json::from_value(serde_json::json!({
            "id": id,
            "file": "src/a.rs",
            "hunk_index": 0,
            "line_start": 2,
            "comment": "text",
            "source": source,
            "github_id": github_id,
            "author": "You"
        }))
        .unwrap()
    }

    #[test]
    fn pull_keeps_private_local_threads_and_drops_github_ones() {
        assert!(keep_on_pull(&stored_comment("c-private", "local", None)));
        assert!(!keep_on_pull(&stored_comment("gh-1", "github", Some(1))));
    }

    #[test]
    fn pull_drops_a_pushed_local_comment_that_has_a_github_id() {
        assert!(!keep_on_pull(&stored_comment(
            "c-old-push",
            "local",
            Some(42)
        )));

        let ctx = CommentSyncContext {
            owner: "owner".to_string(),
            repo_name: "repo".to_string(),
            pr_number: 7,
            is_remote: true,
            repo_root: String::new(),
            comments_path: "/tmp/unused/github-comments.json".to_string(),
            diff_hash: "hash".to_string(),
            anchor_hash: "hash".to_string(),
            files: Vec::new(),
            pr_number_for_overview: Some(7),
            github: std::sync::Arc::new(er_github::FakeGitHub::default()),
        };
        let mut gc = er_core::annotations::ErGithubComments {
            version: 1,
            diff_hash: "hash".to_string(),
            github: None,
            comments: vec![stored_comment("c-old-push", "local", Some(42))],
        };
        let listed: er_github::GitHubComment = serde_json::from_value(serde_json::json!({
            "id": 42,
            "body": "text",
            "path": "src/a.rs",
            "line": 2,
            "user": { "login": "viewer" },
            "created_at": "2026-01-01T00:00:00Z",
            "updated_at": "2026-01-01T00:00:00Z",
            "diff_hunk": null
        }))
        .unwrap();
        let threads = std::collections::HashMap::new();
        gc = rebuild_comment_store(&ctx, gc, &[listed], &threads);
        let matching: Vec<_> = gc
            .comments
            .iter()
            .filter(|c| c.github_id == Some(42))
            .collect();
        assert_eq!(matching.len(), 1, "exactly one gh-42 entry");
        assert_eq!(matching[0].id, "gh-42");
        assert_eq!(gc.comments.len(), 1, "the pushed local copy is not kept");
    }

    #[test]
    fn sync_does_not_seed_stale_from_outdated() {
        let ctx = comment_sync_context(std::sync::Arc::new(er_github::FakeGitHub::default()));
        let gc = er_core::annotations::ErGithubComments {
            version: 1,
            diff_hash: "hash".to_string(),
            github: None,
            comments: Vec::new(),
        };
        let listed = |id: u64| -> er_github::GitHubComment {
            serde_json::from_value(serde_json::json!({
                "id": id,
                "body": "text",
                "path": "src/a.rs",
                "line": 2,
                "user": { "login": "viewer" },
                "created_at": "2026-01-01T00:00:00Z",
                "updated_at": "2026-01-01T00:00:00Z",
                "diff_hunk": null
            }))
            .unwrap()
        };
        let threads = std::collections::HashMap::from([(
            7,
            ReviewThreadState {
                resolved: false,
                outdated: true,
                ..Default::default()
            },
        )]);
        let gc = rebuild_comment_store(&ctx, gc, &[listed(7), listed(8)], &threads);
        let outdated = &gc.comments[0];
        assert!(outdated.outdated, "GitHub's flag is stored as sent");
        assert!(!outdated.stale);
        assert_eq!(outdated.relocated_at_hash, "", "the next read places it");
        let current = &gc.comments[1];
        assert!(!current.outdated && !current.stale);
        assert_eq!(current.relocated_at_hash, "hash");
    }

    #[test]
    fn a_comment_with_no_thread_read_keeps_its_last_known_state() {
        let ctx = comment_sync_context(std::sync::Arc::new(er_github::FakeGitHub::default()));
        let listed: er_github::GitHubComment = serde_json::from_value(serde_json::json!({
            "id": 1, "body": "text", "path": "src/a.rs", "line": 2,
            "user": { "login": "viewer" },
            "created_at": "2026-01-01T00:00:00Z", "updated_at": "2026-01-01T00:00:00Z",
        }))
        .unwrap();
        let stored = er_core::annotations::ErGithubComments {
            version: 1,
            diff_hash: "hash".to_string(),
            github: None,
            comments: vec![er_core::annotations::GithubComment {
                votes_up: None,
                votes_down: None,
                viewer_vote: None,
                author_association: None,
                resolved: true,
                outdated: true,
                ..stored_comment("gh-1", "github", Some(1))
            }],
        };
        let unread = std::collections::HashMap::new();
        let kept =
            rebuild_comment_store(&ctx, stored.clone(), std::slice::from_ref(&listed), &unread);
        assert!(kept.comments[0].resolved && kept.comments[0].outdated);
        let open = std::collections::HashMap::from([(1, ReviewThreadState::default())]);
        let read = rebuild_comment_store(&ctx, stored, &[listed], &open);
        assert!(!read.comments[0].resolved && !read.comments[0].outdated);
    }

    fn comment_sync_context(github: std::sync::Arc<dyn er_github::GitHub>) -> CommentSyncContext {
        CommentSyncContext {
            owner: "owner".into(),
            repo_name: "repo".into(),
            pr_number: 7,
            is_remote: true,
            repo_root: String::new(),
            comments_path: std::env::temp_dir()
                .join("er-sync-test-unused.json")
                .to_string_lossy()
                .into_owned(),
            diff_hash: "hash".into(),
            anchor_hash: "hash".into(),
            files: Vec::new(),
            pr_number_for_overview: Some(7),
            github,
        }
    }

    #[test]
    fn a_comment_the_viewer_wrote_on_github_is_stored_as_yours() {
        let listed = |id: u64, login: &str| -> er_github::GitHubComment {
            serde_json::from_value(serde_json::json!({
                "id": id, "body": "text", "path": "src/a.rs", "line": 2,
                "user": { "login": login },
                "created_at": "2026-01-01T00:00:00Z",
                "updated_at": "2026-01-01T00:00:00Z",
                "diff_hunk": null
            }))
            .unwrap()
        };
        let authors = |viewer: Result<String, er_github::GhError>| {
            let fake = er_github::FakeGitHub::default()
                .with_pr_comment_bundle_cached(Ok(std::sync::Arc::new(
                    er_github::PrCommentBundle {
                        comments: vec![listed(1, "Octo-Dev"), listed(2, "someone")],
                        threads: std::collections::HashMap::new(),
                    },
                )))
                .with_viewer_login(viewer);
            let ctx = comment_sync_context(std::sync::Arc::new(fake));
            let fetched = fetch_comment_sync(&ctx, true).expect("fetched");
            fetched
                .gh_comments
                .into_iter()
                .map(|comment| comment.user.login)
                .collect::<Vec<_>>()
        };

        assert_eq!(authors(Ok("octo-dev".into())), ["You", "someone"]);
        let offline = er_github::GhError::Local {
            message: "offline".into(),
        };
        assert_eq!(authors(Err(offline)), ["Octo-Dev", "someone"]);
    }

    #[test]
    fn comment_sync_reads_the_bundle_and_overview_through_the_handle() {
        let listed: er_github::GitHubComment = serde_json::from_value(serde_json::json!({
            "id": 42,
            "body": "text",
            "path": "src/a.rs",
            "line": 2,
            "user": { "login": "viewer" },
            "created_at": "2026-01-01T00:00:00Z",
            "updated_at": "2026-01-01T00:00:00Z",
            "diff_hunk": null
        }))
        .unwrap();
        let mut threads = std::collections::HashMap::new();
        threads.insert(
            42u64,
            er_github::ReviewThreadState {
                resolved: true,
                outdated: false,
                ..Default::default()
            },
        );
        let fake = std::sync::Arc::new(
            er_github::FakeGitHub::default()
                .with_pr_comment_bundle_cached(Ok(std::sync::Arc::new(
                    er_github::PrCommentBundle {
                        comments: vec![listed],
                        threads,
                    },
                )))
                .with_overview_remote(Ok(Some(er_github::PrOverviewData {
                    number: 7,
                    title: "T".into(),
                    body: String::new(),
                    state: "OPEN".into(),
                    author: "a".into(),
                    url: "u".into(),
                    base_branch: "main".into(),
                    head_branch: "f".into(),
                    checks: Vec::new(),
                    reviewers: Vec::new(),
                    checks_error: None,
                }))),
        );
        let ctx = comment_sync_context(fake.clone());
        let tmp = tempfile::tempdir().unwrap();
        let result = er_store::root::with_test_storage_root(tmp.path(), || {
            fetch_comment_sync_data_cached(&ctx)
        })
        .expect("sync");
        let stored = result
            .gc
            .comments
            .iter()
            .find(|comment| comment.github_id == Some(42))
            .unwrap_or_else(|| panic!("gh-42 missing from {:?}", result.gc.comments));
        assert!(
            stored.resolved,
            "the scripted thread is resolved: {stored:?}"
        );
        assert_eq!(result.pr_data.as_ref().map(|p| p.title.as_str()), Some("T"));
        let bundle_calls = fake
            .calls()
            .iter()
            .filter(|call| call.starts_with("pr_comment_bundle_cached"))
            .count();
        assert_eq!(bundle_calls, 1, "{:?}", fake.calls());
    }

    #[test]
    fn a_local_sync_reads_the_overview_without_checks_and_a_remote_one_does_not_clone() {
        for is_remote in [false, true] {
            let fake = std::sync::Arc::new(
                er_github::FakeGitHub::default()
                    .with_pr_comment_bundle_cached(Ok(std::sync::Arc::new(
                        er_github::PrCommentBundle {
                            comments: Vec::new(),
                            threads: std::collections::HashMap::new(),
                        },
                    )))
                    .with_overview_remote(Ok(None))
                    .with_overview_no_checks(Ok(None)),
            );
            let mut ctx = comment_sync_context(fake.clone());
            ctx.is_remote = is_remote;
            let tmp = tempfile::tempdir().unwrap();
            er_store::root::with_test_storage_root(tmp.path(), || {
                fetch_comment_sync_data_cached(&ctx)
            })
            .expect("sync");
            let calls = fake.calls();
            let count = |name: &str| calls.iter().filter(|c| c.starts_with(name)).count();
            assert_eq!(
                count("overview_no_checks"),
                usize::from(!is_remote),
                "{calls:?}"
            );
            assert_eq!(
                count("overview_remote"),
                usize::from(is_remote),
                "{calls:?}"
            );
        }
    }

    #[test]
    fn comment_sync_reports_a_rate_limited_bundle() {
        let fake = std::sync::Arc::new(
            er_github::FakeGitHub::default()
                .with_pr_comment_bundle_cached(Err(er_github::GhError::RateLimited {
                    reset_epoch_secs: Some(1),
                    kind: er_github::RateKind::Exhausted,
                    message: String::new(),
                }))
                .with_overview_remote(Ok(None)),
        );
        let ctx = comment_sync_context(fake);
        let error = match fetch_comment_sync_data_cached(&ctx) {
            Ok(_) => panic!("a rate-limited bundle must fail the sync"),
            Err(error) => error,
        };
        assert!(
            matches!(
                error.downcast_ref::<er_github::GhError>(),
                Some(er_github::GhError::RateLimited { .. })
            ),
            "{error}"
        );
    }

    #[test]
    fn a_local_reply_written_between_the_fetch_and_the_write_survives_the_pull() {
        let dir = tempfile::tempdir().unwrap();
        let storage_root = dir.path().to_path_buf();
        er_store::root::with_test_storage_root(&storage_root, || {
            let comments_path = dir.path().join("github-comments.json");
            let seeded = er_core::annotations::ErGithubComments {
                version: 1,
                diff_hash: "hash".to_string(),
                github: None,
                comments: Vec::new(),
            };
            tests_io::write_sidecar(dir.path(), &seeded);

            let listed: er_github::GitHubComment = serde_json::from_value(serde_json::json!({
                "id": 42,
                "body": "text",
                "path": "src/a.rs",
                "line": 2,
                "user": { "login": "viewer" },
                "created_at": "2026-01-01T00:00:00Z",
                "updated_at": "2026-01-01T00:00:00Z",
                "diff_hunk": null
            }))
            .unwrap();
            let fake = std::sync::Arc::new(
                er_github::FakeGitHub::default()
                    .with_fetch_pr_comment_bundle(Ok(er_github::PrCommentBundle {
                        comments: vec![listed],
                        threads: std::collections::HashMap::new(),
                    }))
                    .with_overview_remote(Ok(None)),
            );
            let mut ctx = comment_sync_context(fake.clone());
            ctx.comments_path = comments_path.to_string_lossy().into_owned();

            let store = er_store::ArtifactStore::new(er_store::root::storage_root());
            let scope = er_store::Scope::dir(dir.path()).unwrap();
            let guard = store
                .lock_scope(&scope, er_store::DEFAULT_LOCK_TIMEOUT)
                .unwrap();
            let pull_root = storage_root.clone();
            let pull = std::thread::spawn(move || {
                er_store::root::with_test_storage_root(&pull_root, || fetch_comment_sync_data(&ctx))
            });
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
            while !fake
                .calls()
                .iter()
                .any(|call| call.starts_with("fetch_pr_comment_bundle"))
            {
                assert!(
                    std::time::Instant::now() < deadline,
                    "the pull never fetched"
                );
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
            let with_reply = er_core::annotations::ErGithubComments {
                version: 1,
                diff_hash: "hash".to_string(),
                github: None,
                comments: vec![stored_comment("c-local", "local", None)],
            };
            let key =
                er_store::ArtifactKey::<er_core::annotations::ErGithubComments>::new(scope, ())
                    .unwrap();
            store.write_locked(&guard, &key, &with_reply).unwrap();
            drop(guard);

            let result = pull.join().expect("the pull thread").expect("sync");

            assert!(
                result.gc.comments.iter().any(|c| c.id == "c-local"),
                "the pull keeps the local reply: {:?}",
                result.gc.comments
            );
            let on_disk: er_core::annotations::ErGithubComments =
                tests_io::read_sidecar(dir.path());
            assert!(
                on_disk.comments.iter().any(|c| c.id == "c-local"),
                "the written file keeps the local reply: {:?}",
                on_disk.comments
            );
            assert!(on_disk.comments.iter().any(|c| c.github_id == Some(42)));
        });
    }

    fn voted(id: u64, author: &str, body: &str, down: u32) -> er_github::GitHubComment {
        serde_json::from_value(serde_json::json!({
            "id": id, "body": body, "path": "src/ledger.rs", "line": 2,
            "user": { "login": author }, "author_association": "MEMBER",
            "reactions": { "+1": 1, "-1": down, "total_count": down + 1 },
            "created_at": "2026-01-01T00:00:00Z", "updated_at": "2026-01-01T00:00:00Z",
        }))
        .unwrap()
    }

    const MARKED: &str =
        "**Important** Unchecked overflow\n\n<!-- er-finding:v2:0123456789abcdef0123456789abcdef01234567:correctness:arithmetic -->";

    fn pull(
        ctx: &CommentSyncContext,
        store: &er_store::ArtifactStore,
        comment: er_github::GitHubComment,
        viewer_down: Option<bool>,
    ) -> CommentSyncResult {
        let thread_state = viewer_down
            .map(|viewer_down| {
                let state = ReviewThreadState {
                    viewer_down,
                    ..ReviewThreadState::default()
                };
                (comment.id, state)
            })
            .into_iter()
            .collect();
        let fetched = FetchedCommentSync {
            gh_comments: vec![comment],
            thread_state,
            pr_data: None,
        };
        apply_comment_sync(store, ctx, fetched).expect("write")
    }

    fn voting(test: impl FnOnce(&CommentSyncContext, &er_store::ArtifactStore)) {
        let dir = tempfile::tempdir().unwrap();
        er_store::root::with_test_storage_root(dir.path(), || {
            let store = er_store::ArtifactStore::new(dir.path());
            let mut ctx =
                comment_sync_context(std::sync::Arc::new(er_github::FakeGitHub::default()));
            ctx.comments_path = dir
                .path()
                .join("github-comments.json")
                .to_string_lossy()
                .into_owned();
            test(&ctx, &store);
        });
    }

    #[test]
    fn a_pull_stores_the_votes_and_keeps_the_viewers_vote_when_the_thread_is_unread() {
        voting(|ctx, store| {
            let listed = || voted(1, "github-actions[bot]", MARKED, 2);
            let read = pull(ctx, store, listed(), Some(true));
            let row = &read.gc.comments[0];
            assert_eq!((row.votes_up, row.votes_down), (Some(1), Some(2)));
            assert_eq!(row.viewer_vote, Some(Vote::Down));
            assert_eq!(row.author_association.as_deref(), Some("MEMBER"));
            let unread = pull(ctx, store, listed(), None);
            assert_eq!(unread.gc.comments[0].viewer_vote, Some(Vote::Down));
            assert!(!unread.new_viewer_down);
        });
    }

    #[test]
    fn a_down_vote_is_new_once_and_taking_it_back_is_not() {
        voting(|ctx, store| {
            let listed = || voted(1, "github-actions[bot]", MARKED, 1);
            assert!(!pull(ctx, store, listed(), Some(false)).new_viewer_down);
            assert!(pull(ctx, store, listed(), Some(true)).new_viewer_down);
            assert!(!pull(ctx, store, listed(), Some(true)).new_viewer_down);
            let taken_back = pull(ctx, store, listed(), Some(false));
            assert!(!taken_back.new_viewer_down);
            assert_eq!(taken_back.gc.comments[0].viewer_vote, None);
        });
    }

    #[test]
    fn a_down_vote_on_a_finding_the_viewer_posted_is_new() {
        voting(|ctx, store| {
            let listed = voted(1, er_core::annotations::LOCAL_AUTHOR, MARKED, 1);
            assert!(pull(ctx, store, listed, Some(true)).new_viewer_down);
        });
    }

    #[test]
    fn an_account_named_you_is_not_the_viewer() {
        use er_core::memory_feedback::{bucket_events, BucketSignals, FeedbackScope};

        for (login, viewer) in [
            ("you", Some("octo-dev")),
            ("You", Some("octo-dev")),
            ("YOU", None),
        ] {
            voting(|ctx, store| {
                let lookup = viewer
                    .map(str::to_string)
                    .ok_or_else(|| er_github::GhError::Local {
                        message: "offline".into(),
                    });
                let state = ReviewThreadState {
                    viewer_down: true,
                    ..ReviewThreadState::default()
                };
                let fake = er_github::FakeGitHub::default()
                    .with_pr_comment_bundle_cached(Ok(std::sync::Arc::new(
                        er_github::PrCommentBundle {
                            comments: vec![voted(1, login, MARKED, 1)],
                            threads: std::collections::HashMap::from([(1, state)]),
                        },
                    )))
                    .with_viewer_login(lookup);
                let ctx = CommentSyncContext {
                    comments_path: ctx.comments_path.clone(),
                    ..comment_sync_context(std::sync::Arc::new(fake))
                };
                let fetched = fetch_comment_sync(&ctx, true).expect("fetched");
                let pulled = apply_comment_sync(store, &ctx, fetched).expect("write");
                assert!(!pulled.new_viewer_down, "{login}");
                let bucket = BucketSignals {
                    github_comments: Some(pulled.gc),
                    authors: crate::agent_jobs::memory_condense::feedback_authors(),
                    ..BucketSignals::default()
                };
                let events = bucket_events(&FeedbackScope::Pr { number: 7 }, &bucket);
                assert!(events.is_empty(), "{login}: {events:?}");
            });
        }
    }

    #[test]
    fn a_down_vote_off_a_bot_finding_is_ignored() {
        for (author, body) in [
            ("outsider-test", MARKED),
            ("github-actions[bot]", "Coverage fell by 2%"),
        ] {
            voting(|ctx, store| {
                let pulled = pull(ctx, store, voted(1, author, body, 1), Some(true));
                assert!(!pulled.new_viewer_down, "{author}: {body}");
            });
        }
    }

    #[test]
    fn a_stored_comment_without_the_vote_fields_loads() {
        let row = stored_comment("gh-1", "github", Some(1));
        assert_eq!((row.votes_up, row.votes_down), (None, None));
        assert_eq!((row.viewer_vote, row.author_association), (None, None));
    }
}
