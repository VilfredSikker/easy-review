use crate::prompts::CARD_AI_READ_BUDGET_LINE;
use er_core::diff::{filter_raw_diff_by_paths, DiffFile, DiffHunk};

const MAX_CONTEXT_BYTES: usize = 16 * 1024;
const MAX_DIFF_EXCERPT_BYTES: usize = 12 * 1024;
const WHOLE_FILE_EXCERPT_BYTES: usize = 6 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReviewedRev<'a> {
    PrHead(Option<&'a str>),
    Branch(&'a str),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeadOnDisk {
    CheckedOut,
    InRepository,
    Missing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReviewedHead<'a> {
    pub rev: ReviewedRev<'a>,
    pub on_disk: HeadOnDisk,
}

pub struct CardAiContextParams<'a> {
    pub repo_root: &'a str,
    pub base_branch: &'a str,
    pub current_branch: &'a str,
    pub head: Option<ReviewedHead<'a>>,
    pub files: &'a [DiffFile],
    pub raw_diff: Option<&'a str>,
    pub file: &'a str,
    pub hunk_index: usize,
    pub line_start: Option<usize>,
    pub line_content: Option<&'a str>,
    pub thread_body: &'a str,
    pub finding_title: Option<&'a str>,
    pub finding_description: Option<&'a str>,
}

pub fn build_card_ai_system_context(p: &CardAiContextParams<'_>) -> String {
    let mut out = String::new();
    out.push_str("## Repository\n\n");
    out.push_str(&format!("- **repo_root:** `{}`\n", p.repo_root));
    out.push_str(&format!("- **branch:** `{}`\n", p.current_branch));
    out.push_str(&format!("- **base:** `{}`\n", p.base_branch));
    match p.head.map(|h| h.rev) {
        Some(ReviewedRev::PrHead(Some(sha))) => {
            out.push_str(&format!("- **PR head:** `{sha}`\n"));
        }
        Some(ReviewedRev::PrHead(None)) => out.push_str("- **PR head:** unknown\n"),
        Some(ReviewedRev::Branch(name)) => {
            out.push_str(&format!("- **reviewed branch:** `{name}`\n"));
        }
        None => {}
    }
    out.push_str(
        "\nYou are reviewing code in **this** repository. Do not assume the working directory is the easy-review app repo.\n\n",
    );
    out.push_str(CARD_AI_READ_BUDGET_LINE);
    out.push('\n');

    if let Some(head) = p.head {
        out.push_str("\n## Revision under review\n\n");
        out.push_str(&revision_guidance(head, p.current_branch));
    }

    if let (Some(title), _) = (p.finding_title, p.finding_description) {
        out.push_str("\n## Linked finding\n\n");
        out.push_str(&format!("**Title:** {title}\n"));
        if let Some(desc) = p.finding_description {
            if !desc.trim().is_empty() {
                out.push_str(&format!("**Description:** {desc}\n"));
            }
        }
    }

    out.push_str("\n## Diff excerpt\n\n```diff\n");
    let excerpt = diff_excerpt_for_anchor(p);
    out.push_str(&excerpt);
    if !excerpt.ends_with('\n') {
        out.push('\n');
    }
    out.push_str("```\n");

    if let Some(lc) = p.line_content {
        if !lc.trim().is_empty() {
            out.push_str("\n## Anchor line content\n\n");
            out.push_str("```\n");
            out.push_str(lc);
            if !lc.ends_with('\n') {
                out.push('\n');
            }
            out.push_str("```\n");
        }
    }

    out.push_str("\n## Thread\n\n");
    out.push_str(p.thread_body);

    truncate_to_byte_cap(&mut out, MAX_CONTEXT_BYTES);
    out
}

fn revision_guidance(head: ReviewedHead<'_>, checkout: &str) -> String {
    let (what, subject, rev) = match head.rev {
        ReviewedRev::PrHead(sha) => ("the PR head", "The PR head", sha),
        ReviewedRev::Branch(name) => ("the reviewed branch", "The reviewed branch", Some(name)),
    };
    let named = rev.map_or(String::new(), |rev| format!(" `{rev}`"));
    if head.on_disk == HeadOnDisk::CheckedOut {
        return format!(
            "The working directory is checked out at {what}{named}, so files on disk are the code under review. Uncommitted local edits, if any, are not part of the reviewed diff.\n"
        );
    }
    let mut out = format!(
        "The working directory is the checkout at `{checkout}`. It is **not** {what}, so files on disk do not show the changes under review.\n\
         The diff excerpt below is authoritative for the changed lines.\n"
    );
    match (head.on_disk, rev) {
        (HeadOnDisk::InRepository, Some(rev)) => out.push_str(&format!(
            "{subject}{named} is in the local repository: read its version of a file with `git show {rev}:<path>` (and `git grep <pattern> {rev}`), not from disk.\n"
        )),
        _ => out.push_str(&format!(
            "{subject}{named} is not in the local repository. Files on disk show `{checkout}` (often the base) without these changes: judge the changed lines from the diff excerpt, and read disk only for code the diff does not touch.\n"
        )),
    }
    out
}

