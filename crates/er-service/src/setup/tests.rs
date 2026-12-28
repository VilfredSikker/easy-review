use super::*;
use er_agent::job::{JobKind, JobOutput};
use er_agent::jobs::{JobId, JobResult, JobSubmission, JobTicket};
use er_core::memory::{MemoryEntry, MemoryOrigin};
use er_core::repo_profile::content_hash;
use er_core::risk_rules::{IMPORTANCE_JSON_BEGIN, IMPORTANCE_JSON_END};
use er_core::setup_digest::{setup_entry_id, SETUP_DIGEST_JSON_BEGIN, SETUP_DIGEST_JSON_END};
use er_git::CliGit;
use er_store::kinds::memory::load_memory;
use er_store::kinds::memory::update_memory;
use er_store::kinds::repo_profile::load_repo_profile;
use std::collections::BTreeMap;
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

pub(super) const OWNER: &str = "acme";
pub(super) const REPO: &str = "widgets";

pub(super) struct Agent {
    pub(super) digest: Mutex<serde_json::Value>,
    pub(super) importance: Mutex<Option<serde_json::Value>>,
    pub(super) replies: Mutex<String>,
    pub(super) replies_prompt: Mutex<Option<String>>,
    kinds: Mutex<Vec<String>>,
    staged: Mutex<BTreeMap<String, String>>,
}

impl Agent {
    pub(super) fn new(entries: serde_json::Value) -> Self {
        Self {
            digest: Mutex::new(entries),
            importance: Mutex::new(Some(serde_json::json!({
                "repo": REPO,
                "default": "ai",
                "rules": {"docs/**": {"tier": "low", "label": "Docs"}},
                "report": "ranked",
            }))),
            replies: Mutex::new(String::new()),
            replies_prompt: Mutex::new(None),
            kinds: Mutex::new(Vec::new()),
            staged: Mutex::new(BTreeMap::new()),
        }
    }

    fn reply(&self, spec: &er_agent::job::JobSpec) -> String {
        let JobKind::Other(kind) = &spec.kind else {
            panic!("setup submitted {:?}", spec.kind);
        };
        self.kinds.lock().unwrap().push(kind.clone());
        if kind == prompts::SETUP_DIGEST_TASK_KIND {
            for path in ["CLAUDE.md", "docs/adr/0001-why.md"] {
                let text = std::fs::read_to_string(Path::new(&spec.work_dir).join(path))
                    .unwrap_or_default();
                self.staged.lock().unwrap().insert(path.to_string(), text);
            }
            let body = self.digest.lock().unwrap().clone();
            return format!("{SETUP_DIGEST_JSON_BEGIN}\n{body}\n{SETUP_DIGEST_JSON_END}");
        }
        if kind == er_agent::feedback_condense_prompt::FEEDBACK_CONDENSE_TASK_KIND {
            *self.replies_prompt.lock().unwrap() = Some(spec.prompt.clone());
            return self.replies.lock().unwrap().clone();
        }
        match self.importance.lock().unwrap().clone() {
            Some(table) => format!("{IMPORTANCE_JSON_BEGIN}\n{table}\n{IMPORTANCE_JSON_END}"),
            None => "I could not rank the tree.".to_string(),
        }
    }

    pub(super) fn kinds(&self) -> Vec<String> {
        self.kinds.lock().unwrap().clone()
    }
}

