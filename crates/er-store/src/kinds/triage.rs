use er_core::triage::TriageReview;

use crate::layout::read_found;

pub fn load_triage_review(er_dir: &str) -> Option<TriageReview> {
    read_found::<TriageReview>(er_dir, ())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::root::with_test_storage_root;
    use crate::test_support::write_sidecar_json;
    use er_core::triage::TriageVerdictPrimary;

    #[test]
    fn triage_file_written_by_an_agent_loads() {
        let dir = tempfile::TempDir::new().unwrap();
        with_test_storage_root(dir.path(), || {
            write_sidecar_json::<TriageReview>(
                dir.path(),
                serde_json::json!({"version":1,"diff_hash":"hash","first_impression":"small change","verdict":{"primary":"general"}}),
            );

            let triage =
                load_triage_review(dir.path().to_str().unwrap()).expect("the agent's triage");

            assert_eq!(triage.first_impression, "small change");
            assert_eq!(triage.verdict.primary, TriageVerdictPrimary::General);
        });
    }

    #[test]
    fn a_triage_file_for_another_version_reads_as_absent() {
        let dir = tempfile::TempDir::new().unwrap();
        with_test_storage_root(dir.path(), || {
            std::fs::write(
                dir.path().join("triage.json"),
                r#"{"version":2,"diff_hash":"hash","verdict":{"primary":"general"}}"#,
            )
            .unwrap();

            assert!(load_triage_review(dir.path().to_str().unwrap()).is_none());
        });
    }
}
