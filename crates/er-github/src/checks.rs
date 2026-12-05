use anyhow::{Context, Result};

use crate::{default_handle, CliGitHub, GhError};

const CHECK_RUNS_MAX_BYTES: usize = 2 * 1024 * 1024;
const SUMMARY_MAX_CHARS: usize = 240;
const FAILING_CONCLUSIONS: [&str; 4] = ["failure", "timed_out", "cancelled", "action_required"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FailedCheck {
    pub name: String,
    pub summary: String,
    pub url: Option<String>,
}

pub fn parse_failed_check_runs(json: &str) -> Result<Vec<FailedCheck>> {
    let value: serde_json::Value = serde_json::from_str(json).context("invalid check-runs JSON")?;
    let runs = value["check_runs"].as_array().cloned().unwrap_or_default();
    Ok(runs
        .iter()
        .filter(|run| {
            run["conclusion"]
                .as_str()
                .is_some_and(|conclusion| FAILING_CONCLUSIONS.contains(&conclusion))
        })
        .map(|run| FailedCheck {
            name: run["name"].as_str().unwrap_or_default().to_string(),
            summary: failure_summary(&run["output"]),
            url: run["html_url"]
                .as_str()
                .filter(|url| !url.is_empty())
                .map(str::to_string),
        })
        .collect())
}

fn failure_summary(output: &serde_json::Value) -> String {
    let first_line = |key: &str| {
        output[key]
            .as_str()
            .and_then(|text| text.lines().map(str::trim).find(|line| !line.is_empty()))
            .map(str::to_string)
    };
    let line = first_line("title")
        .or_else(|| first_line("summary"))
        .unwrap_or_default();
    line.chars().take(SUMMARY_MAX_CHARS).collect()
}

impl CliGitHub {
    pub(crate) fn failed_checks_remote(
        &self,
        owner: &str,
        repo: &str,
        head_oid: &str,
    ) -> Result<Vec<FailedCheck>, GhError> {
        let body = self.api_get_bounded(
            &format!("repos/{owner}/{repo}/commits/{head_oid}/check-runs?per_page=100"),
            CHECK_RUNS_MAX_BYTES,
        )?;
        parse_failed_check_runs(&String::from_utf8_lossy(&body)).map_err(GhError::from)
    }
}

pub fn gh_failed_checks(owner: &str, repo: &str, head_oid: &str) -> Result<Vec<FailedCheck>> {
    default_handle()
        .failed_checks_remote(owner, repo, head_oid)
        .map_err(anyhow::Error::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_failing_runs_are_kept_with_a_one_line_summary() {
        let json = r#"{"check_runs":[
            {"name":"build","conclusion":"success","html_url":"u1","output":{"title":"ok","summary":""}},
            {"name":"lint","conclusion":"failure","html_url":"https://ci/lint","output":{"title":"2 errors","summary":"detail"}},
            {"name":"test","conclusion":"timed_out","html_url":"","output":{"title":null,"summary":"\n  \nTimed out after 30m\nmore"}},
            {"name":"slow","conclusion":null,"html_url":"u3","output":{"title":"running"}},
            {"name":"cancelled","conclusion":"cancelled","output":{}}
        ]}"#;
        let failed = parse_failed_check_runs(json).unwrap();
        assert_eq!(
            failed,
            vec![
                FailedCheck {
                    name: "lint".into(),
                    summary: "2 errors".into(),
                    url: Some("https://ci/lint".into()),
                },
                FailedCheck {
                    name: "test".into(),
                    summary: "Timed out after 30m".into(),
                    url: None,
                },
                FailedCheck {
                    name: "cancelled".into(),
                    summary: String::new(),
                    url: None,
                },
            ]
        );
    }

    #[test]
    fn a_long_summary_is_cut_on_a_character_boundary() {
        let title = "é".repeat(400);
        let json = format!(
            r#"{{"check_runs":[{{"name":"n","conclusion":"failure","output":{{"title":"{title}"}}}}]}}"#
        );
        let failed = parse_failed_check_runs(&json).unwrap();
        assert_eq!(failed[0].summary.chars().count(), SUMMARY_MAX_CHARS);
    }

    #[test]
    fn malformed_json_is_an_error() {
        assert!(parse_failed_check_runs("nope").is_err());
    }
}
