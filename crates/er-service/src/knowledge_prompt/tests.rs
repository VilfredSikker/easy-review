use super::*;
use crate::knowledge::NewDoc;
use er_core::knowledge::KnowledgeSource;
use std::fmt::Write as _;
use std::path::Path;
use std::process::Command;

const REMOTE: Option<&str> = Some("northwind/ledger");

#[cfg(test)]
fn git(root: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(["-c", "commit.gpgsign=false"])
        .args(args)
        .current_dir(root)
        .env("GIT_AUTHOR_NAME", "Ledger Dev")
        .env("GIT_AUTHOR_EMAIL", "dev@northwind.test")
        .env("GIT_COMMITTER_NAME", "Ledger Dev")
        .env("GIT_COMMITTER_EMAIL", "dev@northwind.test")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn write_lines(root: &Path, path: &str, word: &str, changed: usize) {
    let mut text = String::new();
    for n in 0..100 {
        let _ = writeln!(text, "{} line {n}", if n < changed { word } else { "post" });
    }
    let full = root.join(path);
    std::fs::create_dir_all(full.parent().unwrap()).unwrap();
    std::fs::write(full, text).unwrap();
}

fn commit_all(root: &Path) -> String {
    git(root, &["add", "-A"]);
    git(root, &["commit", "-q", "-m", "ledger"]);
    git(root, &["rev-parse", "HEAD"])
}

fn raw_diff(paths: &[&str]) -> String {
    let mut raw = String::new();
    for path in paths {
        let _ = write!(
            raw,
            "diff --git a/{path} b/{path}\n--- a/{path}\n+++ b/{path}\n@@ -1 +1 @@\n-old\n+new\n"
        );
    }
    raw
}

fn add_doc(title: &str, routes: &[&str], commit: Option<&str>) -> String {
    let store = ArtifactStore::new(er_store::root::storage_root());
    KnowledgeRepo::new(&store, "northwind", "ledger")
        .create_doc(
            crate::activity::user("knowledge_prompt_test"),
            NewDoc {
                title: title.to_string(),
                body: format!("{title}: how this part works."),
                routes: routes.iter().map(ToString::to_string).collect(),
                part: None,
                follows_part: false,
                source: KnowledgeSource::User,
                commit: commit.map(str::to_string),
            },
        )
        .unwrap()
        .value
}

fn remember(scope: Option<&str>) {
    let store = ArtifactStore::new(er_store::root::storage_root());
    er_store::kinds::memory::update_memory("northwind", "ledger", &store, |held| {
        let entry = er_core::memory::MemoryEntry {
            id: "mem-ledger".to_string(),
            text: "Postings are never edited in place.".to_string(),
            source: er_core::memory::MemorySource::User,
            origin: er_core::memory::MemoryOrigin::User,
            evidence: Vec::new(),
            enabled: true,
            created_at: "2026-12-01T00:00:00Z".to_string(),
            updated_at: "2026-12-01T00:00:00Z".to_string(),
            edited: false,
            scope: scope.map(str::to_string),
            kind: None,
            proposal: None,
            extra: serde_json::Map::new(),
        };
        *held = vec![entry];
    })
    .unwrap();
}

fn reads() -> Vec<ReadTally> {
    let store = ArtifactStore::new(er_store::root::storage_root());
    er_store::kinds::activity::read_journal("northwind", "ledger", &store)
        .unwrap()
        .map(|journal| journal.tallies().cloned().collect())
        .unwrap_or_default()
}

#[test]
fn a_doc_whose_route_matches_the_diff_reaches_the_prompt_and_others_do_not() {
    let root = tempfile::tempdir().unwrap();
    er_store::root::with_test_storage_root(root.path(), || {
        add_doc("Posting", &["src/post/**"], None);
        add_doc("Refunds", &["src/refund/**"], None);
        add_doc("Rules", &["REVIEW.md"], None);
        let context = review_context(
            &er_git::CliGit,
            "",
            REMOTE,
            &raw_diff(&["src/post/entry.rs", "REVIEW.md"]),
        );
        let knowledge = context.knowledge().unwrap();
        assert!(knowledge.contains("> Posting: how this part works."));
        assert!(knowledge.contains("> Covers in this diff: src/post/entry.rs"));
        assert!(!knowledge.contains("Refunds"));
        assert!(!knowledge.contains("Rules"));
        assert!(!knowledge.contains("(may be out of date)"));
        let prompt = context.apply("base prompt".to_string());
        assert!(prompt.starts_with("base prompt\n\n## Repository knowledge\n"));
    });
}

#[test]
fn no_matching_doc_and_no_memory_gives_an_unchanged_prompt_and_records_nothing() {
    let root = tempfile::tempdir().unwrap();
    er_store::root::with_test_storage_root(root.path(), || {
        add_doc("Refunds", &["src/refund/**"], None);
        let context = review_context(
            &er_git::CliGit,
            "",
            REMOTE,
            &raw_diff(&["src/post/entry.rs"]),
        );
        assert_eq!(context.knowledge(), None);
        assert_eq!(context.apply("base".to_string()), "base");
        context.record_reads(Some(7), "review");
        assert!(reads().is_empty());
    });
}

#[test]
fn an_out_of_date_doc_is_labelled_in_the_prompt_and_in_the_read_tally() {
    let storage = tempfile::tempdir().unwrap();
    let repo = tempfile::tempdir().unwrap();
    let root = repo.path();
    git(root, &["init", "-q", "-b", "main"]);
    write_lines(root, "src/post/entry.rs", "post", 0);
    let stamp = commit_all(root);
    write_lines(root, "src/post/entry.rs", "rewritten", 60);
    commit_all(root);
    let path = root.to_str().unwrap();
    er_store::root::with_test_storage_root(storage.path(), || {
        let id = add_doc("Posting", &["src/post/**"], Some(&stamp));
        let context = review_context(
            &er_git::CliGit,
            path,
            REMOTE,
            &raw_diff(&["src/post/entry.rs"]),
        );
        assert!(context
            .knowledge()
            .unwrap()
            .contains(&format!("### Doc 1, id `{id}` (may be out of date)\n")));
        context.record_reads(Some(42), "review_flow");
        let tallies = reads();
        assert_eq!(tallies.len(), 1);
        assert_eq!(tallies[0].docs, [DocRead::new(id, true)]);
        assert_eq!(tallies[0].pr, Some(42));
        assert_eq!(tallies[0].flow, "review_flow");
    });
}

#[test]
fn one_run_records_one_tally_with_the_docs_and_memory_it_was_given() {
    let root = tempfile::tempdir().unwrap();
    er_store::root::with_test_storage_root(root.path(), || {
        let id = add_doc("Posting", &["src/post/**"], None);
        remember(None);
        let context = review_context(
            &er_git::CliGit,
            "",
            REMOTE,
            &raw_diff(&["src/post/entry.rs"]),
        );
        assert!(context.memory().unwrap().contains("never edited in place"));
        context.record_reads(None, "triage");
        let tallies = reads();
        assert_eq!(tallies.len(), 1);
        assert_eq!(tallies[0].docs, [DocRead::new(id, false)]);
        assert_eq!(tallies[0].memory, ["mem-ledger"]);
        let journal_entries = crate::activity::tests::entries(
            &ArtifactStore::new(er_store::root::storage_root()),
            "northwind",
            "ledger",
        );
        assert!(journal_entries
            .iter()
            .all(|entry| entry.change.kind != "reads"));
    });
}

#[test]
fn a_memory_entry_scoped_elsewhere_stays_out_of_the_prompt_and_the_tally() {
    let root = tempfile::tempdir().unwrap();
    er_store::root::with_test_storage_root(root.path(), || {
        remember(Some("src/refund"));
        let context = review_context(
            &er_git::CliGit,
            "",
            REMOTE,
            &raw_diff(&["src/post/entry.rs"]),
        );
        assert_eq!(context.memory(), None);
        context.record_reads(None, "triage");
        assert!(reads().is_empty());
        let inside = review_context(
            &er_git::CliGit,
            "",
            REMOTE,
            &raw_diff(&["src/refund/mod.rs"]),
        );
        assert!(inside.memory().is_some());
    });
}

#[test]
fn the_doc_cap_holds_through_the_service() {
    let root = tempfile::tempdir().unwrap();
    er_store::root::with_test_storage_root(root.path(), || {
        let limit = er_core::knowledge::prompt::KNOWLEDGE_PROMPT_MAX_DOCS;
        let paths: Vec<String> = (0..limit + 3).map(|n| format!("src/p{n}/a.rs")).collect();
        for (n, path) in paths.iter().enumerate() {
            add_doc(&format!("Part {n}"), &[path.as_str()], None);
        }
        let refs: Vec<&str> = paths.iter().map(String::as_str).collect();
        let context = review_context(&er_git::CliGit, "", REMOTE, &raw_diff(&refs));
        let knowledge = context.knowledge().unwrap();
        assert_eq!(
            knowledge.matches("<<<ER_KNOWLEDGE_BEGIN>>>").count() - 1,
            limit
        );
        assert!(knowledge.ends_with("3 more matching docs were left out to keep the prompt short."));
    });
}

const MAP: &str = include_str!("../../../er-core/src/arch/fixtures/declared.er-arch.json");

fn map_repo() {
    let store = ArtifactStore::new(er_store::root::storage_root());
    crate::arch::import_arch(&store, "northwind/ledger", MAP).unwrap();
}

fn add_long_doc(title: &str, routes: &[&str]) {
    let store = ArtifactStore::new(er_store::root::storage_root());
    KnowledgeRepo::new(&store, "northwind", "ledger")
        .create_doc(
            crate::activity::user("knowledge_prompt_test"),
            NewDoc {
                title: title.to_string(),
                body: "p".repeat(3700),
                routes: routes.iter().map(ToString::to_string).collect(),
                part: None,
                follows_part: false,
                source: KnowledgeSource::User,
                commit: None,
            },
        )
        .unwrap();
}

#[test]
fn a_repo_with_no_map_gives_no_parts_section() {
    let root = tempfile::tempdir().unwrap();
    er_store::root::with_test_storage_root(root.path(), || {
        let context = review_context(
            &er_git::CliGit,
            "",
            REMOTE,
            &raw_diff(&["src/ledger/post.ts"]),
        );
        assert_eq!(context.parts(), None);
        assert_eq!(context.apply("base".to_string()), "base");
    });
}

#[test]
fn a_mapped_repo_gives_the_parts_the_diff_touches_between_memory_and_knowledge() {
    let root = tempfile::tempdir().unwrap();
    er_store::root::with_test_storage_root(root.path(), || {
        map_repo();
        remember(None);
        add_doc("Posting", &["src/ledger/**"], None);
        let context = review_context(
            &er_git::CliGit,
            "",
            REMOTE,
            &raw_diff(&["src/ledger/post.ts", "src/web/main.ts"]),
        );
        let parts = context.parts().unwrap();
        assert!(parts.starts_with("## Parts this change touches, and the parts that import them\n"));
        assert!(parts.contains("- `ledger` (layer Service): `src/ledger/post.ts`"));
        assert!(parts.contains("- `web` (layer Front): `src/web/main.ts`"));
        assert!(parts.contains("Importing parts:\n"));
        let prompt = context.apply("base".to_string());
        let memory = prompt.find("## Repository memory").unwrap();
        let map = prompt.find("## Parts this change touches").unwrap();
        let knowledge = prompt.find("## Repository knowledge").unwrap();
        assert!(memory < map && map < knowledge, "{prompt}");
    });
}

#[test]
fn a_diff_outside_every_part_gives_no_parts_section() {
    let root = tempfile::tempdir().unwrap();
    er_store::root::with_test_storage_root(root.path(), || {
        map_repo();
        let context = review_context(&er_git::CliGit, "", REMOTE, &raw_diff(&["docs/notes.md"]));
        assert_eq!(context.parts(), None);
    });
}

#[test]
fn the_parts_section_comes_out_of_the_knowledge_byte_budget() {
    let root = tempfile::tempdir().unwrap();
    er_store::root::with_test_storage_root(root.path(), || {
        for (title, route) in [
            ("Invoices", "src/invoices/**"),
            ("Postings", "src/ledger/**"),
            ("Pages", "src/web/**"),
        ] {
            add_long_doc(title, &[route]);
        }
        let diff = raw_diff(&[
            "src/invoices/issue.ts",
            "src/ledger/post.ts",
            "src/web/main.ts",
        ]);
        let docs_in = |context: &ReviewContext| {
            context
                .knowledge()
                .unwrap()
                .matches("\n<<<ER_KNOWLEDGE_BEGIN>>>\n")
                .count()
        };
        let unmapped = review_context(&er_git::CliGit, "", REMOTE, &diff);
        assert_eq!(docs_in(&unmapped), 3);
        map_repo();
        let mapped = review_context(&er_git::CliGit, "", REMOTE, &diff);
        assert_eq!(docs_in(&mapped), 2);
        assert!(mapped
            .knowledge()
            .unwrap()
            .contains("1 more matching doc was left out"));
    });
}
