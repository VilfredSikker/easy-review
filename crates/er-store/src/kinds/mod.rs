pub mod accepted_findings;
pub mod activity;
pub mod annotation_cleanup;
pub mod annotation_store;
pub mod arbiter;
pub mod arch_map;
pub mod browser_annotations;
pub mod checklist_store;
pub mod diagrams;
pub mod experts;
pub mod finding_cleanup;
pub mod finding_responses;
pub mod knowledge;
pub mod loader;
pub mod memory;
pub mod memory_feedback;
pub mod panel_run;
pub mod pr_open_cache;
pub mod prepared_inputs;
pub mod professor;
pub mod projects_pins;
pub mod promotions;
pub mod release_update;
pub mod repo_profile;
pub mod repo_txn;
pub mod review;
pub mod review_cleanup;
pub mod review_rounds;
pub mod risk_rules;
pub mod scoped_overlay;
pub mod scoped_stamp;
pub mod session;
pub mod setup_dismissal;
pub mod tab_refresh;
pub mod tabs_record;
pub mod triage;
pub mod ui_annotations;
pub mod workflow_record;

use crate::{Registry, StoreError};

pub fn register(registry: &mut Registry) -> Result<(), StoreError> {
    annotation_store::register(registry)?;
    browser_annotations::register(registry)?;
    checklist_store::register(registry)?;
    register_ai_kinds(registry)?;
    session::register(registry)?;
    Ok(())
}

