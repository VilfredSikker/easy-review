use super::{
    append_file_scope_if_present, build_arena_round1_prompt_agent, build_arena_round2_prompt,
    build_arena_round3_prompt, build_expert_review_prompt_prepared_diff,
    build_review_prompt_prepared_diff, build_triage_review_prompt_prepared_diff,
    proposals_output_section, with_knowledge_section, with_memory_section, with_parts_section,
    with_reviewed_ref_note,
};

pub fn arena_propose_prompt(
    annotated_path: &str,
    reviewer_name: &str,
    agent_kind: Option<&str>,
    review_md: Option<&str>,
    reviewed_ref_note: Option<&str>,
) -> String {
    with_reviewed_ref_note(
        build_arena_round1_prompt_agent(annotated_path, reviewer_name, agent_kind, review_md),
        reviewed_ref_note,
    )
}

pub fn arena_cross_prompt(
    patch_path: &str,
    reviewer_id: &str,
    round: u8,
    findings_json: &str,
    reviewed_ref_note: Option<&str>,
) -> String {
    with_reviewed_ref_note(
        build_arena_round2_prompt(patch_path, reviewer_id, round, findings_json),
        reviewed_ref_note,
    )
}

pub fn arena_arbiter_prompt(
    findings_summary_json: &str,
    anchored_diff: &str,
    review_md: Option<&str>,
    reviewed_ref_note: Option<&str>,
) -> String {
    with_reviewed_ref_note(
        build_arena_round3_prompt(findings_summary_json, anchored_diff, review_md),
        reviewed_ref_note,
    )
}

pub fn review_flow_triage_prompt(
    scope: &str,
    er_dir: &str,
    diff_hash: &str,
    context: RepoSections<'_>,
    reviewed_ref_note: Option<&str>,
) -> String {
    with_reviewed_ref_note(
        context.apply(build_triage_review_prompt_prepared_diff(
            scope, er_dir, diff_hash,
        )),
        reviewed_ref_note,
    )
}

#[derive(Debug, Clone, Copy, Default)]
pub struct RepoSections<'a> {
    pub memory: Option<&'a str>,
    pub knowledge: Option<&'a str>,
    pub parts: Option<&'a str>,
}

impl RepoSections<'_> {
    pub fn apply(self, prompt: String) -> String {
        with_knowledge_section(
            with_parts_section(with_memory_section(prompt, self.memory), self.parts),
            self.knowledge,
        )
    }
}

pub struct FinderPromptInputs<'a> {
    pub lens: &'a str,
    pub scope: &'a str,
    pub er_dir: &'a str,
    pub base_branch: &'a str,
    pub branch_ref: &'a str,
    pub diff_hash: &'a str,
    pub reviewed_ref_note: Option<&'a str>,
    pub context: RepoSections<'a>,
    pub changes_only: Option<ChangesOnlyFinder<'a>>,
}

pub struct ChangesOnlyFinder<'a> {
    pub overlay: &'a str,
    pub prior: &'a ChangesOnlyPrior,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PriorFinding {
    pub file: String,
    pub title: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ChangesOnlyPrior {
    pub open: Vec<PriorFinding>,
    pub dismissed: Vec<PriorFinding>,
}

pub fn review_flow_finder_prompt(inputs: &FinderPromptInputs<'_>) -> String {
    let overlay = inputs.changes_only.as_ref().map(|finder| finder.overlay);
    let prompt = if inputs.lens == "general" {
        build_review_prompt_prepared_diff(
            inputs.scope,
            inputs.er_dir,
            inputs.base_branch,
            inputs.branch_ref,
            inputs.diff_hash,
            overlay,
        )
    } else {
        build_expert_review_prompt_prepared_diff(
            inputs.scope,
            inputs.er_dir,
            inputs.lens,
            inputs.diff_hash,
            overlay,
        )
    };
    let prompt = match &inputs.changes_only {
        Some(finder) => {
            let mut prompt = append_file_scope_if_present(prompt, inputs.er_dir, overlay);
            prompt.push_str("\n\n");
            prompt.push_str(&proposals_output_section(inputs.er_dir));
            prompt.push_str(&changes_only_appendix(finder.prior));
            prompt
        }
        None => prompt,
    };
    with_reviewed_ref_note(inputs.context.apply(prompt), inputs.reviewed_ref_note)
}

