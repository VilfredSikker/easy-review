use super::*;
use crate::tab_refresh::{reattach, AnchorUpdates, Reattach};

const SAVED: &str = "c5c51333dd61fa192211ca0cb991306cfa11bf13";
const OTHER: &str = "50006c94e8be4ceafbfe5d1a00472310e9cc78f1";

fn saved_note(id: &str, blob: Option<&str>) -> PrivateAnnotation {
    let mut n = document_note(id);
    n.blob_id = blob.map(str::to_string);
    n
}

fn named(id: &str) -> FileFacts {
    FileFacts {
        blob_ids: HashMap::from([("README.md".to_string(), id.to_string())]),
        ..FileFacts::default()
    }
}

fn plan_of(notes: Vec<PrivateAnnotation>, facts: &FileFacts) -> AnchorPlan {
    let state = with_rows(Vec::new(), notes, Vec::new());
    plan_anchor_updates(&state, &readme_diff(), false, facts, "new")
}

#[test]
fn an_equal_blob_id_places_a_document_row_as_original_with_no_text() {
    let plan = plan_of(vec![saved_note("n1", Some(SAVED))], &named(SAVED));
    assert_eq!(
        plan.notes["n1"],
        PlannedAnchor {
            place: Place::Original,
            update: None,
        }
    );
}

#[test]
fn a_saved_full_id_matches_the_diffs_short_id() {
    let plan = plan_of(vec![saved_note("n1", Some(SAVED))], &named("c5c5133"));
    assert_eq!(plan.notes["n1"].place, Place::Original);
}

#[test]
fn an_equal_blob_id_keeps_a_lost_row_detached() {
    let mut note = saved_note("n1", Some(SAVED));
    note.anchor_status = "lost".to_string();
    let plan = plan_of(vec![note], &named(SAVED));
    assert_eq!(
        plan.notes["n1"],
        PlannedAnchor {
            place: Place::detached(DetachReason::LineGone),
            update: None,
        }
    );
}

#[test]
fn an_invalid_saved_id_counts_as_absent() {
    for bad in ["not-a-blob", "0000000000", "c5c51", ""] {
        let facts = named(bad);
        let plan = plan_of(vec![saved_note("n1", Some(bad))], &facts);
        assert_eq!(plan.notes["n1"].place, Place::Unverified, "{bad:?}");
    }
}

#[test]
fn a_different_blob_id_places_the_row_from_the_text_and_saves_the_texts_id() {
    let facts = FileFacts {
        texts: HashMap::from([("README.md".to_string(), padded(5, README).into())]),
        blob_ids: HashMap::from([("README.md".to_string(), "50006c9".to_string())]),
        text_ids: HashMap::from([("README.md".to_string(), OTHER.to_string())]),
        ..FileFacts::default()
    };
    let plan = plan_of(vec![saved_note("n1", Some(SAVED))], &facts);
    let planned = &plan.notes["n1"];
    assert_eq!(
        planned.place,
        Place::Moved {
            hunk_index: None,
            line_start: 12,
            line_end: Some(13),
        }
    );
    assert_eq!(
        planned.update.as_ref().and_then(|u| u.blob_id.as_deref()),
        Some(OTHER)
    );
}

#[test]
fn a_row_with_no_saved_id_gets_the_texts_id_even_when_nothing_moved() {
    let facts = FileFacts {
        texts: HashMap::from([("README.md".to_string(), README.into())]),
        text_ids: HashMap::from([("README.md".to_string(), SAVED.to_string())]),
        ..FileFacts::default()
    };
    let plan = plan_of(vec![saved_note("n1", None)], &facts);
    let planned = &plan.notes["n1"];
    assert_eq!(planned.place, Place::Original);
    let update = planned.update.as_ref().expect("the id is written");
    assert_eq!(update.blob_id.as_deref(), Some(SAVED));
    assert_eq!(update.anchor_status, "original");
}

#[test]
fn a_text_with_no_verified_id_clears_a_stale_saved_id() {
    let facts = FileFacts {
        texts: HashMap::from([("README.md".to_string(), padded(5, README).into())]),
        ..FileFacts::default()
    };
    let mut state = with_rows(Vec::new(), vec![saved_note("n1", Some(SAVED))], Vec::new());
    let plan = plan_anchor_updates(&state, &readme_diff(), false, &facts, "new");
    let update = plan.notes["n1"]
        .update
        .as_ref()
        .expect("the move is written");
    assert_eq!(update.blob_id, None);
    apply_anchor_plan(&mut state, &plan);
    assert_eq!(state.notes.as_ref().unwrap().notes[0].blob_id, None);
}

