use super::*;
use crate::annotations::{ErGithubComments, ErNotes, ErQuestions};
use crate::diff::parse::parse_diff;
use crate::identity::finding_key;
use crate::review::{ErFileReview, RiskLevel};

const PATH: &str = "src/a.rs";
const TARGET: &str = "let target = compute();";

fn hunk(old_start: usize, new_start: usize, lines: &[&str]) -> String {
    let old_count = lines.iter().filter(|l| !l.starts_with('+')).count();
    let new_count = lines.iter().filter(|l| !l.starts_with('-')).count();
    let mut out = format!("@@ -{old_start},{old_count} +{new_start},{new_count} @@\n");
    for line in lines {
        out.push_str(line);
        out.push('\n');
    }
    out
}

fn file_diff(path: &str, hunks: &[String]) -> String {
    format!(
        "diff --git a/{path} b/{path}\n--- a/{path}\n+++ b/{path}\n{}",
        hunks.concat()
    )
}

fn renamed_diff(old: &str, new: &str, hunks: &[String]) -> String {
    format!(
        "diff --git a/{old} b/{new}\nsimilarity index 90%\nrename from {old}\nrename to {new}\n--- a/{old}\n+++ b/{new}\n{}",
        hunks.concat()
    )
}

fn head_moves(before: &str, after: &str) -> (Vec<DiffFile>, Vec<DiffFile>) {
    (parse_diff(before), parse_diff(after))
}

fn target_hunk(new_start: usize) -> String {
    hunk(
        8,
        new_start,
        &[
            " fn ten() {",
            " let a = 1;",
            "+let target = compute();",
            " let b = 2;",
            " }",
        ],
    )
}

fn inserted_above(n: usize) -> String {
    let mut lines = vec![" first".to_string()];
    lines.extend((1..=n).map(|i| format!("+inserted {i}")));
    lines.push(" second".to_string());
    let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
    hunk(1, 1, &refs)
}

fn before() -> String {
    file_diff(PATH, &[target_hunk(8)])
}

fn shifted(n: usize) -> String {
    file_diff(PATH, &[inserted_above(n), target_hunk(8 + n)])
}

fn finding(id: &str, line: Option<usize>, content: &str) -> Finding {
    serde_json::from_value(serde_json::json!({
        "id": id,
        "severity": "medium",
        "title": format!("Finding {id}"),
        "hunk_index": 0,
        "line_start": line,
        "line_content": content,
    }))
    .unwrap()
}

fn target_finding() -> Finding {
    let mut f = finding("f1", Some(10), TARGET);
    f.line_end = Some(11);
    f
}

fn review_of(path: &str, findings: Vec<Finding>) -> ErReview {
    ErReview {
        version: 1,
        diff_hash: "old".to_string(),
        created_at: String::new(),
        base_branch: String::new(),
        head_branch: String::new(),
        files: HashMap::from([(
            path.to_string(),
            ErFileReview {
                risk: RiskLevel::Medium,
                risk_reason: String::new(),
                summary: String::new(),
                findings,
            },
        )]),
        file_hashes: HashMap::new(),
    }
}

fn stale_facts() -> FileFacts {
    FileFacts {
        review_stale: true,
        ..FileFacts::default()
    }
}

fn attached(review: &mut ErReview, files: &[DiffFile], facts: &FileFacts) -> Place {
    attach_findings(review, files, false, facts);
    review.files.values().next().unwrap().findings[0].place
}

#[test]
fn finding_follows_n_lines_inserted_above_it() {
    for n in [5, 60] {
        let (_, after) = head_moves(&before(), &shifted(n));
        let mut review = review_of(PATH, vec![target_finding()]);
        let place = attached(&mut review, &after, &stale_facts());
        assert_eq!(
            place,
            Place::Moved {
                hunk_index: Some(1),
                line_start: 10 + n,
                line_end: Some(11 + n),
            },
            "n = {n}"
        );
        let placed = review.files[PATH].findings[0].placed().unwrap();
        assert_eq!(placed.line_start, Some(10 + n));
        assert_eq!(placed.line_end, Some(11 + n));
    }
}

#[test]
fn finding_moved_to_another_hunk_takes_that_hunks_index() {
    let before = file_diff(
        PATH,
        &[
            hunk(2, 2, &[" a", "+x", " b"]),
            hunk(20, 21, &[" c", "+let target = compute();", " d"]),
        ],
    );
    let after = file_diff(
        PATH,
        &[
            hunk(2, 2, &[" a", "+let target = compute();", " b"]),
            hunk(20, 21, &[" c", "+y", " d"]),
        ],
    );
    let (_, after) = head_moves(&before, &after);
    let mut f = finding("f1", Some(22), TARGET);
    f.hunk_index = Some(1);
    let mut review = review_of(PATH, vec![f]);
    assert_eq!(
        attached(&mut review, &after, &stale_facts()),
        Place::Moved {
            hunk_index: Some(0),
            line_start: 3,
            line_end: None,
        }
    );
}