fn diff_excerpt_for_anchor(p: &CardAiContextParams<'_>) -> String {
    if let Some(df) = p.files.iter().find(|f| f.path == p.file) {
        if !df.hunks.is_empty() {
            let whole = df
                .hunks
                .iter()
                .map(DiffHunk::to_text)
                .collect::<Vec<_>>()
                .join("\n");
            let text = match df.hunks.get(p.hunk_index) {
                Some(hunk) if whole.len() > WHOLE_FILE_EXCERPT_BYTES => hunk.to_text(),
                _ => whole,
            };
            return truncate_str_by_bytes(&text, MAX_DIFF_EXCERPT_BYTES);
        }
    }
    if let Some(raw) = p.raw_diff {
        let filtered = filter_raw_diff_by_paths(raw, &[p.file.to_string()]);
        if !filtered.is_empty() {
            return truncate_str_by_bytes(&filtered, MAX_DIFF_EXCERPT_BYTES);
        }
    }
    format!("(no diff excerpt available for `{}`)\n", p.file)
}

fn truncate_str_by_bytes(s: &str, max: usize) -> String {
    if s.len() <= max {
        return s.to_string();
    }
    let mut end = max;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    let mut t = s.get(..end).unwrap_or_default().to_string();
    t.push_str("\n… (truncated)\n");
    t
}

fn truncate_to_byte_cap(s: &mut String, max: usize) {
    if s.len() <= max {
        return;
    }
    let mut end = max.saturating_sub(40);
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    s.truncate(end);
    s.push_str("\n\n… (context truncated)\n");
}

#[cfg(test)]
mod tests {
    use super::*;
    use er_core::diff::{DiffFile, DiffHunk, DiffLine, LineType};
    use er_core::status::FileStatus;

    fn sample_hunk() -> DiffHunk {
        DiffHunk {
            header: "@@ -1,1 +1,2 @@".to_string(),
            old_start: 1,
            old_count: 1,
            new_start: 1,
            new_count: 2,
            lines: vec![
                DiffLine {
                    line_type: LineType::Context,
                    content: "fn main() {}".to_string(),
                    old_num: Some(1),
                    new_num: Some(1),
                },
                DiffLine {
                    line_type: LineType::Add,
                    content: "    println!(\"hi\");".to_string(),
                    old_num: None,
                    new_num: Some(2),
                },
            ],
        }
    }

    #[test]
    fn context_includes_repo_and_hunk() {
        let file = DiffFile {
            path: "src/lib.rs".to_string(),
            status: FileStatus::Modified,
            hunks: vec![sample_hunk()],
            adds: 1,
            dels: 0,
            compacted: false,
            raw_hunk_count: 1,
            similarity: None,
        };
        let p = CardAiContextParams {
            repo_root: "/tmp/my-repo",
            base_branch: "main",
            current_branch: "feature/x",
            head: None,
            files: std::slice::from_ref(&file),
            raw_diff: None,
            file: "src/lib.rs",
            hunk_index: 0,
            line_start: Some(2),
            line_content: Some("+    println!(\"hi\");"),
            thread_body: "Please validate.",
            finding_title: Some("Missing check"),
            finding_description: Some("Input not validated."),
        };
        let ctx = build_card_ai_system_context(&p);
        assert!(ctx.contains("/tmp/my-repo"));
        assert!(ctx.contains("feature/x"));
        assert!(ctx.contains("@@ -1,1 +1,2 @@"));
        assert!(ctx.contains("println"));
        assert!(ctx.contains("~10"));
        assert!(!ctx.contains("~30 total"));
        assert!(!ctx.contains("~50 total"));
        assert!(ctx.contains("Missing check"));
    }

    fn sample_file(hunks: Vec<DiffHunk>) -> DiffFile {
        DiffFile {
            path: ".ci/deploy.yml".to_string(),
            status: FileStatus::Modified,
            raw_hunk_count: hunks.len(),
            hunks,
            adds: 1,
            dels: 0,
            compacted: false,
            similarity: None,
        }
    }

    fn params<'a>(file: &'a DiffFile, head: Option<ReviewedHead<'a>>) -> CardAiContextParams<'a> {
        CardAiContextParams {
            repo_root: "/work/acme-widgets",
            base_branch: "trunk",
            current_branch: "trunk",
            head,
            files: std::slice::from_ref(file),
            raw_diff: None,
            file: ".ci/deploy.yml",
            hunk_index: 0,
            line_start: Some(2),
            line_content: None,
            thread_body: "Is this still read from a variable?",
            finding_title: None,
            finding_description: None,
        }
    }

