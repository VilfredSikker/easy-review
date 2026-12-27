//! Triage's review regrade on the `annotations(tab)` path, against the cases `triage_update.rs` in er-desktop meets.

use er_protocol as wire;
use serde_json::json;

use super::{annotations_resource, triage, triage_review_update};
use crate::people_facts::PeopleFacts;
use er_core::config::{ErConfig, PeopleNeededConfig, PeopleNeededRepoConfig};

fn finding(file: &str, severity: &str, agent: &str) -> wire::Finding {
    let row = json!({
        "id": format!("{file}-{severity}"), "file": file, "severity": severity,
        "place": "original", "earlier_review": false,
        "confidence": "", "lens_category": "", "resolved": false, "agent_label": agent,
        "raised_by": [], "providers": [], "security_stage": false, "pre_existing": false,
        "title": format!("{severity} in {file}"), "message_markdown": "", "responses": []
    });
    serde_json::from_value(row).unwrap()
}

fn risk(path: &str, risk: &str) -> wire::FileRisk {
    let row = json!({ "path": path, "risk": risk, "risk_reason": "", "summary": "" });
    serde_json::from_value(row).unwrap()
}

fn pf(path: &str, risk: &str) -> wire::TriagePriorityFile {
    let row = json!({ "path": path, "reason": "triage said so", "risk": risk });
    serde_json::from_value(row).unwrap()
}

#[test]
fn a_stale_review_leaves_triage_alone() {
    let open = [finding("a.rs", "high", "General")];
    assert!(triage_review_update(false, "", &[], [&open, &[], &[]], &[]).is_none());
}

#[test]
fn no_review_output_leaves_triage_alone() {
    let triage = [pf("a.rs", "high")];
    assert!(triage_review_update(true, "", &triage, [&[], &[], &[]], &[]).is_none());
}

#[test]
fn findings_regrade_triage_files_and_add_the_ones_it_missed() {
    let triage = [pf("a.rs", "high"), pf("b.rs", "low")];
    let open = [
        finding("b.rs", "high", "General"),
        finding("c.rs", "med", "Security"),
        finding("d.rs", "low", "Security"),
    ];
    let risks = [risk("a.rs", "low"), risk("b.rs", "med")];
    let u = triage_review_update(true, "t", &triage, [&open, &[], &[]], &risks).unwrap();
    assert_eq!((u.approx_risk.as_str(), u.next.as_str()), ("high", "fix"));
    assert_eq!((u.high, u.med, u.low), (1, 1, 1));
    assert_eq!(u.reviewed_by, ["General", "Security"]);
    let files: Vec<_> = u
        .priority_files
        .iter()
        .map(|p| (p.path.as_str(), p.risk.as_str()))
        .collect();
    // b.rs rises to its finding; a.rs falls to the review's grade; c.rs is
    // new; a low finding alone does not make d.rs a priority.
    assert_eq!(files, [("b.rs", "high"), ("c.rs", "med"), ("a.rs", "low")]);
    assert_eq!(u.priority_files[1].reason, "med in c.rs");
}

#[test]
fn a_clean_review_says_done_at_the_file_risk_it_assigned() {
    let other = [finding("a.rs", "high", "Testing")];
    let risks = [risk("a.rs", "med")];
    let u = triage_review_update(true, "t", &[], [&[], &[], &other], &risks).unwrap();
    assert_eq!((u.approx_risk.as_str(), u.next.as_str()), ("med", "done"));
    assert_eq!(u.reviewed_by, ["Testing"]);
}

