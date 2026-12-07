use crate::ai_state::AiState;
use crate::diff::DiffFile;
use crate::relocate::{relocate_comment, CommentAnchor, RelocationResult};
use crate::status::FileStatus;
use std::collections::HashMap;

#[derive(Clone)]
pub struct AnchorUpdate {
    pub hunk_index: Option<usize>,
    pub line_start: Option<usize>,
    pub anchor_status: String,
    pub relocated_at_hash: String,
    pub stale: bool,
}

pub struct RelocatedAnchors {
    pub questions: HashMap<String, AnchorUpdate>,
    pub notes: HashMap<String, AnchorUpdate>,
    pub comments: HashMap<String, AnchorUpdate>,
    pub questions_changed: bool,
    pub notes_changed: bool,
    pub comments_changed: bool,
}

pub fn relocate_all_comments(
    state: &mut AiState,
    files: &[DiffFile],
    lazy: bool,
    current_hash: &str,
) -> RelocatedAnchors {
    let current_hash = current_hash.to_string();

    let mut question_updates: std::collections::HashMap<String, AnchorUpdate> =
        std::collections::HashMap::new();
    let mut note_updates: std::collections::HashMap<String, AnchorUpdate> =
        std::collections::HashMap::new();
    let mut comment_updates: std::collections::HashMap<String, AnchorUpdate> =
        std::collections::HashMap::new();
    macro_rules! record {
        ($map:ident, $item:expr) => {
            $map.insert(
                $item.id.clone(),
                AnchorUpdate {
                    hunk_index: $item.hunk_index,
                    line_start: $item.line_start,
                    anchor_status: $item.anchor_status.clone(),
                    relocated_at_hash: $item.relocated_at_hash.clone(),
                    stale: $item.stale,
                },
            );
        };
    }

    let rename_map: std::collections::HashMap<String, String> = files
        .iter()
        .filter_map(|f| {
            if let FileStatus::Renamed(ref old_path) = f.status {
                Some((old_path.clone(), f.path.clone()))
            } else {
                None
            }
        })
        .collect();

    let is_lazy = lazy;

    enum RelocateLookup {
        Ready(usize),
        UnparsedStub,
        Missing,
    }
    let lookup_file = |path: &str| -> RelocateLookup {
        let find_idx = |p: &str| -> Option<usize> { files.iter().position(|f| f.path == p) };
        let Some(idx) = find_idx(path).or_else(|| rename_map.get(path).and_then(|np| find_idx(np)))
        else {
            return RelocateLookup::Missing;
        };
        if is_lazy {
            let f = &files[idx];
            if f.hunks.is_empty() && !f.compacted {
                return RelocateLookup::UnparsedStub;
            }
        }
        RelocateLookup::Ready(idx)
    };

    let questions_changed = if let Some(ref mut qs) = state.questions {
        let mut changed = false;
        for q in &mut qs.questions {
            if q.relocated_at_hash == current_hash {
                continue;
            }
            if q.is_file_level() || q.is_document_anchor() {
                q.relocated_at_hash = current_hash.clone();
                continue;
            }
            let result = match lookup_file(&q.file) {
                RelocateLookup::UnparsedStub => continue,
                RelocateLookup::Ready(idx) => {
                    let anchor = CommentAnchor {
                        hunk_index: q.hunk_index,
                        line_start: q.line_start,
                        line_content: q.line_content.clone(),
                        context_before: q.context_before.clone(),
                        context_after: q.context_after.clone(),
                        old_line_start: q.old_line_start,
                        hunk_header: q.hunk_header.clone(),
                    };
                    relocate_comment(&anchor, &files[idx])
                }
                RelocateLookup::Missing => RelocationResult::Lost,
            };
            match result {
                RelocationResult::Unchanged => {
                    q.anchor_status = "original".to_string();
                    q.relocated_at_hash = current_hash.clone();
                    q.stale = false;
                    changed = true;
                    record!(question_updates, q);
                }
                RelocationResult::Relocated {
                    new_hunk_index,
                    new_line_start,
                } => {
                    q.hunk_index = Some(new_hunk_index);
                    q.line_start = Some(new_line_start);
                    q.anchor_status = "relocated".to_string();
                    q.relocated_at_hash = current_hash.clone();
                    q.stale = false;
                    changed = true;
                    record!(question_updates, q);
                }
                RelocationResult::Lost => {
                    q.anchor_status = "lost".to_string();
                    q.stale = true;
                    q.relocated_at_hash = current_hash.clone();
                    changed = true;
                    record!(question_updates, q);
                }
            }
        }
        changed
    } else {
        false
    };

    let notes_changed = if let Some(ref mut ns) = state.notes {
        let mut changed = false;
        for n in &mut ns.notes {
            if n.relocated_at_hash == current_hash {
                continue;
            }
            if n.is_file_level() || n.is_document_anchor() {
                n.relocated_at_hash = current_hash.clone();
                continue;
            }
            let result = match lookup_file(&n.file) {
                RelocateLookup::UnparsedStub => continue,
                RelocateLookup::Ready(idx) => {
                    let anchor = CommentAnchor {
                        hunk_index: n.hunk_index,
                        line_start: n.line_start,
                        line_content: n.line_content.clone(),
                        context_before: n.context_before.clone(),
                        context_after: n.context_after.clone(),
                        old_line_start: n.old_line_start,
                        hunk_header: n.hunk_header.clone(),
                    };
                    relocate_comment(&anchor, &files[idx])
                }
                RelocateLookup::Missing => RelocationResult::Lost,
            };
            match result {
                RelocationResult::Unchanged => {
                    n.anchor_status = "original".to_string();
                    n.relocated_at_hash = current_hash.clone();
                    n.stale = false;
                    changed = true;
                    record!(note_updates, n);
                }
                RelocationResult::Relocated {
                    new_hunk_index,
                    new_line_start,
                } => {
                    n.hunk_index = Some(new_hunk_index);
                    n.line_start = Some(new_line_start);
                    n.anchor_status = "relocated".to_string();
                    n.relocated_at_hash = current_hash.clone();
                    n.stale = false;
                    changed = true;
                    record!(note_updates, n);
                }
                RelocationResult::Lost => {
                    n.anchor_status = "lost".to_string();
                    n.stale = true;
                    n.relocated_at_hash = current_hash.clone();
                    changed = true;
                    record!(note_updates, n);
                }
            }
        }
        changed
    } else {
        false
    };

    let comments_changed = if let Some(ref mut gc) = state.github_comments {
        let mut changed = false;
        for c in &mut gc.comments {
            if c.relocated_at_hash == current_hash {
                continue;
            }
            if c.in_reply_to.is_some() {
                continue;
            }
            if c.hunk_index.is_none() && c.line_start.is_none() && c.hunk_header.is_empty() {
                c.relocated_at_hash = current_hash.clone();
                continue;
            }
            let result = match lookup_file(&c.file) {
                RelocateLookup::UnparsedStub => continue,
                RelocateLookup::Ready(idx) => {
                    let anchor = CommentAnchor {
                        hunk_index: c.hunk_index,
                        line_start: c.line_start,
                        line_content: c.line_content.clone(),
                        context_before: c.context_before.clone(),
                        context_after: c.context_after.clone(),
                        old_line_start: c.old_line_start,
                        hunk_header: c.hunk_header.clone(),
                    };
                    relocate_comment(&anchor, &files[idx])
                }
                RelocateLookup::Missing => RelocationResult::Lost,
            };
            match result {
                RelocationResult::Unchanged => {
                    c.anchor_status = "original".to_string();
                    c.relocated_at_hash = current_hash.clone();
                    c.stale = false;
                    changed = true;
                    record!(comment_updates, c);
                }
                RelocationResult::Relocated {
                    new_hunk_index,
                    new_line_start,
                } => {
                    c.hunk_index = Some(new_hunk_index);
                    c.line_start = Some(new_line_start);
                    c.anchor_status = "relocated".to_string();
                    c.relocated_at_hash = current_hash.clone();
                    c.stale = false;
                    changed = true;
                    record!(comment_updates, c);
                }
                RelocationResult::Lost => {
                    c.anchor_status = "lost".to_string();
                    c.stale = true;
                    c.relocated_at_hash = current_hash.clone();
                    changed = true;
                    record!(comment_updates, c);
                }
            }
        }
        changed
    } else {
        false
    };

    if questions_changed || notes_changed || comments_changed {
        state.rebuild_comment_index();
    }

    RelocatedAnchors {
        questions: question_updates,
        notes: note_updates,
        comments: comment_updates,
        questions_changed,
        notes_changed,
        comments_changed,
    }
}