impl JobSink for Agent {
    fn submit(&self, job: JobSubmission) -> JobTicket {
        let reply = self.reply(&job.spec);
        let stdout = format!(
            "{}\n",
            serde_json::json!({"type": "result", "result": reply})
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

fn entry(file: &str, key: &str, text: &str) -> serde_json::Value {
    serde_json::json!({"file": file, "rule_key": key, "text": text})
}

pub(super) fn two_rules(suffix: &str) -> serde_json::Value {
    serde_json::json!({"entries": [
        entry("CLAUDE.md", "no-comments", &format!("Flag new code comments{suffix}.")),
        entry("docs/adr/0001-why.md", "why", &format!("Reasons go in ADRs{suffix}.")),
        entry("README.md", "not-an-instruction-file", "Dropped."),
    ]})
}

#[cfg(test)]
pub(super) fn git(root: &Path, args: &[&str]) {
    let out = Command::new("git")
        .args(["-c", "commit.gpgsign=false"])
        .args(args)
        .current_dir(root)
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@t")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@t")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

pub(super) fn write(root: &Path, path: &str, text: &str) {
    let full = root.join(path);
    std::fs::create_dir_all(full.parent().unwrap()).unwrap();
    std::fs::write(full, text).unwrap();
}

pub(super) struct Fixture {
    _dir: tempfile::TempDir,
    pub(super) repo: PathBuf,
    pub(super) storage: PathBuf,
    pub(super) request: SetupRequest,
}

pub(super) fn fixture() -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join(REPO);
    let storage = dir.path().join("storage");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    write(&repo, "Cargo.toml", "[package]\nname = \"widgets\"\n");
    write(&repo, "CLAUDE.md", "committed rules");
    write(&repo, "docs/adr/0001-why.md", "because");
    write(&repo, "README.md", "readme");
    git(&repo, &["add", "-A"]);
    git(&repo, &["commit", "-q", "-m", "base"]);
    write(&repo, "CLAUDE.md", "an edit in the working tree");
    let request = SetupRequest {
        repo_root: repo.to_string_lossy().into_owned(),
        default_branch: "main".into(),
        owner: OWNER.into(),
        repo: REPO.into(),
        er_dir: storage.join("bucket").to_string_lossy().into_owned(),
    };
    Fixture {
        _dir: dir,
        repo,
        storage,
        request,
    }
}

pub(super) fn claude_config() -> ErConfig {
    let mut config = ErConfig::default();
    config.ai_hub.providers.clear();
    config.agent.command = "claude".into();
    config.agent.args = vec!["--print".into(), "{prompt}".into()];
    config.repo_setup.github_feedback = false;
    config
}

fn setup(fixture: &Fixture, agent: &Agent) -> anyhow::Result<SetupOutcome> {
    setup_with(fixture, agent, &claude_config())
}

pub(super) fn setup_with(
    fixture: &Fixture,
    agent: &Agent,
    config: &ErConfig,
) -> anyhow::Result<SetupOutcome> {
    setup_on(fixture, agent, config, &no_map())
}

pub(super) fn setup_on(
    fixture: &Fixture,
    agent: &Agent,
    config: &ErConfig,
    arch: &crate::arch::ArchRunner,
) -> anyhow::Result<SetupOutcome> {
    er_store::root::with_test_storage_root(&fixture.storage, || {
        let git: Arc<dyn Git> = Arc::new(CliGit);
        let github = er_github::ports::Ports::for_test().github;
        let (log, _lines) = std::sync::mpsc::channel();
        run_setup(&SetupRun {
            priced: &|_| {},
            request: &fixture.request,
            git: &git,
            github: &github,
            store: &er_store::layout::store(),
            arch,
            config,
            selection: &AiSelection::default(),
            sink: agent,
            handle: AgentRunHandle::new(),
            log: &log,
            feedback: FeedbackChoice::Config,
            github_left: &|| None,
        })
    })
}

pub(super) fn no_map() -> crate::arch::ArchRunner {
    crate::arch::ArchRunner::on_path(std::env::temp_dir(), std::ffi::OsString::new())
}

pub(super) fn memory(fixture: &Fixture) -> Vec<MemoryEntry> {
    let store = ArtifactStore::new(&fixture.storage);
    load_memory(OWNER, REPO, &store)
        .map(|memory| memory.entries)
        .unwrap_or_default()
}

fn mtimes(root: &Path) -> BTreeMap<PathBuf, SystemTime> {
    let mut out = BTreeMap::new();
    let mut dirs = vec![root.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        let Ok(read) = std::fs::read_dir(&dir) else {
            continue;
        };
        for item in read {
            let path = item.unwrap().path();
            if path.is_dir() {
                dirs.push(path);
            } else {
                let modified = std::fs::metadata(&path).unwrap().modified().unwrap();
                out.insert(path, modified);
            }
        }
    }
    out
}

fn setup_entry<'a>(entries: &'a [MemoryEntry], key: &str) -> &'a MemoryEntry {
    entries
        .iter()
        .find(|entry| matches!(&entry.origin, MemoryOrigin::Setup { rule_key, .. } if rule_key == key))
        .unwrap_or_else(|| panic!("no setup entry {key} in {entries:#?}"))
}

