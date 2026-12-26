use super::*;
use er_agent::job::{JobKind, JobOutput};
use er_agent::jobs::{JobId, JobResult, JobSubmission, JobTicket};
use er_core::activity::{ActivityResult, ActivityTrigger};
use er_core::knowledge::{KnowledgeSource, PendingKind};
use er_git::CliGit;
use er_store::kinds::knowledge::{load_knowledge, update_knowledge};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub(crate) const OWNER: &str = "northwind";
pub(crate) const REPO: &str = "ledger";
pub(crate) const REMOTE: &str = "northwind/ledger";
pub(crate) const DOC: &str = "doc-posting";
const README_DOC: &str = "doc-readme";
const OLD_BODY: &str = "Entries post through `post_entry`.";
const NEW_BODY: &str = "Entries post through `post_journal` first.";

#[cfg(test)]
pub(crate) fn git(root: &Path, args: &[&str]) -> String {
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

pub(crate) struct Ledger {
    _dir: tempfile::TempDir,
    pub(crate) repo: PathBuf,
    pub(crate) storage: PathBuf,
    pub(crate) stamp: String,
    pub(crate) head: String,
}

impl Ledger {
    pub(crate) fn root(&self) -> String {
        self.repo.to_string_lossy().into_owned()
    }

    pub(crate) fn store(&self) -> ArtifactStore {
        ArtifactStore::new(&self.storage)
    }
}

pub(crate) fn ledger() -> Ledger {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join(REPO);
    let storage = dir.path().join("storage");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    write(&repo, "src/ledger/post.rs", &numbered("post", 20));
    write(&repo, "README.md", "The northwind ledger.\n");
    let stamp = commit_all(&repo, "base");
    write(&repo, "src/ledger/post.rs", &numbered("posted", 20));
    write(&repo, "src/other.rs", &numbered("other", 5));
    let head = commit_all(&repo, "post through the journal");
    Ledger {
        _dir: dir,
        repo,
        storage,
        stamp,
        head,
    }
}

fn doc(id: &str, routes: &[&str], commit: &str) -> KnowledgeDoc {
    KnowledgeDoc {
        id: id.to_string(),
        title: "Posting entries".to_string(),
        body: OLD_BODY.to_string(),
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

pub(crate) fn seed_docs(ledger: &Ledger) {
    update_knowledge(OWNER, REPO, &ledger.store(), |artifact| {
        artifact
            .docs
            .push(doc(DOC, &["src/ledger/**"], &ledger.stamp));
        artifact
            .docs
            .push(doc(README_DOC, &["README.md"], &ledger.stamp));
        Ok(())
    })
    .unwrap();
}

pub(crate) struct Agent {
    reply: String,
    calls: Mutex<Vec<BTreeMap<String, String>>>,
}

impl Agent {
    pub(crate) fn replying(body: &str) -> Self {
        let block = serde_json::json!({"body": body, "reason": "Posting goes through the journal"});
        Self::raw(format!(
            "Done.\n{KNOWLEDGE_REFRESH_JSON_BEGIN}\n{block}\n{KNOWLEDGE_REFRESH_JSON_END}\n"
        ))
    }

    fn raw(reply: String) -> Self {
        Self {
            reply,
            calls: Mutex::new(Vec::new()),
        }
    }

    fn calls(&self) -> Vec<BTreeMap<String, String>> {
        self.calls.lock().unwrap().clone()
    }
}

fn staged_files(dir: &Path) -> BTreeMap<String, String> {
    let mut files = BTreeMap::new();
    let mut walk = vec![dir.to_path_buf()];
    while let Some(at) = walk.pop() {
        for entry in std::fs::read_dir(&at).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk.push(path);
            } else {
                let relative = path
                    .strip_prefix(dir)
                    .unwrap()
                    .to_string_lossy()
                    .into_owned();
                files.insert(relative, std::fs::read_to_string(&path).unwrap_or_default());
            }
        }
    }
    files
}

impl JobSink for Agent {
    fn submit(&self, job: JobSubmission) -> JobTicket {
        let JobKind::Other(kind) = &job.spec.kind else {
            panic!("the refresh submitted {:?}", job.spec.kind);
        };
        assert_eq!(kind, KNOWLEDGE_REFRESH_TASK_KIND);
        self.calls
            .lock()
            .unwrap()
            .push(staged_files(Path::new(&job.spec.work_dir)));
        let stdout = format!(
            "{}\n",
            serde_json::json!({"type": "result", "result": self.reply})
        );
        let text = er_agent::decode::decode_final_text(&stdout, job.spec.provider.protocol);
        let (tx, rx) = std::sync::mpsc::channel::<JobResult>();
        let _ = tx.send(Ok(JobOutput {
            text,
            stdout,
            stderr: String::new(),
            status: std::process::ExitStatus::from_raw(0),
        }));
        JobTicket::new(JobId::next(), rx)
    }
}

pub(crate) fn claude_config() -> ErConfig {
    let mut config = ErConfig::default();
    config.ai_hub.providers.clear();
    config.agent.command = "claude".into();
    config.agent.args = vec!["--print".into(), "{prompt}".into()];
    config
}

fn refresh(ledger: &Ledger, agent: &Agent, doc_ids: &[&str]) -> anyhow::Result<RefreshOutcome> {
    er_store::root::with_test_storage_root(&ledger.storage, || {
        let git: Arc<dyn Git> = Arc::new(CliGit);
        let github = er_github::ports::Ports::for_test().github;
        let (log, _lines) = std::sync::mpsc::channel();
        let request = RefreshRequest {
            remote: REMOTE.to_string(),
            root: ledger.root(),
            doc_ids: doc_ids.iter().map(ToString::to_string).collect(),
        };
        refresh_docs(&RefreshRun {
            request: &request,
            git: &git,
            github: &github,
            store: &er_store::layout::store(),
            config: &claude_config(),
            selection: &AiSelection::default(),
            sink: agent,
            handle: AgentRunHandle::new(),
            log: &log,
            run_id: "refresh-1",
            priced: &|_| {},
        })
    })
}

fn knowledge(ledger: &Ledger) -> er_core::knowledge::KnowledgeArtifact {
    load_knowledge(OWNER, REPO, &ledger.store()).unwrap()
}

fn journal(ledger: &Ledger) -> Vec<er_core::activity::ActivityEntry> {
    crate::activity::tests::entries(&ledger.store(), OWNER, REPO)
}

#[test]
fn a_fake_agent_refresh_gives_a_pending_item_not_an_applied_edit() -> anyhow::Result<()> {
    let ledger = ledger();
    seed_docs(&ledger);
    let agent = Agent::replying(NEW_BODY);

    let outcome = refresh(&ledger, &agent, &[DOC])?;

    assert_eq!(outcome.pending.len(), 1, "{outcome:?}");
    assert!(outcome.failed.is_empty());
    let held = knowledge(&ledger);
    let posting = held.doc(DOC).unwrap();
    assert_eq!(posting.body, OLD_BODY, "the refresh applied its edit");
    assert_eq!(posting.commit.as_deref(), Some(ledger.stamp.as_str()));
    assert!(!posting.edited);
    assert_eq!(held.pending.len(), 1);
    let item = &held.pending[0];
    assert_eq!(item.id, outcome.pending[0]);
    assert_eq!(item.kind, PendingKind::Content);
    assert_eq!(item.doc_id.as_deref(), Some(DOC));
    assert_eq!(item.body.as_deref(), Some(NEW_BODY));
    assert_eq!(item.reason, "Posting goes through the journal");
    assert_eq!(item.from.trigger, ProposalTrigger::Refresh);
    assert_eq!(item.from.run.as_deref(), Some("refresh-1"));
    assert!(!item.from.from_contributor);
    let entries = journal(&ledger);
    assert_eq!(entries.len(), 1, "{entries:#?}");
    assert_eq!(entries[0].change.kind, "knowledge_proposed");
    assert_eq!(entries[0].result, ActivityResult::Waiting);
    assert!(matches!(
        &entries[0].trigger,
        ActivityTrigger::User { action } if action == REFRESH_ACTION
    ));
    Ok(())
}

#[test]
fn the_agent_is_given_the_doc_the_routed_diff_since_its_stamp_and_the_routed_files(
) -> anyhow::Result<()> {
    let ledger = ledger();
    seed_docs(&ledger);
    let agent = Agent::replying(NEW_BODY);

    refresh(&ledger, &agent, &[DOC])?;

    let calls = agent.calls();
    assert_eq!(calls.len(), 1);
    let staged = &calls[0];
    assert_eq!(
        staged.get(REFRESH_DOC_FILE).map(String::as_str),
        Some(OLD_BODY)
    );
    let diff = staged
        .get(REFRESH_DIFF_FILE)
        .expect("no routed diff was staged");
    assert!(diff.contains("+posted line 0"), "{diff}");
    assert!(diff.contains("-post line 0"), "{diff}");
    assert!(!diff.contains("src/other.rs"), "{diff}");
    assert!(staged
        .get("src/ledger/post.rs")
        .is_some_and(|text| text.starts_with("posted line 0")));
    assert!(!staged.contains_key("src/other.rs"));
    assert!(!staged.contains_key("README.md"));
    Ok(())
}

#[test]
fn refreshing_out_of_date_docs_takes_only_the_docs_past_the_threshold() -> anyhow::Result<()> {
    let ledger = ledger();
    seed_docs(&ledger);
    let agent = Agent::replying(NEW_BODY);

    let outcome = refresh(&ledger, &agent, &[])?;

    assert_eq!(agent.calls().len(), 1);
    let held = knowledge(&ledger);
    let docs: Vec<Option<&str>> = held
        .pending
        .iter()
        .map(|item| item.doc_id.as_deref())
        .collect();
    assert_eq!(docs, [Some(DOC)]);
    assert_eq!(outcome.pending.len(), 1);
    Ok(())
}

#[test]
fn a_reply_that_keeps_the_doc_as_it_is_queues_nothing() -> anyhow::Result<()> {
    let ledger = ledger();
    seed_docs(&ledger);
    let agent = Agent::replying(OLD_BODY);

    let outcome = refresh(&ledger, &agent, &[DOC])?;

    assert_eq!(outcome.unchanged, [DOC]);
    assert!(knowledge(&ledger).pending.is_empty());
    assert!(journal(&ledger).is_empty());
    Ok(())
}

#[test]
fn a_reply_without_a_block_fails_the_refresh_and_stores_nothing() {
    let ledger = ledger();
    seed_docs(&ledger);
    let agent = Agent::raw("I could not read the files.".to_string());

    let error = refresh(&ledger, &agent, &[DOC]).unwrap_err();

    assert!(
        format!("{error:#}").contains(KNOWLEDGE_REFRESH_JSON_BEGIN),
        "{error:#}"
    );
    assert!(knowledge(&ledger).pending.is_empty());
    assert!(journal(&ledger).is_empty());
}

#[test]
fn with_no_doc_out_of_date_there_is_nothing_to_refresh() {
    let ledger = ledger();
    update_knowledge(OWNER, REPO, &ledger.store(), |artifact| {
        artifact
            .docs
            .push(doc(README_DOC, &["README.md"], &ledger.stamp));
        Ok(())
    })
    .unwrap();
    let agent = Agent::replying(NEW_BODY);

    let error = refresh(&ledger, &agent, &[]).unwrap_err();

    assert!(error.to_string().contains("nothing to refresh"), "{error}");
    assert!(agent.calls().is_empty());
}

#[test]
fn a_refresh_task_runs_as_a_held_agent_and_leaves_its_result_pending() {
    let ledger = ledger();
    seed_docs(&ledger);
    er_store::root::with_process_test_storage_root(&ledger.storage, || {
        let config = Arc::new(claude_config());
        let hooks = TaskHooks {
            ports: er_github::ports::Ports {
                git: Arc::new(CliGit),
                github: Arc::new(er_github::FakeGitHub::default()),
            },
            config: Arc::new(move || Arc::clone(&config)),
            notify: Arc::new(|_, _| {}),
            finished: Arc::new(|_| {}),
        };
        let host = TaskHost::default();
        let agent = Arc::new(Agent::replying(NEW_BODY));
        let request = RefreshRequest {
            remote: REMOTE.to_string(),
            root: ledger.root(),
            doc_ids: vec![DOC.to_string()],
        };

        let id = start_refresh_with(&host, &hooks, request, agent).unwrap();

        let deadline = Instant::now() + Duration::from_secs(30);
        let row = loop {
            let row = host.rows().into_iter().find(|row| row.id == id).unwrap();
            if row.status == "done" || row.status == "failed" {
                break row;
            }
            assert!(
                Instant::now() < deadline,
                "the refresh never finished: {row:?}"
            );
            std::thread::sleep(Duration::from_millis(20));
        };
        assert_eq!(row.kind, KNOWLEDGE_REFRESH_TASK_KIND);
        assert_eq!(row.status, "done", "{row:?}");
        let held = knowledge(&ledger);
        assert_eq!(held.pending.len(), 1);
        assert_eq!(held.pending[0].from.run.as_deref(), Some(id.as_str()));
        assert_eq!(held.doc(DOC).unwrap().body, OLD_BODY);
    });
}

#[test]
fn a_refresh_of_a_doc_that_is_not_there_is_refused_before_a_task_starts() {
    let ledger = ledger();
    seed_docs(&ledger);
    er_store::root::with_process_test_storage_root(&ledger.storage, || {
        let config = Arc::new(claude_config());
        let hooks = TaskHooks {
            ports: er_github::ports::Ports {
                git: Arc::new(CliGit),
                github: Arc::new(er_github::FakeGitHub::default()),
            },
            config: Arc::new(move || Arc::clone(&config)),
            notify: Arc::new(|_, _| {}),
            finished: Arc::new(|_| {}),
        };
        let host = TaskHost::default();
        let request = RefreshRequest {
            remote: REMOTE.to_string(),
            root: ledger.root(),
            doc_ids: vec!["doc-missing".to_string()],
        };

        let error = start_refresh_with(&host, &hooks, request, Arc::new(Agent::replying(NEW_BODY)))
            .unwrap_err();

        assert!(error.message.contains("doc-missing"), "{error:?}");
        assert!(host.rows().is_empty());
    });
}

#[test]
fn only_the_routed_sections_of_a_diff_are_kept() {
    let raw = "diff --git a/src/ledger/post.rs b/src/ledger/post.rs\n--- a/src/ledger/post.rs\n+++ b/src/ledger/post.rs\n@@ -1 +1 @@\n-a\n+b\ndiff --git a/src/other.rs b/src/other.rs\n--- a/src/other.rs\n+++ b/src/other.rs\n@@ -1 +1 @@\n-c\n+d\ndiff --git a/src/ledger/gone.rs b/src/ledger/gone.rs\ndeleted file mode 100644\n--- a/src/ledger/gone.rs\n+++ /dev/null\n@@ -1 +0,0 @@\n-e\n";
    let kept = keep_routed(raw, &RouteSet::new(&["src/ledger/**".to_string()]));
    assert!(kept.contains("+b"));
    assert!(kept.contains("-e"));
    assert!(!kept.contains("src/other.rs"));
}

#[test]
fn the_last_block_of_a_reply_wins_over_an_echoed_example() {
    let reply = format!(
        "{KNOWLEDGE_REFRESH_JSON_BEGIN}\n{{\"body\": \"example\"}}\n{KNOWLEDGE_REFRESH_JSON_END}\nThen:\n{KNOWLEDGE_REFRESH_JSON_BEGIN}\n{{\"body\": \"real\", \"reason\": \"first\\nsecond\"}}\n{KNOWLEDGE_REFRESH_JSON_END}"
    );
    let drafted = parse_refresh_reply(&reply).unwrap();
    assert_eq!(drafted.body, "real");
    assert_eq!(drafted.reason, "first");
    assert!(parse_refresh_reply("no block").is_err());
}
