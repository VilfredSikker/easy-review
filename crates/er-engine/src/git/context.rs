//! The context-line steps and the automatic pick, shared by the service and
//! the TUI so both choose the same count.

use super::{
    DiffFile, FileStatus, CONTEXT_STEPS, DEFAULT_CONTEXT_LINES, FULL_CONTEXT, SIZE_LADDER,
};

pub fn next_context_step(current: usize) -> Option<usize> {
    let next = CONTEXT_STEPS
        .iter()
        .copied()
        .find(|&step| step > current)
        .unwrap_or(FULL_CONTEXT);
    (next != current).then_some(next)
}

pub fn prev_context_step(current: usize) -> Option<usize> {
    (current > DEFAULT_CONTEXT_LINES).then(|| {
        CONTEXT_STEPS
            .iter()
            .rev()
            .copied()
            .find(|&step| step < current)
            .unwrap_or(DEFAULT_CONTEXT_LINES)
    })
}

pub fn shows_whole_file(file: &DiffFile) -> bool {
    file.status == FileStatus::Added && file.hunks.len() <= 1
}

pub fn auto_context(file: &DiffFile) -> Option<usize> {
    if file.compacted || shows_whole_file(file) {
        return None;
    }
    let total_lines: usize = file.hunks.iter().map(|hunk| hunk.lines.len()).sum();
    if total_lines == 0 {
        return None;
    }
    let picked = pick_context_for_size(total_lines, file.hunks.len());
    (picked > DEFAULT_CONTEXT_LINES).then_some(picked)
}

pub fn pick_context_for_size(total_lines: usize, hunks: usize) -> usize {
    let Some(tier) = SIZE_LADDER
        .iter()
        .position(|(limit, _)| total_lines <= *limit)
    else {
        return DEFAULT_CONTEXT_LINES;
    };
    // Many scattered small hunks read better with more context.
    let nudged = if hunks >= 4 && tier > 0 {
        tier - 1
    } else {
        tier
    };
    SIZE_LADDER[nudged].1
}
