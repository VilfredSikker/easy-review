use super::*;
use crate::knowledge::KnowledgeSource;
use serde_json::Map;

const STAMP: &str = "0123456789abcdef0123456789abcdef01234567";

fn doc(routes: &[&str]) -> KnowledgeDoc {
    KnowledgeDoc {
        id: "posting".to_string(),
        title: "Posting entries".to_string(),
        body: "Entries post through `ledger::post`.".to_string(),
        routes: routes.iter().map(ToString::to_string).collect(),
        part: None,
        commit: Some(STAMP.to_string()),
        checked_at: "2026-12-01T00:00:00Z".to_string(),
        source: KnowledgeSource::User,
        edited: false,
        follows_part: false,
        extra: Map::new(),
    }
}

fn posting() -> KnowledgeDoc {
    doc(&["src/post/**"])
}

fn edit(path: &str, added: u64, removed: u64) -> FileChange {
    FileChange {
        path: path.to_string(),
        old_path: None,
        added,
        removed,
        binary: false,
        new_file: false,
    }
}

fn lines(rows: &[(&str, u64)]) -> HeadLines {
    HeadLines {
        counted: rows
            .iter()
            .map(|(path, lines)| ((*path).to_string(), *lines))
            .collect(),
        uncounted: 0,
    }
}

fn hundred_lines() -> HeadLines {
    lines(&[
        ("src/post/entry.rs", 60),
        ("src/post/journal.rs", 40),
        ("src/refund/mod.rs", 500),
    ])
}

fn graded(changes: &[FileChange], threshold: u8) -> (FreshnessState, u8) {
    let got = freshness(
        &posting(),
        Since::Changes(changes),
        &hundred_lines(),
        threshold,
    );
    (got.state, got.changed_pct)
}

#[test]
fn the_grade_table_at_a_threshold_of_thirty() {
    let rows: &[(&str, Vec<FileChange>, FreshnessState, u8)] = &[
        ("nothing changed", vec![], FreshnessState::Current, 0),
        (
            "below half the threshold",
            vec![edit("src/post/entry.rs", 14, 3)],
            FreshnessState::Current,
            14,
        ),
        (
            "half the threshold starts aging",
            vec![edit("src/post/entry.rs", 15, 0)],
            FreshnessState::Aging,
            15,
        ),
        (
            "the threshold minus one",
            vec![edit("src/post/entry.rs", 9, 29)],
            FreshnessState::Aging,
            29,
        ),
        (
            "the threshold",
            vec![
                edit("src/post/entry.rs", 20, 4),
                edit("src/post/journal.rs", 2, 10),
            ],
            FreshnessState::OutOfDate,
            30,
        ),
        (
            "an unrouted change counts nothing",
            vec![edit("src/refund/mod.rs", 400, 400)],
            FreshnessState::Current,
            0,
        ),
    ];
    for (name, changes, state, pct) in rows {
        assert_eq!(graded(changes, 30), (*state, *pct), "{name}");
    }
}

#[test]
fn the_change_of_a_file_is_the_larger_of_added_and_removed() {
    let got = freshness(
        &posting(),
        Since::Changes(&[edit("src/post/entry.rs", 7, 25)]),
        &hundred_lines(),
        30,
    );
    assert_eq!(got.changed_lines, 25);
    assert_eq!(got.routed_lines, 100);
    assert_eq!(
        got.most_changed,
        vec![ChangedFile {
            path: "src/post/entry.rs".to_string(),
            lines: 25
        }]
    );
}

#[test]
fn an_added_file_counts_whole() {
    let mut added = edit("src/post/reversal.rs", 3, 0);
    added.new_file = true;
    let mut head = hundred_lines();
    head.counted.insert("src/post/reversal.rs".to_string(), 50);
    let got = freshness(&posting(), Since::Changes(&[added]), &head, 30);
    assert_eq!(got.new_files, vec!["src/post/reversal.rs".to_string()]);
    assert_eq!(got.changed_lines, 50);
    assert_eq!(got.routed_lines, 150);
    assert_eq!(got.state, FreshnessState::OutOfDate);
}

#[test]
fn renames_table() {
    let rename = |from: &str, to: &str, added: u64, removed: u64| FileChange {
        old_path: Some(from.to_string()),
        ..edit(to, added, removed)
    };
    let mut head = hundred_lines();
    head.counted.insert("src/post/moved.rs".to_string(), 40);
    head.counted.remove("src/post/journal.rs");
    head.counted.insert("src/refund/journal.rs".to_string(), 40);
    let rows: &[(&str, FileChange, u64, bool)] = &[
        (
            "a pure rename inside the routes changes nothing",
            rename("src/post/journal.rs", "src/post/moved.rs", 0, 0),
            0,
            false,
        ),
        (
            "an edited rename inside the routes counts its edit",
            rename("src/post/journal.rs", "src/post/moved.rs", 6, 2),
            6,
            false,
        ),
        (
            "a rename into the routes counts whole",
            rename("src/refund/moved.rs", "src/post/moved.rs", 0, 0),
            40,
            true,
        ),
        (
            "a rename out of the routes counts whole, as a deletion does",
            rename("src/post/journal.rs", "src/refund/journal.rs", 3, 1),
            40,
            false,
        ),
        (
            "a pure move out of the routes counts whole",
            rename("src/post/journal.rs", "src/refund/journal.rs", 0, 0),
            40,
            false,
        ),
    ];
    for (name, change, changed, new) in rows {
        let got = freshness(
            &posting(),
            Since::Changes(std::slice::from_ref(change)),
            &head,
            30,
        );
        assert_eq!(got.changed_lines, *changed, "{name}");
        assert_eq!(!got.new_files.is_empty(), *new, "{name}");
    }
}

