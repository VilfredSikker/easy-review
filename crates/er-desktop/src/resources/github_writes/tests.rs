//! The review-submit error wording the page shows.

fn own_pr_approval_error() -> String {
    "GitHub does not allow approving your own pull request.".to_string()
}

fn is_own_pr_approval_error(raw: &str) -> bool {
    let lower = raw.to_lowercase();
    lower.contains("can not approve your own pull request")
        || lower.contains("cannot approve your own pull request")
}

fn is_one_pending_review_error(raw: &str) -> bool {
    raw.to_lowercase().contains("one pending review")
}

fn gh_review_submit_err(e: anyhow::Error) -> String {
    let raw = e.to_string();
    if is_own_pr_approval_error(&raw) {
        return own_pr_approval_error();
    }
    // Typed, not textual: a PR number or SHA containing "422" used to earn
    // these hints for a failure GitHub never called unprocessable.
    let unprocessable = matches!(
        e.downcast_ref::<er_engine::github::GhError>(),
        Some(er_engine::github::GhError::Unprocessable { .. })
    );
    er_service::with_review_hints(raw, unprocessable)
}

#[cfg(unix)]
fn classified_review_fixture() -> er_engine::github::GhError {
    use std::os::unix::process::ExitStatusExt;
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../er-github/tests/fixtures/gh/api_422_review_string_errors.synthetic");
    let stdout = std::fs::read(dir.join("stdout")).unwrap();
    let stderr = std::fs::read(dir.join("stderr")).unwrap();
    let exit: i32 = std::fs::read_to_string(dir.join("exit"))
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    let output = std::process::Output {
        status: std::process::ExitStatus::from_raw(exit << 8),
        stdout,
        stderr,
    };
    er_engine::github::classify(Ok(output), true, false).unwrap_err()
}

#[cfg(unix)]
#[test]
fn unprocessable_keeps_githubs_message_for_the_message_checks() {
    let error = classified_review_fixture();
    assert!(matches!(
        error,
        er_engine::github::GhError::Unprocessable { .. }
    ));
    let message = error.to_string();
    assert!(is_one_pending_review_error(&message), "{message}");
    assert!(is_own_pr_approval_error(&message), "{message}");
    assert_eq!(
        gh_review_submit_err(anyhow::Error::from(error)),
        "GitHub does not allow approving your own pull request."
    );
}

#[test]
fn the_422_hint_needs_a_typed_error() {
    let textual = gh_review_submit_err(anyhow::anyhow!("gh: failed on PR #4220 (HTTP 500)"));
    assert!(!textual.contains("Likely causes"), "{textual}");

    let typed = gh_review_submit_err(anyhow::Error::from(
        er_engine::github::GhError::Unprocessable {
            message: "pull_request_review_thread.line must be part of the diff".into(),
        },
    ));
    assert!(typed.contains("Likely causes"), "{typed}");
}

#[test]
fn one_pending_review_refusal_is_detected_from_github_422() {
    let raw = r#"gh: Unprocessable Entity (HTTP 422) ({"message":"Unprocessable Entity","errors":["user_id can only have one pending review per pull request"]})"#;
    assert!(is_one_pending_review_error(raw));
    assert!(!is_one_pending_review_error(
        "gh: Unprocessable Entity (HTTP 422) pull_request_review_thread.line must be part of the diff"
    ));
}

#[test]
fn own_pr_approval_error_is_detected_from_github_422() {
    let raw = r#"Failed to submit review: gh: Unprocessable Entity (HTTP 422) ({"errors":["Review Can not approve your own pull request"]})"#;
    assert!(is_own_pr_approval_error(raw));
    assert_eq!(
        gh_review_submit_err(anyhow::anyhow!(raw)),
        "GitHub does not allow approving your own pull request."
    );
}
