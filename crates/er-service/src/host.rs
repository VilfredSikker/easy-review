//! One process's service: a workspace actor per workspace key, the settings
//! actor and one app registry, each started on first use.
//!
//! A front end that runs the service in its own process holds one host. Its
//! registry lives in memory: that front end's tabs come from its own start,
//! so the host never reads or writes another front end's `tabs.json` or
//! `pr-open-cache.json`. The desktop's host is the one built with the app
//! records: its registry saves both files (ADR 0070), and it registers a hook
//! on the app records owner, so each of the owner's publishes that moves a
//! version reaches its events. The host keeps no handle to the owner. Every
//! actor gets the registry in its deps, so a load for a key the registry does
//! not list is refused on every tab.
//!
//! Only the `_and_wait` calls wait on an actor, for the desktop's commands.
//! A command goes out with [`ServiceHost::post`], which answers the reply
//! receiver at once; the caller drains it when it next looks. Events from every actor, the settings actor, the registry and
//! the task host reach one sender, so a front end's loop can wake on any of
//! them. A run or a flow command goes out the same way, through
//! [`ServiceHost::run`] and [`ServiceHost::flow`]: the host plans it on its
//! worker, since planning reads git (ADR 0074).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::Instant;

use crate::review_flow::driver::{flow_run_results, ReviewFlowResults};
use crate::tab_key::TabKey;
use er_core::tabs_record::TabDescriptor;
use er_github::ports::Ports;

use crate::actor::spawn;
use crate::app_records::AppOwner;
use crate::app_registry::AppRegistry;
use crate::content::TabContent;
use crate::deps::WorkspaceDeps;
use crate::error::{WorkspaceError, REPLY_TIMEOUT};
use crate::handle::WorkspaceHandle;
use crate::knowledge::resource::apply_knowledge_edit;
use crate::knowledge::KnowledgeEditError;
use crate::protocol::{Command, Event, Reply};
use crate::run_worker::{self, FlowInputs, FlowRequest, RunReceiver, RunRequest, Worker};
use crate::settings::{spawn_settings, SettingsHandle};
use crate::setup::offer::RepoSetups;
use crate::tasks::{TaskHooks, TaskHost};
use crate::workspace::WorkspaceView;

pub type ReplyReceiver = Receiver<Result<Reply, WorkspaceError>>;

pub struct ServiceHost {
    deps: WorkspaceDeps,
    registry: Arc<AppRegistry>,
    handles: Arc<Mutex<HashMap<String, WorkspaceHandle>>>,
    settings: Arc<OnceLock<SettingsHandle>>,
    settings_path: PathBuf,
    events: Option<Sender<Event>>,
    tasks: TaskHost,
    setups: RepoSetups,
    worker: OnceLock<Worker>,
    /// The sender the task host's and the records owner's events go to, read
    /// at each send, so a host whose tasks started before `with_events` still
    /// sends them.
    hook_events: Arc<Mutex<Option<Sender<Event>>>>,
    /// When each key's last unawaited load was posted, so readers that ask
    /// while it loads post no second one.
    load_requests: Mutex<HashMap<TabKey, Instant>>,
}

impl ServiceHost {
    /// A host whose settings actor owns `settings_path`. The caller names the
    /// config file, so a test never reaches the managed one.
    pub fn new(ports: Ports, settings_path: PathBuf) -> Self {
        Self::with_deps(WorkspaceDeps::new(ports), settings_path)
    }

    /// The same, over deps the caller built, such as a test's job sink. A
    /// registry the deps already carry is replaced by the host's own, which
    /// never persists. A task host the deps carry is kept, and its row
    /// changes reach this host's events too.
    pub fn with_deps(deps: WorkspaceDeps, settings_path: PathBuf) -> Self {
        let registry = AppRegistry::in_memory(deps.ports().clone());
        Self::build(deps, settings_path, registry)
    }

    /// The desktop's host: its registry reads and saves `tabs.json` and
    /// `pr-open-cache.json`, and each publish of `owner` that moves a version
    /// sends `AppRecordsChanged`. A task host the deps carry is kept, as in
    /// [`Self::with_deps`].
    pub fn with_app_records(deps: WorkspaceDeps, settings_path: PathBuf, owner: &AppOwner) -> Self {
        let registry = AppRegistry::new(deps.ports().clone());
        registry.read_pr_list(Arc::clone(owner.pr_cache()));
        let host = Self::build(deps, settings_path, registry);
        let events = Arc::clone(&host.hook_events);
        owner.on_publish(move || send(&events, Event::AppRecordsChanged));
        host
    }

