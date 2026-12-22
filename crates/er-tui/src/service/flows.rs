//! The review flows: the AI hub's Review rows by the tab's flow, the
//! progress and results overlays, and what each says once the holder actor
//! answers. A row only asks: the host builds the flow command on its worker
//! and the actor runs it (ADR 0074), and the results are read there too.

use std::collections::HashSet;

use er_service::front_end::ai::review_flow::{FlowState, ReviewFlow};
use er_service::front_end::review_flow_driver::{EarlierDeepRun, ReviewFlowResults};
use er_service::{FlowRequest, LiveReviewFlow, Reply, ServiceHost, TabContent, WorkspaceError};

use crate::input::keys::OverlayAction;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    Start { scope: String, full: bool },
    Confirm(String),
    Decline(String),
    Cancel(String),
    Progress(String),
    Results { er_dir: String, run_id: String },
    Noop,
}

impl Act {
    pub fn request(self) -> Option<(FlowRequest, Ask)> {
        Some(match self {
            Self::Start { scope, full } => (FlowRequest::Start { scope, full }, Ask::Start),
            Self::Confirm(er_dir) => (FlowRequest::Confirm { er_dir }, Ask::Confirm),
            Self::Decline(er_dir) => (FlowRequest::Decline { er_dir }, Ask::Decline),
            Self::Cancel(er_dir) => (FlowRequest::Cancel { er_dir }, Ask::Cancel),
            Self::Progress(_) | Self::Results { .. } | Self::Noop => return None,
        })
    }
}

#[derive(Clone)]
pub struct FlowFacts {
    er_dir: String,
    scope: String,
    live: Option<Box<LiveReviewFlow>>,
    has_diff: bool,
    rounds_counted: bool,
    earlier: Vec<EarlierDeepRun>,
}

impl FlowFacts {
    pub fn of(content: &TabContent, live: Option<&LiveReviewFlow>) -> Self {
        Self {
            er_dir: content.context.er_dir.clone(),
            scope: content.tab.mode.fetch_scope().to_string(),
            live: live.cloned().map(Box::new),
            has_diff: !content.diff.files.is_empty(),
            rounds_counted: content
                .ai
                .state
                .rounds
                .as_ref()
                .is_some_and(|rounds| !rounds.rounds.is_empty()),
            earlier: Vec::new(),
        }
    }

    #[must_use]
    pub fn with_earlier(self, earlier: Vec<&EarlierDeepRun>) -> Self {
        Self {
            earlier: earlier.into_iter().cloned().collect(),
            ..self
        }
    }
}