#[test]
fn triage_carries_people_needed() {
    let review: er_core::triage::TriageReview = serde_json::from_value(json!({
        "version": 1, "diff_hash": "h",
        "diff_stats": { "approx_risk": "low" },
        "reach": { "level": "isolated" },
        "sensitive": { "reasons": [{ "kind": "secret", "evidence": "src/keys.rs:3" }] },
    }))
    .unwrap();
    let wire = triage(&review, "h", PeopleFacts::default());
    assert_eq!(
        wire.people_needed,
        wire::PeopleNeeded {
            level: "one".into(),
            reasons: vec![
                "low risk, isolated reach".into(),
                "sensitive: secret".into(),
            ],
            paths_checked: true,
        }
    );

    let info: er_core::triage::TriageReview = serde_json::from_value(json!({
        "version": 1, "diff_hash": "old", "diff_stats": { "approx_risk": "info" },
    }))
    .unwrap();
    assert_eq!(
        triage(&info, "h", PeopleFacts::default())
            .people_needed
            .level,
        "unknown"
    );
}

#[test]
fn the_resource_maps_the_pre_existing_flag() {
    let review: er_core::review::ErReview = serde_json::from_value(json!({
        "version": 1, "diff_hash": "h",
        "files": { "a.rs": { "risk": "low", "findings": [
            { "id": "old", "severity": "medium", "title": "Old bug", "confidence": "confirmed", "pre_existing": true },
            { "id": "new", "severity": "medium", "title": "New bug", "confidence": "confirmed" },
        ] } },
    }))
    .unwrap();
    let mut loaded = crate::content_tests::loaded_tab("/repo");
    loaded.ai.review = Some(review);
    let content =
        crate::content::TabContent::from_loaded(crate::front_end::TabKey::next(), *loaded, 1);
    let findings = annotations_resource(&content, &ErConfig::default())
        .ai
        .findings;
    let flag = |id: &str| findings.iter().find(|f| f.id == id).map(|f| f.pre_existing);
    assert_eq!((flag("old"), flag("new")), (Some(true), Some(false)));
}

#[test]
fn the_resource_maps_an_info_finding_to_nit() {
    let review: er_core::review::ErReview = serde_json::from_value(json!({
        "version": 1, "diff_hash": "h",
        "files": { "a.rs": { "risk": "low", "findings": [
            { "id": "info", "severity": "info", "title": "Info", "confidence": "confirmed" },
            { "id": "high", "severity": "high", "title": "High", "confidence": "confirmed" },
            { "id": "old", "severity": "high", "title": "Old", "confidence": "confirmed", "pre_existing": true },
        ] } },
    }))
    .unwrap();
    let mut loaded = crate::content_tests::loaded_tab("/repo");
    loaded.ai.review = Some(review);
    let content =
        crate::content::TabContent::from_loaded(crate::front_end::TabKey::next(), *loaded, 1);
    let findings = annotations_resource(&content, &ErConfig::default())
        .ai
        .findings;
    let mark = |id: &str| findings.iter().find(|f| f.id == id).and_then(|f| f.mark);
    assert_eq!(mark("info"), Some(wire::FindingMark::Nit));
    assert_eq!(mark("high"), Some(wire::FindingMark::Important));
    assert_eq!(mark("old"), Some(wire::FindingMark::PreExisting));
    let json = serde_json::to_value(findings.iter().find(|f| f.id == "old").unwrap()).unwrap();
    assert_eq!(json["mark"], json!("pre-existing"));
}

fn people_content(author: &str) -> crate::content::TabContent {
    let triage: er_core::triage::TriageReview = serde_json::from_value(json!({
        "version": 1, "diff_hash": "",
        "diff_stats": { "approx_risk": "low" },
        "reach": { "level": "isolated" },
    }))
    .unwrap();
    let header = |path: &str| er_core::diff::DiffFileHeader {
        path: path.to_string(),
        status: er_core::status::FileStatus::Modified,
        adds: 1,
        dels: 0,
        hunk_count: 1,
        similarity: None,
        byte_offset: 0,
        byte_length: 0,
    };
    let mut loaded = crate::content_tests::loaded_tab("/repo");
    loaded.ai.triage = Some(triage);
    loaded.diff.meta_mut().rules_key = "er".to_string();
    loaded.diff.meta_mut().headers = vec![header("src/a.rs"), header("db/0001.sql")];
    loaded.pr.overview = Some(er_core::pr_overview::PrOverviewData {
        number: 1,
        title: String::new(),
        body: String::new(),
        state: "open".to_string(),
        author: author.to_string(),
        url: String::new(),
        base_branch: "main".to_string(),
        head_branch: "topic".to_string(),
        checks: Vec::new(),
        reviewers: Vec::new(),
    });
    crate::content::TabContent::from_loaded(crate::front_end::TabKey::next(), *loaded, 1)
}

