use super::*;
use crate::identity::no_repeat_key;

const BOT: &str = "github-actions[bot]";
const VIEWER: &str = "ada-test";
const RUN: &str = "setup-1766700000000";
const NOW: &str = "2026-12-26T00:00:00Z";

fn authors() -> Authors {
    Authors {
        viewer: Some(VIEWER.to_string()),
        ..Authors::default()
    }
}

fn key(file: &str, title: &str) -> String {
    no_repeat_key(file, title)
}

fn v1_body(file: &str, title: &str) -> String {
    format!(
        "**Important** {title}\n\nbody\n\n<!-- er-finding:v1:{} -->",
        key(file, title)
    )
}

fn v2_body(file: &str, title: &str, lens: &str, category: &str) -> String {
    format!(
        "**Important** {title}\n\nbody\n\n<!-- er-finding:v2:{}:{lens}:{category} -->",
        key(file, title)
    )
}

fn comment(id: u64, login: &str, association: &str, body: &str) -> HarvestComment {
    HarvestComment {
        id,
        author: Author::named(login),
        association: association.to_string(),
        body: body.to_string(),
        created_at: "2026-12-01T00:00:00Z".to_string(),
        ..HarvestComment::default()
    }
}

fn down(login: &str) -> Reaction {
    Reaction {
        login: login.to_string(),
        vote: Vote::Down,
    }
}

fn up(login: &str) -> Reaction {
    Reaction {
        login: login.to_string(),
        vote: Vote::Up,
    }
}

fn thread(path: &str, root: HarvestComment) -> HarvestThread {
    HarvestThread {
        path: path.to_string(),
        line: Some(4),
        comments: vec![root],
        ..HarvestThread::default()
    }
}

fn finding_thread(id: u64, path: &str, title: &str, reactions: Vec<Reaction>) -> HarvestThread {
    let mut root = comment(id, BOT, "NONE", &v1_body(path, title));
    root.reactions = reactions;
    thread(path, root)
}

fn members(logins: &[&str]) -> Vec<HarvestReview> {
    logins
        .iter()
        .map(|login| HarvestReview {
            author: Author::named(login),
            association: "MEMBER".to_string(),
        })
        .collect()
}

fn pr(number: u64, threads: Vec<HarvestThread>) -> HarvestPr {
    HarvestPr {
        number,
        author: "author-test".to_string(),
        threads,
        reviews: members(&["maintainer-bo", "maintainer-cy", "maintainer-di"]),
        issue_comments: Vec::new(),
    }
}

fn signal(pr: u64, id: u64, up: u32, down: u32) -> Signal {
    Signal {
        pr,
        comment_id: id,
        marker: FindingMarker {
            key: key("src/ledger/post.rs", "Unchecked overflow"),
            lens: None,
            category: None,
        },
        file: "src/ledger/post.rs".to_string(),
        title: "Unchecked overflow".to_string(),
        at: "2026-12-01T00:00:00Z".to_string(),
        up,
        down,
        resolved: false,
        resolved_by_trusted: false,
        outdated: false,
        suggestion_applied: false,
        trusted_replies: 0,
    }
}

#[test]
fn a_marker_by_the_pr_bot_or_the_viewer_is_an_er_finding() {
    let body = v1_body("src/ledger/post.rs", "Unchecked overflow");
    let marker = parse_marker(&body).unwrap();
    for author in [
        Author::named(BOT),
        Author {
            login: "github-actions".to_string(),
            is_bot: true,
        },
        Author::named("Ada-Test"),
    ] {
        assert_eq!(
            attribute(&author, &body, &authors()),
            Attribution::ErFinding(marker.clone()),
            "{author:?}"
        );
    }
}

