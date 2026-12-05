use er_core::professor::ProfessorReview;

use crate::layout::read_found;

pub fn load_professor_review(er_dir: &str) -> Option<ProfessorReview> {
    read_found::<ProfessorReview>(er_dir, ())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::root::with_test_storage_root;
    use crate::test_support::write_sidecar_json;

    #[test]
    fn professor_file_written_by_an_agent_loads() {
        let dir = tempfile::TempDir::new().unwrap();
        with_test_storage_root(dir.path(), || {
            write_sidecar_json::<ProfessorReview>(
                dir.path(),
                serde_json::json!({"version":1,"diff_hash":"hash","summary":"what the diff implements","files":{"a.rs":{"findings":[]}}}),
            );

            let professor =
                load_professor_review(dir.path().to_str().unwrap()).expect("the agent's professor");

            assert_eq!(professor.summary, "what the diff implements");
            assert!(professor.files.contains_key("a.rs"));
        });
    }

    #[test]
    fn a_professor_file_for_another_version_reads_as_absent() {
        let dir = tempfile::TempDir::new().unwrap();
        with_test_storage_root(dir.path(), || {
            std::fs::write(
                dir.path().join("professor.json"),
                r#"{"version":2,"diff_hash":"hash","summary":"from the future"}"#,
            )
            .unwrap();

            assert!(load_professor_review(dir.path().to_str().unwrap()).is_none());
        });
    }
}