    fn build(deps: WorkspaceDeps, settings_path: PathBuf, registry: AppRegistry) -> Self {
        let registry = Arc::new(registry);
        let task_events: Arc<Mutex<Option<Sender<Event>>>> = Arc::default();
        let tasks = deps.tasks().cloned().unwrap_or_default();
        let events = Arc::clone(&task_events);
        tasks.watch(move |revision| {
            send(&events, Event::TasksChanged { revision });
            true
        });
        let events = Arc::clone(&task_events);
        let settings: Arc<OnceLock<SettingsHandle>> = Arc::default();
        let (live, suggest_path) = (Arc::clone(&settings), settings_path.clone());
        let setups = RepoSetups::new(deps.ports().clone(), move |revision| {
            send(&events, Event::SetupChanged { revision });
        })
        .with_suggest(move || {
            live.get().map_or_else(
                || crate::config::load_config_from(&suggest_path).0.repo_setup,
                |handle| handle.view().config.repo_setup,
            )
        });
        let (watching, rows) = (setups.clone(), tasks.clone());
        tasks.watch(move |_| {
            watching.tasks_moved(&rows.rows());
            true
        });
        Self {
            deps: deps
                .with_app_registry(Arc::clone(&registry))
                .with_tasks(tasks.clone()),
            registry,
            handles: Arc::default(),
            settings,
            settings_path,
            events: None,
            tasks,
            setups,
            worker: OnceLock::new(),
            hook_events: task_events,
            load_requests: Mutex::default(),
        }
    }

    /// Sends every event from the registry, the task host and the records
    /// owner, and from each actor started from now on, to `events`. Set it
    /// before any actor starts.
    #[must_use]
    pub fn with_events(mut self, events: Sender<Event>) -> Self {
        forward(self.registry.subscribe(), events.clone());
        *lock(&self.hook_events) = Some(events.clone());
        self.events = Some(events);
        self
    }

    pub fn ports(&self) -> &Ports {
        self.deps.ports()
    }

    pub fn deps(&self) -> &WorkspaceDeps {
        &self.deps
    }

    /// The one app registry. Its commands run on the caller's thread and
    /// touch no file.
    pub fn registry(&self) -> &Arc<AppRegistry> {
        &self.registry
    }

    pub fn handle_for(&self, workspace_key: &str) -> WorkspaceHandle {
        lock(&self.handles)
            .entry(workspace_key.to_string())
            .or_insert_with(|| {
                let handle = spawn(self.deps.clone());
                if let Some(events) = &self.events {
                    forward(handle.subscribe(), events.clone());
                }
                handle
            })
            .clone()
    }

    pub fn post(&self, workspace_key: &str, command: Command) -> ReplyReceiver {
        self.handle_for(workspace_key).send(command)
    }

    /// The last view the actor for `workspace_key` published, when it is up.
    /// Starts no actor.
    pub fn published_view(&self, workspace_key: &str) -> Option<Arc<WorkspaceView>> {
        self.started(workspace_key)
            .as_ref()
            .map(WorkspaceHandle::view)
    }

    /// The actor for `workspace_key` when it is up. Starts none, so a
    /// command with nothing to act on starts no actor.
    pub fn started(&self, workspace_key: &str) -> Option<WorkspaceHandle> {
        lock(&self.handles).get(workspace_key).cloned()
    }

    pub fn post_if_started(&self, workspace_key: &str, command: Command) -> bool {
        self.started(workspace_key)
            .map(|handle| drop(handle.send(command)))
            .is_some()
    }

    /// The content loaded under `key` on the actor for `workspace_key`.
    /// Starts no actor.
    pub fn content(&self, workspace_key: &str, key: TabKey) -> Option<Arc<TabContent>> {
        self.published_view(workspace_key)?.tab(key).cloned()
    }

    /// The content loaded under `key` on `tab`'s actor. Starts no actor.
    pub fn tab_content(&self, key: TabKey, tab: &TabDescriptor) -> Option<Arc<TabContent>> {
        self.content(&tab.workspace_key(), key)
    }

