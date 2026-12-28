use er_protocol::{RepoSetup, RepoSetupStatus, TaskLogLine};

use crate::input::keys::OverlayAction;
use crate::screen::setup::{description, startable};
use crate::screen::view::SetupPane;

pub const REPO_SETUP: &str = "Repo setup";

const PROGRESS_LINES: usize = 8;

pub const GRACE: std::time::Duration = std::time::Duration::from_millis(700);

pub struct SetupPanel {
    pub setup: RepoSetup,
    pub progress: Vec<String>,
    pub scroll: usize,
    pub auto: bool,
    pub quiet_until: Option<std::time::Instant>,
    seen: u64,
    written: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetupStep {
    Stay,
    Close,
    Later,
    Start,
    Accept,
}

impl SetupPanel {
    pub fn new(setup: RepoSetup, auto: bool) -> Self {
        Self {
            setup,
            progress: Vec::new(),
            scroll: 0,
            auto,
            quiet_until: None,
            seen: 0,
            written: None,
        }
    }

    pub fn root(&self) -> &str {
        &self.setup.root
    }

    pub fn pane(&self) -> SetupPane {
        pane(&self.setup)
    }

    pub fn refresh(&mut self, setup: RepoSetup, log: &[TaskLogLine]) {
        if setup.task_id != self.setup.task_id {
            self.progress.clear();
        }
        if !log.is_empty() {
            self.progress = progress_lines(log);
        }
        if pane(&setup) != self.pane() {
            self.scroll = 0;
        }
        self.setup = setup;
    }
}

pub fn pane(setup: &RepoSetup) -> SetupPane {
    match setup.status {
        RepoSetupStatus::NeverSetUp | RepoSetupStatus::Stale => SetupPane::Offer,
        RepoSetupStatus::Running => SetupPane::Progress,
        RepoSetupStatus::Done if setup.summary.is_some() => SetupPane::Summary,
        RepoSetupStatus::Current if setup.summary.is_some() => SetupPane::Summary,
        RepoSetupStatus::Current => SetupPane::Offer,
        RepoSetupStatus::Failed => SetupPane::Failed,
        RepoSetupStatus::Done | RepoSetupStatus::Checking | RepoSetupStatus::Unavailable => {
            SetupPane::Waiting
        }
    }
}

pub fn key(panel: &mut SetupPanel, action: OverlayAction) -> SetupStep {
    use OverlayAction as O;
    if panel
        .quiet_until
        .is_some_and(|until| std::time::Instant::now() < until)
    {
        return SetupStep::Stay;
    }
    let pane = panel.pane();
    match action {
        O::StartSetup
            if matches!(pane, SetupPane::Offer | SetupPane::Failed) && startable(&panel.setup) =>
        {
            SetupStep::Start
        }
        O::SelectRow => match pane {
            SetupPane::Summary => SetupStep::Accept,
            SetupPane::Progress => SetupStep::Close,
            SetupPane::Offer if panel.auto => SetupStep::Stay,
            SetupPane::Offer | SetupPane::Failed if startable(&panel.setup) => SetupStep::Start,
            SetupPane::Offer | SetupPane::Failed | SetupPane::Waiting => SetupStep::Stay,
        },
        O::SecondaryRow
            if pane == SetupPane::Summary
                && startable(&panel.setup)
                && panel
                    .setup
                    .plan
                    .as_ref()
                    .is_some_and(|plan| !plan.unchanged) =>
        {
            SetupStep::Start
        }
        O::Close if panel.setup.offer => SetupStep::Later,
        O::Close => SetupStep::Close,
        O::Next | O::ScrollDetail(_) | O::Prev => {
            let by = match action {
                O::ScrollDetail(by) => by,
                O::Prev => -1,
                _ => 1,
            };
            panel.scroll = panel.scroll.saturating_add_signed(by);
            SetupStep::Stay
        }
        _ => SetupStep::Stay,
    }
}

pub fn progress_lines(log: &[TaskLogLine]) -> Vec<String> {
    let status: Vec<String> = log
        .iter()
        .filter(|line| line.source == "status")
        .map(|line| line.text.clone())
        .collect();
    let skip = status.len().saturating_sub(PROGRESS_LINES);
    status.into_iter().skip(skip).collect()
}

pub fn hub_row(setup: Option<&RepoSetup>) -> (String, bool) {
    (description(setup), setup.is_some())
}

pub fn open(host: &er_service::ServiceHost, root: &str, auto: bool) -> SetupPanel {
    let setups = host.repo_setups();
    if auto {
        setups.check(root);
    } else {
        setups.recheck(root);
    }
    let mut panel = SetupPanel::new(setups.view(root), auto);
    panel.seen = setups.revision();
    refresh(host, &mut panel);
    panel
}

pub fn refresh(host: &er_service::ServiceHost, panel: &mut SetupPanel) -> bool {
    let setups = host.repo_setups();
    let revision = setups.revision();
    let mut moved = false;
    if revision != panel.seen {
        panel.seen = revision;
        let setup = setups.view(panel.root());
        if setup != panel.setup {
            if setup.task_id != panel.setup.task_id {
                panel.written = None;
            }
            panel.refresh(setup, &[]);
            moved = true;
        }
    }
    let Some(id) = panel.setup.task_id.clone() else {
        return moved;
    };
    let written = host.tasks().log_written(&id);
    if written.is_none() || written == panel.written {
        return moved;
    }
    panel.written = written;
    let progress = progress_lines(&host.tasks().log(&id));
    if progress != panel.progress {
        panel.progress = progress;
        moved = true;
    }
    moved
}

pub fn offered(
    host: &er_service::ServiceHost,
    root: &str,
    asked: &mut std::collections::HashSet<String>,
    seen: &mut (String, u64),
    now: std::time::Instant,
) -> Option<SetupPanel> {
    let setups = host.repo_setups();
    setups.check(root);
    let revision = setups.revision();
    if asked.contains(root) || (seen.0 == root && seen.1 == revision) {
        return None;
    }
    *seen = (root.to_owned(), revision);
    if !setups.offers(root) {
        return None;
    }
    asked.insert(root.to_owned());
    let mut panel = open(host, root, true);
    panel.quiet_until = Some(now + GRACE);
    Some(panel)
}

pub enum Done {
    Stay,
    Close,
    Refused(String),
}

pub fn act(host: &er_service::ServiceHost, panel: &mut SetupPanel, step: SetupStep) -> Done {
    let root = panel.root().to_owned();
    match step {
        SetupStep::Stay => Done::Stay,
        SetupStep::Close => Done::Close,
        SetupStep::Later => match host.repo_setups().dismiss(&root) {
            Ok(()) => Done::Close,
            Err(error) => {
                refresh(host, panel);
                Done::Refused(error.message)
            }
        },
        SetupStep::Accept => {
            host.repo_setups().accept(&root);
            Done::Close
        }
        SetupStep::Start => {
            let commit = panel.setup.plan.as_ref().map(|plan| plan.commit.clone());
            match host.start_repo_setup(&root, &commit.unwrap_or_default()) {
                Ok(_) => {
                    panel.auto = false;
                    refresh(host, panel);
                    Done::Stay
                }
                Err(error) => {
                    refresh(host, panel);
                    Done::Refused(error.message)
                }
            }
        }
    }
}