fn people_config(repo: &str, trusted: &[&str], always_human: &[(&str, &str)]) -> ErConfig {
    let people_needed = PeopleNeededConfig {
        repos: std::collections::BTreeMap::from([(
            repo.to_string(),
            PeopleNeededRepoConfig {
                trusted_authors: trusted.iter().map(|s| (*s).to_string()).collect(),
                always_human: always_human
                    .iter()
                    .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
                    .collect(),
            },
        )]),
    };
    ErConfig {
        people_needed,
        ..ErConfig::default()
    }
}

fn level(content: &crate::content::TabContent, config: &ErConfig) -> String {
    annotations_resource(content, config)
        .ai
        .triage
        .unwrap()
        .people_needed
        .level
}

#[test]
fn configured_rules_change_the_people_needed_label() {
    let content = people_content("alice");
    assert_eq!(level(&content, &ErConfig::default()), "one");

    let trusted = people_config("er", &["Alice"], &[]);
    assert_eq!(level(&content, &trusted), "none");

    let stranger = people_content("mallory");
    assert_eq!(level(&stranger, &trusted), "one");

    let human = people_config("er", &["alice"], &[("db/**", "two")]);
    assert_eq!(level(&content, &human), "two");

    let other_repo = people_config("other", &["alice"], &[("db/**", "two")]);
    assert_eq!(level(&content, &other_repo), "one");
}

#[test]
fn only_ers_own_comments_carry_their_vote_counts() {
    let ours = "root\n\n<!-- er-finding:v2:0123456789abcdef0123456789abcdef01234567:review:bug -->";
    let comments = json!({"version": 1, "diff_hash": "", "comments": [
        {"id": "gh-1", "file": "src/ledger.rs", "comment": ours, "source": "github",
         "author": "You", "votes_up": 2, "votes_down": 1},
        {"id": "gh-2", "file": "src/ledger.rs", "comment": ours, "source": "github",
         "author": "github-actions[bot]", "in_reply_to": "gh-1", "votes_up": 0, "votes_down": 3},
        {"id": "gh-3", "file": "src/ledger.rs", "comment": ours, "source": "github",
         "author": "You"},
        {"id": "gh-4", "file": "src/ledger.rs", "comment": ours, "source": "github",
         "author": "ada-test", "votes_up": 4, "votes_down": 4},
        {"id": "gh-5", "file": "src/ledger.rs", "comment": "plain", "source": "github",
         "author": "You", "votes_up": 4, "votes_down": 4},
    ]});
    let mut loaded = crate::content_tests::loaded_tab("/repo");
    loaded.ai.github_comments = Some(serde_json::from_value(comments).unwrap());
    let content =
        crate::content::TabContent::from_loaded(crate::front_end::TabKey::next(), *loaded, 1);
    let threads = annotations_resource(&content, &ErConfig::default())
        .ai
        .threads;
    let thread = |id: &str| threads.iter().find(|t| t.id == id).unwrap();
    let votes = |m: &wire::ThreadMessage| (m.votes_up, m.votes_down);
    assert_eq!(votes(&thread("gh-1").root), (Some(2), Some(1)));
    assert_eq!(votes(&thread("gh-1").replies[0]), (Some(0), Some(3)));
    assert_eq!(votes(&thread("gh-3").root), (None, None));
    assert_eq!(votes(&thread("gh-4").root), (None, None));
    assert_eq!(votes(&thread("gh-5").root), (None, None));
}