#[test]
fn finding_whose_line_was_edited_is_detached_line_gone_with_its_old_line() {
    let edited = file_diff(
        PATH,
        &[hunk(
            8,
            8,
            &[
                " fn ten() {",
                " let a = 1;",
                "+let target = compute_twice();",
                " let b = 2;",
                " }",
            ],
        )],
    );
    let (_, after) = head_moves(&before(), &edited);
    let mut review = review_of(PATH, vec![target_finding()]);
    assert_eq!(
        attached(&mut review, &after, &stale_facts()),
        Place::detached(DetachReason::LineGone)
    );
    let f = &review.files[PATH].findings[0];
    assert_eq!(f.line_start, Some(10));
    assert!(f.placed().is_none());
}

#[test]
fn finding_whose_line_was_deleted_is_detached() {
    let deleted = file_diff(
        PATH,
        &[hunk(
            8,
            8,
            &[" fn ten() {", " let a = 1;", " let b = 2;", " }"],
        )],
    );
    let (_, after) = head_moves(&before(), &deleted);
    let mut review = review_of(PATH, vec![target_finding()]);
    assert!(attached(&mut review, &after, &stale_facts()).is_detached());
}

fn edited_diff() -> String {
    file_diff(
        PATH,
        &[hunk(
            8,
            8,
            &[
                " fn ten() {",
                " let a = 1;",
                "+let target = compute_twice();",
                " let b = 2;",
                " }",
            ],
        )],
    )
}

#[test]
fn stamped_finding_whose_line_was_edited_is_still_detached_line_gone() {
    let finding = stamped(&before(), target_finding());
    assert!(!finding.context_before.is_empty());
    let (_, after) = head_moves(&before(), &edited_diff());
    let mut review = review_of(PATH, vec![finding]);
    assert_eq!(
        attached(&mut review, &after, &stale_facts()),
        Place::detached(DetachReason::LineGone)
    );
}

#[test]
fn stamped_finding_whose_line_was_deleted_is_still_detached_line_gone() {
    let finding = stamped(&before(), target_finding());
    let deleted = file_diff(
        PATH,
        &[hunk(
            8,
            8,
            &[" fn ten() {", " let a = 1;", " let b = 2;", " }"],
        )],
    );
    let (_, after) = head_moves(&before(), &deleted);
    let mut review = review_of(PATH, vec![finding]);
    assert_eq!(
        attached(&mut review, &after, &stale_facts()),
        Place::detached(DetachReason::LineGone)
    );
}

#[test]
fn finding_in_a_renamed_file_attaches_under_the_new_path() {
    let after = renamed_diff(PATH, "src/b.rs", &[inserted_above(5), target_hunk(13)]);
    let (_, after) = head_moves(&before(), &after);
    let mut state = AiState::default();
    state.review = Some(review_of(PATH, vec![target_finding()]));
    state.renamed_from = renamed_from(&after);
    attach_findings(
        state.review.as_mut().unwrap(),
        &after,
        false,
        &stale_facts(),
    );

    assert!(state.review.as_ref().unwrap().files.contains_key(PATH));
    assert!(state.file_review("src/b.rs").is_some());
    let layers = crate::review::InlineLayers::default();
    assert_eq!(state.findings_for_line("src/b.rs", 1, 15, &layers).len(), 1);
    assert!(state
        .findings_for_line("src/b.rs", 0, 10, &layers)
        .is_empty());
}

#[test]
fn finding_whose_file_left_the_diff_is_detached_file_left_diff() {
    let other = file_diff("src/other.rs", &[hunk(1, 1, &[" a", "+b"])]);
    let (_, after) = head_moves(&before(), &other);
    let mut review = review_of(PATH, vec![target_finding()]);
    assert_eq!(
        attached(&mut review, &after, &stale_facts()),
        Place::detached(DetachReason::FileLeftDiff)
    );
}

#[test]
fn finding_on_a_repeated_line_is_ambiguous_with_a_near_hint() {
    let before = file_diff(
        PATH,
        &[hunk(8, 8, &[" fn ten() {", "+    return None;", " }"])],
    );
    let after = file_diff(
        PATH,
        &[
            inserted_above(5),
            hunk(
                8,
                13,
                &[
                    " fn ten() {",
                    " let a = 1;",
                    "+    return None;",
                    " let b = 2;",
                    "+    return None;",
                    " }",
                ],
            ),
        ],
    );
    let (_, after) = head_moves(&before, &after);
    let mut review = review_of(PATH, vec![finding("f1", Some(9), "    return None;")]);
    assert_eq!(
        attached(&mut review, &after, &stale_facts()),
        Place::detached(DetachReason::Ambiguous { near: Some(15) })
    );
}

fn twice_returning(new_start: usize) -> String {
    hunk(
        8,
        new_start,
        &[
            " fn ten() {",
            " let a = 1;",
            "+    return None;",
            " let b = 2;",
            "+    return None;",
            " }",
        ],
    )
}

fn stamped(before: &str, mut finding: Finding) -> Finding {
    let file = parse_diff(before).remove(0);
    crate::finding_context::stamp_finding(&mut finding, &file);
    finding
}