#[test]
fn setup_on_a_fresh_repo_writes_a_profile_risk_rules_and_seed_memory() -> anyhow::Result<()> {
    let fixture = fixture();
    let agent = Agent::new(two_rules(""));

    let outcome = setup(&fixture, &agent)?;

    let SetupOutcome::Written(writes) = outcome else {
        panic!("setup wrote nothing: {outcome:?}");
    };
    assert_eq!(
        (
            writes.entries,
            writes.dropped,
            writes.memory,
            writes.profile
        ),
        (2, 1, true, true)
    );
    assert_eq!(
        agent.kinds(),
        [
            prompts::SETUP_DIGEST_TASK_KIND,
            prompts::IMPORTANCE_TASK_KIND
        ]
    );
    assert_eq!(
        agent.staged.lock().unwrap()["CLAUDE.md"],
        "committed rules",
        "the digest read the working tree, not the default branch"
    );
    let store = ArtifactStore::new(&fixture.storage);
    let profile = load_repo_profile(OWNER, REPO, &store).expect("no profile was written");
    let claude_hash = content_hash(b"committed rules");
    assert!(profile
        .instruction_files
        .iter()
        .any(|file| file.path == "CLAUDE.md" && file.hash == claude_hash));
    let rules = er_store::kinds::risk_rules::load_risk_rules_artifact(REPO, &store)
        .expect("no risk rules were written");
    assert_eq!(rules.table.rules["docs/**"].tier, "low");
    let entries = memory(&fixture);
    assert_eq!(entries.len(), 2, "{entries:#?}");
    let held = setup_entry(&entries, "no-comments");
    assert_eq!(held.id, setup_entry_id("CLAUDE.md", "no-comments"));
    assert_eq!(held.source, MemorySource::Setup);
    assert!(held.enabled);
    assert_eq!(
        held.origin,
        MemoryOrigin::Setup {
            file: "CLAUDE.md".into(),
            hash: claude_hash,
            rule_key: "no-comments".into(),
        }
    );
    let adr = setup_entry(&entries, "why");
    assert!(
        matches!(&adr.origin, MemoryOrigin::Setup { file, hash, .. } if file == "docs/adr/0001-why.md" && *hash == content_hash(b"because"))
    );
    Ok(())
}

#[test]
fn a_second_run_with_nothing_changed_writes_nothing() -> anyhow::Result<()> {
    let fixture = fixture();
    let agent = Agent::new(two_rules(""));
    setup(&fixture, &agent)?;
    let before = mtimes(&fixture.storage);
    assert!(before.len() >= 3, "{before:#?}");
    *agent.digest.lock().unwrap() = two_rules(" on a second read");
    std::thread::sleep(Duration::from_millis(50));
    write(
        &fixture.repo,
        "AGENTS.md",
        "untracked, so not an instruction file yet",
    );

    let outcome = setup(&fixture, &agent)?;

    assert_eq!(outcome, SetupOutcome::Unchanged);
    assert_eq!(agent.kinds().len(), 2, "a second run spent agent jobs");
    assert_eq!(mtimes(&fixture.storage), before);
    Ok(())
}

#[test]
fn user_edited_and_user_owned_entries_survive_a_rerun() -> anyhow::Result<()> {
    let fixture = fixture();
    let agent = Agent::new(two_rules(""));
    setup(&fixture, &agent)?;
    let store = ArtifactStore::new(&fixture.storage);
    let user = MemoryEntry {
        id: "user-1".into(),
        text: "A person's own rule.".into(),
        source: MemorySource::User,
        origin: MemoryOrigin::User,
        evidence: Vec::new(),
        enabled: true,
        created_at: "2026-12-01T00:00:00Z".into(),
        updated_at: "2026-12-01T00:00:00Z".into(),
        edited: false,
        scope: None,
        kind: None,
        proposal: None,
        extra: serde_json::Map::new(),
    };
    update_memory(OWNER, REPO, &store, |entries| {
        for entry in entries.iter_mut() {
            if entry.id == setup_entry_id("CLAUDE.md", "no-comments") {
                entry.text = "The person rewrote this rule.".into();
                entry.edited = true;
            } else {
                entry.enabled = false;
            }
        }
        entries.push(user.clone());
    })?;
    write(&fixture.repo, "CLAUDE.md", "changed rules");
    write(&fixture.repo, "docs/adr/0001-why.md", "because, again");
    git(&fixture.repo, &["commit", "-q", "-am", "rules"]);
    *agent.digest.lock().unwrap() = two_rules(" as reread");

    let outcome = setup(&fixture, &agent)?;

    assert!(matches!(outcome, SetupOutcome::Written(_)), "{outcome:?}");
    let entries = memory(&fixture);
    assert_eq!(entries.len(), 3, "{entries:#?}");
    let edited = setup_entry(&entries, "no-comments");
    assert_eq!(edited.text, "The person rewrote this rule.");
    assert!(
        matches!(&edited.origin, MemoryOrigin::Setup { hash, .. } if *hash == content_hash(b"committed rules")),
        "a re-run touched an edited entry"
    );
    let disabled = setup_entry(&entries, "why");
    assert_eq!(disabled.text, "Reasons go in ADRs as reread.");
    assert!(
        !disabled.enabled,
        "a re-run turned a disabled entry back on"
    );
    assert!(entries.contains(&user), "a re-run touched a user entry");
    Ok(())
}

