use crate::ai_state::AiState;
use crate::attach::{
    apply_anchor_plan, attach_findings, keep_unowned, plan_anchor_updates, renamed_from,
    AnchorPlan, FileFacts, PlannedAnchor,
};
use crate::diff::DiffFile;
use std::borrow::Borrow;
use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnchorUpdate {
    pub hunk_index: Option<usize>,
    pub line_start: Option<usize>,
    pub line_end: Option<usize>,
    pub anchor_status: String,
    pub relocated_at_hash: String,
    pub stale: bool,
    pub blob_id: Option<String>,
}

#[derive(Debug, Clone, Copy)]
pub struct Reattach<'a> {
    pub lazy: bool,
    pub current_hash: &'a str,
    pub owns_private: bool,
    pub owns_comments: bool,
}

#[derive(Debug, Default)]
pub struct AnchorUpdates {
    pub questions: HashMap<String, AnchorUpdate>,
    pub notes: HashMap<String, AnchorUpdate>,
    pub comments: HashMap<String, AnchorUpdate>,
}

fn updates(planned: &HashMap<String, PlannedAnchor>) -> HashMap<String, AnchorUpdate> {
    planned
        .iter()
        .filter_map(|(id, plan)| Some((id.clone(), plan.update.clone()?)))
        .collect()
}

impl AnchorUpdates {
    pub fn of(plan: &AnchorPlan) -> Self {
        Self {
            questions: updates(&plan.questions),
            notes: updates(&plan.notes),
            comments: updates(&plan.comments),
        }
    }
}

pub fn reattach<F: Borrow<DiffFile>>(
    state: &mut AiState,
    files: &[F],
    facts: &FileFacts,
    how: Reattach<'_>,
) -> AnchorPlan {
    let plan = plan_anchor_updates(state, files, how.lazy, facts, how.current_hash);
    reattach_planned(state, files, facts, how, plan)
}

