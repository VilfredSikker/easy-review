use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use er_agent::jobs::JobSink;
use er_github::ports::Ports;

use crate::guard;

#[derive(Clone)]
pub struct WorkspaceDeps {
    ports: Ports,
    jobs: Option<Arc<dyn JobSink>>,
    post_session: Arc<Mutex<crate::github_posts::session::PostSession>>,
    app_registry: Option<Arc<crate::app_registry::AppRegistry>>,
    tasks: Option<crate::tasks::TaskHost>,
    ui_locks: BucketLocks,
}

impl WorkspaceDeps {
    pub fn new(ports: Ports) -> Self {
        Self {
            ports,
            jobs: None,
            post_session: Arc::new(Mutex::new(
                crate::github_posts::session::PostSession::default(),
            )),
            app_registry: None,
            tasks: None,
            ui_locks: BucketLocks::default(),
        }
    }

    #[must_use]
    pub fn with_tasks(mut self, tasks: crate::tasks::TaskHost) -> Self {
        self.tasks = Some(tasks);
        self
    }

    pub fn tasks(&self) -> Option<&crate::tasks::TaskHost> {
        self.tasks.as_ref()
    }

    #[must_use]
    pub fn with_app_registry(mut self, registry: Arc<crate::app_registry::AppRegistry>) -> Self {
        self.app_registry = Some(registry);
        self
    }

    pub fn app_registry(&self) -> Option<&Arc<crate::app_registry::AppRegistry>> {
        self.app_registry.as_ref()
    }

    #[must_use]
    pub fn with_jobs(mut self, jobs: Arc<dyn JobSink>) -> Self {
        self.jobs = Some(jobs);
        self
    }

    pub(crate) fn jobs(&self) -> Option<Arc<dyn JobSink>> {
        self.jobs.clone()
    }

    pub(crate) fn ui_locks(&self) -> &BucketLocks {
        &self.ui_locks
    }

    pub(crate) fn post_session(&self) -> &Arc<Mutex<crate::github_posts::session::PostSession>> {
        &self.post_session
    }

    pub fn ports(&self) -> &Ports {
        guard::assert_off_actor();
        &self.ports
    }
}

#[derive(Clone, Default)]
pub(crate) struct BucketLocks(Arc<Mutex<HashMap<String, Arc<Mutex<()>>>>>);

impl BucketLocks {
    pub(crate) fn holding<T>(&self, er_dir: &str, f: impl FnOnce() -> T) -> T {
        let lock = {
            let mut locks = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            Arc::clone(locks.entry(er_dir.to_string()).or_default())
        };
        let _held = lock.lock().unwrap_or_else(PoisonError::into_inner);
        f()
    }
}
