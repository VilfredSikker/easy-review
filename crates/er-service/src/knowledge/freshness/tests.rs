use super::*;
use er_core::knowledge::freshness::{FreshnessState, UnknownReason};
use er_core::knowledge::KnowledgeSource;
use er_git::{CliGit, FakeGit, NumStat, TreeFile};
use std::fmt::Write as _;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

const MISSING: &str = "0123456789abcdef0123456789abcdef01234567";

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

fn write(root: &Path, path: &str, text: &str) {
    let full = root.join(path);
    std::fs::create_dir_all(full.parent().unwrap()).unwrap();
    std::fs::write(full, text).unwrap();
}

fn numbered(prefix: &str, count: usize) -> String {
    let mut text = String::new();
    for n in 0..count {
        let _ = writeln!(text, "{prefix} line {n}");
    }
    text
}

fn commit_all(root: &Path, message: &str) -> String {
    git(root, &["add", "-A"]);
    git(root, &["commit", "-q", "-m", message]);
    git(root, &["rev-parse", "HEAD"])
}

fn ledger() -> (tempfile::TempDir, String) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    git(root, &["init", "-q", "-b", "main"]);
    write(root, "src/post/entry.rs", &numbered("post", 100));
    write(root, "src/refund/mod.rs", &numbered("refund", 300));
    let stamp = commit_all(root, "base");
    (dir, stamp)
}

fn doc(routes: &[&str], commit: &str) -> KnowledgeDoc {
    KnowledgeDoc {
        id: "posting".to_string(),
        title: "Posting entries".to_string(),
        body: "Entries post through `ledger::post`.".to_string(),
        routes: routes.iter().map(ToString::to_string).collect(),
        part: None,
        commit: Some(commit.to_string()),
        checked_at: "2026-12-01T00:00:00Z".to_string(),
        source: KnowledgeSource::User,
        edited: false,
        follows_part: false,
        extra: serde_json::Map::new(),
    }
}

fn rewrite(root: &Path, lines: usize) {
    let mut text = String::new();
    for n in 0..100 {
        let word = if n < lines { "rewritten" } else { "post" };
        let _ = writeln!(text, "{word} line {n}");
    }
    write(root, "src/post/entry.rs", &text);
}

#[test]
fn the_fixture_doc_goes_out_of_date_after_a_41_percent_rewrite() {
    let (dir, stamp) = ledger();
    let root = dir.path();
    let path = root.to_str().unwrap();
    let posting = doc(&["src/post/**"], &stamp);
    let mut cache = FreshnessCache::new();
    let at_stamp = cache
        .doc_freshness(&CliGit, path, &stamp, 0, &posting, 40)
        .unwrap();
    assert_eq!(at_stamp.state, FreshnessState::Current);

    rewrite(root, 39);
    let aging_head = commit_all(root, "rewrite 39%");
    let aging = cache
        .doc_freshness(&CliGit, path, &aging_head, 0, &posting, 40)
        .unwrap();
    assert_eq!(
        (aging.state, aging.changed_pct),
        (FreshnessState::Aging, 39)
    );

    rewrite(root, 41);
    let head = commit_all(root, "rewrite 41%");
    let got = cache
        .doc_freshness(&CliGit, path, &head, 1, &posting, 40)
        .unwrap();
    assert_eq!(
        (got.state, got.changed_pct),
        (FreshnessState::OutOfDate, 41)
    );
    assert_eq!(got.routed_lines, 100);
    assert_eq!(got.most_changed[0].path, "src/post/entry.rs");
}

#[test]
fn an_added_file_in_a_temp_repo_counts_whole() {
    let (dir, stamp) = ledger();
    let root = dir.path();
    write(root, "src/post/reversal.rs", &numbered("reversal", 100));
    let head = commit_all(root, "add reversals");
    let got = FreshnessCache::new()
        .doc_freshness(
            &CliGit,
            root.to_str().unwrap(),
            &head,
            0,
            &doc(&["src/post/**"], &stamp),
            30,
        )
        .unwrap();
    assert_eq!(got.new_files, vec!["src/post/reversal.rs".to_string()]);
    assert_eq!((got.changed_lines, got.routed_lines), (100, 200));
    assert_eq!(got.state, FreshnessState::OutOfDate);
}

#[test]
fn a_stamp_git_does_not_know_is_unknown() {
    let (dir, stamp) = ledger();
    let got = FreshnessCache::new()
        .doc_freshness(
            &CliGit,
            dir.path().to_str().unwrap(),
            &stamp,
            0,
            &doc(&["src/post/**"], MISSING),
            30,
        )
        .unwrap();
    assert_eq!(
        got.state,
        FreshnessState::Unknown(UnknownReason::CommitMissing)
    );
}

