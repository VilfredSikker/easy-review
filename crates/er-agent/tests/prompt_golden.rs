#![expect(
    clippy::expect_used,
    reason = "the whole file is test code; clippy exempts #[test] fns but not their helpers"
)]

use std::path::Path;

use er_agent::prompts as p;
use er_core::arch::prompt::render_parts_section;
use er_core::arch::{parts_for_paths, ArchFacts};
use er_core::experts::FindingCaps;
use er_core::identity::finding_key;
use er_core::knowledge::prompt::{render_knowledge_section, PromptDoc};
use er_core::memory::{render_memory_section, MemoryEntry, MemoryOrigin, MemorySource};
use er_core::review::ErReview;
use er_core::scoped::{apply_scoped_review, ScopedReview};
use er_core::validation::ValidationReview;
use serde_json::json;

const HASH: &str = "abc123abc123abc123abc123abc123abc123abc123abc123abc123abc123abc1";
const GOLDEN: &str = "tests/golden/prompts/all.txt";
const ER_DIR: &str = "<ER_DIR>";
const BUCKET: &str = "/er-golden/bucket";
const MAP: &str = include_str!("../../er-core/src/arch/fixtures/declared.er-arch.json");

struct Bucket {
    review: Option<ErReview>,
    scoped: Option<ScopedReview>,
    validation: Option<ValidationReview>,
}

fn seeded_bucket() -> Bucket {
    let moved = finding_key("src/a.rs", Some(7), None, "Moved later");
    Bucket {
        review: Some(
            serde_json::from_value(json!({
                "version": 1, "diff_hash": HASH, "created_at": "t0",
                "files": {
                    "src/a.rs": { "risk": "medium", "findings": [
                        { "id": "a1", "severity": "medium", "title": "Old A", "line_start": 1 }
                    ] },
                    "src/b.rs": { "risk": "medium", "findings": [
                        { "id": "b1", "severity": "medium", "title": "Kept | piped\nline", "line_start": 2 },
                        { "id": "b2", "severity": "medium", "title": "Already dropped",
                          "line_start": 4, "confidence": "dropped" }
                    ] },
                    "src/c|d.rs": { "risk": "low", "findings": [
                        { "id": "c1", "severity": "low", "title": "No line" }
                    ] }
                }
            }))
            .expect("review fixture"),
        ),
        scoped: Some(
            serde_json::from_value(json!({
                "version": 1, "diff_hash": HASH, "created_at": "t1",
                "files": { "src/a.rs": { "risk": "medium", "findings": [
                    { "id": "n1", "severity": "medium", "title": "New A", "line_start": 5 },
                    { "id": "n2", "severity": "medium", "title": "Moved later", "line_start": 7 }
                ] } },
                "scope_paths": ["src/a.rs"],
                "base_diff_hash": HASH,
                "base_created_at": "t0",
                "host_stamped": true
            }))
            .expect("scoped fixture"),
        ),
        validation: Some(
            serde_json::from_value(json!({
                "version": 1, "diff_hash": HASH, "review_created_at": "t0",
                "created_at": "t1",
                "outcomes": [
                    { "key": moved, "file": "src/a.rs", "result": "shifted",
                      "patch": { "line_start": 9, "title": "Moved later, patched" } }
                ]
            }))
            .expect("validation fixture"),
        ),
    }
}

const fn empty_bucket() -> Bucket {
    Bucket {
        review: None,
        scoped: None,
        validation: None,
    }
}

fn validate_prompt(bucket: Bucket) -> String {
    let mut review = bucket.review;
    if review.is_some() {
        if let Some(overlay) = bucket.scoped.as_ref() {
            apply_scoped_review(&mut review, overlay);
        }
    }
    let validation = review.as_ref().and(bucket.validation);
    p::build_validate_prompt_prepared_diff(
        "branch",
        BUCKET,
        HASH,
        review.as_ref(),
        validation.as_ref(),
    )
    .replace(BUCKET, ER_DIR)
}

fn changes_only_prior() -> p::ChangesOnlyPrior {
    p::ChangesOnlyPrior {
        open: vec![p::PriorFinding {
            file: "src/a.rs".to_string(),
            title: "Index read before the length check".to_string(),
        }],
        dismissed: vec![p::PriorFinding {
            file: "src/a.rs".to_string(),
            title: "Retry loop has no cap".to_string(),
        }],
    }
}