pub fn refresh_finding_staleness(state: &mut AiState, files: &[DiffFile], lazy: bool) {
    let is_lazy = lazy;
    let rename_map: std::collections::HashMap<String, String> = files
        .iter()
        .filter_map(|f| match &f.status {
            FileStatus::Renamed(old_path) => Some((old_path.clone(), f.path.clone())),
            _ => None,
        })
        .collect();

    let Some(ref mut review) = state.review else {
        return;
    };
    let index_by_path: std::collections::HashMap<&str, usize> = files
        .iter()
        .enumerate()
        .map(|(idx, f)| (f.path.as_str(), idx))
        .collect();
    for (path, file_review) in review.files.iter_mut() {
        let idx = index_by_path
            .get(path.as_str())
            .or_else(|| {
                rename_map
                    .get(path)
                    .and_then(|p| index_by_path.get(p.as_str()))
            })
            .copied();
        let diff_file = match idx {
            Some(idx) => {
                let file = &files[idx];
                if is_lazy && file.hunks.is_empty() && !file.compacted {
                    continue;
                }
                Some(file)
            }
            None => None,
        };
        for finding in &mut file_review.findings {
            finding.refresh_stale(diff_file);
        }
    }
}

pub fn compute_stale_files(state: &mut AiState, branch_raw_diff: &str) {
    if let Some(ref review) = state.review {
        if review.file_hashes.is_empty() {
            return;
        }
        let current_hashes = crate::hash::compute_per_file_hashes(branch_raw_diff);
        state.stale_files = crate::hash::moved_files(&review.file_hashes, &current_hashes);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RAW: &str = "\
diff --git a/src/a.rs b/src/a.rs
--- a/src/a.rs
+++ b/src/a.rs
@@ -1,2 +1,2 @@
 a-one
-a-old
+a-new
diff --git a/src/b.rs b/src/b.rs
--- a/src/b.rs
+++ b/src/b.rs
@@ -1,2 +1,2 @@
 b-one
-b-old
+b-new
";

    type HashMapOf = std::collections::HashMap<String, String>;

    fn reviewed_against(file_hashes: HashMapOf) -> AiState {
        let mut state = AiState::default();
        state.review = Some(crate::review::ErReview {
            version: 1,
            diff_hash: "old".to_string(),
            created_at: String::new(),
            base_branch: String::new(),
            head_branch: String::new(),
            files: std::collections::HashMap::new(),
            file_hashes,
        });
        state
    }

    #[test]
    fn a_file_whose_hash_moved_or_left_the_diff_is_stale() {
        let current = crate::hash::compute_per_file_hashes(RAW);
        let mut file_hashes = HashMapOf::new();
        file_hashes.insert("src/a.rs".to_string(), current["src/a.rs"].clone());
        file_hashes.insert("src/b.rs".to_string(), "moved".to_string());
        file_hashes.insert("src/gone.rs".to_string(), "gone".to_string());
        let mut state = reviewed_against(file_hashes);

        compute_stale_files(&mut state, RAW);

        let mut stale: Vec<&str> = state.stale_files.iter().map(String::as_str).collect();
        stale.sort_unstable();
        assert_eq!(stale, vec!["src/b.rs", "src/gone.rs"]);
    }

    #[test]
    fn stamped_review_marks_only_the_moved_file_stale() {
        let diff_a = format!("{RAW}diff --git a/src/c.rs b/src/c.rs\n+c-new\n");
        let mut file_hashes = HashMapOf::new();
        file_hashes.insert("src/a.rs".to_string(), "agent guess".to_string());
        crate::hash::stamp_file_hashes(&mut file_hashes, &diff_a);
        let mut state = reviewed_against(file_hashes);
        let diff_b = RAW.replace("+b-new", "+b-newer");

        compute_stale_files(&mut state, &diff_b);

        let mut stale: Vec<&str> = state.stale_files.iter().map(String::as_str).collect();
        stale.sort_unstable();
        assert_eq!(stale, vec!["src/b.rs", "src/c.rs"]);
    }

    #[test]
    fn a_review_without_file_hashes_leaves_the_stale_set_alone() {
        let mut state = reviewed_against(HashMapOf::new());
        state.stale_files.insert("kept.rs".to_string());

        compute_stale_files(&mut state, RAW);

        assert!(state.stale_files.contains("kept.rs"));
    }

    fn question(
        id: &str,
        file: &str,
        hunk_index: Option<usize>,
    ) -> crate::annotations::PrivateAnnotation {
        serde_json::from_value(serde_json::json!({
            "id": id,
            "file": file,
            "hunk_index": hunk_index,
            "line_start": hunk_index.map(|_| 1),
            "text": "text",
        }))
        .unwrap()
    }

    fn stub(path: &str) -> DiffFile {
        DiffFile {
            path: path.to_string(),
            status: FileStatus::Modified,
            hunks: Vec::new(),
            adds: 1,
            dels: 0,
            compacted: false,
            raw_hunk_count: 0,
            similarity: None,
        }
    }

    fn state_with_questions(questions: Vec<crate::annotations::PrivateAnnotation>) -> AiState {
        let mut state = AiState::default();
        state.questions = Some(crate::annotations::ErQuestions {
            version: 1,
            diff_hash: "old".to_string(),
            questions,
        });
        state
    }

    #[test]
    fn an_unparsed_lazy_stub_is_not_a_lost_comment() {
        let mut state = state_with_questions(vec![question("q1", "src/stub.rs", Some(0))]);
        let moved = relocate_all_comments(&mut state, &[stub("src/stub.rs")], true, "new");
        assert!(!moved.questions_changed);
        assert!(moved.questions.is_empty());
        let kept = &state.questions.as_ref().unwrap().questions[0];
        assert_eq!(kept.anchor_status, "original");
        assert!(!kept.stale);
    }

    #[test]
    fn a_comment_on_a_file_that_left_the_diff_is_lost_and_stale() {
        let mut state = state_with_questions(vec![question("q1", "src/gone.rs", Some(0))]);
        let moved = relocate_all_comments(&mut state, &[stub("src/other.rs")], false, "new");
        assert!(moved.questions_changed);
        let update = &moved.questions["q1"];
        assert_eq!(update.anchor_status, "lost");
        assert!(update.stale);
        assert_eq!(update.relocated_at_hash, "new");
        assert!(state.questions.as_ref().unwrap().questions[0].stale);
    }

    #[test]
    fn a_file_level_comment_is_only_stamped_with_the_hash() {
        let mut state = state_with_questions(vec![question("q1", "src/gone.rs", None)]);
        let moved = relocate_all_comments(&mut state, &[], false, "new");
        assert!(!moved.questions_changed);
        assert!(moved.questions.is_empty());
        assert_eq!(
            state.questions.as_ref().unwrap().questions[0].relocated_at_hash,
            "new"
        );
    }

    #[test]
    fn a_comment_already_relocated_at_this_hash_is_left_alone() {
        let mut already = question("q1", "src/gone.rs", Some(0));
        already.relocated_at_hash = "new".to_string();
        let mut state = state_with_questions(vec![already]);
        let moved = relocate_all_comments(&mut state, &[], false, "new");
        assert!(!moved.questions_changed);
    }

    #[test]
    fn relocation_rebuilds_the_comment_index_so_inline_lookups_follow_the_move() {
        let raw = "diff --git a/src/a.rs b/src/a.rs
--- a/src/a.rs
+++ b/src/a.rs
@@ -1,2 +1,2 @@
 one
-two
+TWO
@@ -10,2 +10,2 @@
 ten
-eleven
+anchored
";
        let files = crate::diff::parse::parse_diff(raw);
        let mut moving = question("q1", "src/a.rs", Some(0));
        moving.line_content = "anchored".to_string();
        let mut state = state_with_questions(vec![moving]);
        assert_eq!(state.comments_for_hunk("src/a.rs", 0).len(), 1);

        let moved = relocate_all_comments(&mut state, &files, false, "new");
        assert_eq!(moved.questions["q1"].hunk_index, Some(1));
        assert!(state.comments_for_hunk("src/a.rs", 0).is_empty());
        assert_eq!(state.comments_for_hunk("src/a.rs", 1).len(), 1);
    }

    #[test]
    fn a_github_reply_is_skipped_because_it_follows_its_parent() {
        let reply: crate::annotations::GithubComment = serde_json::from_value(serde_json::json!({
            "id": "c2",
            "file": "src/gone.rs",
            "hunk_index": 0,
            "line_start": 1,
            "line_end": null,
            "comment": "reply",
            "in_reply_to": "c1",
        }))
        .unwrap();
        let mut state = AiState::default();
        state.github_comments = Some(crate::annotations::ErGithubComments {
            version: 1,
            diff_hash: "old".to_string(),
            github: None,
            comments: vec![reply],
        });
        let moved = relocate_all_comments(&mut state, &[], false, "new");
        assert!(!moved.comments_changed);
        let kept = &state.github_comments.as_ref().unwrap().comments[0];
        assert_eq!(kept.anchor_status, "original");
        assert!(!kept.stale);
        assert_eq!(kept.relocated_at_hash, "");
    }

    fn finding_state(path: &str) -> AiState {
        let finding: crate::review::Finding = serde_json::from_value(serde_json::json!({
            "id": "f1",
            "severity": "low",
            "title": "t",
            "hunk_index": 0,
            "line_start": 5,
            "line_content": "let x = 1;",
        }))
        .unwrap();
        let mut state = AiState::default();
        let mut files = std::collections::HashMap::new();
        files.insert(
            path.to_string(),
            crate::review::ErFileReview {
                risk: crate::review::RiskLevel::Low,
                risk_reason: String::new(),
                summary: String::new(),
                findings: vec![finding],
            },
        );
        state.review = Some(crate::review::ErReview {
            version: 1,
            diff_hash: "old".to_string(),
            created_at: String::new(),
            base_branch: String::new(),
            head_branch: String::new(),
            files,
            file_hashes: HashMapOf::new(),
        });
        state
    }

    fn finding_stale(state: &AiState, path: &str) -> bool {
        state.review.as_ref().unwrap().files[path].findings[0].stale
    }

    #[test]
    fn a_finding_in_a_file_that_left_the_diff_is_stale() {
        let mut state = finding_state("src/gone.rs");
        refresh_finding_staleness(&mut state, &[stub("src/other.rs")], false);
        assert!(finding_stale(&state, "src/gone.rs"));
    }

    #[test]
    fn a_finding_in_an_unparsed_lazy_stub_keeps_its_flag() {
        let mut state = finding_state("src/stub.rs");
        refresh_finding_staleness(&mut state, &[stub("src/stub.rs")], true);
        assert!(!finding_stale(&state, "src/stub.rs"));
    }

    #[test]
    fn a_finding_follows_its_file_through_a_rename() {
        let mut state = finding_state("src/old.rs");
        let mut renamed = stub("src/new.rs");
        renamed.status = FileStatus::Renamed("src/old.rs".to_string());
        refresh_finding_staleness(&mut state, &[renamed], true);
        assert!(!finding_stale(&state, "src/old.rs"));
    }
}
