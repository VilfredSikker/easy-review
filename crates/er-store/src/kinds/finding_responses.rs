use super::finding_cleanup::{sidecar_update, SidecarWrite};
use crate::layout::store;
use er_core::experts::{expert_by_id, ExpertReview};
use er_core::findings::apply_to_findings;
use er_core::professor::{ProfessorReview, PROFESSOR_ID_PREFIX};
use er_core::review::{AiResponse, ErReview, Finding};

fn iso_now() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let dur = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let secs = dur.as_secs();
    let days = secs / 86400;
    let remaining = secs % 86400;
    let hours = remaining / 3600;
    let minutes = (remaining % 3600) / 60;
    let seconds = remaining % 60;

    let mut year = 1970i32;
    let mut month = 1u32;
    let mut day = 1u32;
    let mut d = days as i64;
    loop {
        let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
        let ydays = if leap { 366 } else { 365 };
        if d < ydays {
            let month_days = [
                31,
                if leap { 29 } else { 28 },
                31,
                30,
                31,
                30,
                31,
                31,
                30,
                31,
                30,
                31,
            ];
            for (i, &md) in month_days.iter().enumerate() {
                if d < i64::from(md) {
                    month = (i + 1) as u32;
                    day = (d + 1) as u32;
                    break;
                }
                d -= i64::from(md);
            }
            break;
        }
        d -= ydays;
        year += 1;
    }
    format!("{year:04}-{month:02}-{day:02}T{hours:02}:{minutes:02}:{seconds:02}Z")
}

fn with_finding_mut<F>(er_dir: &str, finding_id: &str, f: F) -> anyhow::Result<()>
where
    F: FnOnce(&mut Finding) -> anyhow::Result<()>,
{
    let mut f = Some(f);
    if super::scoped_overlay::with_finding_in_overlay(er_dir, finding_id, &mut f)? {
        return Ok(());
    }

    let store = store();
    let scope = crate::Scope::dir(er_dir)?;

    let written = sidecar_update::<ErReview, _>(&store, &scope, (), |review| {
        let mut files: Vec<&mut Vec<Finding>> = review
            .files
            .values_mut()
            .map(|fr| &mut fr.findings)
            .collect();
        apply_to_findings(&mut files, finding_id, None, &mut f)
    })?;
    if written == SidecarWrite::Written {
        return Ok(());
    }

    let written = sidecar_update::<ProfessorReview, _>(&store, &scope, (), |prof| {
        let mut files: Vec<&mut Vec<Finding>> = prof
            .files
            .values_mut()
            .map(|pfr| &mut pfr.findings)
            .collect();
        apply_to_findings(&mut files, finding_id, Some(PROFESSOR_ID_PREFIX), &mut f)
    })?;
    if written == SidecarWrite::Written {
        return Ok(());
    }

    if let Ok(slots) = store.list::<ExpertReview>(&scope) {
        for slot in slots {
            let Some(def) = expert_by_id(slot.as_str()) else {
                continue;
            };
            let written = sidecar_update::<ExpertReview, _>(&store, &scope, slot, |expert| {
                let mut files: Vec<&mut Vec<Finding>> = expert
                    .files
                    .values_mut()
                    .map(|efr| &mut efr.findings)
                    .collect();
                apply_to_findings(&mut files, finding_id, Some(def.id_prefix), &mut f)
            })?;
            if written == SidecarWrite::Written {
                return Ok(());
            }
        }
    }

    anyhow::bail!("Finding not found: {finding_id}");
}

pub fn append_finding_response(
    er_dir: &str,
    finding_id: &str,
    text: &str,
) -> anyhow::Result<String> {
    let id = format!(
        "fr-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0)
    );
    let response_id = id.clone();
    with_finding_mut(er_dir, finding_id, |finding| {
        finding.responses.push(AiResponse {
            id,
            in_reply_to: String::new(),
            timestamp: iso_now(),
            text: text.to_string(),
            new_findings: Vec::new(),
        });
        Ok(())
    })?;
    Ok(response_id)
}

pub fn update_finding_response(
    er_dir: &str,
    finding_id: &str,
    response_id: &str,
    text: &str,
) -> anyhow::Result<()> {
    with_finding_mut(er_dir, finding_id, |finding| {
        let response = finding
            .responses
            .iter_mut()
            .find(|r| r.id == response_id)
            .ok_or_else(|| anyhow::anyhow!("Finding response not found: {response_id}"))?;
        response.text = text.to_string();
        Ok(())
    })
}