fn cases() -> Vec<(&'static str, String)> {
    vec![
        (
            "CARD_AI_READ_BUDGET_LINE",
            p::CARD_AI_READ_BUDGET_LINE.to_string(),
        ),
        ("IMPORTANCE_TASK_KIND", p::IMPORTANCE_TASK_KIND.to_string()),
        ("SETUP_TASK_KIND", p::SETUP_TASK_KIND.to_string()),
        (
            "SETUP_DIGEST_TASK_KIND",
            p::SETUP_DIGEST_TASK_KIND.to_string(),
        ),
        (
            "build_setup_digest_prompt",
            p::build_setup_digest_prompt(
                "acme/widgets",
                &["CLAUDE.md".to_string(), "docs/adr/0001-it's.md".to_string()],
                &p::SetupDocsBrief::default(),
            ),
        ),
        (
            "build_setup_digest_prompt/with_facts_and_parts",
            p::build_setup_digest_prompt(
                "northwind/ledger",
                &["CLAUDE.md".to_string()],
                &p::SetupDocsBrief {
                    facts: &[
                        "Language: Rust".to_string(),
                        "Test command: cargo test (from Cargo.toml)".to_string(),
                    ],
                    parts: &[
                        ("app/core".to_string(), vec!["crates/core".to_string()]),
                        (
                            "app/api".to_string(),
                            (0..10).map(|n| format!("crates/api{n}")).collect(),
                        ),
                    ],
                },
            ),
        ),
        (
            "sanitize_for_shell",
            p::sanitize_for_shell("it's a $dir/x y"),
        ),
        (
            "review_rules_preamble/prepared",
            p::review_rules_preamble("/tmp/out", true, FindingCaps::general(), None),
        ),
        (
            "review_rules_preamble/git",
            p::review_rules_preamble(
                "/tmp/out",
                false,
                FindingCaps::expert(),
                Some("git diff main"),
            ),
        ),
        (
            "review_rules_preamble/professor_caps",
            p::review_rules_preamble("/tmp/out", true, FindingCaps::professor(), None),
        ),
        (
            "build_review_prompt_local_managed",
            p::build_review_prompt_local_managed("main", "branch", "/tmp/out"),
        ),
        (
            "build_review_prompt_prepared_diff",
            p::build_review_prompt_prepared_diff("branch", "/tmp/out", "main", "feat", HASH, None),
        ),
        (
            "build_review_prompt_prepared_diff/scoped",
            p::build_review_prompt_prepared_diff(
                "branch",
                "/tmp/out",
                "",
                " ",
                HASH,
                Some("/tmp/out/scoped/general.json"),
            ),
        ),
        (
            "reviewed_ref_section",
            p::reviewed_ref_section("abc123", Some(42)),
        ),
        (
            "reviewed_ref_section/no_pr",
            p::reviewed_ref_section("abc123", None),
        ),
        (
            "with_reviewed_ref_note",
            p::with_reviewed_ref_note("prompt".to_string(), Some("note")),
        ),
        (
            "with_reviewed_ref_note/none",
            p::with_reviewed_ref_note("prompt".to_string(), None),
        ),
        (
            "build_expert_review_prompt_local_managed",
            p::build_expert_review_prompt_local_managed("main", "branch", "/tmp/out", "security"),
        ),
        (
            "build_expert_review_prompt_prepared_diff",
            p::build_expert_review_prompt_prepared_diff(
                "branch",
                "/tmp/out",
                "performance",
                HASH,
                None,
            ),
        ),
        (
            "build_expert_review_prompt_prepared_diff/mentorship_scoped",
            p::build_expert_review_prompt_prepared_diff(
                "branch",
                "/tmp/out",
                "mentorship",
                HASH,
                Some("/tmp/out/scoped/mentorship.json"),
            ),
        ),
        (
            "build_tour_prompt_prepared_diff",
            p::build_tour_prompt_prepared_diff("branch", "/tmp/out", "tour.json", HASH),
        ),
        (
            "build_tour_prompt_split_dirs",
            p::build_tour_prompt_split_dirs("branch", "/b/tour-input", "/b", "tour.json", HASH),
        ),
        (
            "build_diagram_prompt_prepared_diff/mental-model",
            p::build_diagram_prompt_prepared_diff(
                "branch",
                "/tmp/out",
                "diagram.json",
                HASH,
                "mental-model",
                None,
            ),
        ),
        (
            "build_diagram_prompt_prepared_diff/subsystems",
            p::build_diagram_prompt_prepared_diff(
                "branch",
                "/tmp/out",
                "diagram.json",
                HASH,
                "subsystems",
                None,
            ),
        ),
        (
            "build_diagram_prompt_prepared_diff/flows",
            p::build_diagram_prompt_prepared_diff(
                "branch",
                "/tmp/out",
                "diagram.json",
                HASH,
                "flows",
                None,
            ),
        ),
        (
            "build_diagram_prompt_prepared_diff/custom",
            p::build_diagram_prompt_prepared_diff(
                "branch",
                "/tmp/out",
                "diagram.json",
                HASH,
                "custom",
                Some("draw the cache"),
            ),
        ),
        (
            "build_diagram_prompt_mcp",
            p::build_diagram_prompt_mcp("branch", "/tmp/out", HASH, "flows", None),
        ),
        (
            "build_diagram_prompt_mcp/custom",
            p::build_diagram_prompt_mcp("branch", "/tmp/out", HASH, "custom", Some("draw it")),
        ),
        (
            "file_scope_appendix",
            p::file_scope_appendix("/tmp/out", "/tmp/out/scoped/general.json"),
        ),
        (
            "changes_only_appendix",
            p::changes_only_appendix(&changes_only_prior()),
        ),
        (
            "review_flow_finder_prompt changes only",
            p::review_flow_finder_prompt(&p::FinderPromptInputs {
                lens: "security",
                scope: "branch",
                er_dir: "/tmp/out",
                base_branch: "main",
                branch_ref: "feat",
                diff_hash: HASH,
                reviewed_ref_note: None,
                context: p::RepoSections::default(),
                changes_only: Some(p::ChangesOnlyFinder {
                    overlay: "scoped/experts/security.json",
                    prior: &changes_only_prior(),
                }),
            }),
        ),
        (
            "build_importance_prompt",
            p::build_importance_prompt("owner/repo", "/repo"),
        ),
        (
            "build_professor_review_prompt_local_managed",
            p::build_professor_review_prompt_local_managed(
                "main",
                "branch",
                "/tmp/out",
                Some("the cache"),
            ),
        ),
        (
            "build_professor_review_prompt_prepared_diff",
            p::build_professor_review_prompt_prepared_diff("branch", "/tmp/out", None, None, HASH),
        ),
        (
            "build_professor_review_prompt_prepared_diff/scoped",
            p::build_professor_review_prompt_prepared_diff(
                "branch",
                "/tmp/out",
                Some("focus"),
                Some("/tmp/out/scoped/professor.json"),
                HASH,
            ),
        ),
        (
            "append_file_scope_if_present",
            p::append_file_scope_if_present(
                "prompt".to_string(),
                "/tmp/out",
                Some("/tmp/out/scoped/general.json"),
            ),
        ),
        (
            "build_triage_review_prompt_local_managed",
            p::build_triage_review_prompt_local_managed("main", "branch", "/tmp/out"),
        ),
        (
            "build_triage_review_prompt_prepared_diff",
            p::build_triage_review_prompt_prepared_diff("branch", "/tmp/out", HASH),
        ),
        (
            "build_questions_prompt_local_managed",
            p::build_questions_prompt_local_managed("/tmp/out"),
        ),
        (
            "build_validate_prompt_prepared_diff/seeded",
            validate_prompt(seeded_bucket()),
        ),
        (
            "build_validate_prompt_prepared_diff/empty",
            validate_prompt(empty_bucket()),
        ),
        (
            "build_validate_accepted_prompt_prepared_diff",
            p::build_validate_accepted_prompt_prepared_diff(
                "/tmp/out",
                HASH,
                &[er_core::accepted_validation::RowToCheck {
                    id: "arena-run-1-f1".to_string(),
                    accepted_at: "t0".to_string(),
                    file: "src/a|b.rs".to_string(),
                    line: Some(3),
                    title: "Kept | piped\nline".to_string(),
                    place: "lost: the line is gone".to_string(),
                }],
                &[er_core::accepted_validation::AcceptedOutcome {
                    id: "arena-run-1-f1".to_string(),
                    accepted_at: "t0".to_string(),
                    file: "src/a|b.rs".to_string(),
                    diff_hash: "older".to_string(),
                    checked_at: String::new(),
                    confidence_at: None,
                    result: er_core::validation::ValidationResult::Persists,
                    patch: er_core::accepted_validation::AcceptedPatch {
                        description: Some("Corrected".to_string()),
                        confidence: Some(er_core::review::Confidence::Tentative),
                        ..Default::default()
                    },
                    anchor: None,
                }],
            ),
        ),
        (
            "build_validate_github_comments_prompt_prepared_diff",
            p::build_validate_github_comments_prompt_prepared_diff("/tmp/out", HASH),
        ),
        (
            "build_summary_prompt_local_managed",
            p::build_summary_prompt_local_managed("/tmp/out"),
        ),
        (
            "build_summary_prompt_remote",
            p::build_summary_prompt_remote("/tmp/out"),
        ),
        (
            "build_questions_prompt_remote",
            p::build_questions_prompt_remote("/tmp/out"),
        ),
        (
            "build_notes_prompt_local_managed",
            p::build_notes_prompt_local_managed("/tmp/out"),
        ),
        (
            "build_notes_prompt_remote",
            p::build_notes_prompt_remote("/tmp/out"),
        ),
        (
            "build_arena_round1_prompt",
            p::build_arena_round1_prompt("/tmp/diff.patch", "reviewer-a"),
        ),
        (
            "build_arena_round1_prompt_agent/general",
            p::build_arena_round1_prompt_agent(
                "/tmp/diff.patch",
                "reviewer-a",
                Some("general"),
                Some("skip vendor/"),
            ),
        ),
        (
            "build_arena_round1_prompt_agent/security",
            p::build_arena_round1_prompt_agent(
                "/tmp/diff.patch",
                "reviewer-b",
                Some("security"),
                None,
            ),
        ),
        (
            "build_arena_round1_prompt_agent/professor",
            p::build_arena_round1_prompt_agent(
                "/tmp/diff.patch",
                "reviewer-c",
                Some("professor"),
                None,
            ),
        ),
        (
            "build_arena_round1_prompt_agent/none",
            p::build_arena_round1_prompt_agent("/tmp/diff.patch", "reviewer-d", None, None),
        ),
        (
            "build_arena_round2_prompt",
            p::build_arena_round2_prompt("/tmp/diff.patch", "reviewer-a", 2, "[{\"id\":1}]"),
        ),
        (
            "build_arena_round3_prompt",
            p::build_arena_round3_prompt("{\"f\":[]}", "@@ -1 +1 @@", Some("skip vendor/")),
        ),
        (
            "build_arena_round3_prompt/none",
            p::build_arena_round3_prompt("{}", "", None),
        ),
        (
            "review_flow_triage_prompt with memory",
            p::review_flow_triage_prompt(
                "branch",
                "/tmp/out",
                HASH,
                p::RepoSections {
                    memory: memory().as_deref(),
                    knowledge: None,
                    parts: None,
                },
                None,
            ),
        ),
        (
            "review_flow_triage_prompt with memory and knowledge",
            p::review_flow_triage_prompt(
                "branch",
                "/tmp/out",
                HASH,
                p::RepoSections {
                    memory: memory().as_deref(),
                    knowledge: knowledge().as_deref(),
                    parts: None,
                },
                None,
            ),
        ),
        (
            "review_flow_finder_prompt security with knowledge",
            p::review_flow_finder_prompt(&p::FinderPromptInputs {
                lens: "security",
                scope: "branch",
                er_dir: "/tmp/out",
                base_branch: "main",
                branch_ref: "feat",
                diff_hash: HASH,
                reviewed_ref_note: None,
                context: p::RepoSections {
                    memory: None,
                    knowledge: knowledge().as_deref(),
                    parts: None,
                },
                changes_only: None,
            }),
        ),
        (
            "review_flow_finder_prompt general with memory",
            p::review_flow_finder_prompt(&p::FinderPromptInputs {
                lens: "general",
                scope: "branch",
                er_dir: "/tmp/out",
                base_branch: "main",
                branch_ref: "feat",
                diff_hash: HASH,
                reviewed_ref_note: None,
                context: p::RepoSections {
                    memory: memory().as_deref(),
                    knowledge: None,
                    parts: None,
                },
                changes_only: None,
            }),
        ),
        (
            "review_flow_triage_prompt with a map",
            p::review_flow_triage_prompt(
                "branch",
                "/tmp/out",
                HASH,
                p::RepoSections {
                    memory: memory().as_deref(),
                    knowledge: knowledge().as_deref(),
                    parts: parts().as_deref(),
                },
                None,
            ),
        ),
        (
            "review_flow_finder_prompt general with a map",
            p::review_flow_finder_prompt(&p::FinderPromptInputs {
                lens: "general",
                scope: "branch",
                er_dir: "/tmp/out",
                base_branch: "main",
                branch_ref: "feat",
                diff_hash: HASH,
                reviewed_ref_note: None,
                context: p::RepoSections {
                    memory: None,
                    knowledge: None,
                    parts: parts().as_deref(),
                },
                changes_only: None,
            }),
        ),
    ]
}