    /// Sends `command` to the actor for `workspace_key` and waits for its
    /// bounded reply. A front end whose loop must never wait uses
    /// [`Self::post`].
    pub fn send_and_wait(
        &self,
        workspace_key: &str,
        command: Command,
    ) -> Result<Reply, WorkspaceError> {
        self.handle_for(workspace_key).send_and_wait(command)
    }

    /// The last published view of every actor that is up. Starts none.
    pub fn published_views(&self) -> Vec<Arc<WorkspaceView>> {
        let handles: Vec<WorkspaceHandle> = lock(&self.handles).values().cloned().collect();
        handles.iter().map(WorkspaceHandle::view).collect()
    }

    /// The key of the started actor whose published view holds `run_id`
    /// live. Starts no actor.
    pub fn live_arena_key(&self, run_id: &str) -> Option<String> {
        let handles: Vec<(String, WorkspaceHandle)> = lock(&self.handles)
            .iter()
            .map(|(key, handle)| (key.clone(), handle.clone()))
            .collect();
        handles
            .into_iter()
            .find(|(_, handle)| handle.view().arena_run(run_id).is_some())
            .map(|(key, _)| key)
    }

    /// The key of the started actor whose published view holds the review
    /// flow on `er_dir`. Starts no actor.
    pub fn flow_key(&self, er_dir: &str) -> Option<String> {
        self.holder(er_dir).map(|(key, _)| key)
    }

    /// Posts a load of `key` to `tab`'s actor without waiting, starting the
    /// actor when none runs. A key asked for within the reply bound is not
    /// asked for again: the first load is still on its way, and its publish
    /// brings the content or the failure. Answers whether it posted.
    pub fn request_load(&self, key: TabKey, tab: &TabDescriptor) -> bool {
        if !self.claim_load(key) {
            return false;
        }
        drop(self.post(&tab.workspace_key(), load_command(key, tab)));
        true
    }

    pub fn load_and_wait(&self, key: TabKey, tab: &TabDescriptor) -> bool {
        self.claim_load(key)
            && self
                .send_and_wait(&tab.workspace_key(), load_command(key, tab))
                .is_ok()
    }

    /// Whether `tab`'s actor has published `key`'s content or a failed
    /// load. Never starts an actor.
    pub fn has_published(&self, key: TabKey, tab: &TabDescriptor) -> bool {
        self.published_view(&tab.workspace_key())
            .is_some_and(|view| view.tab(key).is_some() || view.load_errors.contains_key(&key))
    }

    pub fn claim_load(&self, key: TabKey) -> bool {
        let mut asked = lock(&self.load_requests);
        asked.retain(|_, at| at.elapsed() < REPLY_TIMEOUT);
        if asked.contains_key(&key) {
            return false;
        }
        asked.insert(key, Instant::now());
        true
    }

    /// The settings actor, started on first use. It reads the config before
    /// its loop starts.
    pub fn settings(&self) -> SettingsHandle {
        self.settings
            .get_or_init(|| {
                let handle = spawn_settings(self.deps.clone(), self.settings_path.clone());
                if let Some(events) = &self.events {
                    forward(handle.subscribe(), events.clone());
                }
                handle
            })
            .clone()
    }

    /// The settings actor when it is up. Never starts it.
    pub fn settings_if_started(&self) -> Option<SettingsHandle> {
        self.settings.get().cloned()
    }

    pub fn actor_count(&self) -> usize {
        lock(&self.handles).len()
    }

    pub fn tasks(&self) -> &TaskHost {
        &self.tasks
    }

    pub fn repo_setups(&self) -> &RepoSetups {
        &self.setups
    }

    pub fn knowledge_edit(
        &self,
        git: &dyn er_git::Git,
        root: Option<&str>,
        remote: &str,
        edit: er_protocol::KnowledgeEdit,
    ) -> Result<Option<String>, KnowledgeEditError> {
        let threshold = matches!(edit, er_protocol::KnowledgeEdit::SetThreshold { .. });
        let missed = apply_knowledge_edit(git, root, remote, edit)?;
        if threshold {
            self.setups.settings_moved();
        }
        Ok(missed)
    }

    pub fn start_repo_setup(
        &self,
        root: &str,
        commit: &str,
    ) -> Result<String, er_protocol::ErError> {
        self.setups
            .start(root, commit, &self.tasks, &self.task_hooks())
    }

    pub fn read_github_feedback(&self, root: &str) -> Result<String, er_protocol::ErError> {
        self.setups
            .read_again(root, &self.tasks, &self.task_hooks())
    }

