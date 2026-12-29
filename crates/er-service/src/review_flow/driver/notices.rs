use er_core::review_flow::{FlowDepth, FlowState, ReviewFlow};
use er_core::task_target::BackgroundTaskTarget;
use er_protocol::NoticeLevel;

pub(super) fn flow_notice_level(flow: &ReviewFlow) -> NoticeLevel {
    match flow.state {
        FlowState::Failed { .. } => NoticeLevel::Error,
        _ => NoticeLevel::Success,
    }
}

pub(super) fn flow_notification_message(
    flow: &ReviewFlow,
    target: &BackgroundTaskTarget,
    draining: bool,
) -> String {
    let subject = if target.branch_label.is_empty() {
        format!("Review flow ({})", target.scope)
    } else {
        format!("Review flow for {} ({})", target.branch_label, target.scope)
    };
    match &flow.state {
        FlowState::Triaging => format!("{subject} started triage."),
        FlowState::Skipped => format!("{subject} was skipped by triage."),
        FlowState::AwaitingConfirmation => format!(
            "{subject} is ready for Deep review confirmation. Estimated cost ${:.2}; latency {} seconds.",
            flow.estimated_cost.unwrap_or_default(),
            flow.estimated_latency_seconds.unwrap_or_default()
        ),
        FlowState::Finding => {
            let depth = match flow.depth {
                Some(FlowDepth::Quick) => "Quick",
                Some(FlowDepth::Standard) => "Standard",
                Some(FlowDepth::Deep) => "Deep",
                None => "planned",
            };
            let lens_label = if flow.lenses.len() == 1 {
                "lens"
            } else {
                "lenses"
            };
            format!(
                "{subject} is running {depth} finders across {} {lens_label}.",
                flow.lenses.len()
            )
        }
        FlowState::Verifying => format!("{subject} is verifying finder results."),
        FlowState::Done {
            kept,
            dropped,
            awaiting_accept,
        } if flow.arena_run_id.is_none() && flow.successful_arbiter_provider.is_none() => {
            let providers = if flow.successful_finder_providers.is_empty() {
                String::new()
            } else {
                format!(
                    " Finder providers: {}.",
                    flow.successful_finder_providers.join(", ")
                )
            };
            let _ = (kept, dropped, awaiting_accept);
            format!("{subject} finished with no candidates to verify.{providers}")
        }
        FlowState::Done {
            kept,
            dropped,
            awaiting_accept,
        } => {
            let outcome = if *awaiting_accept > 0 {
                format!("{awaiting_accept} findings await acceptance")
            } else {
                format!("kept {kept}, dropped {dropped}")
            };
            let providers = if flow.providers_used.is_empty() {
                String::new()
            } else {
                format!(" Providers: {}.", flow.providers_used.join(", "))
            };
            let cross_provider_note =
                if flow.successful_arbiter_provider.is_some() && flow.providers_used.len() < 2 {
                    " The arbiter used one provider, so no cross-provider check ran."
                } else {
                    ""
                };
            format!("{subject} finished; {outcome}.{providers}{cross_provider_note}")
        }
        FlowState::Failed { reason } => format!("{subject} failed: {reason}"),
        FlowState::Cancelled if draining => {
            format!("{subject} was cancelled; background work is draining.")
        }
        FlowState::Cancelled => format!("{subject} was cancelled."),
        FlowState::Interrupted { unfinished } => format!(
            "{subject} was interrupted; {unfinished} unfinished stage(s) can be re-run."
        ),
    }
}
