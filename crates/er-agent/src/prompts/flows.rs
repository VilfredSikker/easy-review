use super::{
    build_arena_round1_prompt_agent, build_arena_round2_prompt, build_arena_round3_prompt,
    build_expert_review_prompt_prepared_diff, build_review_prompt_prepared_diff,
    build_triage_review_prompt_prepared_diff, with_reviewed_ref_note,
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
    reviewed_ref_note: Option<&str>,
) -> String {
    with_reviewed_ref_note(
        build_triage_review_prompt_prepared_diff(scope, er_dir, diff_hash),
        reviewed_ref_note,
    )
}

pub struct FinderPromptInputs<'a> {
    pub lens: &'a str,
    pub scope: &'a str,
    pub er_dir: &'a str,
    pub base_branch: &'a str,
    pub branch_ref: &'a str,
    pub diff_hash: &'a str,
    pub reviewed_ref_note: Option<&'a str>,
}

pub fn review_flow_finder_prompt(inputs: &FinderPromptInputs<'_>) -> String {
    let prompt = if inputs.lens == "general" {
        build_review_prompt_prepared_diff(
            inputs.scope,
            inputs.er_dir,
            inputs.base_branch,
            inputs.branch_ref,
            inputs.diff_hash,
            None,
        )
    } else {
        build_expert_review_prompt_prepared_diff(
            inputs.scope,
            inputs.er_dir,
            inputs.lens,
            inputs.diff_hash,
            None,
        )
    };
    with_reviewed_ref_note(prompt, inputs.reviewed_ref_note)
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
            review_flow_triage_prompt("branch", "/er", HASH, NOTE),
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
}