#[test]
fn stamped_finding_on_a_repeated_line_follows_its_context() {
    let before = file_diff(PATH, &[twice_returning(8)]);
    let after = file_diff(PATH, &[inserted_above(5), twice_returning(13)]);
    let (_, after) = head_moves(&before, &after);
    let first = stamped(&before, finding("f1", Some(10), ""));
    assert_eq!(first.line_content, "    return None;");
    let mut review = review_of(PATH, vec![first]);
    assert_eq!(
        attached(&mut review, &after, &stale_facts()),
        Place::Moved {
            hunk_index: Some(1),
            line_start: 15,
            line_end: None,
        }
    );
    let second = stamped(&before, finding("f2", Some(12), ""));
    let mut review = review_of(PATH, vec![second]);
    assert_eq!(
        attached(&mut review, &after, &stale_facts()),
        Place::Moved {
            hunk_index: Some(1),
            line_start: 17,
            line_end: None,
        }
    );
}

#[test]
fn the_same_finding_without_its_stamped_context_is_ambiguous() {
    let before = file_diff(PATH, &[twice_returning(8)]);
    let after = file_diff(PATH, &[inserted_above(5), twice_returning(13)]);
    let (_, after) = head_moves(&before, &after);
    let bare = finding("f1", Some(10), "    return None;");
    let mut review = review_of(PATH, vec![bare]);
    assert_eq!(
        attached(&mut review, &after, &stale_facts()),
        Place::detached(DetachReason::Ambiguous { near: Some(15) })
    );
}

#[test]
fn a_finding_whose_context_an_older_build_dropped_still_relocates_on_unique_content() {
    let mut json = serde_json::to_value(stamped(&before(), target_finding())).unwrap();
    assert!(json.get("context_before").is_some(), "stamped: {json}");
    let object = json.as_object_mut().unwrap();
    object.remove("context_before");
    object.remove("context_after");
    let rewritten: Finding = serde_json::from_value(json).unwrap();
    assert!(rewritten.context_before.is_empty());
    let (_, after) = head_moves(&before(), &shifted(5));
    let mut review = review_of(PATH, vec![rewritten]);
    assert_eq!(
        attached(&mut review, &after, &stale_facts()),
        Place::Moved {
            hunk_index: Some(1),
            line_start: 15,
            line_end: Some(16),
        }
    );
}

fn hashed_facts(after: &str) -> FileFacts {
    FileFacts {
        review_stale: true,
        current_hashes: Some(crate::hash::compute_per_file_hashes(after)),
        texts: HashMap::new(),
        ..FileFacts::default()
    }
}

#[test]
fn finding_without_line_content_in_a_changed_file_is_unverified() {
    let changed = before().replace("compute();", "compute_twice();");
    let (_, after) = head_moves(&before(), &changed);
    let mut review = review_of(PATH, vec![finding("f1", Some(9), "")]);
    crate::hash::stamp_file_hashes(&mut review.file_hashes, &before());
    assert_eq!(
        attached(&mut review, &after, &hashed_facts(&changed)),
        Place::Unverified
    );
}

#[test]
fn finding_without_line_content_in_an_unchanged_file_is_original() {
    let other = file_diff("src/other.rs", &[hunk(1, 1, &[" a", "+b"])]);
    let current = format!("{}{other}", before());
    let (_, after) = head_moves(&before(), &current);
    let mut review = review_of(PATH, vec![finding("f1", Some(9), "")]);
    crate::hash::stamp_file_hashes(&mut review.file_hashes, &before());
    assert_eq!(
        attached(&mut review, &after, &hashed_facts(&current)),
        Place::Original
    );
}

#[test]
fn finding_without_line_content_whose_line_left_every_hunk_is_detached() {
    let (_, after) = head_moves(&before(), &shifted(5));
    let mut review = review_of(PATH, vec![finding("f1", Some(9), "")]);
    assert_eq!(
        attached(&mut review, &after, &stale_facts()),
        Place::detached(DetachReason::LineGone)
    );
}

#[test]
fn hunk_level_finding_past_the_last_hunk_is_detached_hunk_gone() {
    let (_, after) = head_moves(&before(), &shifted(5));
    let mut past = finding("f1", None, "");
    past.hunk_index = Some(3);
    let mut within = finding("f2", None, "");
    within.hunk_index = Some(1);
    let mut review = review_of(PATH, vec![past, within]);
    attach_findings(&mut review, &after, false, &stale_facts());
    let findings = &review.files[PATH].findings;
    assert_eq!(findings[0].place, Place::detached(DetachReason::HunkGone));
    assert_eq!(findings[1].place, Place::Unverified);
}

#[test]
fn lazy_unparsed_file_leaves_place_untouched() {
    let (_, mut after) = head_moves(&before(), &shifted(5));
    after[0].hunks.clear();
    let mut f = target_finding();
    f.place = Place::OutsideHunks { line_start: 42 };
    let mut review = review_of(PATH, vec![f]);
    attach_findings(&mut review, &after, true, &stale_facts());
    assert_eq!(
        review.files[PATH].findings[0].place,
        Place::OutsideHunks { line_start: 42 }
    );
}