fn scripted() -> FakeGit {
    FakeGit::default()
        .with_rev_parse_verify(Ok(Some(MISSING.to_string())))
        .with_diff_numstat(Ok(vec![NumStat {
            path: "src/post/entry.rs".to_string(),
            old_path: None,
            added: 10,
            removed: 2,
            binary: false,
        }]))
        .with_paths_present_at(Ok(Vec::new()))
        .with_regular_files_at(Ok(vec![TreeFile {
            path: "src/post/entry.rs".to_string(),
            size: 900,
        }]))
        .with_line_counts_at(Ok(HashMap::from([("src/post/entry.rs".to_string(), 100)])))
}

fn numstat_calls(git: &FakeGit) -> usize {
    git.calls()
        .iter()
        .filter(|call| call.starts_with("diff_numstat"))
        .count()
}

const HEAD: &str = "89abcdef0123456789abcdef0123456789abcdef";
const STAMP: &str = "fedcba9876543210fedcba9876543210fedcba98";

#[test]
fn the_cache_holds_until_the_generation_moves() {
    let git = scripted();
    let posting = doc(&["src/post/**"], STAMP);
    let mut cache = FreshnessCache::new();
    let first = cache
        .doc_freshness(&git, "/repos/ledger", HEAD, 3, &posting, 30)
        .unwrap();
    let again = cache
        .doc_freshness(&git, "/repos/ledger", HEAD, 3, &posting, 30)
        .unwrap();
    assert_eq!(first, again);
    assert_eq!(numstat_calls(&git), 1);

    let mut wider = posting.clone();
    wider.routes.push("src/refund/**".to_string());
    cache
        .doc_freshness(&git, "/repos/ledger", HEAD, 3, &wider, 30)
        .unwrap();
    assert_eq!(numstat_calls(&git), 1, "one diff serves every doc");
    assert_eq!(cache.len(), 2);

    cache
        .doc_freshness(&git, "/repos/ledger", HEAD, 4, &posting, 30)
        .unwrap();
    assert_eq!(numstat_calls(&git), 2, "a new generation recomputes");
    assert_eq!(cache.len(), 1);
}

#[test]
fn a_doc_with_no_stamp_asks_git_nothing() {
    let git = FakeGit::default();
    let mut unstamped = doc(&["src/post/**"], STAMP);
    unstamped.commit = None;
    let got = FreshnessCache::new()
        .doc_freshness(&git, "/repos/ledger", HEAD, 0, &unstamped, 30)
        .unwrap();
    assert_eq!(got.state, FreshnessState::Unknown(UnknownReason::NoStamp));
    assert!(git.calls().is_empty());
}

#[test]
fn review_md_and_instruction_files_are_whole_repo_docs() {
    let (dir, _) = ledger();
    let root = dir.path();
    write(root, "REVIEW.md", "Check posting balances.");
    write(root, "CLAUDE.md", "Ledger rules.");
    commit_all(root, "instructions");
    let store_dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(store_dir.path());
    let source = ProfileSource {
        repo_root: root.to_str().unwrap(),
        rev: "main",
        owner: "northwind",
        repo: "ledger",
    };
    let states = |store: &ArtifactStore| -> Vec<(String, FreshnessState)> {
        instruction_docs(&CliGit, store, &source)
            .unwrap()
            .into_iter()
            .map(|doc| (doc.path, doc.state))
            .collect()
    };
    let not_set_up = FreshnessState::Unknown(UnknownReason::NotSetUp);
    assert_eq!(
        states(&store),
        vec![
            ("CLAUDE.md".to_string(), not_set_up),
            ("REVIEW.md".to_string(), not_set_up),
        ]
    );
    crate::repo_profile::scan_and_store_repo_profile(&CliGit, &store, &source).unwrap();
    write(root, "CLAUDE.md", "Ledger rules, revised.");
    commit_all(root, "revise rules");
    assert_eq!(
        states(&store),
        vec![
            ("CLAUDE.md".to_string(), FreshnessState::OutOfDate),
            ("REVIEW.md".to_string(), FreshnessState::Current),
        ]
    );
}