    /// What a task on this host reads and tells: the settings view's config,
    /// and `TaskNotice` events for its messages. A committed importance or setup
    /// run reloads its repo's risk rules and refreshes the loaded tabs on it.
    pub fn task_hooks(&self) -> TaskHooks {
        let settings = self.settings();
        let events = Arc::clone(&self.hook_events);
        let notify = Arc::new(move |message, long| {
            send(&events, Event::TaskNotice { message, long });
        });
        let (registry, handles) = (Arc::clone(&self.registry), Arc::clone(&self.handles));
        let (rules, told) = (settings.clone(), Arc::clone(&notify));
        TaskHooks {
            ports: self.deps.ports().clone(),
            config: Arc::new(move || Arc::clone(&settings.view().config)),
            notify,
            finished: Arc::new(move |task| {
                let importance = crate::risk_reload::committed_importance(task.row);
                if !importance && !crate::setup::take_committed_setup(task.row) {
                    return;
                }
                let handle = |entry: &crate::TabEntry| {
                    lock(&handles)
                        .get(&entry.descriptor.workspace_key())
                        .cloned()
                };
                let reloaded = crate::risk_reload::reload_risk_rules(
                    &registry.tabs_view(),
                    task.target,
                    &rules,
                    |entry| handle(entry)?.view().tab(entry.key).cloned(),
                    |entry| {
                        if let Some(handle) = handle(entry) {
                            let _ = handle.send(Command::RefreshDiff {
                                key: entry.key,
                                force: false,
                                adopt_head_oid: None,
                                background: false,
                            });
                        }
                    },
                );
                let message = match reloaded {
                    Ok(()) if !importance => return,
                    Ok(()) => "Risk rules committed — see the task log for its report".into(),
                    Err(error) => format!("Risk rules committed, but not reloaded: {error}"),
                };
                told(message, true);
            }),
        }
    }

    /// Plans on the worker; the content is the tab's when asked, whatever is
    /// active when it plans.
    pub fn run(&self, key: TabKey, request: RunRequest) -> RunReceiver {
        let Some(content) = self.listed_content(key) else {
            return run_worker::refused_now("The tab has not loaded yet");
        };
        run_worker::plan(
            self.worker(),
            self.tasks().clone(),
            self.task_hooks(),
            content,
            request,
        )
    }

    pub fn flow(&self, key: TabKey, request: FlowRequest) -> ReplyReceiver {
        let tabs = self.registry.tabs_view();
        let Some(entry) = tabs.tabs.iter().find(|entry| entry.key == key) else {
            return failed_now("no open tab has that key");
        };
        let workspace_key = entry.descriptor.workspace_key();
        let Some(content) = self.content(&workspace_key, key) else {
            return failed_now("The tab has not loaded yet");
        };
        if request
            .controlled_bucket()
            .is_some_and(|bucket| bucket != content.context.er_dir)
        {
            return failed_now(
                "The active review bucket changed. Refresh before controlling this review.",
            );
        }
        let actor = self.flow_actor(&workspace_key, &request);
        let contents = tabs
            .tabs
            .iter()
            .filter_map(|entry| self.content(&entry.descriptor.workspace_key(), entry.key))
            .collect();
        let inputs = FlowInputs {
            ports: self.deps.ports().clone(),
            config: Arc::clone(&self.settings().view().config),
            content,
            handle: self.handle_for(&actor),
            contents,
        };
        run_worker::flow(self.worker(), inputs, request)
    }

    /// An acceptance goes to the actor holding the flow, since the user may
    /// have switched to another project's tab.
    pub(crate) fn flow_actor(&self, workspace_key: &str, request: &FlowRequest) -> String {
        let FlowRequest::Accept { er_dir, .. } = request else {
            return workspace_key.to_string();
        };
        self.holder(er_dir)
            .map_or_else(|| workspace_key.to_string(), |(key, _)| key)
    }

    fn holder(&self, er_dir: &str) -> Option<(String, Arc<WorkspaceView>)> {
        lock(&self.handles).iter().find_map(|(key, handle)| {
            let view = handle.view();
            view.review_flow(er_dir)
                .is_some()
                .then(|| (key.clone(), view))
        })
    }

