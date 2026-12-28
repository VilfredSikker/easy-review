use std::collections::HashMap;

use crate::relocate::shifted_end;

pub(crate) const LOST: &str = "lost";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Place {
    #[default]
    Original,
    Moved {
        hunk_index: Option<usize>,
        line_start: usize,
        line_end: Option<usize>,
    },
    OutsideHunks {
        line_start: usize,
    },
    Unverified,
    Detached {
        reason: DetachReason,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DetachReason {
    FileLeftDiff,
    LineGone,
    Ambiguous { near: Option<usize> },
    HunkGone,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Placement {
    pub hunk_index: Option<usize>,
    pub line_start: Option<usize>,
    pub line_end: Option<usize>,
}

impl Place {
    pub const fn detached(reason: DetachReason) -> Self {
        Self::Detached { reason }
    }

    pub const fn is_detached(&self) -> bool {
        matches!(self, Self::Detached { .. })
    }

    pub const fn detach_reason(&self) -> Option<DetachReason> {
        match self {
            Self::Detached { reason } => Some(*reason),
            _ => None,
        }
    }

    pub fn placement(&self, stored: Placement) -> Option<Placement> {
        match *self {
            Self::Original | Self::Unverified => Some(stored),
            Self::Moved {
                hunk_index,
                line_start,
                line_end,
            } => Some(Placement {
                hunk_index,
                line_start: Some(line_start),
                line_end,
            }),
            Self::OutsideHunks { line_start } => Some(Placement {
                hunk_index: None,
                line_start: Some(line_start),
                line_end: stored
                    .line_start
                    .and_then(|start| shifted_end(start, stored.line_end, line_start)),
            }),
            Self::Detached { .. } => None,
        }
    }

    #[must_use]
    pub fn or_stored(self, anchor_status: &str) -> Self {
        if self == Self::Original && anchor_status == LOST {
            Self::detached(DetachReason::LineGone)
        } else {
            self
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum AnnotationKind {
    Finding,
    Question,
    Note,
    Comment,
}

pub type CommentPlaces = HashMap<(AnnotationKind, String), Place>;