#[test]
fn two_roots_on_different_generations_keep_their_own_entries() {
    let git = scripted();
    let posting = doc(&["src/post/**"], STAMP);
    let mut cache = FreshnessCache::new();
    for _ in 0..3 {
        cache
            .doc_freshness(&git, "/repos/ledger", HEAD, 3, &posting, 30)
            .unwrap();
        cache
            .doc_freshness(&git, "/repos/billing", HEAD, 5, &posting, 30)
            .unwrap();
    }
    assert_eq!(numstat_calls(&git), 2, "one diff per root");
    assert_eq!(cache.len(), 2);

    cache
        .doc_freshness(&git, "/repos/ledger", HEAD, 4, &posting, 30)
        .unwrap();
    cache
        .doc_freshness(&git, "/repos/billing", HEAD, 5, &posting, 30)
        .unwrap();
    assert_eq!(numstat_calls(&git), 3, "only the moved root recomputes");
}

#[test]
fn a_diff_past_the_byte_limit_is_unknown_not_an_error() {
    let git = scripted().with_diff_numstat(Err(GitError::Spawn {
        context: "Failed to run git diff --numstat".to_string(),
        source: std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "command output exceeds byte limit",
        ),
    }));
    let got = FreshnessCache::new()
        .doc_freshness(
            &git,
            "/repos/ledger",
            HEAD,
            0,
            &doc(&["src/post/**"], STAMP),
            30,
        )
        .unwrap();
    assert_eq!(got.state, FreshnessState::Unknown(UnknownReason::TooLarge));
}

#[test]
fn moving_routed_files_out_counts_them_as_gone() {
    let (dir, _) = ledger();
    let root = dir.path();
    write(root, "src/post/journal.rs", &numbered("journal", 100));
    let stamp = commit_all(root, "journal");
    std::fs::create_dir_all(root.join("src/posting")).unwrap();
    git(
        root,
        &["mv", "src/post/journal.rs", "src/posting/journal.rs"],
    );
    let head = commit_all(root, "move journal out");
    let got = FreshnessCache::new()
        .doc_freshness(
            &CliGit,
            root.to_str().unwrap(),
            &head,
            0,
            &doc(&["src/post/**"], &stamp),
            40,
        )
        .unwrap();
    assert_eq!((got.changed_lines, got.routed_lines), (100, 100));
    assert_eq!(got.state, FreshnessState::OutOfDate);
}

#[test]
fn a_recheck_on_this_repo_after_the_generation_moves_is_fast() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap();
    let path = root.to_str().unwrap();
    let Ok(head) = CliGit.rev_parse_commit(path, "HEAD") else {
        return;
    };
    let head = head.trim().to_string();
    let stamp = CliGit
        .rev_parse_verify(path, "HEAD~20^{commit}")
        .ok()
        .flatten()
        .unwrap_or_else(|| head.clone());
    let docs = [
        doc(&["crates/**"], &stamp),
        doc(&["desktop-ui/src/**"], &stamp),
        doc(&["docs/**", "*.md"], &stamp),
    ];
    let mut cache = FreshnessCache::new();
    let check = |cache: &mut FreshnessCache, generation: u64| {
        let started = Instant::now();
        for held in &docs {
            cache
                .doc_freshness(&CliGit, path, &head, generation, held, 30)
                .unwrap();
        }
        started.elapsed()
    };
    let cold = check(&mut cache, 0);
    let moved = check(&mut cache, 1);
    let budget = if cfg!(debug_assertions) {
        Duration::from_millis(600)
    } else {
        Duration::from_millis(300)
    };
    assert!(
        moved < budget,
        "a recheck after the generation moved took {moved:?} (cold {cold:?})"
    );
}

#[test]
fn commits_since_counts_the_commits_after_the_stamp_and_holds_the_count() {
    let (dir, stamp) = ledger();
    let root = dir.path();
    write(root, "src/post/entry.rs", &numbered("post", 101));
    commit_all(root, "one");
    write(root, "README.md", "ledger\n");
    let head = commit_all(root, "two");
    let root = root.to_str().unwrap();
    let mut cache = FreshnessCache::new();

    assert_eq!(
        cache.commits_since(&CliGit, root, &head, 1, &stamp),
        Some(2)
    );
    assert_eq!(cache.commits_since(&CliGit, root, &head, 1, &head), Some(0));
    assert_eq!(cache.commits_since(&CliGit, root, &head, 1, MISSING), None);
    assert_eq!(cache.commits_since(&CliGit, root, &head, 1, "--all"), None);

    let fake = FakeGit::default();
    assert_eq!(cache.commits_since(&fake, root, &head, 1, &stamp), Some(2));
    assert_eq!(cache.commits_since(&fake, root, &head, 2, &stamp), None);
}