#[test]
fn a_commit_git_no_longer_knows_is_unknown_never_stale() {
    let got = freshness(&posting(), Since::CommitMissing, &hundred_lines(), 30);
    assert_eq!(
        got.state,
        FreshnessState::Unknown(UnknownReason::CommitMissing)
    );
    assert_eq!(UnknownReason::CommitMissing.label(), "commit missing");
}

#[test]
fn a_doc_with_no_stamp_or_no_routes_is_unknown() {
    let mut unstamped = posting();
    unstamped.commit = None;
    let changes = [edit("src/post/entry.rs", 90, 90)];
    let got = freshness(&unstamped, Since::Changes(&changes), &hundred_lines(), 30);
    assert_eq!(got.state, FreshnessState::Unknown(UnknownReason::NoStamp));
    let got = freshness(&doc(&[]), Since::Changes(&changes), &hundred_lines(), 30);
    assert_eq!(got.state, FreshnessState::Unknown(UnknownReason::NoRoutes));
}

#[test]
fn routes_that_match_nothing_are_unknown_until_something_is_deleted() {
    let empty = freshness(&posting(), Since::Changes(&[]), &HeadLines::default(), 30);
    assert_eq!(
        empty.state,
        FreshnessState::Unknown(UnknownReason::NothingRouted)
    );
    let gone = freshness(
        &posting(),
        Since::Changes(&[edit("src/post/entry.rs", 0, 60)]),
        &HeadLines::default(),
        30,
    );
    assert_eq!(
        (gone.state, gone.changed_pct),
        (FreshnessState::OutOfDate, 100)
    );
}

#[test]
fn binary_files_count_nothing() {
    let mut image = edit("src/post/diagram.png", 0, 0);
    image.binary = true;
    let got = freshness(&posting(), Since::Changes(&[image]), &hundred_lines(), 30);
    assert_eq!(got.changed_lines, 0);
}

#[test]
fn uncounted_files_are_estimated_and_marked_approximate() {
    let mut head = hundred_lines();
    head.uncounted = 2;
    let got = freshness(
        &posting(),
        Since::Changes(&[edit("src/post/entry.rs", 40, 0)]),
        &head,
        30,
    );
    assert!(got.approximate);
    assert_eq!(got.routed_lines, 200);
    assert_eq!((got.state, got.changed_pct), (FreshnessState::Aging, 20));
}

#[test]
fn most_changed_keeps_the_largest_few() {
    let changes: Vec<FileChange> = (0..8)
        .map(|n| edit(&format!("src/post/f{n}.rs"), n, 0))
        .collect();
    let got = freshness(&posting(), Since::Changes(&changes), &hundred_lines(), 30);
    let paths: Vec<&str> = got.most_changed.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(
        paths,
        vec![
            "src/post/f7.rs",
            "src/post/f6.rs",
            "src/post/f5.rs",
            "src/post/f4.rs",
            "src/post/f3.rs"
        ]
    );
}

fn instruction(path: &str, kind: InstructionKind, hash: &str) -> InstructionFile {
    InstructionFile {
        path: path.to_string(),
        kind,
        hash: hash.to_string(),
        extra: Default::default(),
    }
}

#[test]
fn instruction_files_are_current_when_their_hash_matches() {
    let stored = RepoProfile {
        instruction_files: vec![
            instruction("REVIEW.md", InstructionKind::Review, "h1"),
            instruction("CLAUDE.md", InstructionKind::Claude, "h2"),
        ],
        ..Default::default()
    };
    let now = [
        instruction("REVIEW.md", InstructionKind::Review, "h1"),
        instruction("CLAUDE.md", InstructionKind::Claude, "h3"),
        instruction("AGENTS.md", InstructionKind::Agents, "h4"),
    ];
    let states: Vec<(String, FreshnessState)> = instruction_freshness(Some(&stored), &now)
        .into_iter()
        .map(|doc| (doc.path, doc.state))
        .collect();
    assert_eq!(
        states,
        vec![
            (
                "AGENTS.md".to_string(),
                FreshnessState::Unknown(UnknownReason::NotSetUp)
            ),
            ("CLAUDE.md".to_string(), FreshnessState::OutOfDate),
            ("REVIEW.md".to_string(), FreshnessState::Current),
        ]
    );
    let never = instruction_freshness(None, &now);
    assert!(never
        .iter()
        .all(|doc| doc.state == FreshnessState::Unknown(UnknownReason::NotSetUp)));
}