fn prior_lines(rows: &[PriorFinding]) -> String {
    if rows.is_empty() {
        return "- none\n".to_string();
    }
    let mut lines = String::new();
    for row in rows {
        let title = serde_json::to_string(&row.title).unwrap_or_default();
        lines.push_str(&format!("- `{}`: {title}\n", row.file));
    }
    lines
}

// ADR 0107
pub fn changes_only_appendix(prior: &ChangesOnlyPrior) -> String {
    format!(
        "\n\n## Changes-only round\n\nAn earlier review round covered this diff. Only the files in `review-files.txt` changed since; review those and nothing else.\n\n### Still open from the earlier round\nEach of these was raised before and is still open. If the problem is still in the changed code, report it again with this exact title, word for word, so it reads as the same finding. Each title is shown as a JSON string; use the text inside the quotes, with any escape read as the character it stands for. If the change fixed it, leave it out.\n{}\n### Already answered\nThe person dismissed these. Do not raise them again, under this title or another:\n{}",
        prior_lines(&prior.open),
        prior_lines(&prior.dismissed),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const HASH: &str = "abc123abc123abc123abc123abc123abc123abc123abc123abc123abc123abc1";
    const NOTE: Option<&str> = Some("### Reviewed code\n- note");

    #[test]
    fn arena_round_prompts_end_with_the_reviewed_ref_note() {
        assert_eq!(
            arena_propose_prompt("/p", "reviewer", Some("security"), Some("rules"), NOTE),
            format!(
                "{}\n\n{}",
                build_arena_round1_prompt_agent("/p", "reviewer", Some("security"), Some("rules")),
                NOTE.unwrap_or_default()
            )
        );
        assert_eq!(
            arena_cross_prompt("/p", "r1", 2, "[]", None),
            build_arena_round2_prompt("/p", "r1", 2, "[]")
        );
        assert_eq!(
            arena_arbiter_prompt("{}", "@@", None, NOTE),
            format!(
                "{}\n\n{}",
                build_arena_round3_prompt("{}", "@@", None),
                NOTE.unwrap_or_default()
            )
        );
    }

    #[test]
    fn the_triage_prompt_is_the_prepared_diff_prompt_plus_the_note() {
        assert_eq!(
            review_flow_triage_prompt("branch", "/er", HASH, RepoSections::default(), NOTE),
            with_reviewed_ref_note(
                build_triage_review_prompt_prepared_diff("branch", "/er", HASH),
                NOTE
            )
        );
    }

    #[test]
    fn the_general_lens_gets_the_general_review_and_others_the_expert_review() {
        let inputs = |lens| FinderPromptInputs {
            lens,
            scope: "branch",
            er_dir: "/er",
            base_branch: "main",
            branch_ref: "feat",
            diff_hash: HASH,
            reviewed_ref_note: NOTE,
            context: RepoSections::default(),
            changes_only: None,
        };
        assert_eq!(
            review_flow_finder_prompt(&inputs("general")),
            with_reviewed_ref_note(
                build_review_prompt_prepared_diff("branch", "/er", "main", "feat", HASH, None),
                NOTE
            )
        );
        assert_eq!(
            review_flow_finder_prompt(&inputs("security")),
            with_reviewed_ref_note(
                build_expert_review_prompt_prepared_diff("branch", "/er", "security", HASH, None),
                NOTE
            )
        );
    }

    fn prior() -> ChangesOnlyPrior {
        ChangesOnlyPrior {
            open: vec![PriorFinding {
                file: "src/a.rs".to_string(),
                title: "Missing  null\ncheck".to_string(),
            }],
            dismissed: vec![PriorFinding {
                file: "src/b.rs".to_string(),
                title: "Retry loop never ends".to_string(),
            }],
        }
    }

    #[test]
    fn changes_only_appendix_lists_prior_titles() {
        let appendix = changes_only_appendix(&prior());
        assert!(appendix.contains("- `src/a.rs`: \"Missing  null\\ncheck\"\n"));
        assert!(appendix.contains("exact title, word for word"));
        let answered = appendix.split("### Already answered").nth(1).unwrap();
        assert!(answered.contains("- `src/b.rs`: \"Retry loop never ends\""));
        assert!(!answered.contains("Missing"));
        assert!(changes_only_appendix(&ChangesOnlyPrior::default()).contains("- none"));
    }

    #[test]
    fn a_changes_only_finder_writes_its_overlay_and_carries_the_prior_round() {
        let prior = prior();
        let prompt = review_flow_finder_prompt(&FinderPromptInputs {
            lens: "general",
            scope: "branch",
            er_dir: "/er",
            base_branch: "main",
            branch_ref: "feat",
            diff_hash: HASH,
            reviewed_ref_note: None,
            context: RepoSections::default(),
            changes_only: Some(ChangesOnlyFinder {
                overlay: "scoped/general.json",
                prior: &prior,
            }),
        });
        assert!(prompt.contains("/scoped/general.json` — the scoped overlay"));
        assert!(prompt.contains("review-files.txt"));
        assert!(prompt.ends_with(&changes_only_appendix(&prior)));
        assert!(prompt.contains(&proposals_output_section("/er")));
    }

    const MEMORY: Option<&str> = Some("### Repository memory\n- entries");

    #[test]
    fn no_memory_leaves_the_triage_and_finder_prompts_unchanged() {
        assert_eq!(
            review_flow_triage_prompt("branch", "/er", HASH, RepoSections::default(), None),
            build_triage_review_prompt_prepared_diff("branch", "/er", HASH)
        );
        for lens in ["general", "security"] {
            let base = if lens == "general" {
                build_review_prompt_prepared_diff("branch", "/er", "main", "feat", HASH, None)
            } else {
                build_expert_review_prompt_prepared_diff("branch", "/er", lens, HASH, None)
            };
            assert_eq!(
                review_flow_finder_prompt(&FinderPromptInputs {
                    lens,
                    scope: "branch",
                    er_dir: "/er",
                    base_branch: "main",
                    branch_ref: "feat",
                    diff_hash: HASH,
                    reviewed_ref_note: None,
                    context: RepoSections::default(),
                    changes_only: None,
                }),
                base
            );
        }
    }

    #[test]
    fn memory_lands_before_the_reviewed_ref_note_in_triage_and_finder_prompts() {
        assert_eq!(
            review_flow_triage_prompt(
                "branch",
                "/er",
                HASH,
                RepoSections {
                    memory: MEMORY,
                    knowledge: None,
                    parts: None,
                },
                NOTE
            ),
            format!(
                "{}\n\n{}\n\n{}",
                build_triage_review_prompt_prepared_diff("branch", "/er", HASH),
                MEMORY.unwrap_or_default(),
                NOTE.unwrap_or_default()
            )
        );
        let prior = prior();
        let prompt = review_flow_finder_prompt(&FinderPromptInputs {
            lens: "security",
            scope: "branch",
            er_dir: "/er",
            base_branch: "main",
            branch_ref: "feat",
            diff_hash: HASH,
            reviewed_ref_note: NOTE,
            context: RepoSections {
                memory: MEMORY,
                knowledge: None,
                parts: None,
            },
            changes_only: Some(ChangesOnlyFinder {
                overlay: "scoped/experts/security.json",
                prior: &prior,
            }),
        });
        assert!(prompt.ends_with(&format!(
            "{}\n\n{}\n\n{}",
            changes_only_appendix(&prior),
            MEMORY.unwrap_or_default(),
            NOTE.unwrap_or_default()
        )));
    }

    fn knowledge() -> String {
        er_core::knowledge::prompt::render_knowledge_section(&[
            er_core::knowledge::prompt::PromptDoc {
                id: "doc-posting".to_string(),
                title: "How postings balance".to_string(),
                body: "Postings sum to zero.".to_string(),
                paths: vec!["src/ledger/post.rs".to_string()],
                out_of_date: false,
            },
            er_core::knowledge::prompt::PromptDoc {
                id: "doc-close".to_string(),
                title: "Month-end close".to_string(),
                body: "Closing locks the period.".to_string(),
                paths: vec!["src/ledger/close.rs".to_string()],
                out_of_date: true,
            },
        ])
        .map(|rendered| rendered.section)
        .unwrap_or_default()
    }

    #[test]
    fn knowledge_lands_after_memory_and_before_the_note_in_triage_and_lens_prompts() {
        let knowledge = knowledge();
        let sections = RepoSections {
            memory: MEMORY,
            knowledge: Some(&knowledge),
            parts: None,
        };
        let tail = format!(
            "{}\n\n{knowledge}\n\n{}",
            MEMORY.unwrap_or_default(),
            NOTE.unwrap_or_default()
        );
        let triage = review_flow_triage_prompt("branch", "/er", HASH, sections, NOTE);
        assert!(triage.ends_with(&tail));
        for lens in ["general", "security", "performance"] {
            let finder = review_flow_finder_prompt(&FinderPromptInputs {
                lens,
                scope: "branch",
                er_dir: "/er",
                base_branch: "main",
                branch_ref: "feat",
                diff_hash: HASH,
                reviewed_ref_note: NOTE,
                context: sections,
                changes_only: None,
            });
            assert!(finder.ends_with(&tail), "{lens}");
        }
    }

    #[test]
    fn the_knowledge_section_names_the_matching_route_and_labels_the_out_of_date_doc() {
        let knowledge = knowledge();
        let prompt = review_flow_triage_prompt(
            "branch",
            "/er",
            HASH,
            RepoSections {
                memory: None,
                knowledge: Some(&knowledge),
                parts: None,
            },
            None,
        );
        assert!(prompt.contains("> Covers in this diff: src/ledger/post.rs"));
        assert!(prompt.contains(
            "### Doc 2, id `doc-close` (may be out of date)\n<<<ER_KNOWLEDGE_BEGIN>>>\n> Month-end close"
        ));
        assert!(prompt.contains(
            "### Doc 1, id `doc-posting`\n<<<ER_KNOWLEDGE_BEGIN>>>\n> How postings balance"
        ));
    }

    #[test]
    fn a_finder_offers_proposals_above_the_doc_ids_it_points_to() {
        let knowledge = knowledge();
        let finder = review_flow_finder_prompt(&FinderPromptInputs {
            lens: "security",
            scope: "branch",
            er_dir: "/er",
            base_branch: "main",
            branch_ref: "feat",
            diff_hash: HASH,
            reviewed_ref_note: NOTE,
            context: RepoSections {
                memory: MEMORY,
                knowledge: Some(&knowledge),
                parts: None,
            },
            changes_only: None,
        });
        let proposals = finder.find(er_core::proposals::PROPOSALS_FILE).unwrap();
        let doc_id = finder.find("### Doc 1, id `doc-posting`").unwrap();
        assert!(proposals < doc_id, "{finder}");
    }

    #[test]
    fn the_parts_section_lands_between_memory_and_knowledge_in_triage_and_lens_prompts() {
        let knowledge = knowledge();
        let parts = "## Parts this change touches, and the parts that import them\nTouched parts:\n- `ledger`";
        let sections = RepoSections {
            memory: MEMORY,
            knowledge: Some(&knowledge),
            parts: Some(parts),
        };
        let tail = format!(
            "{}\n\n{parts}\n\n{knowledge}\n\n{}",
            MEMORY.unwrap_or_default(),
            NOTE.unwrap_or_default()
        );
        let triage = review_flow_triage_prompt("branch", "/er", HASH, sections, NOTE);
        assert!(triage.ends_with(&tail));
        for lens in ["general", "security"] {
            let finder = review_flow_finder_prompt(&FinderPromptInputs {
                lens,
                scope: "branch",
                er_dir: "/er",
                base_branch: "main",
                branch_ref: "feat",
                diff_hash: HASH,
                reviewed_ref_note: NOTE,
                context: sections,
                changes_only: None,
            });
            assert!(finder.ends_with(&tail), "{lens}");
        }
    }
}