#[test]
fn attach_never_changes_stored_line_or_finding_key() {
    let (_, after) = head_moves(&before(), &shifted(5));
    let mut review = review_of(PATH, vec![target_finding()]);
    let bytes = serde_json::to_vec(&review).unwrap();
    let f = &review.files[PATH].findings[0];
    let key = finding_key(PATH, f.line_start, None, &f.title);
    let answer = crate::dispositions::Answer {
        kind: crate::dispositions::DispositionKind::Wrong,
        reason: None,
    };
    let stamp = crate::dispositions::Stamp {
        diff_hash: "h",
        recorded_at: "t",
    };
    let disposition = crate::dispositions::from_finding(PATH, f, answer, stamp).key;

    attach_findings(&mut review, &after, false, &stale_facts());

    let f = &review.files[PATH].findings[0];
    assert!(matches!(f.place, Place::Moved { .. }));
    assert_eq!(serde_json::to_vec(&review).unwrap(), bytes);
    assert_eq!(
        (f.hunk_index, f.line_start, f.line_end),
        (Some(0), Some(10), Some(11))
    );
    assert_eq!(finding_key(PATH, f.line_start, None, &f.title), key);
    assert_eq!(
        crate::dispositions::from_finding(PATH, f, answer, stamp).key,
        disposition
    );
}

#[test]
fn pre_existing_finding_on_a_context_line_stays_original() {
    let (_, after) = head_moves(&before(), &before());
    let mut f = finding("f1", Some(9), "let a = 1;");
    f.pre_existing = true;
    let mut review = review_of(PATH, vec![f]);
    assert_eq!(
        attached(&mut review, &after, &stale_facts()),
        Place::Original
    );
}

fn file_text(lines_above: usize) -> String {
    let mut text = String::new();
    for i in 1..=lines_above {
        text.push_str(&format!("pad {i}\n"));
    }
    text.push_str("fn far() {\n    let outside = 1;\n}\n");
    text
}

#[test]
fn outside_hunk_line_found_in_file_text_is_outside_hunks() {
    let (_, after) = head_moves(&before(), &shifted(5));
    let mut f = finding("f1", Some(20), "    let outside = 1;");
    f.outside_diff = true;
    let mut review = review_of(PATH, vec![f]);
    let facts = FileFacts {
        review_stale: true,
        current_hashes: None,
        texts: HashMap::from([(PATH.to_string(), file_text(29).into())]),
        ..FileFacts::default()
    };
    assert_eq!(
        attached(&mut review, &after, &facts),
        Place::OutsideHunks { line_start: 31 }
    );
    let placed = review.files[PATH].findings[0].placed().unwrap();
    assert_eq!((placed.hunk_index, placed.line_start), (None, Some(31)));
}

fn question(
    id: &str,
    file: &str,
    hunk_index: Option<usize>,
    line: Option<usize>,
) -> PrivateAnnotation {
    serde_json::from_value(serde_json::json!({
        "id": id,
        "file": file,
        "hunk_index": hunk_index,
        "line_start": line,
        "text": format!("text of {id}"),
    }))
    .unwrap()
}

fn github(id: &str, file: &str, line: Option<usize>) -> GithubComment {
    serde_json::from_value(serde_json::json!({
        "id": id,
        "file": file,
        "hunk_index": 0,
        "line_start": line,
        "line_end": null,
        "comment": format!("comment {id}"),
    }))
    .unwrap()
}

fn with_rows(
    questions: Vec<PrivateAnnotation>,
    notes: Vec<PrivateAnnotation>,
    comments: Vec<GithubComment>,
) -> AiState {
    let mut state = AiState::default();
    state.questions = Some(ErQuestions {
        version: 1,
        diff_hash: "old".to_string(),
        questions,
    });
    state.notes = Some(ErNotes {
        version: 1,
        diff_hash: "old".to_string(),
        notes,
    });
    state.github_comments = Some(ErGithubComments {
        version: 1,
        diff_hash: "old".to_string(),
        github: None,
        comments,
    });
    state
}

fn target_question(id: &str) -> PrivateAnnotation {
    let mut q = question(id, PATH, Some(0), Some(10));
    q.line_content = TARGET.to_string();
    q
}

#[test]
fn comment_in_a_renamed_file_is_found_under_the_new_path() {
    let after = renamed_diff(PATH, "src/b.rs", &[inserted_above(5), target_hunk(13)]);
    let (_, after) = head_moves(&before(), &after);
    let mut state = with_rows(vec![target_question("q1")], Vec::new(), Vec::new());
    state.renamed_from = renamed_from(&after);
    let plan = plan_anchor_updates(&state, &after, false, &FileFacts::default(), "new");
    apply_anchor_plan(&mut state, &plan);

    assert_eq!(state.comments_for_line("src/b.rs", 1, 15).len(), 1);
    let q = &state.questions.as_ref().unwrap().questions[0];
    assert_eq!(q.file, PATH);
    assert_eq!(q.line_start, Some(15));
    let hunk = &after[0].hunks[1];
    assert_eq!(state.comments_for_diff_hunk("src/b.rs", 1, hunk).len(), 1);
}