#[test]
fn a_rule_the_new_digest_no_longer_gives_is_gone() -> anyhow::Result<()> {
    let fixture = fixture();
    let agent = Agent::new(two_rules(""));
    setup(&fixture, &agent)?;
    write(&fixture.repo, "docs/adr/0001-why.md", "rewritten");
    git(&fixture.repo, &["commit", "-q", "-am", "adr"]);
    *agent.digest.lock().unwrap() = serde_json::json!({"entries": [
        entry("CLAUDE.md", "no-comments", "Flag new code comments."),
    ]});

    setup(&fixture, &agent)?;

    let entries = memory(&fixture);
    assert_eq!(entries.len(), 1, "{entries:#?}");
    assert_eq!(entries[0].id, setup_entry_id("CLAUDE.md", "no-comments"));
    Ok(())
}

#[test]
fn a_refused_digest_or_a_failed_importance_writes_nothing() -> anyhow::Result<()> {
    for broken in ["digest", "importance"] {
        let fixture = fixture();
        let agent = Agent::new(two_rules(""));
        if broken == "digest" {
            *agent.digest.lock().unwrap() = serde_json::json!({"entries": [
                entry("README.md", "not-an-instruction-file", "Dropped."),
            ]});
        } else {
            *agent.importance.lock().unwrap() = None;
        }

        let error = setup(&fixture, &agent).unwrap_err();

        assert!(
            mtimes(&fixture.storage)
                .keys()
                .all(|path| !path.starts_with(fixture.storage.join("repos"))),
            "a failed {broken} wrote repository data: {error:#}"
        );
    }
    Ok(())
}

#[test]
fn a_stored_profile_of_another_repo_fails_before_any_agent() -> anyhow::Result<()> {
    let fixture = fixture();
    setup(&fixture, &Agent::new(two_rules("")))?;
    let store = ArtifactStore::new(&fixture.storage);
    let path = mtimes(&fixture.storage)
        .into_keys()
        .find(|path| path.ends_with("repo-profile.json"))
        .expect("no profile was written");
    let text = std::fs::read_to_string(&path)?.replace("acme/widgets", "other/widgets");
    std::fs::write(&path, text)?;
    assert!(load_repo_profile(OWNER, REPO, &store).is_none());
    let agent = Agent::new(two_rules(" again"));

    assert!(setup(&fixture, &agent).is_err());

    assert!(
        agent.kinds().is_empty(),
        "a foreign profile still spent agents"
    );
    Ok(())
}

#[test]
fn deleted_risk_rules_make_the_next_run_redo_setup() -> anyhow::Result<()> {
    let fixture = fixture();
    let agent = Agent::new(two_rules(""));
    setup(&fixture, &agent)?;
    let rules = mtimes(&fixture.storage)
        .into_keys()
        .find(|path| path.ends_with("risk-rules.json"))
        .expect("no risk rules were written");
    std::fs::remove_file(&rules)?;

    let outcome = setup(&fixture, &agent)?;

    assert!(matches!(outcome, SetupOutcome::Written(_)), "{outcome:?}");
    assert_eq!(agent.kinds().len(), 4);
    assert!(rules.is_file(), "the risk rules were not written again");
    Ok(())
}

#[test]
fn deleted_memory_makes_the_next_run_redo_setup() -> anyhow::Result<()> {
    let fixture = fixture();
    let agent = Agent::new(two_rules(""));
    setup(&fixture, &agent)?;
    let path = mtimes(&fixture.storage)
        .into_keys()
        .find(|path| path.ends_with("memory.json"))
        .expect("no memory was written");
    std::fs::remove_file(&path)?;

    let outcome = setup(&fixture, &agent)?;

    assert!(matches!(outcome, SetupOutcome::Written(_)), "{outcome:?}");
    assert_eq!(agent.kinds().len(), 4);
    assert_eq!(memory(&fixture).len(), 2);
    Ok(())
}