#[test]
fn a_forged_marker_by_anyone_else_is_not_an_er_finding() {
    let body = v1_body("src/ledger/post.rs", "Unchecked overflow");
    assert_eq!(
        attribute(&Author::named("outsider-test"), &body, &authors()),
        Attribution::Human
    );
    assert_eq!(
        attribute(&Author::named("github-actions"), &body, &authors()),
        Attribution::Human
    );
    assert_eq!(
        attribute(&Author::named("lint-helper[bot]"), &body, &authors()),
        Attribution::OtherBot
    );
    assert_eq!(
        attribute(&Author::named(BOT), "plain text", &authors()),
        Attribution::OtherBot
    );
    let viewer_bot = Authors {
        viewer: Some("helper[bot]".to_string()),
        ..Authors::default()
    };
    assert_eq!(
        attribute(&Author::named("helper[bot]"), &body, &viewer_bot),
        Attribution::OtherBot
    );
}

#[test]
fn a_forged_marker_thread_yields_no_signal_however_it_is_voted() {
    let body = v1_body("src/ledger/post.rs", "Unchecked overflow");
    let mut forged = comment(1, "outsider-test", "NONE", &body);
    forged.reactions = vec![down("maintainer-bo"), down("maintainer-cy")];
    forged.viewer_vote = Some(Vote::Down);
    let prs = vec![pr(12, vec![thread("src/ledger/post.rs", forged)])];
    assert!(signals(&prs, &authors()).is_empty());
}

#[test]
fn only_the_viewer_and_trusted_commenters_count_and_bots_never_do() {
    let mut threads = vec![finding_thread(
        1,
        "src/ledger/post.rs",
        "Unchecked overflow",
        vec![
            down("maintainer-bo"),
            down("outsider-test"),
            down("helper[bot]"),
            down(BOT),
            up("contributor-test"),
            down("maintainer-bo"),
        ],
    )];
    threads[0].comments[0].viewer_vote = Some(Vote::Down);
    threads[0]
        .comments
        .push(comment(2, "contributor-test", "CONTRIBUTOR", "thanks"));
    let prs = vec![pr(12, threads)];
    let found = signals(&prs, &authors());
    assert_eq!(found.len(), 1);
    assert_eq!((found[0].up, found[0].down), (0, 2));
    assert_eq!(found[0].trusted_replies, 0);
}

#[test]
fn a_reactor_seen_with_a_trusted_association_on_another_pr_counts() {
    let mut other = pr(
        19,
        vec![thread(
            "src/ledger/post.rs",
            comment(9, "owner-test", "OWNER", "looks right"),
        )],
    );
    other.reviews.clear();
    let mut first = pr(
        12,
        vec![finding_thread(
            1,
            "src/ledger/post.rs",
            "Unchecked overflow",
            vec![down("owner-test")],
        )],
    );
    first.reviews.clear();
    let found = signals(&[first, other], &authors());
    assert_eq!(found[0].down, 1);
}

#[test]
fn a_pr_authors_down_vote_on_their_own_pr_does_not_count_unless_they_are_the_viewer() {
    let reactions = vec![down("maintainer-bo"), up("maintainer-bo")];
    let mut own = pr(
        12,
        vec![finding_thread(
            1,
            "src/ledger/post.rs",
            "Unchecked overflow",
            reactions.clone(),
        )],
    );
    own.author = "maintainer-bo".to_string();
    let found = signals(&[own], &authors());
    assert_eq!((found[0].up, found[0].down), (1, 0));

    let mut viewer_pr = pr(
        12,
        vec![finding_thread(
            1,
            "src/ledger/post.rs",
            "Unchecked overflow",
            Vec::new(),
        )],
    );
    viewer_pr.author = VIEWER.to_string();
    viewer_pr.threads[0].comments[0].viewer_vote = Some(Vote::Down);
    let found = signals(&[viewer_pr], &authors());
    assert_eq!(found[0].down, 1);
}