#[test]
fn outside_hunk_comment_keeps_its_stored_anchor() {
    let (_, after) = head_moves(&before(), &shifted(5));
    let mut q = question("q1", PATH, Some(0), Some(20));
    q.line_content = "    let outside = 1;".to_string();
    q.relocated_at_hash = "old".to_string();
    let stored = q.clone();
    let mut state = with_rows(vec![q], Vec::new(), Vec::new());
    let facts = FileFacts {
        texts: HashMap::from([(PATH.to_string(), file_text(29).into())]),
        ..FileFacts::default()
    };
    let plan = plan_anchor_updates(&state, &after, false, &facts, "new");
    assert_eq!(
        plan.questions["q1"],
        PlannedAnchor {
            place: Place::OutsideHunks { line_start: 31 },
            update: None,
        }
    );
    apply_anchor_plan(&mut state, &plan);
    let kept = &state.questions.as_ref().unwrap().questions[0];
    assert_eq!(
        (
            kept.hunk_index,
            kept.line_start,
            kept.relocated_at_hash.as_str()
        ),
        (stored.hunk_index, stored.line_start, "old")
    );
    assert_eq!(kept.anchor_status, "original");
    let c = state.find_comment("q1").unwrap();
    assert_eq!(
        state.comment_place(&c),
        Place::OutsideHunks { line_start: 31 }
    );
}

#[test]
fn comment_plan_never_yields_a_fourth_anchor_status() {
    let (_, after) = head_moves(&before(), &shifted(5));
    let repeated = {
        let mut q = question("q-repeat", PATH, Some(1), Some(14));
        q.line_content = " }".trim().to_string();
        q
    };
    let mut gone = question("q-gone", PATH, Some(0), Some(10));
    gone.line_content = "never there".to_string();
    let mut outside = question("q-outside", PATH, Some(0), Some(20));
    outside.line_content = "    let outside = 1;".to_string();
    let mut doc = question("q-doc", PATH, None, Some(2));
    doc.line_content = "    let outside = 1;".to_string();
    let mut left = question("q-left", PATH, Some(0), Some(9));
    left.side = "LEFT".to_string();
    left.line_content = "removed".to_string();
    let questions = vec![
        target_question("q-moved"),
        repeated,
        gone,
        outside,
        doc,
        left,
        question("q-hunk", PATH, Some(7), None),
        question("q-left-diff", "src/gone.rs", Some(0), Some(3)),
    ];
    let comments = vec![
        github("c1", PATH, Some(10)),
        github("c2", "src/gone.rs", Some(1)),
    ];
    let state = with_rows(questions.clone(), questions, comments);
    let facts = FileFacts {
        texts: HashMap::from([(PATH.to_string(), file_text(29).into())]),
        ..FileFacts::default()
    };
    let plan = plan_anchor_updates(&state, &after, false, &facts, "new");
    let statuses: HashSet<&str> = [&plan.questions, &plan.notes, &plan.comments]
        .into_iter()
        .flat_map(|kind| kind.values())
        .filter_map(|planned| planned.update.as_ref())
        .map(|update| update.anchor_status.as_str())
        .collect();
    assert!(!statuses.is_empty());
    for status in &statuses {
        assert!(
            ["original", "relocated", "lost"].contains(status),
            "{status}"
        );
    }
    assert_eq!(
        plan.questions["q-moved"]
            .update
            .as_ref()
            .unwrap()
            .anchor_status,
        "relocated"
    );
    assert_eq!(
        plan.questions["q-left-diff"].place,
        Place::detached(DetachReason::FileLeftDiff)
    );
}

#[test]
fn a_moved_comment_shifts_its_line_end() {
    let (_, after) = head_moves(&before(), &shifted(5));
    let mut q = target_question("q1");
    q.line_end = Some(11);
    let state = with_rows(vec![q], Vec::new(), Vec::new());
    let plan = plan_anchor_updates(&state, &after, false, &FileFacts::default(), "new");
    let update = plan.questions["q1"].update.clone().unwrap();
    assert_eq!(
        (update.hunk_index, update.line_start, update.line_end),
        (Some(1), Some(15), Some(16))
    );
}