pub fn reattach_planned<F: Borrow<DiffFile>>(
    state: &mut AiState,
    files: &[F],
    facts: &FileFacts,
    how: Reattach<'_>,
    mut plan: AnchorPlan,
) -> AnchorPlan {
    state.renamed_from = renamed_from(files);
    keep_unowned(&mut plan, state, how.owns_private, how.owns_comments);
    apply_anchor_plan(state, &plan);
    if let Some(review) = state.review.as_mut() {
        attach_findings(review, files, how.lazy, facts);
        crate::code_fix::check_fixes(review, files, how.lazy);
    }
    plan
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
    use crate::status::FileStatus;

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

    fn relocate_all_comments(
        state: &mut AiState,
        files: &[DiffFile],
        lazy: bool,
        current_hash: &str,
    ) -> AnchorUpdates {
        let how = Reattach {
            lazy,
            current_hash,
            owns_private: true,
            owns_comments: true,
        };
        AnchorUpdates::of(&reattach(state, files, &FileFacts::default(), how))
    }

    fn refresh_finding_staleness(state: &mut AiState, files: &[DiffFile], lazy: bool) {
        let facts = FileFacts {
            review_stale: state.is_stale,
            ..FileFacts::default()
        };
        let how = Reattach {
            lazy,
            current_hash: "new",
            owns_private: true,
            owns_comments: true,
        };
        reattach(state, files, &facts, how);
    }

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
        assert!(moved.questions.is_empty());
        let kept = &state.questions.as_ref().unwrap().questions[0];
        assert_eq!(kept.anchor_status, "original");
        assert!(!kept.stale);
    }

    #[test]
    fn a_comment_on_a_file_that_left_the_diff_is_lost_and_stale() {
        let mut state = state_with_questions(vec![question("q1", "src/gone.rs", Some(0))]);
        let moved = relocate_all_comments(&mut state, &[stub("src/other.rs")], false, "new");
        assert!(!moved.questions.is_empty());
        let update = &moved.questions["q1"];
        assert_eq!(update.anchor_status, "lost");
        assert!(update.stale);
        assert_eq!(update.relocated_at_hash, "new");
        assert!(state.questions.as_ref().unwrap().questions[0].stale);
    }

    #[test]
    fn a_file_level_comment_is_never_written() {
        let mut state = state_with_questions(vec![question("q1", "src/gone.rs", None)]);
        let moved = relocate_all_comments(&mut state, &[], false, "new");
        assert!(moved.questions.is_empty());
        let kept = &state.questions.as_ref().unwrap().questions[0];
        assert_eq!(kept.anchor_status, "original");
        assert_eq!(kept.relocated_at_hash, "");
    }

    #[test]
    fn without_file_text_a_document_row_and_its_reply_are_never_written() {
        for status in ["lost", "original"] {
            for files in [Vec::new(), vec![stub("README.md")]] {
                let mut document = question("q1", "README.md", None);
                document.line_start = Some(7);
                document.anchor_status = status.to_string();
                let mut reply = question("q2", "README.md", None);
                reply.line_start = Some(7);
                reply.in_reply_to = Some("q1".to_string());
                let mut state = state_with_questions(vec![document, reply]);

                let moved = relocate_all_comments(&mut state, &files, false, "new");

                let case = format!("status {status:?}, {} files", files.len());
                assert!(moved.questions.is_empty(), "{case}");
                let rows = &state.questions.as_ref().unwrap().questions;
                assert_eq!(rows[0].anchor_status, status, "{case}");
                assert_eq!(rows[1].anchor_status, "original", "{case}");
                assert!(
                    rows.iter().all(|row| row.relocated_at_hash.is_empty()),
                    "{case}"
                );
                assert!(rows.iter().all(|row| row.hunk_index.is_none()), "{case}");
            }
        }
    }

    #[test]
    fn a_comment_already_relocated_at_this_hash_is_left_alone() {
        let mut already = question("q1", "src/gone.rs", Some(0));
        already.relocated_at_hash = "new".to_string();
        let mut state = state_with_questions(vec![already]);
        let moved = relocate_all_comments(&mut state, &[], false, "new");
        assert!(moved.questions.is_empty());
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
        assert!(moved.comments.is_empty());
        let kept = &state.github_comments.as_ref().unwrap().comments[0];
        assert_eq!(kept.anchor_status, "original");
        assert!(!kept.stale);
        assert_eq!(kept.relocated_at_hash, "");
    }

    #[test]
    fn a_view_that_does_not_own_a_bucket_draws_its_rows_and_never_detaches_a_placed_one() {
        let mut unplaced = question("q1", "src/gone.rs", Some(0));
        unplaced.line_content = "gone".to_string();
        let mut lost = question("q2", "src/gone.rs", Some(0));
        lost.anchor_status = "lost".to_string();
        let mut state = state_with_questions(vec![unplaced, lost]);
        let how = Reattach {
            lazy: false,
            current_hash: "new",
            owns_private: false,
            owns_comments: false,
        };

        let plan = reattach(
            &mut state,
            &[stub("src/other.rs")],
            &FileFacts::default(),
            how,
        );

        assert!(AnchorUpdates::of(&plan).questions.is_empty());
        assert_eq!(plan.questions["q1"].place, crate::attach::Place::Unverified);
        assert_eq!(
            plan.questions["q2"].place,
            crate::attach::Place::detached(crate::attach::DetachReason::LineGone)
        );
        let rows = &state.questions.as_ref().unwrap().questions;
        assert!(rows.iter().all(|row| row.relocated_at_hash.is_empty()));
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

    fn finding_place(state: &AiState, path: &str) -> crate::attach::Place {
        state.review.as_ref().unwrap().files[path].findings[0].place
    }

    #[test]
    fn a_finding_in_a_file_that_left_the_diff_is_detached() {
        let mut state = finding_state("src/gone.rs");
        refresh_finding_staleness(&mut state, &[stub("src/other.rs")], false);
        assert_eq!(
            finding_place(&state, "src/gone.rs"),
            crate::attach::Place::detached(crate::attach::DetachReason::FileLeftDiff)
        );
    }

    #[test]
    fn a_finding_in_an_unparsed_lazy_stub_keeps_its_place() {
        let mut state = finding_state("src/stub.rs");
        refresh_finding_staleness(&mut state, &[stub("src/stub.rs")], true);
        assert_eq!(
            finding_place(&state, "src/stub.rs"),
            crate::attach::Place::Original
        );
    }

    #[test]
    fn a_finding_follows_its_file_through_a_rename() {
        let mut state = finding_state("src/old.rs");
        let mut renamed = stub("src/new.rs");
        renamed.status = FileStatus::Renamed("src/old.rs".to_string());
        refresh_finding_staleness(&mut state, &[renamed], true);
        assert_eq!(
            finding_place(&state, "src/old.rs"),
            crate::attach::Place::Original
        );
        assert_eq!(state.renamed_from["src/new.rs"], "src/old.rs");
    }
}
