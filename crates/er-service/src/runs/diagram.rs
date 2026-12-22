//! The diagram run: one diagram, whose JSON from the agent the task host
//! writes into the bucket's `diagrams/`. Planned here as every other run is
//! (ADR 0074).

use er_agent::prompts;
use er_protocol::ErError;
use er_store::scratch::bucket_dir;

use super::{admit, filtered, launch, review_raw, target, RunTab};
use crate::tasks::{self, refused};

/// A diagram request whose kind and prompt were checked. A front end builds
/// it before it looks up the tab, so a bad kind is refused first.
#[derive(Debug)]
pub struct DiagramAsk {
    kind: String,
    custom_prompt: Option<String>,
}

impl DiagramAsk {
    pub fn new(kind: String, custom_prompt: Option<String>) -> Result<Self, ErError> {
        if !er_core::diagram::is_valid_diagram_kind(&kind) {
            return Err(refused(format!("Unknown diagram kind: {kind}")));
        }
        let custom_prompt = custom_prompt
            .map(|p| p.trim().to_string())
            .filter(|p| !p.is_empty());
        if kind == er_core::diagram::DIAGRAM_KIND_CUSTOM && custom_prompt.is_none() {
            return Err(refused("A custom diagram needs a prompt"));
        }
        Ok(Self {
            kind,
            custom_prompt,
        })
    }
}

pub fn diagram(run: &RunTab<'_>, ask: DiagramAsk) -> Result<(), ErError> {
    let DiagramAsk {
        kind,
        custom_prompt,
    } = ask;
    let content = run.content;
    let er_dir = content.context.er_dir.clone();
    admit(&er_dir)?;
    bucket_dir(&er_dir, Some(std::path::Path::new("diagrams")))
        .map_err(|e| refused(format!("Failed to create diagrams directory: {e}")))?;
    let raw = filtered(review_raw(&run.hooks.ports, content, "branch")?, content);
    if raw.trim().is_empty() {
        return Err(refused("Nothing to diagram"));
    }
    let diff_hash =
        er_store::kinds::prepared_inputs::ensure_diff_artifacts(&er_dir, &raw).map_err(refused)?;
    let output_file = er_core::diagram::diagram_output_file(&kind);
    let scope_label = if content.tab.identity().tour_context_is_pr() {
        "PR diff"
    } else {
        "branch diff"
    };
    let prompt = prompts::build_diagram_prompt_prepared_diff(
        scope_label,
        &er_dir,
        &output_file,
        &diff_hash,
        &kind,
        custom_prompt.as_deref(),
    );
    let output_path = er_store::kinds::diagrams::diagram_sidecar_path(&er_dir, &output_file)
        .ok_or_else(|| refused(format!("Invalid diagram output file: {output_file}")))?;
    let host_write = crate::agent_jobs::stage_job::HostWriteDiagram {
        output_path,
        kind: kind.clone(),
        diff_hash,
        custom_prompt,
    };
    let mut launch = launch(
        (run.hooks.config)(),
        &er_core::diagram::diagram_task_kind(&kind),
        "diagram",
        target(content, er_dir, "branch".to_string()),
        prompt,
        None,
    );
    launch.host_write_diagram = Some(host_write);
    tasks::enqueue(run.host, run.hooks, launch)
        .map(|_| ())
        .map_err(refused)
}

#[cfg(test)]
mod tests {
    use super::DiagramAsk;
    use er_protocol::ErErrorKind;

    fn refusal(kind: &str, prompt: Option<&str>) -> (ErErrorKind, String) {
        let err = DiagramAsk::new(kind.into(), prompt.map(str::to_string))
            .expect_err("the request was accepted");
        (err.kind, err.message)
    }

    #[test]
    fn a_diagram_of_an_unknown_kind_is_refused() {
        assert_eq!(
            refusal("bogus", None),
            (ErErrorKind::Refused, "Unknown diagram kind: bogus".into())
        );
        let custom = er_core::diagram::DIAGRAM_KIND_CUSTOM;
        assert_eq!(
            refusal(custom, Some("   ")),
            (
                ErErrorKind::Refused,
                "A custom diagram needs a prompt".into()
            )
        );
        let ask = DiagramAsk::new(custom.into(), Some("  the flows  ".into()))
            .unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(ask.custom_prompt.as_deref(), Some("the flows"));
        assert!(DiagramAsk::new("flows".into(), None).is_ok());
    }
}