#[test]
fn detached_items_lists_each_kind_once_and_skips_resolved_and_replies() {
    let mut gone = target_finding();
    gone.place = Place::detached(DetachReason::LineGone);
    let mut resolved = finding("f2", Some(3), "x");
    resolved.place = Place::detached(DetachReason::LineGone);
    resolved.resolved = true;
    let mut dropped = finding("f3", Some(4), "y");
    dropped.place = Place::detached(DetachReason::LineGone);
    dropped.confidence = crate::review::Confidence::Dropped;
    let placed = finding("f4", Some(5), "z");

    let mut lost_q = question("q1", PATH, Some(0), Some(10));
    lost_q.anchor_status = "lost".to_string();
    let mut reply_q = lost_q.clone();
    reply_q.id = "q2".to_string();
    reply_q.in_reply_to = Some("q1".to_string());
    let mut resolved_n = question("n1", PATH, Some(0), Some(10));
    resolved_n.anchor_status = "lost".to_string();
    resolved_n.resolved = true;
    let n2 = question("n2", PATH, Some(0), Some(12));
    let mut lost_c = github("c1", PATH, Some(10));
    lost_c.anchor_status = "lost".to_string();
    let mut reply_c = lost_c.clone();
    reply_c.id = "c2".to_string();
    reply_c.in_reply_to = Some("c1".to_string());

    let mut state = with_rows(
        vec![lost_q, reply_q],
        vec![resolved_n, n2],
        vec![lost_c, reply_c],
    );
    state.comment_places.insert(
        (AnnotationKind::Note, "n2".to_string()),
        Place::detached(DetachReason::Ambiguous { near: Some(14) }),
    );
    state.review = Some(review_of(PATH, vec![gone, resolved, dropped, placed]));

    let items = detached_items(&state);
    let kinds: Vec<(AnnotationKind, &str)> = items
        .iter()
        .map(|item| (item.kind, item.id.as_str()))
        .collect();
    assert_eq!(
        kinds,
        vec![
            (AnnotationKind::Finding, "f1"),
            (AnnotationKind::Question, "q1"),
            (AnnotationKind::Comment, "c1"),
            (AnnotationKind::Note, "n2"),
        ]
    );
    assert_eq!(items[0].original_line, Some(10));
    assert_eq!(items[0].title, "Finding f1");
    assert_eq!(items[0].reason, DetachReason::LineGone);
    assert_eq!(items[3].reason, DetachReason::Ambiguous { near: Some(14) });
}

const README: &str = "# Title\n\nIntro paragraph.\n\n## Setup\n\nRun the installer.\n\n## Usage\n";

fn readme_diff() -> Vec<DiffFile> {
    parse_diff(&file_diff(
        "README.md",
        &[hunk(1, 1, &["-# Old", "+# Title"])],
    ))
}

fn document_note(id: &str) -> PrivateAnnotation {
    let mut n = question(id, "README.md", None, Some(7));
    n.line_end = Some(8);
    n.line_content = "Run the installer.".to_string();
    n.context_before = vec![String::new(), "## Setup".to_string(), String::new()];
    n.context_after = vec![String::new(), "## Usage".to_string()];
    n.relocated_at_hash = "new".to_string();
    n
}

fn readme_facts(text: String) -> FileFacts {
    FileFacts {
        texts: HashMap::from([("README.md".to_string(), text.into())]),
        ..FileFacts::default()
    }
}

fn padded(n: usize, text: &str) -> String {
    let mut out = String::new();
    for i in 1..=n {
        out.push_str(&format!("added {i}\n"));
    }
    out.push_str(text);
    out
}

#[test]
fn document_anchor_follows_n_lines_inserted_above_it() {
    for n in [5, 60] {
        let state = with_rows(Vec::new(), vec![document_note("n1")], Vec::new());
        let facts = readme_facts(padded(n, README));
        let plan = plan_anchor_updates(&state, &readme_diff(), false, &facts, "new");
        let planned = &plan.notes["n1"];
        assert_eq!(
            planned.place,
            Place::Moved {
                hunk_index: None,
                line_start: 7 + n,
                line_end: Some(8 + n),
            }
        );
        let update = planned.update.as_ref().unwrap();
        assert_eq!(
            (update.hunk_index, update.line_start, update.line_end),
            (None, Some(7 + n), Some(8 + n))
        );
        assert_eq!(update.anchor_status, "relocated");
    }
}

#[test]
fn document_anchor_is_never_matched_against_hunks() {
    let diff = parse_diff(&file_diff(
        "README.md",
        &[hunk(1, 1, &["-# Old", "+Run the installer."])],
    ));
    let text = "Run the installer.\nx\nRun the installer.\n".to_string();
    let mut note = document_note("n1");
    note.line_start = Some(3);
    note.line_end = None;
    note.context_before = Vec::new();
    note.context_after = Vec::new();
    let state = with_rows(Vec::new(), vec![note], Vec::new());
    let plan = plan_anchor_updates(&state, &diff, false, &readme_facts(text), "new");
    assert_eq!(
        plan.notes["n1"].place,
        Place::detached(DetachReason::Ambiguous { near: Some(3) })
    );
    assert_eq!(
        plan.notes["n1"].update.as_ref().unwrap().anchor_status,
        "lost"
    );
}