#[test]
fn memory_of_another_repo_fails_the_run_before_any_agent() -> anyhow::Result<()> {
    let fixture = fixture();
    let agent = Agent::new(two_rules(""));
    setup(&fixture, &agent)?;
    let path = mtimes(&fixture.storage)
        .into_keys()
        .find(|path| path.ends_with("memory.json"))
        .expect("no memory was written");
    let foreign = std::fs::read_to_string(&path)?.replace("acme/widgets", "other/widgets");
    std::fs::write(&path, &foreign)?;
    write(&fixture.repo, "CLAUDE.md", "changed rules");
    git(&fixture.repo, &["commit", "-q", "-am", "rules"]);

    assert!(setup(&fixture, &agent).is_err());

    assert_eq!(
        agent.kinds().len(),
        2,
        "a run over foreign memory spent agents"
    );
    assert_eq!(std::fs::read_to_string(&path)?, foreign);
    Ok(())
}

#[test]
fn unreadable_memory_fails_the_run_before_any_agent_and_is_kept() -> anyhow::Result<()> {
    let fixture = fixture();
    let agent = Agent::new(two_rules(""));
    setup(&fixture, &agent)?;
    let path = mtimes(&fixture.storage)
        .into_keys()
        .find(|path| path.ends_with("memory.json"))
        .expect("no memory was written");
    std::fs::write(&path, b"{ not json")?;
    write(&fixture.repo, "CLAUDE.md", "changed rules");
    git(&fixture.repo, &["commit", "-q", "-am", "rules"]);
    let before = mtimes(&fixture.storage);

    assert!(setup(&fixture, &agent).is_err());

    assert_eq!(
        agent.kinds().len(),
        2,
        "a run over unreadable memory spent agents"
    );
    assert_eq!(std::fs::read(&path)?, b"{ not json");
    assert_eq!(mtimes(&fixture.storage), before);
    Ok(())
}

#[test]
fn a_launch_the_read_only_checks_refuse_starts_no_agent() {
    let fixture = fixture();
    let agent = Agent::new(two_rules(""));
    let mut config = claude_config();
    config.agent.command = "/bin/sh".into();

    let error = setup_with(&fixture, &agent, &config).unwrap_err();

    assert!(agent.kinds().is_empty(), "{error:#}");
    assert!(
        format!("{error:#}").contains("Setup digest"),
        "the refusal names the wrong job: {error:#}"
    );
}

#[test]
fn a_repo_with_no_instruction_files_runs_importance_alone() -> anyhow::Result<()> {
    let fixture = fixture();
    git(
        &fixture.repo,
        &["rm", "-q", "-f", "CLAUDE.md", "docs/adr/0001-why.md"],
    );
    git(&fixture.repo, &["commit", "-q", "-m", "none"]);
    let agent = Agent::new(serde_json::json!({"entries": []}));

    let outcome = setup(&fixture, &agent)?;

    assert!(matches!(
        outcome,
        SetupOutcome::Written(SetupWrites { entries: 0, .. })
    ));
    assert_eq!(agent.kinds(), [prompts::IMPORTANCE_TASK_KIND]);
    Ok(())
}

#[test]
fn an_incomplete_request_is_refused_before_anything_runs() {
    let host = TaskHost::default();
    let config = Arc::new(claude_config());
    let hooks = TaskHooks {
        ports: er_github::ports::Ports::for_test(),
        config: Arc::new(move || Arc::clone(&config)),
        notify: Arc::new(|_, _| {}),
        finished: Arc::new(|_| {}),
    };
    let mut request = fixture().request;
    request.default_branch = " ".into();
    assert!(start(&host, &hooks, request).is_err());
    assert!(host.rows().is_empty());
}

#[test]
fn a_started_setup_is_one_task_row_that_finishes_done() -> anyhow::Result<()> {
    let fixture = fixture();
    er_store::root::with_process_test_storage_root(&fixture.storage, || {
        let host = TaskHost::default();
        let config = Arc::new(claude_config());
        let (finished_tx, finished) = std::sync::mpsc::channel();
        let finished_tx = Mutex::new(finished_tx);
        let ports = er_github::ports::Ports {
            git: Arc::new(CliGit),
            ..er_github::ports::Ports::for_test()
        };
        let hooks = TaskHooks {
            ports,
            config: Arc::new(move || Arc::clone(&config)),
            notify: Arc::new(|_, _| {}),
            finished: Arc::new(move |task| {
                let _ = finished_tx.lock().unwrap().send(task.row.clone());
            }),
        };
        let agent = Arc::new(Agent::new(two_rules("")));

        let id = start_with(
            &host,
            &hooks,
            fixture.request.clone(),
            None,
            agent.clone(),
            no_map(),
        )
        .map_err(|error| anyhow::anyhow!(error.message))?;

        let row = finished.recv_timeout(Duration::from_secs(20))?;
        assert_eq!(row.id, id);
        assert_eq!(row.kind, prompts::SETUP_TASK_KIND);
        assert_eq!(row.status, "done", "{:?}", row.error);
        assert!(take_committed_setup(&row));
        assert!(!take_committed_setup(&row), "one run reloads once");
        assert_eq!(memory(&fixture).len(), 2);
        assert!(host
            .log(&id)
            .iter()
            .any(|line| line.text.contains("2 memory entries")));
        Ok(())
    })
}