    /// A flow run's results, checked against the flow and the target its
    /// holder published, read on the worker since they are read from disk.
    pub fn flow_results(
        &self,
        er_dir: &str,
        run_id: &str,
    ) -> Receiver<Result<ReviewFlowResults, WorkspaceError>> {
        let view = self.holder(er_dir).map(|(_, view)| view);
        let (er_dir, run_id) = (er_dir.to_string(), run_id.to_string());
        run_worker::read(self.worker(), move || {
            let live = view.as_ref().and_then(|view| view.review_flow(&er_dir));
            let target = live.and_then(|live| live.run_target(&run_id));
            flow_run_results(live.map(|live| &live.flow), target, &er_dir, &run_id)
                .map_err(|error| WorkspaceError::Failed(format!("{error:#}")))
        })
    }

    fn worker(&self) -> &Worker {
        self.worker.get_or_init(Worker::start)
    }

    fn listed_content(&self, key: TabKey) -> Option<Arc<TabContent>> {
        let tabs = self.registry.tabs_view();
        let entry = tabs.tabs.iter().find(|entry| entry.key == key)?;
        self.content(&entry.descriptor.workspace_key(), key)
    }
}

fn load_command(key: TabKey, tab: &TabDescriptor) -> Command {
    Command::LoadTab {
        key,
        tab: tab.clone(),
        mode: None,
    }
}

fn failed_now(message: &str) -> ReplyReceiver {
    let (tx, rx) = std::sync::mpsc::channel();
    let _ = tx.send(Err(WorkspaceError::Failed(message.to_string())));
    rx
}

fn send(events: &Mutex<Option<Sender<Event>>>, event: Event) {
    if let Some(events) = lock(events).as_ref() {
        let _ = events.send(event);
    }
}