#[test]
fn document_plan_never_sets_a_hunk_index() {
    let texts = [
        README.to_string(),
        padded(5, README),
        README.replace("Run the installer.", "Run something else."),
        "Run the installer.\nRun the installer.\n".to_string(),
    ];
    for text in texts {
        let state = with_rows(
            vec![document_note("q1")],
            vec![document_note("n1")],
            Vec::new(),
        );
        let plan = plan_anchor_updates(&state, &readme_diff(), false, &readme_facts(text), "new");
        for planned in plan.questions.values().chain(plan.notes.values()) {
            if let Place::Moved { hunk_index, .. } = planned.place {
                assert_eq!(hunk_index, None);
            }
            if let Some(update) = &planned.update {
                assert_eq!(update.hunk_index, None);
            }
        }
    }
    let gone = with_rows(Vec::new(), vec![document_note("n1")], Vec::new());
    let plan = plan_anchor_updates::<DiffFile>(&gone, &[], false, &FileFacts::default(), "new");
    assert_eq!(
        plan.notes["n1"].place,
        Place::detached(DetachReason::FileLeftDiff)
    );
    assert_eq!(
        plan.notes["n1"].update, None,
        "an absence alone writes nothing"
    );
}

#[test]
fn a_document_row_whose_file_left_the_diff_is_not_written_lost_even_with_its_text() {
    let edited = README.replace("Run the installer.", "Run something else.");
    for text in [README.to_string(), edited] {
        for status in ["", "original", "relocated"] {
            let mut note = document_note("n1");
            note.anchor_status = status.to_string();
            note.relocated_at_hash = "older".to_string();
            let state = with_rows(Vec::new(), vec![note], Vec::new());
            let plan = plan_anchor_updates::<DiffFile>(
                &state,
                &[],
                false,
                &readme_facts(text.clone()),
                "new",
            );
            assert_eq!(
                plan.notes["n1"].place,
                Place::detached(DetachReason::FileLeftDiff)
            );
            assert_eq!(plan.notes["n1"].update, None, "stored {status:?}");
        }
    }
}

#[test]
fn document_anchor_without_text_is_unverified_and_keeps_its_stored_row() {
    let mut note = document_note("n1");
    note.relocated_at_hash = "older".to_string();
    let stored = note.clone();
    let mut state = with_rows(Vec::new(), vec![note], Vec::new());
    let plan = plan_anchor_updates(&state, &readme_diff(), false, &FileFacts::default(), "new");
    assert_eq!(
        plan.notes["n1"],
        PlannedAnchor {
            place: Place::Unverified,
            update: None,
        }
    );
    apply_anchor_plan(&mut state, &plan);
    let kept = &state.notes.as_ref().unwrap().notes[0];
    assert_eq!(kept.line_start, stored.line_start);
    assert_eq!(kept.relocated_at_hash, "older");
    assert_eq!(kept.anchor_status, "original");
}

#[test]
fn document_reply_moves_with_its_parent() {
    let parent = document_note("n1");
    let mut reply = question("n2", "README.md", None, Some(7));
    reply.in_reply_to = Some("n1".to_string());
    let state = with_rows(Vec::new(), vec![reply, parent], Vec::new());
    let plan = plan_anchor_updates(
        &state,
        &readme_diff(),
        false,
        &readme_facts(padded(5, README)),
        "new",
    );
    assert_eq!(plan.notes["n2"].place, plan.notes["n1"].place);
    assert_eq!(
        plan.notes["n2"].update.as_ref().unwrap().line_start,
        Some(12)
    );
}

#[test]
fn a_stored_lost_document_anchor_without_text_stays_detached() {
    let mut note = document_note("n1");
    note.anchor_status = "lost".to_string();
    let state = with_rows(Vec::new(), vec![note], Vec::new());
    let plan = plan_anchor_updates(&state, &readme_diff(), false, &FileFacts::default(), "new");
    assert!(plan.notes["n1"].place.is_detached());
    assert_eq!(plan.notes["n1"].update, None);
}

mod ai_state_lookups {
    use super::*;
    use crate::review::InlineLayers;

    fn state_with(f: Finding) -> AiState {
        let mut state = AiState::default();
        state.review = Some(review_of(PATH, vec![f]));
        state
    }

    #[test]
    fn findings_for_line_reads_the_reattached_line() {
        let mut f = target_finding();
        f.place = Place::Moved {
            hunk_index: Some(1),
            line_start: 15,
            line_end: Some(16),
        };
        let state = state_with(f);
        let layers = InlineLayers::default();
        assert_eq!(state.findings_for_line(PATH, 1, 15, &layers).len(), 1);
        assert_eq!(state.findings_for_line_by_range(PATH, 15, &layers).len(), 1);
        assert!(state.findings_for_line(PATH, 0, 10, &layers).is_empty());
        assert!(state
            .findings_for_line_by_range(PATH, 10, &layers)
            .is_empty());
    }