pub(super) fn ports() -> Ports {
    Ports {
        git: Arc::new(CliGit),
        github: Arc::new(
            er_github::FakeGitHub::default().with_get_repo_info(Ok((OWNER.into(), REPO.into()))),
        ),
    }
}

fn headless(fixture: &Fixture, agent: &Agent) -> anyhow::Result<(SetupOutcome, Vec<String>)> {
    er_store::root::with_test_storage_root(&fixture.storage, || {
        let lines = Mutex::new(Vec::new());
        let plan = plan(&ports(), fixture.repo.to_str().unwrap())?;
        let outcome = run_headless_with(
            &ports(),
            &plan,
            &Headless {
                config: &claude_config(),
                sink: agent,
                arch: &no_map(),
                feedback: FeedbackChoice::Config,
                github_left: &|| None,
            },
            &|line| {
                lines.lock().unwrap().push(line.to_string());
            },
        )?;
        Ok((outcome, lines.into_inner().unwrap()))
    })
}

#[test]
fn the_plan_names_the_repo_the_commit_and_the_instruction_files_and_starts_no_agent(
) -> anyhow::Result<()> {
    let fixture = fixture();
    let plan = er_store::root::with_test_storage_root(&fixture.storage, || {
        plan(&ports(), fixture.repo.to_str().unwrap())
    })?;

    assert_eq!(plan.request.owner, OWNER);
    assert_eq!(plan.request.repo, REPO);
    assert_eq!(plan.request.default_branch, "main");
    assert_eq!(plan.request.repo_root, fixture.request.repo_root);
    assert_eq!(plan.commit.len(), 40);
    assert_eq!(
        plan.instruction_files,
        ["CLAUDE.md", "docs/adr/0001-why.md"]
    );
    assert!(!plan.unchanged);
    assert_eq!(
        plan.agent_calls(&RepoSetupConfig::default(), FeedbackChoice::Config),
        2
    );
    Ok(())
}

#[test]
fn a_headless_run_writes_then_a_second_is_unchanged_and_writes_nothing() -> anyhow::Result<()> {
    let fixture = fixture();
    let agent = Agent::new(two_rules(""));

    let (first, lines) = headless(&fixture, &agent)?;
    assert!(matches!(first, SetupOutcome::Written(_)), "{first:?}");
    assert!(
        lines.iter().any(|line| line.contains("reading main")),
        "{lines:?}"
    );
    assert_eq!(agent.kinds().len(), 2);

    let plan = er_store::root::with_test_storage_root(&fixture.storage, || {
        plan(&ports(), fixture.repo.to_str().unwrap())
    })?;
    assert!(plan.unchanged);
    assert_eq!(
        plan.agent_calls(&RepoSetupConfig::default(), FeedbackChoice::Config),
        0
    );

    let before = mtimes(&fixture.storage);
    let (second, _) = headless(&fixture, &agent)?;
    assert_eq!(second, SetupOutcome::Unchanged);
    assert_eq!(agent.kinds().len(), 2, "an unchanged run started an agent");
    assert_eq!(mtimes(&fixture.storage), before);
    Ok(())
}

#[test]
fn an_instruction_file_past_the_size_cap_is_named_in_the_status_and_not_read() -> anyhow::Result<()>
{
    let fixture = fixture();
    let text = "a".repeat(250 * 1024);
    for n in 10..20 {
        write(&fixture.repo, &format!("docs/adr/00{n}-big.md"), &text);
    }
    git(&fixture.repo, &["add", "docs/adr"]);
    git(&fixture.repo, &["commit", "-q", "-m", "big"]);

    let (_, lines) = headless(&fixture, &Agent::new(two_rules("")))?;

    assert!(
        lines.iter().any(|line| {
            line.contains("instruction files are past the digest's size cap and not read: ")
                && line.contains("docs/adr/0019-big.md")
        }),
        "{lines:?}"
    );
    Ok(())
}

