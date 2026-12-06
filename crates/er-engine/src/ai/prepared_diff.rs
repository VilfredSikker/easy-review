pub use er_core::prepared_diff::{annotate_diff_raw, hunks_for_findings};
pub use er_store::kinds::prepared_inputs::{
    diff_tmp_hash, diff_tmp_len, ensure_diff_artifacts, ensure_review_inputs, read_diff_tmp,
    tour_input_dir,
};

pub fn ensure_review_inputs_from_config(
    er_dir: &str,
    raw: &str,
    repo_key: &str,
    review_md: Option<&str>,
) -> Result<String, String> {
    let config = crate::config::load_global_config();
    let rules = er_core::change_facts::OwnedRepoRules::from_config(
        &config,
        repo_key,
        crate::config::load_risk_rules_table(repo_key),
    );
    ensure_review_inputs(er_dir, raw, rules.as_rules(), review_md)
}