    const SHA: &str = "0123456789abcdef0123456789abcdef01234567";

    #[test]
    fn a_pr_head_in_the_repository_is_read_with_git_show() {
        let file = sample_file(vec![sample_hunk()]);
        let head = ReviewedHead {
            rev: ReviewedRev::PrHead(Some(SHA)),
            on_disk: HeadOnDisk::InRepository,
        };
        let ctx = build_card_ai_system_context(&params(&file, Some(head)));
        assert!(ctx.contains(&format!("- **PR head:** `{SHA}`")), "{ctx}");
        assert!(ctx.contains("## Revision under review"), "{ctx}");
        assert!(
            ctx.contains("the checkout at `trunk`. It is **not** the PR head"),
            "{ctx}"
        );
        assert!(ctx.contains("authoritative for the changed lines"), "{ctx}");
        assert!(ctx.contains(&format!("`git show {SHA}:<path>`")), "{ctx}");
        assert!(!ctx.contains("not in the local repository"), "{ctx}");
    }

    #[test]
    fn a_missing_pr_head_says_disk_shows_the_checkout() {
        let file = sample_file(vec![sample_hunk()]);
        let head = ReviewedHead {
            rev: ReviewedRev::PrHead(Some(SHA)),
            on_disk: HeadOnDisk::Missing,
        };
        let ctx = build_card_ai_system_context(&params(&file, Some(head)));
        assert!(ctx.contains(&format!("- **PR head:** `{SHA}`")), "{ctx}");
        assert!(ctx.contains("It is **not** the PR head"), "{ctx}");
        assert!(ctx.contains("authoritative for the changed lines"), "{ctx}");
        assert!(
            ctx.contains(&format!(
                "The PR head `{SHA}` is not in the local repository"
            )),
            "{ctx}"
        );
        assert!(ctx.contains("Files on disk show `trunk`"), "{ctx}");
        assert!(!ctx.contains("git show"), "{ctx}");
    }

    #[test]
    fn a_checked_out_pr_head_reads_from_disk() {
        let file = sample_file(vec![sample_hunk()]);
        let head = ReviewedHead {
            rev: ReviewedRev::PrHead(Some(SHA)),
            on_disk: HeadOnDisk::CheckedOut,
        };
        let ctx = build_card_ai_system_context(&params(&file, Some(head)));
        assert!(
            ctx.contains(&format!("checked out at the PR head `{SHA}`")),
            "{ctx}"
        );
        assert!(!ctx.contains("**not**"), "{ctx}");
    }

    #[test]
    fn a_working_tree_ask_keeps_its_wording() {
        let file = sample_file(vec![sample_hunk()]);
        let ctx = build_card_ai_system_context(&params(&file, None));
        let expected = format!(
            "## Repository\n\n- **repo_root:** `/work/acme-widgets`\n- **branch:** `trunk`\n- **base:** `trunk`\n\nYou are reviewing code in **this** repository. Do not assume the working directory is the easy-review app repo.\n\n{CARD_AI_READ_BUDGET_LINE}\n\n## Diff excerpt\n\n"
        );
        assert!(ctx.starts_with(&expected), "{ctx}");
        assert!(!ctx.contains("Revision under review"), "{ctx}");
        assert!(!ctx.contains("PR head"), "{ctx}");
    }

    fn hunk_at(new_start: usize, body: &str) -> DiffHunk {
        DiffHunk {
            header: format!("@@ -{new_start},1 +{new_start},1 @@"),
            old_start: new_start,
            old_count: 1,
            new_start,
            new_count: 1,
            lines: vec![DiffLine {
                line_type: LineType::Add,
                content: body.to_string(),
                old_num: None,
                new_num: Some(new_start),
            }],
        }
    }

    #[test]
    fn a_small_file_shows_all_its_hunks() {
        let file = sample_file(vec![hunk_at(3, "first"), hunk_at(60, "second")]);
        let ctx = build_card_ai_system_context(&params(&file, None));
        assert!(ctx.contains("@@ -3,1 +3,1 @@"), "{ctx}");
        assert!(ctx.contains("@@ -60,1 +60,1 @@"), "{ctx}");
    }

    #[test]
    fn a_large_file_shows_only_the_anchor_hunk() {
        let big = "y".repeat(WHOLE_FILE_EXCERPT_BYTES);
        let file = sample_file(vec![hunk_at(3, "first"), hunk_at(60, &big)]);
        let ctx = build_card_ai_system_context(&params(&file, None));
        assert!(ctx.contains("@@ -3,1 +3,1 @@"), "{ctx}");
        assert!(!ctx.contains("@@ -60,1 +60,1 @@"), "{ctx}");
    }
}
