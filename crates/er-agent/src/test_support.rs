#[cfg(unix)]
use std::io::Write;
use std::path::Path;
#[cfg(unix)]
use std::process::{Command, Stdio};

#[expect(
    clippy::string_slice,
    reason = "every index comes from an ASCII needle match, so each is a char boundary"
)]
pub fn staged_script(script: &str, bucket: &str) -> String {
    let token = "__BUCKET__";
    let mut out = String::new();
    let mut rest = script;
    while let Some(start) = rest.find("'__BUCKET__") {
        let (before, tail) = rest.split_at(start);
        out.push_str(before);
        let Some(relative_end) = tail[1..].find('\'') else {
            break;
        };
        let end = 1 + relative_end;
        let word = &tail[1..end];
        let suffix = &word[token.len()..];
        out.push_str(&format!("\"${{ER_JOB_STAGING:-{token}}}{suffix}\""));
        rest = &tail[end + 1..];
    }
    out.push_str(rest);
    out.replace(token, bucket)
}

pub const STAGING_PREAMBLE: &str = r#"out="${ER_JOB_STAGING:?}"; [ -f "$out/diff-tmp" ] || printf 'test diff\n' > "$out/diff-tmp"; h=$(sha256sum "$out/diff-tmp" 2>/dev/null || shasum -a 256 "$out/diff-tmp"); h=${h%% *}"#;

pub const WRITE_REVIEW_SIDECARS: &str = r#"printf '{"version":1,"diff_hash":"%s","files":{}}' "$h" > "$out/review.json"; printf '{"version":1,"diff_hash":"%s","order":[],"groups":{}}' "$h" > "$out/order.json"; printf '{"version":1,"diff_hash":"%s","items":[]}' "$h" > "$out/checklist.json"; printf 'summary\n' > "$out/summary.md""#;

pub const WRITE_TRIAGE_SIDECAR: &str = r#"printf '{"version":1,"diff_hash":"%s","verdict":{"primary":"arena","experts":[]}}' "$h" > "$out/triage.json""#;

#[cfg(unix)]
pub fn write_executable_script(path: &Path, body: &str) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut child = Command::new("sh")
        .arg("-c")
        .arg("cat > \"$1\" && chmod 755 \"$1\"")
        .arg("sh")
        .arg(path)
        .stdin(Stdio::piped())
        .spawn()?;
    let written = child
        .stdin
        .take()
        .map(|mut stdin| stdin.write_all(body.as_bytes()));
    let status = child.wait()?;
    written.transpose()?;
    if !status.success() {
        return Err(std::io::Error::other(format!(
            "writing {} failed: {status}",
            path.display()
        )));
    }
    Ok(())
}

#[cfg(not(unix))]
pub fn write_executable_script(path: &Path, body: &str) -> std::io::Result<()> {
    std::fs::write(path, body)
}

pub fn claude_shell(name: &str, script: &str) -> std::io::Result<String> {
    use sha2::{Digest, Sha256};
    use std::sync::atomic::{AtomicUsize, Ordering};
    static STAGED: AtomicUsize = AtomicUsize::new(0);
    let quoted = script.replace('\'', r"'\''");
    let body =
        format!("#!/bin/sh\nprompt=\"$(cat)\"\nexec /bin/sh -c '{quoted}' '{name}' \"$prompt\"\n");
    let digest = format!("{:x}", Sha256::digest(body.as_bytes()));
    let dir = std::env::temp_dir().join(format!("er-claude-shell-{digest}"));
    let path = dir.join("claude");
    if !path.exists() {
        let staged = dir.join(format!(
            "claude.{}.{}",
            std::process::id(),
            STAGED.fetch_add(1, Ordering::SeqCst)
        ));
        write_executable_script(&staged, &body)?;
        std::fs::rename(&staged, &path)?;
    }
    Ok(path.to_string_lossy().into_owned())
}