fn forward(subscription: Receiver<Event>, events: Sender<Event>) {
    let _ = std::thread::Builder::new()
        .name("er-host-events".into())
        .spawn(move || {
            for event in subscription {
                if events.send(event).is_err() {
                    return;
                }
            }
        });
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    match mutex.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use er_core::pr_open_entry::{PrOpenCacheEntry, PrOpenCacheKey, PrOpenFreshness};
    use er_store::kinds::pr_open_cache::save_persisted_pr_open_cache;
    use er_store::kinds::tabs_record::{save_tabs, TabDescriptor, TabKind, TabsFile};

    use super::*;
    use crate::app_registry::AppCommand;

    const WAIT: Duration = Duration::from_secs(5);

    fn working(root: &str) -> TabDescriptor {
        TabDescriptor {
            kind: TabKind::Working,
            repo_root: root.to_string(),
            branch: None,
            pr_owner: None,
            pr_repo: None,
            pr_number: None,
            pr_head_ref: None,
            base_ref: None,
            extra: serde_json::Map::new(),
        }
    }

    fn host(dir: &std::path::Path) -> ServiceHost {
        ServiceHost::new(Ports::for_test(), dir.join("config.toml"))
    }

    fn new_tab(host: &ServiceHost, tab: TabDescriptor) -> anyhow::Result<TabKey> {
        match host.registry().send(AppCommand::NewTab { tab })? {
            Reply::Tabs(view) => view.active.ok_or_else(|| anyhow::anyhow!("no active tab")),
            other => anyhow::bail!("a new tab answered {other:?}"),
        }
    }

    #[test]
    fn a_repo_setup_check_is_told_on_the_events_and_a_start_it_refuses_queues_nothing(
    ) -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        er_store::root::with_process_test_storage_root(dir.path().join("storage"), || {
            let (tx, rx) = std::sync::mpsc::channel();
            let host = host(dir.path()).with_events(tx);
            let root = dir.path().join("nowhere").to_string_lossy().into_owned();

            host.repo_setups().check(&root);

            loop {
                if let Event::SetupChanged { .. } = rx.recv_timeout(WAIT)? {
                    let status = host.repo_setups().view(&root).status;
                    if status == er_protocol::RepoSetupStatus::Unavailable {
                        break;
                    }
                }
            }
            assert!(host.start_repo_setup(&root, "").is_err());
            assert!(host.tasks().rows().is_empty());
            Ok(())
        })
    }

    #[test]
    fn two_tabs_on_one_repo_share_one_actor() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let host = host(dir.path());
        assert_eq!(host.actor_count(), 0);
        assert!(host.settings_if_started().is_none());

        let (first, second) = (working("/repo"), working("/repo"));
        host.handle_for(&first.workspace_key());
        host.handle_for(&second.workspace_key());
        assert_eq!(host.actor_count(), 1, "one repo started two actors");

        host.handle_for(&working("/other").workspace_key());
        assert_eq!(host.actor_count(), 2);
        assert!(host.settings_if_started().is_none());
        Ok(())
    }

    #[test]
    fn a_load_for_an_unlisted_key_is_refused() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        er_store::root::with_test_storage_root(dir.path(), || -> anyhow::Result<()> {
            let host = host(dir.path());
            let tab = working("/repo");
            new_tab(&host, tab.clone())?;
            let unlisted = TabKey::next();
            let reply = host
                .post(
                    &tab.workspace_key(),
                    Command::LoadTab {
                        key: unlisted,
                        tab,
                        mode: None,
                    },
                )
                .recv_timeout(WAIT)?;
            assert_eq!(
                reply,
                Err(WorkspaceError::Failed(
                    "the tab closed before its load".into()
                )),
                "an unlisted key reached the load"
            );
            Ok(())
        })
    }

    #[test]
    fn the_host_registry_reads_and_writes_no_app_record() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        er_store::root::with_test_storage_root(dir.path(), || -> anyhow::Result<()> {
            save_tabs(&[working("/saved")], 0)?;
            let cache_key = PrOpenCacheKey {
                project_id: "project".into(),
                repo_root: "/saved".into(),
                pr_number: 7,
            };
            let seeded = Arc::new(Mutex::new(HashMap::from([(
                cache_key,
                PrOpenCacheEntry {
                    freshness: PrOpenFreshness {
                        head_oid: "head".into(),
                        base_branch: "main".into(),
                        head_branch: "feature".into(),
                        updated_at: "2026-11-21T00:00:00Z".into(),
                    },
                    raw_diff: String::new(),
                    pr_data: None,
                    pr_commits: None,
                    last_touched: 0,
                },
            )])));
            save_persisted_pr_open_cache(&seeded);
            let tabs_file = er_store::layout::app_path::<TabsFile>()
                .ok_or_else(|| anyhow::anyhow!("no tabs path"))?;
            let cache_file = tabs_file.with_file_name("pr-open-cache.json");
            let files = [tabs_file, cache_file];
            let before = files
                .iter()
                .map(std::fs::read_to_string)
                .collect::<Result<Vec<_>, _>>()?;

            let host = host(dir.path());
            assert!(
                host.registry().tabs_view().tabs.is_empty(),
                "the host opened the saved tabs"
            );
            assert!(
                host.registry().cached_pr(None, "/saved", 7).is_none(),
                "the host opened the saved open cache"
            );
            let first = new_tab(&host, working("/a"))?;
            new_tab(&host, working("/b"))?;
            host.registry().send(AppCommand::CloseTab { key: first })?;
            host.registry().send(AppCommand::PrunePrOpenCache {
                keep: std::collections::HashSet::new(),
            })?;

            let after = files
                .iter()
                .map(std::fs::read_to_string)
                .collect::<Result<Vec<_>, _>>()?;
            assert_eq!(
                before, after,
                "a tab command or a prune wrote an app record"
            );
            Ok(())
        })
    }

    fn owner() -> AppOwner {
        AppOwner::new(
            Arc::default(),
            Arc::default(),
            Arc::default(),
            Arc::default(),
            Default::default(),
        )
    }

    #[test]
    fn the_records_host_saves_the_tab_list() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        er_store::root::with_test_storage_root(dir.path(), || -> anyhow::Result<()> {
            let deps = WorkspaceDeps::new(Ports::for_test());
            let host = ServiceHost::with_app_records(deps, dir.path().join("c.toml"), &owner());
            new_tab(&host, working("/saved"))?;
            let saved = er_store::kinds::tabs_record::load_tabs()
                .ok_or_else(|| anyhow::anyhow!("no saved tab list"))?;
            let roots: Vec<_> = saved
                .tabs
                .iter()
                .map(|tab| tab.repo_root.as_str())
                .collect();
            assert_eq!(roots, ["/saved"], "the records host saved no tab list");
            Ok(())
        })
    }

    #[test]
    fn a_records_publish_reaches_the_sender() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        er_store::root::with_test_storage_root(dir.path(), || -> anyhow::Result<()> {
            let (tx, events) = std::sync::mpsc::channel();
            let owner = owner();
            let deps = WorkspaceDeps::new(Ports::for_test());
            let _host = ServiceHost::with_app_records(deps, dir.path().join("c.toml"), &owner)
                .with_events(tx);
            owner.ensure_remote_project("acme/widgets")?;
            let heard = std::iter::from_fn(|| events.recv_timeout(WAIT).ok())
                .any(|event| event == Event::AppRecordsChanged);
            assert!(heard, "the owner's publish did not reach the sender");
            Ok(())
        })
    }

    #[test]
    fn a_second_load_inside_its_window_posts_none() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        er_store::root::with_test_storage_root(dir.path(), || -> anyhow::Result<()> {
            let host = host(dir.path());
            let tab = working("/repo");
            let key = new_tab(&host, tab.clone())?;
            assert!(
                host.request_load(key, &tab),
                "the first load was not posted"
            );
            assert!(!host.request_load(key, &tab), "a second load was posted");
            assert!(
                !host.load_and_wait(key, &tab),
                "a waited load ran beside it"
            );
            assert!(
                host.request_load(TabKey::next(), &tab),
                "another key was held"
            );
            Ok(())
        })
    }

    #[test]
    fn actor_and_registry_events_reach_the_sender() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        er_store::root::with_test_storage_root(dir.path(), || -> anyhow::Result<()> {
            let (tx, events) = std::sync::mpsc::channel();
            let github = er_github::FakeGitHub::default().with_pr_state(Ok("OPEN".to_string()));
            let ports = Ports::with_github(Arc::new(github));
            let host = ServiceHost::new(ports, dir.path().join("config.toml")).with_events(tx);
            new_tab(&host, working("/repo"))?;
            assert!(matches!(
                events.recv_timeout(WAIT)?,
                Event::TabsChanged { revision: 1 }
            ));
            let target = crate::protocol::OpenTarget::RemotePr {
                owner: "acme".to_string(),
                repo: "widgets".to_string(),
                number: 7,
                repo_root: "/repo".to_string(),
            };
            let opened = host.post(
                "/repo",
                Command::OpenTarget {
                    target,
                    replace: false,
                },
            );
            assert!(opened.recv_timeout(WAIT)?.is_ok());
            let published = std::iter::from_fn(|| events.recv_timeout(WAIT).ok())
                .any(|event| matches!(event, Event::ViewPublished { .. }));
            assert!(published, "the actor's events did not reach the sender");
            Ok(())
        })
    }

    fn ledger_git(root: &std::path::Path, args: &[&str]) {
        let out = std::process::Command::new("git")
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
    }

    #[test]
    fn a_threshold_knowledge_edit_moves_the_repo_setup_settings() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let repo = dir.path().join("ledger");
        std::fs::create_dir_all(&repo)?;
        ledger_git(&repo, &["init", "-q", "-b", "main"]);
        std::fs::write(repo.join("CLAUDE.md"), "post through ledger::post")?;
        ledger_git(&repo, &["add", "-A"]);
        ledger_git(&repo, &["commit", "-q", "-m", "base"]);
        let root = repo.to_string_lossy().into_owned();
        let ports = Ports {
            git: Arc::new(er_git::CliGit),
            github: Arc::new(
                er_github::FakeGitHub::default()
                    .with_get_repo_info(Ok(("northwind".into(), "ledger".into()))),
            ),
        };
        er_store::root::with_process_test_storage_root(dir.path().join("storage"), || {
            let host = ServiceHost::new(ports, dir.path().join("config.toml"));
            let setups = host.repo_setups();
            setups.check(&root);
            let deadline = Instant::now() + WAIT;
            let threshold = |setups: &RepoSetups| {
                setups
                    .view(&root)
                    .settings
                    .map(|settings| settings.stale_threshold_pct)
            };
            while threshold(setups).is_none() {
                assert!(Instant::now() < deadline, "{:#?}", setups.view(&root));
                std::thread::sleep(Duration::from_millis(20));
            }
            assert_eq!(threshold(setups), Some(30));
            let before = setups.revision();

            host.knowledge_edit(
                &er_git::CliGit,
                Some(&root),
                "northwind/ledger",
                er_protocol::KnowledgeEdit::SetThreshold { pct: 45 },
            )?;

            assert!(setups.revision() > before);
            assert_eq!(threshold(setups), Some(45));
            Ok(())
        })
    }
}
