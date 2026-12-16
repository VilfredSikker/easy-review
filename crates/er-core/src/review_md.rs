pub const REVIEW_MD_FILE: &str = "review-md.md";
pub const MAX_FILE_BYTES: usize = 16 * 1024;
pub const MAX_TOTAL_BYTES: usize = 48 * 1024;
const MAX_CANDIDATES: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReviewMdSource {
    Git { repo_root: String, base_ref: String },
    Gh { repo_slug: String, base_ref: String },
    None,
}

pub fn candidate_paths(changed: &[String]) -> Vec<String> {
    let mut out: Vec<String> = vec!["REVIEW.md".to_string()];
    for path in changed {
        let mut folder = String::new();
        let parts: Vec<&str> = path.split('/').collect();
        for part in &parts[..parts.len().saturating_sub(1)] {
            if !folder.is_empty() {
                folder.push('/');
            }
            folder.push_str(part);
            let candidate = format!("{folder}/REVIEW.md");
            if !out.contains(&candidate) {
                out.push(candidate);
            }
        }
    }
    out.sort_by(|a, b| {
        let depth = |s: &str| s.matches('/').count();
        depth(a).cmp(&depth(b)).then_with(|| a.cmp(b))
    });
    out.truncate(MAX_CANDIDATES);
    out
}

pub fn read_text(bytes: Vec<u8>) -> Option<String> {
    let text = String::from_utf8(bytes).ok()?;
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_string())
}

pub fn render_review_md(base_ref: &str, files: &[(String, String)]) -> Option<String> {
    if files.is_empty() {
        return None;
    }
    let mut out = format!(
        "REVIEW.md files from the base branch ({base_ref}). Each applies to files under its folder.\n\n"
    );
    let total = files.len();
    for (i, (path, text)) in files.iter().enumerate() {
        let block = format!("## {path}\n\n{text}\n\n");
        if out.len() + block.len() > MAX_TOTAL_BYTES {
            out.push_str(&format!(
                "({} more REVIEW.md files not included)",
                total - i
            ));
            return Some(out);
        }
        out.push_str(&block);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn candidate_paths_cover_root_and_each_ancestor() {
        let changed = vec![
            "src/a/b.rs".to_string(),
            "src/c.rs".to_string(),
            "README.md".to_string(),
        ];
        assert_eq!(
            candidate_paths(&changed),
            vec!["REVIEW.md", "src/REVIEW.md", "src/a/REVIEW.md"]
        );
    }
}