fn resolved(fixture: &Fixture) -> anyhow::Result<String> {
    default_branch(&CliGit, fixture.repo.to_str().unwrap())
}

#[test]
fn a_stacked_branch_resolves_to_main_not_its_upstream() -> anyhow::Result<()> {
    let fixture = fixture();
    git(
        &fixture.repo,
        &["update-ref", "refs/remotes/origin/feature-x", "HEAD"],
    );
    git(&fixture.repo, &["checkout", "-q", "-b", "fix"]);
    git(&fixture.repo, &["config", "branch.fix.remote", "origin"]);
    git(
        &fixture.repo,
        &["config", "branch.fix.merge", "refs/heads/feature-x"],
    );

    assert_eq!(resolved(&fixture)?, "main");
    Ok(())
}

#[test]
fn main_checked_out_with_a_local_develop_resolves_to_main() -> anyhow::Result<()> {
    let fixture = fixture();
    git(&fixture.repo, &["branch", "develop"]);

    assert_eq!(resolved(&fixture)?, "main");
    Ok(())
}

#[test]
fn origin_head_names_the_default_branch() -> anyhow::Result<()> {
    let fixture = fixture();
    git(
        &fixture.repo,
        &["update-ref", "refs/remotes/origin/trunk", "HEAD"],
    );
    git(
        &fixture.repo,
        &[
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/trunk",
        ],
    );
    assert_eq!(resolved(&fixture)?, "origin/trunk");

    git(&fixture.repo, &["branch", "trunk"]);
    assert_eq!(resolved(&fixture)?, "trunk");
    Ok(())
}

#[test]
fn master_is_the_last_resort_and_nothing_to_go_on_is_an_error() -> anyhow::Result<()> {
    let fixture = fixture();
    git(&fixture.repo, &["branch", "-m", "main", "master"]);
    assert_eq!(resolved(&fixture)?, "master");

    git(&fixture.repo, &["branch", "-m", "master", "other"]);
    assert!(resolved(&fixture).is_err());
    Ok(())
}

#[test]
fn a_run_reads_the_planned_commit_even_after_the_branch_moves() -> anyhow::Result<()> {
    let fixture = fixture();
    let agent = Agent::new(two_rules(""));
    let planned = er_store::root::with_test_storage_root(&fixture.storage, || {
        plan(&ports(), fixture.repo.to_str().unwrap())
    })?;
    write(&fixture.repo, "AGENTS.md", "added after the plan");
    git(&fixture.repo, &["add", "-A"]);
    git(&fixture.repo, &["commit", "-q", "-m", "moved"]);

    er_store::root::with_test_storage_root(&fixture.storage, || {
        run_headless_with(
            &ports(),
            &planned,
            &Headless {
                config: &claude_config(),
                sink: &agent,
                arch: &no_map(),
                feedback: FeedbackChoice::Config,
                github_left: &|| None,
            },
            &|_| {},
        )
    })?;

    let store = ArtifactStore::new(&fixture.storage);
    let profile = load_repo_profile(OWNER, REPO, &store).unwrap();
    assert!(!profile
        .instruction_files
        .iter()
        .any(|file| file.path == "AGENTS.md"));
    Ok(())
}

#[test]
fn a_setup_run_is_one_journal_entry_and_an_unchanged_rerun_adds_none() -> anyhow::Result<()> {
    use er_core::activity::{ActivityArea, ActivityResult, ActivityTrigger};
    let fixture = fixture();
    let agent = Agent::new(two_rules(""));
    setup(&fixture, &agent)?;
    let store = ArtifactStore::new(&fixture.storage);
    let entry = crate::activity::tests::only_entry(&store, OWNER, REPO);
    assert_eq!(entry.area, ActivityArea::Setup);
    assert_eq!(entry.change.kind, "setup_written");
    assert_eq!(
        entry.change.subjects,
        [MEMORY_SUBJECT, PROFILE_SUBJECT, RISK_RULES_SUBJECT]
    );
    assert!(
        matches!(&entry.trigger, ActivityTrigger::SetupRun { run } if run.starts_with("setup-"))
    );
    assert_eq!(entry.result, ActivityResult::Applied);
    assert_eq!(setup(&fixture, &agent)?, SetupOutcome::Unchanged);
    assert_eq!(
        crate::activity::tests::entries(&store, OWNER, REPO).len(),
        1
    );
    Ok(())
}