fn memory_entry(id: &str, text: &str, source: MemorySource, enabled: bool) -> MemoryEntry {
    MemoryEntry {
        id: id.to_string(),
        text: text.to_string(),
        source,
        origin: MemoryOrigin::User,
        evidence: Vec::new(),
        enabled,
        created_at: "2026-12-01T00:00:00Z".to_string(),
        updated_at: "2026-12-01T00:00:00Z".to_string(),
        edited: false,
        scope: None,
        kind: None,
        proposal: None,
        extra: serde_json::Map::new(),
    }
}

fn memory() -> Option<String> {
    render_memory_section(&[
        memory_entry(
            "s1",
            "Generated files under gen/ are not reviewed.",
            MemorySource::Setup,
            true,
        ),
        memory_entry(
            "l1",
            "Do not report \"Missing timeout\" in src/net.rs: dismissed 3 times as wrong or not worth changing.",
            MemorySource::Learned,
            false,
        ),
        memory_entry(
            "u1",
            "Errors here are logged, never shown to the user.",
            MemorySource::User,
            true,
        ),
    ])
}

fn knowledge() -> Option<String> {
    render_knowledge_section(&[
        PromptDoc {
            id: "doc-posting".to_string(),
            title: "How postings balance".to_string(),
            body: "Every posting in src/ledger/ sums to zero across its lines.".to_string(),
            paths: vec!["src/ledger/post.rs".to_string()],
            out_of_date: false,
        },
        PromptDoc {
            id: "doc-close".to_string(),
            title: "Month-end close".to_string(),
            body: "Closing locks the period; later postings go to the next one.".to_string(),
            paths: vec!["src/ledger/close.rs".to_string()],
            out_of_date: true,
        },
    ])
    .map(|rendered| rendered.section)
}

