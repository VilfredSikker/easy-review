use sha2::{Digest, Sha256};

const READABLE_MAX_BYTES: usize = 80;

pub fn slugify(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '.' {
                c
            } else {
                '-'
            }
        })
        .collect::<String>()
        .trim_matches('-')
        .to_string()
}

pub fn slug_branch(branch: &str) -> String {
    named_slug(branch, &readable_part(branch))
}

pub fn readable_part(raw: &str) -> String {
    let slug = slugify(raw).to_lowercase();
    if slug.len() <= READABLE_MAX_BYTES {
        return slug;
    }
    let mut end = READABLE_MAX_BYTES;
    while !slug.is_char_boundary(end) {
        end -= 1;
    }
    slug.get(..end).map(str::to_string).unwrap_or(slug)
}

pub fn short_hash(raw: &str) -> String {
    let digest = Sha256::digest(raw.as_bytes());
    format!(
        "{:08x}",
        u32::from_be_bytes([digest[0], digest[1], digest[2], digest[3]])
    )
}

pub fn named_slug(raw: &str, readable: &str) -> String {
    format!("{readable}-{}", short_hash(raw))
}

pub fn repo_storage_slug(owner: &str, repo: &str) -> String {
    let repo = repo.strip_suffix(".git").unwrap_or(repo);
    let raw = format!("{owner}/{repo}").to_lowercase();
    named_slug(&raw, &readable_part(&raw))
}

pub fn pr_placeholder_branch(pr_number: u64) -> String {
    format!("pr/{pr_number}")
}

pub fn is_pr_placeholder_branch(name: &str) -> bool {
    name.strip_prefix("pr/")
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

pub fn storage_branches_match(expected: &str, stored: &str) -> bool {
    if expected == stored {
        return true;
    }
    slug_branch(expected) == slug_branch(stored)
}

pub fn summary_declares_branch(summary: &str) -> Option<String> {
    for line in summary.lines() {
        let trimmed = line.trim();
        let rest = trimmed
            .strip_prefix("# Branch Review:")
            .or_else(|| trimmed.strip_prefix("## Branch Review:"))
            .map(str::trim);
        if let Some(branch) = rest {
            if !branch.is_empty() {
                return Some(branch.to_string());
            }
        }
    }
    None
}

pub fn branch_declaration_is_real(branch: &str) -> bool {
    !branch.is_empty()
        && !branch.eq_ignore_ascii_case("unknown")
        && !branch.starts_with('<')
        && !is_pr_placeholder_branch(branch)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pr_placeholder_branch_round_trips_and_rejects_real_branches() {
        assert_eq!(pr_placeholder_branch(1560), "pr/1560");
        assert!(is_pr_placeholder_branch("pr/1560"));
        assert!(!is_pr_placeholder_branch("pr/"));
        assert!(!is_pr_placeholder_branch("pr/1560-fix"));
        assert!(!is_pr_placeholder_branch("fix/superviewer-manager"));
        assert!(!is_pr_placeholder_branch("unknown"));
        assert!(!is_pr_placeholder_branch(""));
    }

    #[test]
    fn different_owners_with_the_same_repo_name_get_different_folders() {
        let slug = repo_storage_slug("acme", "widgets");
        assert_eq!(slug, "acme-widgets-d782c874");
        assert_eq!(slug.len(), "acme-widgets-".len() + 8);
        assert_ne!(slug, repo_storage_slug("other", "widgets"));
        assert_eq!(
            repo_storage_slug("Acme", "My-Repo.git"),
            "acme-my-repo-80b59845"
        );
    }

    #[test]
    fn storage_branches_match_compares_slugs() {
        assert!(storage_branches_match("main", "main"));
        assert!(!storage_branches_match(
            "claude/dev-5067-remove-async-media-export",
            "dependabot/npm_and_yarn/foo",
        ));
    }

    #[test]
    fn storage_branches_match_keeps_slug_collisions_apart() {
        assert!(!storage_branches_match("feat/x", "feat-x"));
    }

    #[test]
    fn summary_declares_branch_parses_heading() {
        let md = "# Branch Review: claude/dev-5067\n\nBody.";
        assert_eq!(
            summary_declares_branch(md).as_deref(),
            Some("claude/dev-5067")
        );
    }
}