    #[test]
    fn a_detached_finding_is_drawn_nowhere_inline() {
        let mut line = target_finding();
        line.place = Place::detached(DetachReason::LineGone);
        let mut hunk_level = finding("f2", None, "");
        hunk_level.place = Place::detached(DetachReason::HunkGone);
        let mut state = state_with(line);
        state
            .review
            .as_mut()
            .unwrap()
            .files
            .get_mut(PATH)
            .unwrap()
            .findings
            .push(hunk_level);
        let layers = InlineLayers::default();
        assert!(state.findings_for_line(PATH, 0, 10, &layers).is_empty());
        assert!(state
            .findings_for_line_by_range(PATH, 10, &layers)
            .is_empty());
        assert!(state.findings_for_hunk(PATH, 0, 1, &layers).is_empty());
        assert!(state
            .findings_for_hunk_by_line_range(PATH, 1, 1, 0, 1, &layers)
            .is_empty());
    }

    #[test]
    fn an_unverified_hunk_level_finding_is_still_drawn_in_its_hunk() {
        let mut f = finding("f1", None, "");
        f.place = Place::Unverified;
        let state = state_with(f);
        let layers = InlineLayers::default();
        assert_eq!(state.findings_for_hunk(PATH, 0, 3, &layers).len(), 1);
    }

    #[test]
    fn a_lost_comment_is_drawn_nowhere_inline_and_listed_as_detached() {
        let mut q = target_question("q1");
        q.anchor_status = "lost".to_string();
        let state = with_rows(vec![q], Vec::new(), Vec::new());
        assert!(state.comments_for_line(PATH, 0, 10).is_empty());
        assert!(state
            .comments_for_hunk_or_line_range(PATH, 0, 8, 5, 8, 4)
            .is_empty());
        assert!(state.comments_for_hunk(PATH, 0).is_empty());
        assert!(state.comments_for_file_unanchored(PATH).is_empty());
        let listed = detached_items(&state);
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].id, "q1");
        assert_eq!(listed[0].original_line, Some(10));
    }

    #[test]
    fn hints_skip_a_detached_thread_and_put_replies_at_their_parents_place() {
        let detached = question("d1", PATH, Some(0), Some(10));
        let mut detached_reply = question("d1r", PATH, Some(0), Some(20));
        detached_reply.in_reply_to = Some("d1".to_string());
        let placed = question("p1", PATH, Some(0), Some(12));
        let mut placed_reply = question("p1r", PATH, Some(0), Some(99));
        placed_reply.in_reply_to = Some("p1".to_string());
        let mut state = with_rows(
            vec![detached, detached_reply, placed, placed_reply],
            Vec::new(),
            Vec::new(),
        );
        state.comment_places.insert(
            (AnnotationKind::Question, "d1".to_string()),
            Place::detached(DetachReason::LineGone),
        );
        state.comment_places.insert(
            (AnnotationKind::Question, "p1".to_string()),
            Place::Moved {
                hunk_index: Some(1),
                line_start: 30,
                line_end: None,
            },
        );
        let hints: Vec<(Option<usize>, Option<usize>, String)> = state
            .all_hints_ordered()
            .into_iter()
            .map(|(_, hunk, line, id, _)| (hunk, line, id))
            .collect();
        assert_eq!(
            hints,
            vec![
                (Some(1), Some(30), "p1".to_string()),
                (Some(1), Some(30), "p1r".to_string()),
            ]
        );
    }

    #[test]
    fn a_resolved_detached_thread_still_draws_at_its_stored_place() {
        let mut q = target_question("q1");
        q.anchor_status = "lost".to_string();
        q.resolved = true;
        let state = with_rows(vec![q], Vec::new(), Vec::new());
        assert_eq!(state.comments_for_line(PATH, 0, 10).len(), 1);
        assert_eq!(state.all_hints_ordered().len(), 1);
        assert!(detached_items(&state).is_empty());
    }

    #[test]
    fn an_outside_hunk_comment_is_listed_at_its_found_line_and_not_in_its_old_hunk() {
        let q = target_question("q1");
        let mut state = with_rows(vec![q], Vec::new(), Vec::new());
        state.comment_places.insert(
            (AnnotationKind::Question, "q1".to_string()),
            Place::OutsideHunks { line_start: 31 },
        );
        assert!(state.comments_for_line(PATH, 0, 10).is_empty());
        assert!(state
            .comments_for_hunk_or_line_range(PATH, 0, 8, 5, 8, 4)
            .is_empty());
        assert_eq!(state.comments_for_file_unanchored(PATH).len(), 1);
    }
}

mod blob_ids;

#[test]
fn a_row_from_an_earlier_head_is_not_taken_to_be_in_place() {
    let (_, after) = head_moves(&before(), &shifted(5));
    let current = FileFacts {
        review_stale: false,
        ..stale_facts()
    };
    for (earlier, unstamped) in [(false, Place::Original), (true, Place::Unverified)] {
        let mut bare = finding("bare", Some(2), "");
        let mut stamped = target_finding();
        bare.earlier_review = earlier;
        stamped.earlier_review = earlier;
        let mut review = review_of(PATH, vec![bare, stamped]);
        attach_findings(&mut review, &after, false, &current);
        let rows = &review.files[PATH].findings;
        assert_eq!(rows[0].place, unstamped);
        assert!(matches!(rows[1].place, Place::Moved { line_start: 15, .. }));
    }
}