#[test]
fn the_viewers_vote_without_a_known_viewer_login_does_not_count() {
    let mut threads = vec![finding_thread(
        1,
        "src/ledger/post.rs",
        "Unchecked overflow",
        Vec::new(),
    )];
    threads[0].comments[0].viewer_vote = Some(Vote::Down);
    let found = signals(&[pr(12, threads)], &Authors::default());
    assert_eq!(found[0].down, 0);
}

#[test]
fn addressed_needs_a_trusted_resolver_and_a_change() {
    let mut threads = vec![finding_thread(
        1,
        "src/ledger/post.rs",
        "Unchecked overflow",
        Vec::new(),
    )];
    threads[0].resolved = true;
    threads[0].resolved_by = Some("maintainer-bo".to_string());
    threads[0].outdated = true;
    let found = signals(&[pr(12, threads.clone())], &authors());
    assert!(found[0].addressed());

    threads[0].outdated = false;
    assert!(!signals(&[pr(12, threads.clone())], &authors())[0].addressed());

    threads[0].suggestion_applied = true;
    assert!(signals(&[pr(12, threads.clone())], &authors())[0].addressed());

    threads[0].resolved_by = Some("outsider-test".to_string());
    assert!(!signals(&[pr(12, threads)], &authors())[0].addressed());
}

#[test]
fn the_vote_rule_edges() {
    assert!(passes_vote_rule(0, 3, 0, 2));
    assert!(!passes_vote_rule(0, 2, 0, 2));
    assert!(!passes_vote_rule(0, 3, 0, 1));
    assert!(passes_vote_rule(1, 3, 0, 2));
    assert!(!passes_vote_rule(1, 2, 0, 2));
    assert!(!passes_vote_rule(2, 5, 0, 2));
    assert!(passes_vote_rule(2, 6, 0, 2));
    assert!(passes_vote_rule(0, 3, 2, 2));
    assert!(!passes_vote_rule(0, 3, 3, 2));
    assert!(!passes_vote_rule(1, 3, 1, 2));
    assert!(!passes_vote_rule(0, 0, 4, 2));
}

#[test]
fn three_down_votes_across_two_prs_propose_a_disabled_skip() {
    let found = vec![signal(12, 1, 0, 2), signal(19, 2, 0, 1)];
    let entries = vote_rule(&found, RUN, NOW);
    assert_eq!(entries.len(), 1);
    let entry = &entries[0];
    let group = key("src/ledger/post.rs", "Unchecked overflow");
    assert_eq!(
        entry.id,
        entry_id(&MemorySource::Learned, &format!("gh:{group}"))
    );
    assert_eq!(
        entry.text,
        "Do not report \"Unchecked overflow\" in src/ledger/post.rs: voted down 3 of 3 times on GitHub (PRs #12, #19)."
    );
    assert!(!entry.enabled);
    assert!(!entry.edited);
    assert_eq!(entry.source, MemorySource::Learned);
    assert_eq!(entry.kind, Some(MemoryKind::Skip));
    assert_eq!(entry.scope.as_deref(), Some("src/ledger/**"));
    let proposal = entry.proposal.as_ref().unwrap();
    assert_eq!(proposal.run, RUN);
    assert_eq!(proposal.flow, FEEDBACK_FLOW);
    assert_eq!(proposal.pr, None);
    assert_eq!(proposal.finding_keys, vec![group]);
    assert_eq!(proposal.votes_up, Some(0));
    assert_eq!(proposal.votes_down, Some(3));
    assert_eq!(proposal.prs, vec![12, 19]);
}

#[test]
fn the_vote_rule_holds_back_short_or_mixed_groups() {
    assert!(vote_rule(&[signal(12, 1, 0, 1), signal(19, 2, 0, 1)], RUN, NOW).is_empty());
    assert!(vote_rule(&[signal(12, 1, 0, 3)], RUN, NOW).is_empty());
    assert!(vote_rule(&[signal(12, 1, 0, 2), signal(19, 2, 0, 0)], RUN, NOW).is_empty());
    assert!(vote_rule(&[signal(12, 1, 1, 1), signal(19, 2, 0, 1)], RUN, NOW).is_empty());
    assert_eq!(
        vote_rule(&[signal(12, 1, 1, 2), signal(19, 2, 0, 1)], RUN, NOW).len(),
        1
    );
}

