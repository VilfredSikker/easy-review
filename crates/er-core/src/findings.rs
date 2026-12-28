use crate::review::Finding;

pub fn matches_finding_id(stored_id: &str, target_id: &str, id_prefix: Option<&str>) -> bool {
    if stored_id == target_id {
        return true;
    }
    let Some(prefix) = id_prefix else {
        return false;
    };
    let prefixed = format!("{prefix}-{stored_id}");
    prefixed == target_id
        || stored_id == target_id.strip_prefix(&format!("{prefix}-")).unwrap_or("")
}

pub fn retain_findings(
    findings: &mut Vec<Finding>,
    target_id: &str,
    id_prefix: Option<&str>,
) -> bool {
    let before = findings.len();
    findings.retain(|f| !matches_finding_id(&f.id, target_id, id_prefix));
    findings.len() < before
}

pub fn apply_to_findings<F>(
    files: &mut [&mut Vec<Finding>],
    finding_id: &str,
    id_prefix: Option<&str>,
    f: &mut Option<F>,
) -> anyhow::Result<bool>
where
    F: FnOnce(&mut Finding) -> anyhow::Result<()>,
{
    for findings in files.iter_mut() {
        if let Some(finding) = findings
            .iter_mut()
            .find(|f| matches_finding_id(&f.id, finding_id, id_prefix))
        {
            let f = f
                .take()
                .ok_or_else(|| anyhow::anyhow!("apply_to_findings called after finding matched"))?;
            f(finding)?;
            return Ok(true);
        }
    }
    Ok(false)
}