/// One Review row: label, description, whether it is live, what it does.
pub type Row = (&'static str, String, bool, Act);

/// The Review rows at the top of the AI hub, in order: the row by
/// the flow's state, then the Deep decline, the progress row and the cancel
/// the state adds.
pub fn rows(facts: &FlowFacts) -> Vec<Row> {
    let er_dir = facts.er_dir.clone();
    let start = || {
        let about = format!("Start review flow on the active {} diff", facts.scope);
        let act = Act::Start {
            scope: facts.scope.clone(),
            full: false,
        };
        ("Review", about, facts.has_diff, act)
    };
    let live = facts.live.as_deref();
    let draining = live.is_some_and(|live| live.draining);
    let flow = live.map(|live| &live.flow);
    let running = flow.is_some_and(|flow| {
        matches!(
            flow.state,
            FlowState::Triaging | FlowState::Finding | FlowState::Verifying
        )
    });
    let awaiting = flow.is_some_and(|flow| flow.state == FlowState::AwaitingConfirmation);
    let first = match flow {
        _ if draining => (
            "Review stopping",
            "Owned review work is still stopping".into(),
            false,
            Act::Noop,
        ),
        None => start(),
        Some(flow) if awaiting => {
            let description = format!("{} · Enter confirms Deep", estimate(flow));
            ("Review", description, true, Act::Confirm(er_dir.clone()))
        }
        Some(flow) if running => {
            let description = match flow.state {
                FlowState::Triaging => "Triage is running · open task progress",
                FlowState::Finding => "Finding reviewers are running · open task progress",
                _ => "Deep verification is running · open task progress",
            };
            let act = Act::Progress(er_dir.clone());
            ("Review", description.into(), true, act)
        }
        Some(flow) => match (&flow.state, &flow.arena_run_id) {
            (
                FlowState::Done {
                    awaiting_accept, ..
                },
                Some(run_id),
            ) if *awaiting_accept > 0 => {
                let description =
                    format!("{awaiting_accept} findings waiting to accept · open results");
                let act = Act::Results {
                    er_dir: er_dir.clone(),
                    run_id: run_id.clone(),
                };
                ("Review", description, true, act)
            }
            (
                FlowState::Done {
                    awaiting_accept, ..
                },
                None,
            ) if *awaiting_accept > 0 => {
                let (_, _, enabled, act) = start();
                let about = "Previous review is complete; start a new Review".into();
                ("Review", about, enabled, act)
            }
            _ => start(),
        },
    };
    let mut rows = vec![first];
    if awaiting {
        let about = "Decline the pending Deep review".into();
        rows.push((
            "Cancel Deep review",
            about,
            true,
            Act::Decline(er_dir.clone()),
        ));
    }
    if flow.is_some() && (!running || draining) {
        let about = "Inspect the captured plan, models, and task status".into();
        rows.push((
            "Review task progress",
            about,
            true,
            Act::Progress(er_dir.clone()),
        ));
    }
    let idle = !running && !awaiting && !draining;
    for earlier in facts.earlier.iter().filter(|_| idle) {
        let started: String = earlier.created_at.chars().take(16).collect();
        let about = format!(
            "{} findings waiting to accept from the Deep review of {} UTC · open results",
            earlier.awaiting_accept,
            started.replace('T', " ")
        );
        let act = Act::Results {
            er_dir: earlier.er_dir.clone(),
            run_id: earlier.run_id.clone(),
        };
        rows.push(("Earlier Deep results", about, true, act));
    }
    if facts.rounds_counted && idle {
        let about = format!(
            "Review every file of the active {} diff again, past the round cap",
            facts.scope
        );
        let act = Act::Start {
            scope: facts.scope.clone(),
            full: true,
        };
        rows.push(("Review everything again", about, facts.has_diff, act));
    }
    if running && !draining {
        let about = "Stop the running review".into();
        rows.push(("Cancel review", about, true, Act::Cancel(er_dir)));
    }
    rows
}

fn estimate(flow: &ReviewFlow) -> String {
    let minutes = |seconds: f64| (seconds / 60.0).ceil() as u64;
    match (flow.estimated_cost, flow.estimated_latency_seconds) {
        (Some(cost), Some(seconds)) => {
            format!("Estimated ${cost:.2} · about {} min", minutes(seconds))
        }
        (Some(cost), None) => format!("Estimated ${cost:.2}"),
        (None, Some(seconds)) => format!("About {} min", minutes(seconds)),
        (None, None) => "Deep review is ready to confirm".into(),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    Start,
    Confirm,
    Decline,
    Cancel,
    Rerun,
    SaveVerdicts,
    Accept { er_dir: String, run_id: String },
}

impl Ask {
    /// The status line's message, and the results to read again after an
    /// acceptance.
    pub fn landed(
        &self,
        reply: Result<Reply, WorkspaceError>,
    ) -> (Option<String>, Option<(String, String)>) {
        let said = match (self, reply) {
            (
                Self::Accept { er_dir, run_id },
                Ok(Reply::FlowAccepted {
                    accepted,
                    earlier_head,
                }),
            ) => {
                let reread = Some((er_dir.clone(), run_id.clone()));
                let from = if earlier_head {
                    " from an earlier head; run Validate to check them"
                } else {
                    ""
                };
                return (
                    Some(format!("Accepted {accepted} finding(s){from}")),
                    reread,
                );
            }
            (Self::Accept { .. }, Ok(_)) => return (None, None),
            (Self::Start | Self::Rerun, Err(WorkspaceError::RoundRefused(refused))) => {
                refused.note()
            }
            (Self::Accept { .. }, Err(error)) => format!("Could not accept findings: {error}"),
            (Self::Start, Ok(_)) => "Review started".into(),
            (Self::Confirm, Ok(_)) => "Deep review started".into(),
            (Self::Decline, Ok(_)) => "Deep review declined".into(),
            (Self::Cancel, Ok(_)) => "Review stopping".into(),
            (Self::Cancel, Err(_)) => "No running review to cancel".into(),
            (Self::Rerun, Ok(_)) => return (None, None),
            (Self::SaveVerdicts, Ok(_)) => "Verdicts saved".into(),
            (Self::SaveVerdicts, Err(error)) => format!("Could not save the verdicts: {error}"),
            (Self::Start | Self::Rerun, Err(error)) => format!("Review: {error}"),
            (Self::Confirm | Self::Decline, Err(error)) => format!("Deep review: {error}"),
        };
        (Some(said), None)
    }
}

pub struct Progress {
    pub er_dir: String,
    pub flow: ReviewFlow,
    pub selected: usize,
    pub detail_scroll: usize,
}

impl Progress {
    pub fn new(er_dir: String, flow: ReviewFlow) -> Self {
        Self {
            er_dir,
            flow,
            selected: 0,
            detail_scroll: 0,
        }
    }

    pub fn refresh(&mut self, latest: &ReviewFlow) {
        let selected_id = self.flow.tasks.get(self.selected).map(|task| &task.id);
        let next = selected_id
            .and_then(|id| latest.tasks.iter().position(|task| &task.id == id))
            .unwrap_or_else(|| self.selected.min(latest.tasks.len().saturating_sub(1)));
        if next != self.selected {
            self.detail_scroll = 0;
        }
        self.selected = next;
        self.flow = latest.clone();
    }
}

pub struct Results {
    pub found: ReviewFlowResults,
    pub selected: usize,
    pub selected_ids: HashSet<String>,
    pub detail_scroll: usize,
}

impl Results {
    pub fn new(results: ReviewFlowResults) -> Self {
        Self {
            found: results,
            selected: 0,
            selected_ids: HashSet::new(),
            detail_scroll: 0,
        }
    }
}

pub enum Then {
    Stay,
    Close,
    Notify(&'static str),
    /// Sends the request; `close` closes the overlay first.
    Send {
        request: FlowRequest,
        ask: Ask,
        close: bool,
    },
}

fn step(selected: &mut usize, detail_scroll: &mut usize, len: usize, action: &OverlayAction) {
    let to = match action {
        OverlayAction::Next if *selected + 1 < len => *selected + 1,
        OverlayAction::Prev if *selected > 0 => *selected - 1,
        OverlayAction::ScrollDetail(delta) => {
            *detail_scroll = if *delta < 0 {
                detail_scroll.saturating_sub(delta.unsigned_abs())
            } else {
                detail_scroll
                    .saturating_add(delta.unsigned_abs())
                    .min(10_000)
            };
            return;
        }
        _ => return,
    };
    *selected = to;
    *detail_scroll = 0;
}

pub fn progress_key(progress: &mut Progress, action: OverlayAction) -> Then {
    match action {
        OverlayAction::RerunReviewFlow => Then::Send {
            request: FlowRequest::Rerun {
                er_dir: progress.er_dir.clone(),
            },
            ask: Ask::Rerun,
            close: true,
        },
        OverlayAction::SaveVerdicts => {
            let (Some(_), Some(run_id)) = (
                &progress.flow.verdicts_save_error,
                &progress.flow.arena_run_id,
            ) else {
                return Then::Notify("There are no unsaved verdicts");
            };
            Then::Send {
                request: FlowRequest::SaveVerdicts {
                    er_dir: progress.er_dir.clone(),
                    run_id: run_id.clone(),
                },
                ask: Ask::SaveVerdicts,
                close: false,
            }
        }
        OverlayAction::Close => Then::Close,
        action => {
            let len = progress.flow.tasks.len();
            step(
                &mut progress.selected,
                &mut progress.detail_scroll,
                len,
                &action,
            );
            Then::Stay
        }
    }
}

pub fn results_key(results: &mut Results, action: OverlayAction) -> Then {
    match action {
        OverlayAction::ToggleFlowFinding => match results.found.findings.get(results.selected) {
            Some(finding) if finding.selectable => {
                if !results.selected_ids.remove(&finding.id) {
                    results.selected_ids.insert(finding.id.clone());
                }
                Then::Stay
            }
            Some(_) => Then::Notify("This finding cannot be accepted"),
            None => Then::Notify("There are no findings to select"),
        },
        OverlayAction::AcceptFlowFindings if results.selected_ids.is_empty() => {
            Then::Notify("Select at least one finding to accept")
        }
        OverlayAction::AcceptFlowFindings => {
            // In id order; a set orders them, since no TUI module sorts (the
            // thread scan).
            let ordered: std::collections::BTreeSet<_> = results.selected_ids.iter().collect();
            let finding_ids: Vec<String> = ordered.into_iter().cloned().collect();
            let (er_dir, run_id) = (&results.found.er_dir, &results.found.run_id);
            Then::Send {
                request: FlowRequest::Accept {
                    er_dir: er_dir.clone(),
                    run_id: run_id.clone(),
                    finding_ids,
                },
                ask: Ask::Accept {
                    er_dir: er_dir.clone(),
                    run_id: run_id.clone(),
                },
                close: false,
            }
        }
        OverlayAction::Close => Then::Close,
        action => {
            let len = results.found.findings.len();
            step(
                &mut results.selected,
                &mut results.detail_scroll,
                len,
                &action,
            );
            Then::Stay
        }
    }
}

/// Asks each listed tab's actor, once per bucket, to show a flow a dead
/// owner left: it marks records and starts nothing.
pub fn reconcile(host: &ServiceHost, seen: &mut HashSet<String>) {
    for entry in &host.registry().tabs_view().tabs {
        let workspace = entry.descriptor.workspace_key();
        let Some(content) = host.content(&workspace, entry.key) else {
            continue;
        };
        let er_dir = content.context.er_dir.clone();
        if seen.insert(er_dir.clone()) {
            let buckets = vec![er_dir];
            drop(host.post(&workspace, er_service::Command::Reconcile { buckets }));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts(rounds_counted: bool) -> FlowFacts {
        FlowFacts {
            er_dir: "/bucket".into(),
            scope: "branch".into(),
            live: None,
            has_diff: true,
            rounds_counted,
            earlier: Vec::new(),
        }
    }

    #[test]
    fn review_everything_again_shows_once_a_round_is_counted() {
        let labels = |facts: &FlowFacts| -> Vec<&'static str> {
            rows(facts).into_iter().map(|row| row.0).collect()
        };
        assert_eq!(labels(&facts(false)), ["Review"]);
        let counted = rows(&facts(true));
        assert_eq!(
            counted[0].3,
            Act::Start {
                scope: "branch".into(),
                full: false
            }
        );
        assert_eq!(counted[1].0, "Review everything again");
        assert_eq!(
            counted[1].3,
            Act::Start {
                scope: "branch".into(),
                full: true
            }
        );
        assert_eq!(
            counted[1].3.clone().request().map(|(request, _)| request),
            Some(FlowRequest::Start {
                scope: "branch".into(),
                full: true
            })
        );
    }

    #[test]
    fn an_earlier_deep_run_gets_a_row_that_opens_its_results() {
        let earlier = EarlierDeepRun {
            er_dir: "/bucket".into(),
            run_id: "deep-1".into(),
            created_at: "2026-12-01T10:30:00Z".into(),
            awaiting_accept: 3,
        };
        let older = EarlierDeepRun {
            run_id: "deep-0".into(),
            awaiting_accept: 1,
            ..earlier.clone()
        };
        let shown = rows(&facts(false).with_earlier(vec![&earlier, &older]));
        let offered: Vec<_> = shown
            .iter()
            .filter(|row| row.0 == "Earlier Deep results")
            .collect();
        assert_eq!(offered.len(), 2);
        assert!(offered[1].1.starts_with("1 findings"), "{}", offered[1].1);
        let row = offered[0];
        assert!(
            row.1.starts_with("3 findings") && row.1.contains("2026-12-01 10:30 UTC"),
            "{}",
            row.1
        );
        assert_eq!(
            row.3,
            Act::Results {
                er_dir: "/bucket".into(),
                run_id: "deep-1".into()
            }
        );
        let mut waiting = facts(false).with_earlier(vec![&earlier]);
        let mut flow = ReviewFlow::new("a newer diff");
        flow.state = FlowState::AwaitingConfirmation;
        waiting.live = Some(Box::new(LiveReviewFlow {
            er_dir: "/bucket".into(),
            flow,
            draining: false,
            run_targets: Vec::new(),
            rerun_stages: Vec::new(),
        }));
        assert!(rows(&waiting)
            .iter()
            .all(|row| row.0 != "Earlier Deep results"));
    }

    #[test]
    fn an_acceptance_from_an_earlier_head_points_at_validate() {
        let said = |earlier_head| {
            let ask = Ask::Accept {
                er_dir: "/bucket".into(),
                run_id: "deep-1".into(),
            };
            ask.landed(Ok(Reply::FlowAccepted {
                accepted: 2,
                earlier_head,
            }))
            .0
        };
        assert_eq!(said(false).as_deref(), Some("Accepted 2 finding(s)"));
        assert_eq!(
            said(true).as_deref(),
            Some("Accepted 2 finding(s) from an earlier head; run Validate to check them")
        );
    }
}