#[test]
fn an_addressed_thread_is_half_an_up_vote_and_a_bare_resolve_is_neutral() {
    let mut addressed = signal(23, 3, 0, 0);
    addressed.resolved = true;
    addressed.resolved_by_trusted = true;
    addressed.outdated = true;
    let base = [signal(12, 1, 0, 2), signal(19, 2, 0, 1)];
    let with_one: Vec<Signal> = base.iter().cloned().chain([addressed.clone()]).collect();
    assert_eq!(vote_rule(&with_one, RUN, NOW).len(), 1);

    let mut mixed: Vec<Signal> = with_one.clone();
    mixed[0].up = 1;
    mixed[0].down = 3;
    assert!(vote_rule(&mixed, RUN, NOW).is_empty());

    let mut bare = addressed;
    bare.outdated = false;
    let mut with_bare = mixed.clone();
    with_bare[2] = bare;
    assert_eq!(vote_rule(&with_bare, RUN, NOW).len(), 1);
}

fn lens_signal(pr: u64, id: u64, file: &str, title: &str, down: u32) -> Signal {
    let mut found = signal(pr, id, 0, down);
    found.marker = FindingMarker {
        key: key(file, title),
        lens: Some("security".to_string()),
        category: Some("input_validation".to_string()),
    };
    found.file = file.to_string();
    found.title = title.to_string();
    found
}

#[test]
fn v2_markers_also_group_by_lens_category_and_folder() {
    let found = vec![
        lens_signal(12, 1, "src/ledger/post.rs", "Unchecked amount", 2),
        lens_signal(19, 2, "src/ledger/close.rs", "Unchecked period", 1),
        lens_signal(23, 3, "src/ledger/open.rs", "Unchecked date", 1),
    ];
    let entries = vote_rule(&found, RUN, NOW);
    assert_eq!(entries.len(), 1);
    let entry = &entries[0];
    assert_eq!(
        entry.id,
        entry_id(
            &MemorySource::Learned,
            "gh:lc:security:input_validation:src/ledger"
        )
    );
    assert_eq!(
        entry.text,
        "Findings of category input_validation from the security lens in src/ledger/ were voted down 4 of 4 times on GitHub (PRs #12, #19, #23)."
    );
    assert_eq!(entry.scope.as_deref(), Some("src/ledger/**"));
    assert_eq!(
        entry.origin,
        MemoryOrigin::Learned {
            repeat_key: "lc:security:input_validation:src/ledger".to_string(),
            lens: "security".to_string(),
            category: "input_validation".to_string(),
        }
    );
}

#[test]
fn a_single_finding_or_a_root_file_makes_no_lens_category_entry() {
    let one = vec![
        lens_signal(12, 1, "src/ledger/post.rs", "Unchecked amount", 2),
        lens_signal(19, 2, "src/ledger/post.rs", "Unchecked amount", 1),
    ];
    let entries = vote_rule(&one, RUN, NOW);
    assert_eq!(entries.len(), 1);
    assert!(entries[0].text.starts_with("Do not report"));

    let root = vec![
        lens_signal(12, 1, "build.rs", "Unchecked amount", 2),
        lens_signal(19, 2, "main.rs", "Unchecked period", 1),
    ];
    assert!(vote_rule(&root, RUN, NOW).is_empty());
}