#[test]
fn clearing_an_earlier_not_now_is_journaled_with_the_run() -> anyhow::Result<()> {
    use er_core::activity::ActivityTrigger;
    let fixture = fixture();
    let agent = Agent::new(two_rules(""));
    setup(&fixture, &agent)?;
    let store = ArtifactStore::new(&fixture.storage);
    er_store::kinds::setup_dismissal::record_setup_dismissal(OWNER, REPO, &store)?;
    assert_eq!(setup(&fixture, &agent)?, SetupOutcome::Unchanged);
    assert!(er_store::kinds::setup_dismissal::load_setup_dismissal(OWNER, REPO, &store).is_none());
    let held = crate::activity::tests::entries(&store, OWNER, REPO);
    assert_eq!(held.len(), 2, "{held:#?}");
    assert_eq!(held[1].change.subjects, [DISMISSAL_SUBJECT]);
    assert!(matches!(&held[1].trigger, ActivityTrigger::SetupRun { .. }));
    Ok(())
}

#[test]
fn a_cli_run_is_one_journal_entry_with_a_row_per_step() -> anyhow::Result<()> {
    use er_core::activity::StepResult;
    let fixture = fixture();
    let agent = Agent::new(two_rules(""));
    headless(&fixture, &agent)?;
    let store = ArtifactStore::new(&fixture.storage);
    let entry = crate::activity::tests::only_entry(&store, OWNER, REPO);
    let steps: Vec<(&str, Option<&str>, &StepResult)> = entry
        .steps
        .iter()
        .map(|step| (step.step.as_str(), step.agent.as_deref(), &step.result))
        .collect();
    assert_eq!(
        steps,
        [
            (STEP_READ, None, &StepResult::Done),
            (STEP_MAP, None, &StepResult::Skipped),
            (STEP_DIGEST, Some("claude"), &StepResult::Done),
            (STEP_RANK, Some("claude"), &StepResult::Done),
            (STEP_GITHUB_FEEDBACK, None, &StepResult::Skipped),
            (STEP_WRITE, None, &StepResult::Done),
        ]
    );
    assert_eq!(entry.steps[4].note.as_deref(), Some("turned_off"));
    assert_eq!(entry.steps[5].wrote, [MEMORY_SUBJECT, PROFILE_SUBJECT]);
    let shown = er_store::root::with_test_storage_root(&fixture.storage, || {
        offer::last_run(&er_store::layout::store(), OWNER, REPO)
    })
    .expect("the run is shown as the last run");
    assert_eq!(shown.entry_id, entry.id);
    assert_eq!(shown.steps.len(), 6);
    assert_eq!(shown.steps[4].note.as_deref(), Some("turned off"));
    assert_eq!(shown.steps[4].action.as_deref(), Some("read_again"));
    Ok(())
}

#[test]
fn a_repo_with_no_instruction_files_skips_the_digest_step() -> anyhow::Result<()> {
    use er_core::activity::StepResult;
    let fixture = fixture();
    git(
        &fixture.repo,
        &["rm", "-q", "-f", "CLAUDE.md", "docs/adr/0001-why.md"],
    );
    git(&fixture.repo, &["commit", "-q", "-m", "no rules"]);
    setup(&fixture, &Agent::new(serde_json::json!({"entries": []})))?;
    let store = ArtifactStore::new(&fixture.storage);
    let entry = crate::activity::tests::only_entry(&store, OWNER, REPO);
    let digest = entry
        .steps
        .iter()
        .find(|step| step.step == STEP_DIGEST)
        .expect("a digest step row");
    assert_eq!(digest.result, StepResult::Skipped);
    assert_eq!(digest.agent, None);
    Ok(())
}

#[test]
fn clearing_a_not_now_on_an_unchanged_run_records_the_read_and_the_clear() -> anyhow::Result<()> {
    use er_core::activity::StepResult;
    let fixture = fixture();
    let agent = Agent::new(two_rules(""));
    setup(&fixture, &agent)?;
    let store = ArtifactStore::new(&fixture.storage);
    er_store::kinds::setup_dismissal::record_setup_dismissal(OWNER, REPO, &store)?;
    setup(&fixture, &agent)?;
    let held = crate::activity::tests::entries(&store, OWNER, REPO);
    let steps: Vec<(&str, &StepResult)> = held[1]
        .steps
        .iter()
        .map(|step| (step.step.as_str(), &step.result))
        .collect();
    assert_eq!(
        steps,
        [
            (STEP_READ, &StepResult::Unchanged),
            (STEP_CLEAR, &StepResult::Done)
        ]
    );
    assert_eq!(held[1].steps[1].wrote, [DISMISSAL_SUBJECT]);
    Ok(())
}
