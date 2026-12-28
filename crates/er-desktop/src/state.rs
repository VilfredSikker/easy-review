use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, OnceLock};

use crate::line_commits_cache::LineCommitsCache;
use crate::watcher::{WatchStatusRecord, WatchStatusState};

// ADR 0072
#[derive(Clone)]
pub struct DesktopState {
    pub ports: er_service::front_end::Ports,
    pub service: Arc<er_service::ServiceHost>,
    pub view: crate::view_state::ViewStateHandle,
    pub app_owner: Arc<er_service::app_records::AppOwner>,
    pub terminals: crate::terminal::Terminals,
    pub pending_ai_replies: er_service::card_asks::AiReplyJobs,
    pub desktop_revision: Arc<AtomicU64>,
    pub watch_status: WatchStatusState,
    pub tauri_app_handle: Arc<Mutex<Option<tauri::AppHandle>>>,
    pub auto_triage_in_flight: er_service::app_records::auto_triage::AutoTriageInFlight,
    pub line_commits_cache: LineCommitsCache,
    pub log_cache: er_service::LogCache,
    pub repo_findings: er_service::RepoFindingsCache,
    pub knowledge_freshness: Arc<er_service::knowledge::resource::KnowledgeFreshness>,
    pub arch: Arc<er_service::arch::resource::ArchResources>,
    pub session: SessionClock,
    pub live_jobs: LiveJobs,
    pub live_tabs: LiveTabs,
    pub pending_reviews: crate::resources::pending_reviews::PendingReviews,
}

#[derive(Clone, Default)]
pub struct LiveJobs {
    seen: Arc<Mutex<Vec<er_protocol::ArenaRunJob>>>,
    flows: Arc<Mutex<Vec<er_protocol::ReviewFlowJob>>>,
    revision: Arc<AtomicU64>,
}

impl LiveJobs {
    pub fn observe(&self, now: &[er_protocol::ArenaRunJob]) -> u64 {
        self.compare(&self.seen, now)
    }

    pub fn observe_flows(&self, now: &[er_protocol::ReviewFlowJob]) -> u64 {
        self.compare(&self.flows, now)
    }

    fn compare<T: Clone + PartialEq>(&self, seen: &Mutex<Vec<T>>, now: &[T]) -> u64 {
        count_change(seen, &self.revision, now)
    }
}

#[derive(Clone, Default)]
pub struct LiveTabs {
    seen: Arc<Mutex<Vec<er_protocol::TabRow>>>,
    revision: Arc<AtomicU64>,
}

impl LiveTabs {
    pub fn observe(&self, now: &[er_protocol::TabRow]) -> u64 {
        count_change(&self.seen, &self.revision, now)
    }
}

fn count_change<T: Clone + PartialEq>(
    seen: &Mutex<Vec<T>>,
    revision: &AtomicU64,
    now: &[T],
) -> u64 {
    let mut seen = match seen.lock() {
        Ok(seen) => seen,
        Err(poisoned) => poisoned.into_inner(),
    };
    if seen.as_slice() != now {
        *seen = now.to_vec();
        revision.fetch_add(1, Ordering::AcqRel);
    }
    revision.load(Ordering::Acquire)
}

#[derive(Clone, Default)]
pub struct SessionClock {
    revision: Arc<AtomicU64>,
    wake: Arc<OnceLock<Sender<()>>>,
    pub update: Arc<Mutex<Option<er_protocol::AppUpdate>>>,
}

impl SessionClock {
    pub fn revision(&self) -> u64 {
        self.revision.load(Ordering::Acquire)
    }

    pub fn bump(&self) {
        self.revision.fetch_add(1, Ordering::AcqRel);
        self.wake();
    }

    pub fn wake(&self) {
        if let Some(wake) = self.wake.get() {
            let _ = wake.send(());
        }
    }

    pub fn wake_with(&self, wake: Sender<()>) {
        let _ = self.wake.set(wake);
    }

    pub fn clock(&self) -> WriteClock {
        WriteClock {
            revision: Arc::default(),
            wake: Arc::clone(&self.wake),
        }
    }

    pub fn set_watch_status(&self, status: &WatchStatusState, next: WatchStatusRecord) {
        let changed = match status.lock() {
            Ok(mut current) => {
                let changed = *current != next;
                *current = next;
                changed
            }
            Err(_) => false,
        };
        if changed {
            self.bump();
        }
    }
}

#[derive(Clone, Default)]
pub struct WriteClock {
    revision: Arc<AtomicU64>,
    wake: Arc<OnceLock<Sender<()>>>,
}

impl WriteClock {
    pub fn revision(&self) -> u64 {
        self.revision.load(Ordering::Acquire)
    }

    pub fn bump(&self) {
        self.revision.fetch_add(1, Ordering::AcqRel);
        if let Some(wake) = self.wake.get() {
            let _ = wake.send(());
        }
    }
}

// ADR 0015
pub async fn run_blocking<T, F>(f: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, String> + Send + 'static,
{
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| format!("blocking task failed: {e}"))?
}