fn register_ai_kinds(registry: &mut Registry) -> Result<(), StoreError> {
    registry.register::<er_core::review::ErReview>()?;
    registry.register::<er_core::experts::ExpertReview>()?;
    registry.register::<er_core::professor::ProfessorReview>()?;
    registry.register::<er_core::triage::TriageReview>()?;
    registry.register::<er_core::arbiter::ArbiterReview>()?;
    registry.register::<er_core::tour::ErTour>()?;
    registry.register::<er_core::diagram::ErDiagram>()?;
    registry.register::<er_core::validation::ValidationReview>()?;
    registry.register::<er_core::scoped::ScopedReview>()?;
    registry.register::<er_core::scoped::ScopedProfessorReview>()?;
    registry.register::<er_core::scoped::ScopedExpertReview>()?;
    registry.register::<er_core::workflow::WorkflowRecord>()?;
    registry.register::<er_core::panel::PanelRun>()?;
    registry.register::<er_core::accepted_findings::AcceptedFindings>()?;
    registry.register::<er_core::accepted_validation::AcceptedValidation>()?;
    registry.register::<er_core::config::RiskRulesArtifact>()?;
    registry.register::<er_core::memory::MemoryArtifact>()?;
    registry.register::<er_core::knowledge::KnowledgeArtifact>()?;
    registry.register::<er_core::activity::ActivityJournal>()?;
    registry.register::<er_core::arch_map::ArchMapCache>()?;
    registry.register::<er_core::repo_profile::RepoProfile>()?;
    registry.register::<er_core::setup_dismissal::SetupDismissal>()?;
    registry.register_text("summary", "summary.md")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_production_kind_is_written_with_its_kind_and_payload() {
        let dir = tempfile::tempdir().unwrap();
        macro_rules! check {
            ($ty:ty, $slot:expr, $payload:expr) => {{
                let value: $ty = serde_json::from_value($payload).unwrap();
                crate::test_support::write_sidecar_slot(dir.path(), $slot, &value);
                let key =
                    crate::ArtifactKey::<$ty>::new(crate::Scope::dir(dir.path()).unwrap(), $slot)
                        .unwrap();
                let raw: serde_json::Value = serde_json::from_slice(
                    &std::fs::read(crate::ArtifactStore::new(dir.path()).path(&key)).unwrap(),
                )
                .unwrap();
                assert_eq!(raw["kind"], <$ty as crate::Artifact>::KIND);
                assert_eq!(
                    raw["version"].as_u64(),
                    Some(u64::from(<$ty as crate::Artifact>::VERSION))
                );
                assert_eq!(raw["payload"], serde_json::to_value(&value).unwrap());
            }};
        }
        check!(
            er_core::review::ErReview,
            (),
            serde_json::json!({"version": 1, "diff_hash": "h", "files": {}})
        );
        check!(
            er_core::experts::ExpertReview,
            crate::ExpertId::new("security").unwrap(),
            serde_json::json!({"version": 1, "expert_id": "security", "diff_hash": "h"})
        );
        check!(
            er_core::professor::ProfessorReview,
            (),
            serde_json::json!({"version": 1, "diff_hash": "h"})
        );
        check!(
            er_core::triage::TriageReview,
            (),
            serde_json::json!({"version": 1, "diff_hash": "h"})
        );
        check!(
            er_core::tour::ErTour,
            (),
            serde_json::json!({"version": 1, "diff_hash": "h"})
        );
        check!(
            er_core::annotations::ErQuestions,
            (),
            serde_json::json!({"version": 1, "diff_hash": "h"})
        );
        check!(
            er_core::annotations::ErNotes,
            (),
            serde_json::json!({"version": 1, "diff_hash": "h"})
        );
        check!(
            er_core::annotations::ErGithubComments,
            (),
            serde_json::json!({"version": 1, "diff_hash": "h"})
        );
        check!(
            er_core::arbiter::ArbiterReview,
            (),
            serde_json::json!({"version": 1, "diff_hash": "h"})
        );
        check!(
            er_core::checklist::ErOrder,
            (),
            serde_json::json!({"version": 1, "diff_hash": "h"})
        );
        check!(
            er_core::checklist::ErChecklist,
            (),
            serde_json::json!({"version": 1, "diff_hash": "h"})
        );
        check!(
            er_core::validation::ValidationReview,
            (),
            serde_json::json!({"version": 1, "diff_hash": "h"})
        );
        check!(
            er_core::scoped::ScopedReview,
            (),
            serde_json::json!({"version": 1})
        );
        check!(
            er_core::scoped::ScopedProfessorReview,
            (),
            serde_json::json!({"version": 1})
        );
        check!(
            er_core::scoped::ScopedExpertReview,
            crate::ExpertId::new("security").unwrap(),
            serde_json::json!({"version": 1, "expert_id": "security"})
        );
        check!(
            er_core::accepted_findings::AcceptedFindings,
            (),
            serde_json::json!({"version": 1, "findings": []})
        );
        check!(
            er_core::accepted_validation::AcceptedValidation,
            (),
            serde_json::json!({"version": 1, "outcomes": []})
        );
        check!(
            er_core::memory::MemoryArtifact,
            (),
            serde_json::json!({"repo": "acme/widgets", "entries": []})
        );
        check!(
            er_core::knowledge::KnowledgeArtifact,
            (),
            serde_json::json!({"repo": "northwind/ledger", "docs": [], "pending": []})
        );
        check!(
            er_core::activity::ActivityJournal,
            (),
            serde_json::json!({"repo": "northwind/ledger", "entries": []})
        );
        check!(
            er_core::arch_map::ArchMapCache,
            (),
            serde_json::json!({"repo": "northwind/ledger", "runs": []})
        );
        check!(
            er_core::repo_profile::RepoProfile,
            (),
            serde_json::json!({"repo": "acme/widgets"})
        );
        check!(
            er_core::browser_annotations::BrowserAnnotations,
            (),
            serde_json::json!({"next_number": 1, "annotations": []})
        );
        check!(
            er_core::setup_dismissal::SetupDismissal,
            (),
            serde_json::json!({"repo": "acme/widgets", "dismissed_at": "2026-12-22T00:00:00Z"})
        );
    }

    fn registry() -> Registry {
        let mut registry = Registry::new();
        register(&mut registry).unwrap();
        registry
    }

    #[test]
    fn registering_a_kind_twice_fails() {
        let mut registry = registry();
        assert!(register(&mut registry).is_err());
        assert!(annotation_store::register(&mut registry).is_err());
        assert!(checklist_store::register(&mut registry).is_err());
        assert!(register_ai_kinds(&mut registry).is_err());
        assert!(session::register(&mut registry).is_err());
    }
}
