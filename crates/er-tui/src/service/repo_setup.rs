use er_protocol::{RepoSetup, RepoSetupStatus, TaskLogLine};

use crate::input::keys::OverlayAction;
use crate::screen::setup::{description, startable};
use crate::screen::view::SetupPane;

pub const REPO_SETUP: &str = "Repo setup";

const PROGRESS_LINES: usize = 8;

pub struct SetupPanel {
    pub setup: RepoSetup,
    pub progress: Vec<String>,
    pub scroll: usize,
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
    pub fn new(setup: RepoSetup) -> Self {
        Self {
            setup,
            progress: Vec::new(),
            scroll: 0,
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
    let pane = panel.pane();
    match action {
        O::SelectRow => match pane {
            SetupPane::Summary => SetupStep::Accept,
            SetupPane::Progress => SetupStep::Close,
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
    let open = setup.is_some_and(|setup| setup.status != RepoSetupStatus::Unavailable);
    (description(setup), open)
}

pub fn open(host: &er_service::ServiceHost, root: &str) -> SetupPanel {
    let setups = host.repo_setups();
    setups.check(root);
    let mut panel = SetupPanel::new(setups.view(root));
    refresh(host, &mut panel);
    panel
}

pub fn refresh(host: &er_service::ServiceHost, panel: &mut SetupPanel) -> bool {
    let setup = host.repo_setups().view(panel.root());
    let log = setup
        .task_id
        .as_deref()
        .map(|id| host.tasks().log(id))
        .unwrap_or_default();
    let progress = progress_lines(&log);
    let moved = setup != panel.setup || (!log.is_empty() && progress != panel.progress);
    panel.refresh(setup, &log);
    moved
}

pub fn offered(
    host: &er_service::ServiceHost,
    root: &str,
    asked: &mut std::collections::HashSet<String>,
) -> Option<SetupPanel> {
    let setups = host.repo_setups();
    setups.check(root);
    if asked.contains(root) || !setups.view(root).offer {
        return None;
    }
    asked.insert(root.to_owned());
    Some(open(host, root))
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
        SetupStep::Later => {
            host.repo_setups().dismiss(&root);
            Done::Close
        }
        SetupStep::Accept => {
            host.repo_setups().accept(&root);
            Done::Close
        }
        SetupStep::Start => match host.start_repo_setup(&root) {
            Ok(_) => {
                refresh(host, panel);
                Done::Stay
            }
            Err(error) => Done::Refused(error.message),
        },
    }
}