fn parts() -> Option<String> {
    let facts = ArchFacts::parse(MAP).expect("map fixture");
    let found = parts_for_paths(
        &facts,
        &[
            "src/ledger/post.ts".to_string(),
            "src/invoices/issue.ts".to_string(),
            "docs/notes.md".to_string(),
        ],
    );
    render_parts_section(&found, &facts.commit)
}

fn render() -> String {
    let mut out = String::new();
    for (name, text) in cases() {
        out.push_str("===== ");
        out.push_str(name);
        out.push_str(" =====\n");
        out.push_str(&text);
        out.push('\n');
    }
    out
}

#[test]
fn every_prompt_matches_its_golden() {
    let actual = render();
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(GOLDEN);
    if std::env::var_os("ER_BLESS_PROMPTS").is_some() {
        std::fs::create_dir_all(path.parent().expect("golden dir")).expect("create golden dir");
        std::fs::write(&path, &actual).expect("write golden");
        return;
    }
    let expected = std::fs::read_to_string(&path).expect("read golden");
    if actual != expected {
        let line = actual
            .lines()
            .zip(expected.lines())
            .position(|(a, e)| a != e)
            .unwrap_or_else(|| actual.lines().count().min(expected.lines().count()));
        panic!(
            "prompts differ from {GOLDEN} at line {}\nactual:   {:?}\nexpected: {:?}",
            line + 1,
            actual.lines().nth(line),
            expected.lines().nth(line)
        );
    }
}

#[test]
fn no_rendered_prompt_carries_an_unescaped_brace_pair() {
    let offenders: Vec<String> = cases()
        .into_iter()
        .filter(|(_, text)| {
            text.contains("{{") || text.lines().any(|l| l.trim_start().starts_with("}}"))
        })
        .map(|(name, _)| name.to_string())
        .collect();
    assert!(
        offenders.is_empty(),
        "prompts render doubled braces: {offenders:?}"
    );
}
