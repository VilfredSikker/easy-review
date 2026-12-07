use crate::ai_state::AiState;
use crate::annotations::PrivateAnnotation;
use crate::attach::{
    apply_anchor_plan, attach_findings, plan_anchor_updates, renamed_from, FileFacts, PlannedAnchor,
};
use crate::diff::DiffFile;
use std::borrow::Borrow;
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnchorUpdate {
    pub hunk_index: Option<usize>,
    pub line_start: Option<usize>,
    pub line_end: Option<usize>,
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

fn updates(planned: &HashMap<String, PlannedAnchor>) -> HashMap<String, AnchorUpdate> {
    planned
        .iter()
        .filter_map(|(id, plan)| Some((id.clone(), plan.update.clone()?)))
        .collect()
}

pub fn relocate_all_comments(
    state: &mut AiState,
    files: &[DiffFile],
    lazy: bool,
    current_hash: &str,
) -> RelocatedAnchors {
    state.renamed_from = renamed_from(files);
    let mut plan = plan_anchor_updates(state, files, lazy, &FileFacts::default(), current_hash);
    if let Some(questions) = &state.questions {
        keep_document_rows(&mut plan.questions, &questions.questions);
    }
    if let Some(notes) = &state.notes {
        keep_document_rows(&mut plan.notes, &notes.notes);
    }
    apply_anchor_plan(state, &plan);
    let questions = updates(&plan.questions);
    let notes = updates(&plan.notes);
    let comments = updates(&plan.comments);
    RelocatedAnchors {
        questions_changed: !questions.is_empty(),
        notes_changed: !notes.is_empty(),
        comments_changed: !comments.is_empty(),
        questions,
        notes,
        comments,
    }
}

fn keep_document_rows(plan: &mut HashMap<String, PlannedAnchor>, rows: &[PrivateAnnotation]) {
    let documents: HashSet<&str> = rows
        .iter()
        .filter(|row| row.in_reply_to.is_none() && row.is_document_anchor())
        .map(|row| row.id.as_str())
        .collect();
    for row in rows {
        let document = documents.contains(row.id.as_str())
            || row
                .in_reply_to
                .as_deref()
                .is_some_and(|parent| documents.contains(parent));
        if let (true, Some(planned)) = (document, plan.get_mut(&row.id)) {
            planned.update = None;
        }
    }
}

pub fn refresh_finding_staleness<F: Borrow<DiffFile>>(
    state: &mut AiState,
    files: &[F],
    lazy: bool,
) {
    state.renamed_from = renamed_from(files);
    let facts = FileFacts {
        review_stale: state.is_stale,
        ..FileFacts::default()
    };
    if let Some(review) = state.review.as_mut() {
        attach_findings(review, files, lazy, &facts);
    }
}

pub fn check_finding_fixes<F: Borrow<DiffFile>>(
    state: &mut AiState,
    files: &[F],
    lazy: bool,
    reattached: bool,
) {
    let Some(review) = state.review.as_mut() else {
        return;
    };
    if reattached {
        crate::code_fix::check_fixes(review, files, lazy);
    } else {
        crate::code_fix::leave_unchecked(review);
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
    fn a_file_level_comment_is_never_written() {
        let mut state = state_with_questions(vec![question("q1", "src/gone.rs", None)]);
        let moved = relocate_all_comments(&mut state, &[], false, "new");
        assert!(!moved.questions_changed);
        assert!(moved.questions.is_empty());
        let kept = &state.questions.as_ref().unwrap().questions[0];
        assert_eq!(kept.anchor_status, "original");
        assert_eq!(kept.relocated_at_hash, "");
    }

    #[test]
    fn without_file_text_a_document_row_and_its_reply_are_never_written() {
        let mut document = question("q1", "README.md", None);
        document.line_start = Some(7);
        document.anchor_status = "lost".to_string();
        let mut reply = question("q2", "README.md", None);
        reply.line_start = Some(7);
        reply.in_reply_to = Some("q1".to_string());
        let mut state = state_with_questions(vec![document, reply]);

        let moved = relocate_all_comments(&mut state, &[], false, "new");

        assert!(!moved.questions_changed);
        assert!(moved.questions.is_empty());
        let rows = &state.questions.as_ref().unwrap().questions;
        assert_eq!(rows[0].anchor_status, "lost");
        assert_eq!(rows[1].anchor_status, "original");
        assert!(rows.iter().all(|row| row.relocated_at_hash.is_empty()));
        assert!(rows.iter().all(|row| row.hunk_index.is_none()));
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