#[test]
fn the_entry_text_is_cleaned_and_capped() {
    let mut first = signal(12, 1, 0, 2);
    first.title = format!("Hidden\u{200B}\u{202E} {}\u{1b}", "long ".repeat(80));
    let mut second = signal(19, 2, 0, 1);
    second.title.clone_from(&first.title);
    let entry = &vote_rule(&[first, second], RUN, NOW)[0];
    assert!(entry.text.chars().count() <= VOTE_MAX_TEXT_CHARS);
    assert!(entry.text.starts_with("Do not report \"Hidden long long"));
    assert!(!entry
        .text
        .chars()
        .any(|ch| ch.is_control() || crate::invisible::is_invisible(ch)));
    assert!(entry
        .text
        .contains("…\" in src/ledger/post.rs: voted down 3 of 3"));
}

#[test]
fn many_prs_are_listed_up_to_five_in_the_text_and_twenty_in_the_proposal() {
    let found: Vec<Signal> = (1..=25).map(|pr| signal(pr, pr, 0, 1)).collect();
    let entry = &vote_rule(&found, RUN, NOW)[0];
    assert!(entry
        .text
        .ends_with("(PRs #1, #2, #3, #4, #5 and 20 more)."));
    let prs = &entry.proposal.as_ref().unwrap().prs;
    assert_eq!(prs.len(), VOTE_MAX_PROPOSAL_PRS);
    assert_eq!(prs.first(), Some(&1));
}

fn proposed(n: usize) -> Vec<MemoryEntry> {
    let found: Vec<Signal> = (0..n)
        .flat_map(|index| {
            let file = format!("src/mod{index}/lib.rs");
            let title = format!("Finding {index}");
            let id = u64::try_from(index).unwrap() * 10;
            [
                lens_signal(12, id, &file, &title, 2),
                lens_signal(19, id + 1, &file, &title, 1),
            ]
        })
        .collect();
    vote_rule(&found, RUN, NOW)
}

#[test]
fn the_same_input_twice_writes_nothing() {
    let mut entries = Vec::new();
    let first = apply_votes(&mut entries, proposed(2));
    assert_eq!(first.created.len(), 2);
    let held = entries.clone();
    let mut again = proposed(2);
    for entry in &mut again {
        entry.created_at = "2026-12-27T00:00:00Z".to_string();
        entry.updated_at = "2026-12-27T00:00:00Z".to_string();
        if let Some(proposal) = entry.proposal.as_mut() {
            proposal.run = "setup-1766800000000".to_string();
        }
    }
    let second = apply_votes(&mut entries, again);
    assert!(!second.wrote());
    assert_eq!(entries, held);
}

#[test]
fn edited_and_rejected_entries_are_untouched() {
    let mut entries = proposed(2);
    entries[0].edited = true;
    entries[0].text = "Do not report unchecked amounts in src/mod0.".to_string();
    entries[1].edited = true;
    let held = entries.clone();
    let mut changed = proposed(2);
    for entry in &mut changed {
        entry.text.push_str(" Changed.");
    }
    let outcome = apply_votes(&mut entries, changed);
    assert!(!outcome.wrote());
    assert_eq!(entries, held);
}

#[test]
fn text_matching_a_rejected_entry_is_not_added_under_a_new_id() {
    let fresh = proposed(1);
    let mut rejected = fresh[0].clone();
    rejected.id = "learned-older".to_string();
    rejected.edited = true;
    let mut entries = vec![rejected];
    let outcome = apply_votes(&mut entries, fresh);
    assert_eq!(outcome.skipped_rejected, 1);
    assert_eq!(entries.len(), 1);
}

#[test]
fn an_update_keeps_enabled_and_created_at() {
    let mut entries = proposed(1);
    entries[0].enabled = true;
    entries[0].created_at = "2026-11-01T00:00:00Z".to_string();
    let mut next = proposed(1);
    next[0].text.push_str(" Changed.");
    let outcome = apply_votes(&mut entries, next);
    assert_eq!(outcome.changed, 1);
    assert!(entries[0].enabled);
    assert_eq!(entries[0].created_at, "2026-11-01T00:00:00Z");
    assert!(entries[0].text.ends_with("Changed."));
}

