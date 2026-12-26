use crate::status::FileStatus;

pub mod context;
pub mod file_kind;
pub mod parse;
pub mod stats;

pub use context::{
    auto_context, next_context_step, pick_context_for_size, prev_context_step, shows_whole_file,
    CONTEXT_STEPS, DEFAULT_CONTEXT_LINES, FULL_CONTEXT, SIZE_LADDER,
};
pub use file_kind::{classify_path, FileKind};
pub use parse::{
    compact_files, compact_files_match, filter_raw_diff_by_paths, filter_raw_diff_exclude_globs,
    header_to_stub, lazy_files_with_compaction, parse_diff, parse_diff_headers,
    parse_file_at_offset, CompactionConfig, DiffFileHeader,
};
pub use stats::{DiffKindStats, FileDiffStat, ProdDiffStats};

#[derive(Debug, Clone)]
pub struct DiffLine {
    pub line_type: LineType,
    pub content: String,
    pub old_num: Option<usize>,
    pub new_num: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineType {
    Context,
    Add,
    Delete,
    Fold(usize),
}

#[derive(Debug, Clone)]
pub struct DiffHunk {
    pub header: String,
    pub old_start: usize,
    pub old_count: usize,
    pub new_start: usize,
    pub new_count: usize,
    pub lines: Vec<DiffLine>,
}

impl DiffFile {
    pub fn held_bytes(&self) -> usize {
        let hunks: usize = self
            .hunks
            .iter()
            .map(|hunk| {
                let lines: usize = hunk
                    .lines
                    .iter()
                    .map(|line| std::mem::size_of::<DiffLine>() + line.content.len())
                    .sum();
                std::mem::size_of::<DiffHunk>() + hunk.header.len() + lines
            })
            .sum();
        std::mem::size_of::<Self>() + self.path.len() + hunks
    }
}

impl DiffHunk {
    pub fn to_text(&self) -> String {
        let mut text = String::new();
        text.push_str(&self.header);
        text.push('\n');
        for line in &self.lines {
            let prefix = match line.line_type {
                LineType::Add => "+",
                LineType::Delete => "-",
                LineType::Context => " ",
                LineType::Fold(_) => continue,
            };
            text.push_str(prefix);
            text.push_str(&line.content);
            text.push('\n');
        }
        text
    }
}

#[derive(Debug, Clone)]
pub struct DiffFile {
    pub path: String,
    pub status: FileStatus,
    pub hunks: Vec<DiffHunk>,
    pub adds: usize,
    pub dels: usize,
    pub compacted: bool,
    pub raw_hunk_count: usize,
    pub similarity: Option<u8>,
}