pub fn delete_finding_response(
    er_dir: &str,
    finding_id: &str,
    response_id: &str,
) -> anyhow::Result<()> {
    with_finding_mut(er_dir, finding_id, |finding| {
        let before = finding.responses.len();
        finding.responses.retain(|r| r.id != response_id);
        if finding.responses.len() == before {
            anyhow::bail!("Finding response not found: {response_id}");
        }
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{read_sidecar, read_sidecar_slot, write_sidecar, write_sidecar_slot};
    use er_core::review::{Confidence, ErFileReview, ErReview, Finding, RiskLevel};
    use std::collections::HashMap;

    #[test]
    fn append_and_update_finding_response() {
        let dir = tempfile::tempdir().unwrap();
        crate::root::with_test_storage_root(dir.path(), || {
            let er = dir.path();
            let finding = Finding {
                id: "f1".to_string(),
                severity: RiskLevel::Medium,
                lens: String::new(),
                category: "correctness".to_string(),
                raised_by: Vec::new(),
                providers: Vec::new(),
                title: "t".to_string(),
                description: "d".to_string(),
                hunk_index: None,
                line_start: None,
                line_end: None,
                line_content: String::new(),
                place: er_core::attach::Place::Original,
                suggestion: String::new(),
                existing_code: None,
                improved_code: None,
                fix_anchor: er_core::review::FixAnchor::NoFix,
                related_files: Vec::new(),
                outside_diff: false,
                pre_existing: false,
                confidence: Confidence::default(),
                verification_plan: String::new(),
                evidence: Vec::new(),
                responses: Vec::new(),
                resolved: false,
                resolved_note: String::new(),
                resolved_at: String::new(),
                promoted_to: None,
                pattern: String::new(),
                sites: Vec::new(),
                recurring: false,
                earlier_review: false,
                checked_line: None,
                context_before: Vec::new(),
                context_after: Vec::new(),
            };
            let review = ErReview {
                version: 1,
                diff_hash: "h".to_string(),
                created_at: String::new(),
                base_branch: String::new(),
                head_branch: String::new(),
                files: std::iter::once((
                    "a.rs".to_string(),
                    ErFileReview {
                        risk: RiskLevel::Low,
                        risk_reason: String::new(),
                        summary: String::new(),
                        findings: vec![finding],
                    },
                ))
                .collect::<HashMap<_, _>>(),
                file_hashes: HashMap::new(),
            };
            write_sidecar(er, &review);

            let id = append_finding_response(er.to_str().unwrap(), "f1", "first").unwrap();
            update_finding_response(er.to_str().unwrap(), "f1", &id, "updated").unwrap();

            let loaded: ErReview = read_sidecar(er);
            assert_eq!(
                loaded.files["a.rs"].findings[0].responses[0].text,
                "updated"
            );
        });
    }

    fn bare_finding(id: &str) -> Finding {
        Finding {
            id: id.to_string(),
            severity: RiskLevel::High,
            lens: String::new(),
            category: String::new(),
            raised_by: Vec::new(),
            providers: Vec::new(),
            title: "t".to_string(),
            description: "d".to_string(),
            hunk_index: None,
            line_start: None,
            line_end: None,
            line_content: String::new(),
            place: er_core::attach::Place::Original,
            suggestion: String::new(),
            existing_code: None,
            improved_code: None,
            fix_anchor: er_core::review::FixAnchor::NoFix,
            related_files: Vec::new(),
            outside_diff: false,
            pre_existing: false,
            confidence: Confidence::default(),
            verification_plan: String::new(),
            evidence: Vec::new(),
            responses: Vec::new(),
            resolved: false,
            resolved_note: String::new(),
            resolved_at: String::new(),
            promoted_to: None,
            pattern: String::new(),
            sites: Vec::new(),
            recurring: false,
            earlier_review: false,
            checked_line: None,
            context_before: Vec::new(),
            context_after: Vec::new(),
        }
    }

    #[test]
    fn append_response_routes_to_expert_sidecar() {
        use er_core::experts::{ExpertFileReview, ExpertReview};

        let dir = tempfile::tempdir().unwrap();
        crate::root::with_test_storage_root(dir.path(), || {
            let er = dir.path();
            std::fs::create_dir_all(er.join("experts")).unwrap();

            let expert = ExpertReview {
                version: 1,
                expert_id: "api".to_string(),
                diff_hash: "h".to_string(),
                diff_scope: String::new(),
                created_at: String::new(),
                summary: String::new(),
                files: std::iter::once((
                    "a.rs".to_string(),
                    ExpertFileReview {
                        findings: vec![bare_finding("1")],
                    },
                ))
                .collect::<HashMap<_, _>>(),
            };
            write_sidecar_slot(er, crate::ExpertId::new("api").unwrap(), &expert);

            append_finding_response(er.to_str().unwrap(), "api-1", "validated").unwrap();

            let loaded: ExpertReview = read_sidecar_slot(er, crate::ExpertId::new("api").unwrap());
            assert_eq!(
                loaded.files["a.rs"].findings[0].responses[0].text,
                "validated"
            );
        });
    }

    #[test]
    fn replying_to_a_finding_leaves_a_malformed_review_json_untouched() {
        use er_core::experts::{ExpertFileReview, ExpertReview};

        let dir = tempfile::tempdir().unwrap();
        crate::root::with_test_storage_root(dir.path(), || {
            let er = dir.path();
            std::fs::create_dir_all(er.join("experts")).unwrap();
            let corrupt = "{ not valid json";
            std::fs::write(er.join("review.json"), corrupt).unwrap();

            let expert = ExpertReview {
                version: 1,
                expert_id: "api".to_string(),
                diff_hash: "h".to_string(),
                diff_scope: String::new(),
                created_at: String::new(),
                summary: String::new(),
                files: std::iter::once((
                    "a.rs".to_string(),
                    ExpertFileReview {
                        findings: vec![bare_finding("1")],
                    },
                ))
                .collect::<HashMap<_, _>>(),
            };
            write_sidecar_slot(er, crate::ExpertId::new("api").unwrap(), &expert);

            append_finding_response(er.to_str().unwrap(), "api-1", "validated").unwrap();

            assert_eq!(
                std::fs::read_to_string(er.join("review.json")).unwrap(),
                corrupt,
                "a malformed sidecar is skipped, never rewritten"
            );
            let loaded: ExpertReview = read_sidecar_slot(er, crate::ExpertId::new("api").unwrap());
            assert_eq!(
                loaded.files["a.rs"].findings[0].responses[0].text,
                "validated"
            );
        });
    }

    #[test]
    fn replying_to_a_finding_leaves_a_newer_review_file_untouched() {
        use er_core::experts::{ExpertFileReview, ExpertReview};

        let dir = tempfile::tempdir().unwrap();
        crate::root::with_test_storage_root(dir.path(), || {
            let er = dir.path();
            std::fs::create_dir_all(er.join("experts")).unwrap();
            let newer = r#"{"version":2,"diff_hash":"h","files":{}}"#;
            std::fs::write(er.join("review.json"), newer).unwrap();

            let expert = ExpertReview {
                version: 1,
                expert_id: "api".to_string(),
                diff_hash: "h".to_string(),
                diff_scope: String::new(),
                created_at: String::new(),
                summary: String::new(),
                files: std::iter::once((
                    "a.rs".to_string(),
                    ExpertFileReview {
                        findings: vec![bare_finding("1")],
                    },
                ))
                .collect::<HashMap<_, _>>(),
            };
            write_sidecar_slot(er, crate::ExpertId::new("api").unwrap(), &expert);

            append_finding_response(er.to_str().unwrap(), "api-1", "validated").unwrap();

            assert_eq!(
                std::fs::read_to_string(er.join("review.json")).unwrap(),
                newer,
                "a newer file is left alone"
            );
            let loaded: ExpertReview = read_sidecar_slot(er, crate::ExpertId::new("api").unwrap());
            assert_eq!(
                loaded.files["a.rs"].findings[0].responses[0].text,
                "validated"
            );
        });
    }

    #[test]
    fn routes_general_and_expert_findings_independently() {
        use er_core::experts::{ExpertFileReview, ExpertReview};

        let dir = tempfile::tempdir().unwrap();
        crate::root::with_test_storage_root(dir.path(), || {
            let er = dir.path();
            std::fs::create_dir_all(er.join("experts")).unwrap();

            let review = ErReview {
                version: 1,
                diff_hash: "h".to_string(),
                created_at: String::new(),
                base_branch: String::new(),
                head_branch: String::new(),
                files: std::iter::once((
                    "a.rs".to_string(),
                    ErFileReview {
                        risk: RiskLevel::Low,
                        risk_reason: String::new(),
                        summary: String::new(),
                        findings: vec![bare_finding("f-1")],
                    },
                ))
                .collect::<HashMap<_, _>>(),
                file_hashes: HashMap::new(),
            };
            write_sidecar(er, &review);

            let expert = ExpertReview {
                version: 1,
                expert_id: "security".to_string(),
                diff_hash: "h".to_string(),
                diff_scope: String::new(),
                created_at: String::new(),
                summary: String::new(),
                files: std::iter::once((
                    "a.rs".to_string(),
                    ExpertFileReview {
                        findings: vec![bare_finding("2")],
                    },
                ))
                .collect::<HashMap<_, _>>(),
            };
            write_sidecar_slot(er, crate::ExpertId::new("security").unwrap(), &expert);

            append_finding_response(er.to_str().unwrap(), "f-1", "general-reply").unwrap();
            append_finding_response(er.to_str().unwrap(), "sec-2", "expert-reply").unwrap();

            let r: ErReview = read_sidecar(er);
            assert_eq!(
                r.files["a.rs"].findings[0].responses[0].text,
                "general-reply"
            );

            let e: ExpertReview = read_sidecar_slot(er, crate::ExpertId::new("security").unwrap());
            assert_eq!(
                e.files["a.rs"].findings[0].responses[0].text,
                "expert-reply"
            );
        });
    }

    #[test]
    fn corrupt_review_json_still_routes_to_expert() {
        use er_core::experts::{ExpertFileReview, ExpertReview};

        let dir = tempfile::tempdir().unwrap();
        crate::root::with_test_storage_root(dir.path(), || {
            let er = dir.path();
            std::fs::create_dir_all(er.join("experts")).unwrap();
            std::fs::write(er.join("review.json"), "{ not valid json").unwrap();

            let expert = ExpertReview {
                version: 1,
                expert_id: "security".to_string(),
                diff_hash: "h".to_string(),
                diff_scope: String::new(),
                created_at: String::new(),
                summary: String::new(),
                files: std::iter::once((
                    "a.rs".to_string(),
                    ExpertFileReview {
                        findings: vec![bare_finding("3")],
                    },
                ))
                .collect::<HashMap<_, _>>(),
            };
            write_sidecar_slot(er, crate::ExpertId::new("security").unwrap(), &expert);

            append_finding_response(er.to_str().unwrap(), "sec-3", "validated").unwrap();

            let loaded: ExpertReview =
                read_sidecar_slot(er, crate::ExpertId::new("security").unwrap());
            assert_eq!(
                loaded.files["a.rs"].findings[0].responses[0].text,
                "validated"
            );
        });
    }

    #[test]
    fn append_response_routes_to_professor_sidecar() {
        use er_core::professor::{ProfessorFileReview, ProfessorReview};

        let dir = tempfile::tempdir().unwrap();
        crate::root::with_test_storage_root(dir.path(), || {
            let er = dir.path();

            let prof = ProfessorReview {
                version: 1,
                diff_hash: "h".to_string(),
                diff_scope: String::new(),
                created_at: String::new(),
                focus_prompt: String::new(),
                summary: String::new(),
                files: std::iter::once((
                    "a.rs".to_string(),
                    ProfessorFileReview {
                        findings: vec![bare_finding("1")],
                    },
                ))
                .collect::<HashMap<_, _>>(),
            };
            write_sidecar(er, &prof);

            append_finding_response(er.to_str().unwrap(), "prof-1", "validated").unwrap();

            let loaded: ProfessorReview = read_sidecar(er);
            assert_eq!(
                loaded.files["a.rs"].findings[0].responses[0].text,
                "validated"
            );
        });
    }

    #[test]
    fn unknown_expert_sidecar_is_skipped() {
        use er_core::experts::{ExpertFileReview, ExpertReview};

        let dir = tempfile::tempdir().unwrap();
        crate::root::with_test_storage_root(dir.path(), || {
            let er = dir.path();
            std::fs::create_dir_all(er.join("experts")).unwrap();

            let review = ErReview {
                version: 1,
                diff_hash: "h".to_string(),
                created_at: String::new(),
                base_branch: String::new(),
                head_branch: String::new(),
                files: std::iter::once((
                    "a.rs".to_string(),
                    ErFileReview {
                        risk: RiskLevel::Low,
                        risk_reason: String::new(),
                        summary: String::new(),
                        findings: vec![bare_finding("1")],
                    },
                ))
                .collect::<HashMap<_, _>>(),
                file_hashes: HashMap::new(),
            };
            write_sidecar(er, &review);

            let unknown = ExpertReview {
                version: 1,
                expert_id: "made-up".to_string(),
                diff_hash: "h".to_string(),
                diff_scope: String::new(),
                created_at: String::new(),
                summary: String::new(),
                files: std::iter::once((
                    "a.rs".to_string(),
                    ExpertFileReview {
                        findings: vec![bare_finding("1")],
                    },
                ))
                .collect::<HashMap<_, _>>(),
            };
            write_sidecar_slot(er, crate::ExpertId::new("made-up").unwrap(), &unknown);

            append_finding_response(er.to_str().unwrap(), "1", "general-reply").unwrap();

            let r: ErReview = read_sidecar(er);
            assert_eq!(
                r.files["a.rs"].findings[0].responses[0].text,
                "general-reply"
            );

            let u: ExpertReview = read_sidecar_slot(er, crate::ExpertId::new("made-up").unwrap());
            assert!(u.files["a.rs"].findings[0].responses.is_empty());
        });
    }

    fn append_after_pause(
        store: &crate::ArtifactStore,
        scope: &crate::Scope,
        id: &str,
        text: &str,
    ) -> bool {
        let written = sidecar_update::<ErReview, _>(store, scope, (), |review| {
            std::thread::sleep(std::time::Duration::from_millis(80));
            let mut files: Vec<&mut Vec<Finding>> = review
                .files
                .values_mut()
                .map(|file| &mut file.findings)
                .collect();
            apply_to_findings(
                &mut files,
                id,
                None,
                &mut Some(|finding: &mut Finding| {
                    finding.responses.push(AiResponse {
                        id: text.to_string(),
                        in_reply_to: String::new(),
                        timestamp: "t1".to_string(),
                        text: text.to_string(),
                        new_findings: Vec::new(),
                    });
                    Ok(())
                }),
            )
        })
        .unwrap();
        written == SidecarWrite::Written
    }

    #[test]
    fn concurrent_appends_to_one_review_keep_both_responses() {
        let dir = tempfile::tempdir().unwrap();
        crate::root::with_process_test_storage_root(dir.path(), || {
            let er = dir.path();
            let review = ErReview {
                version: 1,
                diff_hash: "h".to_string(),
                created_at: String::new(),
                base_branch: String::new(),
                head_branch: String::new(),
                files: std::iter::once((
                    "a.rs".to_string(),
                    ErFileReview {
                        risk: RiskLevel::Low,
                        risk_reason: String::new(),
                        summary: String::new(),
                        findings: vec![bare_finding("f1"), bare_finding("f2")],
                    },
                ))
                .collect::<HashMap<_, _>>(),
                file_hashes: HashMap::new(),
            };
            write_sidecar(er, &review);

            let er_dir = er.to_string_lossy().into_owned();
            let barrier = std::sync::Arc::new(std::sync::Barrier::new(3));
            let spawn = |id: &'static str, text: &'static str| {
                let store = crate::layout::store();
                let scope = crate::Scope::dir(&er_dir).unwrap();
                let barrier = std::sync::Arc::clone(&barrier);
                std::thread::spawn(move || {
                    barrier.wait();
                    assert!(append_after_pause(&store, &scope, id, text));
                })
            };
            let first = spawn("f1", "first");
            let second = spawn("f2", "second");
            barrier.wait();
            first.join().unwrap();
            second.join().unwrap();

            let loaded: ErReview = read_sidecar(er);
            let findings = &loaded.files["a.rs"].findings;
            assert!(
                findings
                    .iter()
                    .any(|f| f.responses.iter().any(|r| r.text == "first")),
                "the first reply survived"
            );
            assert!(
                findings
                    .iter()
                    .any(|f| f.responses.iter().any(|r| r.text == "second")),
                "the second reply survived"
            );
        });
    }
}