#[test]
fn one_run_adds_at_most_ten_waiting_entries() {
    let mut entries = Vec::new();
    let outcome = apply_votes(&mut entries, proposed(12));
    assert_eq!(outcome.created.len(), VOTE_MAX_NEW_ENTRIES);
    assert_eq!(outcome.skipped_cap, 2);
    assert_eq!(entries.len(), VOTE_MAX_NEW_ENTRIES);
    assert!(entries.iter().all(|entry| !entry.enabled));
}

#[test]
fn a_whole_harvest_proposes_a_skip_from_trusted_votes_only() {
    let file = "src/ledger/post.rs";
    let title = "Unchecked overflow";
    let mut first = finding_thread(
        1,
        file,
        title,
        vec![
            down("maintainer-bo"),
            down("maintainer-cy"),
            down("outsider-test"),
        ],
    );
    first.comments.push(HarvestComment {
        reply_to: Some(1),
        ..comment(2, "maintainer-bo", "MEMBER", "balances never exceed i64")
    });
    let mut second = finding_thread(3, file, title, vec![down("outsider-test")]);
    second.comments[0].body = v2_body(file, title, "correctness", "overflow");
    second.comments[0].viewer_vote = Some(Vote::Down);
    let prs = vec![pr(12, vec![first]), pr(19, vec![second])];
    let found = signals(&prs, &authors());
    assert_eq!(found[0].trusted_replies, 1);
    assert_eq!(found[1].marker.key, found[0].marker.key);
    assert_eq!(found[1].marker.lens.as_deref(), Some("correctness"));
    let entries = vote_rule(&found, RUN, NOW);
    assert_eq!(entries.len(), 1);
    assert!(entries[0].text.contains("voted down 3 of 3 times"));
    assert!(!entries[0].text.contains("balances"));
}

#[test]
fn a_suggestion_is_applied_when_its_lines_are_near_the_anchor_at_merge() {
    let body = "**Nit** Use checked_add\n\n```suggestion\n    let total = a.checked_add(b)?;\n```\n\n<!-- er-finding:v1:x -->";
    let file =
        "fn add() {\n    let a = 1;\n    let b = 2;\n    let total = a.checked_add(b)?;\n}\n";
    assert!(suggestion_applied(body, file, Some(4)));
    assert!(suggestion_applied(body, file, Some(1)));
    assert!(!suggestion_applied(body, file, None));
    assert!(!suggestion_applied(body, "fn add() {}\n", Some(1)));
    let far = format!("{}{file}", "\n".repeat(60));
    assert!(!suggestion_applied(body, &far, Some(1)));
    assert!(suggestion_applied(body, &far, Some(64)));
}

#[test]
fn a_comment_without_a_suggestion_or_with_an_empty_one_is_not_applied() {
    let file = "fn add() {\n}\n";
    assert!(!suggestion_applied("just a comment", file, Some(1)));
    assert!(!suggestion_applied("```suggestion\n```", file, Some(1)));
    assert!(!suggestion_applied("```suggestion\n\n```", file, Some(1)));
    assert!(!suggestion_applied(
        "```suggestion\nfn add() {\n",
        file,
        Some(1)
    ));
    assert!(!suggestion_applied(
        "```rust\nfn add() {\n```",
        file,
        Some(1)
    ));
}

#[test]
fn a_longer_fence_holds_a_suggestion_with_backticks_inside() {
    let body = "````suggestion\nlet s = \"```\";\n```\n````";
    let file = "let s = \"```\";\n```\n";
    assert!(suggestion_applied(body, file, Some(1)));
}

#[test]
fn a_vote_this_build_does_not_know_reads_as_unknown() {
    let vote: Vote = serde_json::from_value(serde_json::json!("laugh")).unwrap();
    assert_eq!(vote, Vote::Unknown);
    assert_eq!(serde_json::to_value(Vote::Down).unwrap(), "down");
}