#[test]
fn a_reply_takes_its_parents_place_from_the_saved_id() {
    let mut reply = saved_note("n-r", None);
    reply.in_reply_to = Some("n1".to_string());
    reply.line_start = Some(2);
    let plan = plan_of(vec![saved_note("n1", Some(SAVED)), reply], &named(SAVED));
    assert_eq!(plan.notes["n1"].place, Place::Original);
    assert_eq!(
        plan.notes["n-r"],
        PlannedAnchor {
            place: Place::Original,
            update: None,
        }
    );
}

#[test]
fn a_view_that_does_not_own_the_row_writes_no_blob_id() {
    let facts = FileFacts {
        texts: HashMap::from([("README.md".to_string(), padded(5, README).into())]),
        text_ids: HashMap::from([("README.md".to_string(), OTHER.to_string())]),
        ..FileFacts::default()
    };
    let mut state = with_rows(Vec::new(), vec![saved_note("n1", None)], Vec::new());
    let how = Reattach {
        lazy: false,
        current_hash: "new",
        owns_private: false,
        owns_comments: false,
    };
    let plan = reattach(&mut state, &readme_diff(), &facts, how);
    assert!(AnchorUpdates::of(&plan).notes.is_empty());
}

#[test]
fn an_old_row_without_the_field_round_trips_without_it() {
    let stored = serde_json::json!({ "id": "n1", "file": "README.md", "hunk_index": null,
        "line_start": 7, "text": "t" });
    let row: PrivateAnnotation = serde_json::from_value(stored).unwrap();
    assert_eq!(row.blob_id, None);
    let written = serde_json::to_value(&row).unwrap();
    assert!(written.get("blob_id").is_none(), "{written}");
    let mut placed = row;
    placed.blob_id = Some(SAVED.to_string());
    let written = serde_json::to_value(&placed).unwrap();
    assert_eq!(written["blob_id"], SAVED);
}

#[test]
fn a_text_in_hand_that_the_diff_does_not_name_is_trusted_over_the_diffs_id() {
    let facts = FileFacts {
        texts: HashMap::from([("README.md".to_string(), padded(5, README).into())]),
        blob_ids: HashMap::from([("README.md".to_string(), SAVED.to_string())]),
        ..FileFacts::default()
    };
    let plan = plan_of(vec![saved_note("n1", Some(SAVED))], &facts);
    let planned = &plan.notes["n1"];
    assert_eq!(
        planned.place,
        Place::Moved {
            hunk_index: None,
            line_start: 12,
            line_end: Some(13),
        }
    );
    assert_eq!(
        planned.update.as_ref().and_then(|u| u.blob_id.clone()),
        None
    );
}

#[test]
fn a_note_promoted_from_a_lost_document_question_is_not_drawn_attached() {
    let mut question = saved_note("q-1", Some(SAVED));
    question.anchor_status = "lost".to_string();
    question.stale = true;
    let anchor = crate::promote::PromotionAnchor {
        line_content: question.line_content.clone(),
        context_before: question.context_before.clone(),
        context_after: question.context_after.clone(),
        old_line_start: question.old_line_start,
        hunk_header: question.hunk_header.clone(),
    };
    let note = crate::promote::promote_to_note(
        &question,
        std::slice::from_ref(&question),
        None,
        "README.md".to_string(),
        anchor,
        "new".to_string(),
    );
    let note_id = note.id.clone();
    let facts = FileFacts {
        texts: HashMap::from([(
            "README.md".to_string(),
            README
                .replace("Run the installer.", "Download a release.")
                .into(),
        )]),
        blob_ids: HashMap::from([("README.md".to_string(), SAVED.to_string())]),
        text_ids: HashMap::from([("README.md".to_string(), SAVED.to_string())]),
        ..FileFacts::default()
    };
    let plan = plan_of(vec![note], &facts);
    assert!(
        plan.notes[&note_id].place.is_detached(),
        "{:?}",
        plan.notes[&note_id]
    );
}
