use std::borrow::Borrow;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::ai_state::AiState;
use crate::annotations::{GithubComment, PrivateAnnotation};
use crate::diff::{DiffFile, LineType};
use crate::finding_context::hunk_holding;
use crate::preview_key::same_blob;
use crate::relocate::{
    relocate_comment, relocate_in_text, shifted_end, CommentAnchor, RelocationResult, Side,
    TextMatch,
};
use crate::review::{CheckedLine, ErReview, Finding};
use crate::status::FileStatus;
use crate::tab_refresh::AnchorUpdate;

const ORIGINAL: &str = "original";
const RELOCATED: &str = "relocated";
const LOST: &str = "lost";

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

#[derive(Debug, Clone, Copy)]
pub enum DiffLookup<'a> {
    NotParsed,
    Absent,
    Parsed(&'a DiffFile),
}

#[derive(Debug, Clone, Default)]
pub struct FileFacts {
    pub review_stale: bool,
    pub current_hashes: Option<HashMap<String, String>>,
    pub texts: HashMap<String, Arc<str>>,
    pub blob_ids: HashMap<String, String>,
    pub text_ids: HashMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedAnchor {
    pub place: Place,
    pub update: Option<AnchorUpdate>,
}

#[derive(Debug, Clone, Default)]
pub struct AnchorPlan {
    pub questions: HashMap<String, PlannedAnchor>,
    pub notes: HashMap<String, PlannedAnchor>,
    pub comments: HashMap<String, PlannedAnchor>,
}

impl AnchorPlan {
    #[must_use]
    pub fn merged(mut self, newer: Self) -> Self {
        self.questions.extend(newer.questions);
        self.notes.extend(newer.notes);
        self.comments.extend(newer.comments);
        self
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetachedItem {
    pub kind: AnnotationKind,
    pub id: String,
    pub file: String,
    pub original_line: Option<usize>,
    pub reason: DetachReason,
    pub title: String,
}

pub fn renamed_from<F: Borrow<DiffFile>>(files: &[F]) -> HashMap<String, String> {
    files
        .iter()
        .map(Borrow::borrow)
        .filter_map(|file: &DiffFile| match &file.status {
            FileStatus::Renamed(old) => Some((file.path.clone(), old.clone())),
            _ => None,
        })
        .collect()
}

pub(crate) struct DiffIndex<'a> {
    files: Vec<&'a DiffFile>,
    by_path: HashMap<&'a str, usize>,
    by_old_path: HashMap<&'a str, usize>,
    lazy: bool,
}

impl<'a> DiffIndex<'a> {
    pub(crate) fn new<F: Borrow<DiffFile>>(files: &'a [F], lazy: bool) -> Self {
        let files: Vec<&'a DiffFile> = files.iter().map(Borrow::borrow).collect();
        let by_path = files
            .iter()
            .copied()
            .enumerate()
            .map(|(idx, file)| (file.path.as_str(), idx))
            .collect();
        let by_old_path = files
            .iter()
            .copied()
            .enumerate()
            .filter_map(|(idx, file)| match &file.status {
                FileStatus::Renamed(old) => Some((old.as_str(), idx)),
                _ => None,
            })
            .collect();
        Self {
            files,
            by_path,
            by_old_path,
            lazy,
        }
    }

    fn found(&self, idx: usize) -> (DiffLookup<'a>, &'a str) {
        let file = self.files[idx];
        let lookup = if self.lazy && file.hunks.is_empty() && !file.compacted {
            DiffLookup::NotParsed
        } else {
            DiffLookup::Parsed(file)
        };
        (lookup, file.path.as_str())
    }

    pub(crate) fn candidates(&self, path: &str) -> Vec<(DiffLookup<'a>, &'a str)> {
        let found: Vec<_> = [self.by_path.get(path), self.by_old_path.get(path)]
            .into_iter()
            .flatten()
            .map(|&idx| self.found(idx))
            .collect();
        if found.is_empty() {
            vec![(DiffLookup::Absent, "")]
        } else {
            found
        }
    }
}

pub fn placed_path<F: Borrow<DiffFile>>(files: &[F], stored: &str) -> Option<String> {
    DiffIndex::new(files, false)
        .candidates(stored)
        .into_iter()
        .find(|(lookup, _)| !matches!(lookup, DiffLookup::Absent))
        .map(|(_, current)| current.to_string())
}

impl FileFacts {
    fn text(&self, path: &str) -> Option<Vec<&str>> {
        self.texts.get(path).map(|text| text.lines().collect())
    }

    pub fn knows_blob(&self, path: &str, saved: Option<&str>) -> bool {
        let current = if self.texts.contains_key(path) {
            self.text_ids.get(path)
        } else {
            self.blob_ids.get(path)
        };
        saved
            .zip(current)
            .is_some_and(|(saved, current)| same_blob(saved, current))
    }

    fn text_id(&self, path: &str) -> Option<&str> {
        self.texts
            .contains_key(path)
            .then(|| self.text_ids.get(path).map(String::as_str))
            .flatten()
    }

    fn moved(&self, recorded: &HashMap<String, String>) -> Option<HashSet<String>> {
        let current = self.current_hashes.as_ref()?;
        (!recorded.is_empty()).then(|| crate::hash::moved_files(recorded, current))
    }
}

fn first_place<'a>(
    candidates: Vec<(DiffLookup<'a>, &'a str)>,
    mut place_in: impl FnMut(&'a DiffFile, &'a str) -> Place,
) -> Option<Place> {
    let mut first: Option<Place> = None;
    for (lookup, current) in candidates {
        let place = match lookup {
            DiffLookup::NotParsed if first.is_none() => return None,
            DiffLookup::NotParsed => continue,
            DiffLookup::Absent => Place::detached(DetachReason::FileLeftDiff),
            DiffLookup::Parsed(file) => place_in(file, current),
        };
        if !place.is_detached() {
            return Some(place);
        }
        first.get_or_insert(place);
    }
    first
}

fn place_line(anchor: &CommentAnchor, file: &DiffFile, text: Option<Vec<&str>>) -> Place {
    place_relocated(relocate_comment(anchor, file), anchor, text)
}

fn place_finding_line(anchor: &CommentAnchor, file: &DiffFile, text: Option<Vec<&str>>) -> Place {
    let result = match relocate_comment(anchor, file) {
        RelocationResult::Relocated {
            new_hunk_index,
            new_line_start,
            ..
        } if !holds_content(file, new_hunk_index, new_line_start, &anchor.line_content) => {
            RelocationResult::Lost
        }
        result => result,
    };
    place_relocated(result, anchor, text)
}

fn holds_content(file: &DiffFile, hunk_index: usize, line: usize, content: &str) -> bool {
    file.hunks.get(hunk_index).is_some_and(|hunk| {
        hunk.lines.iter().any(|dl| {
            matches!(dl.line_type, LineType::Add | LineType::Context)
                && dl.new_num == Some(line)
                && dl.content == content
        })
    })
}

fn place_relocated(
    result: RelocationResult,
    anchor: &CommentAnchor,
    text: Option<Vec<&str>>,
) -> Place {
    match result {
        RelocationResult::Unchanged => Place::Original,
        RelocationResult::Relocated {
            new_hunk_index,
            new_line_start,
            new_line_end,
        } => Place::Moved {
            hunk_index: Some(new_hunk_index),
            line_start: new_line_start,
            line_end: new_line_end,
        },
        RelocationResult::Ambiguous { near } => {
            Place::detached(DetachReason::Ambiguous { near: Some(near) })
        }
        RelocationResult::Lost if anchor.line_start.is_none() => {
            Place::detached(DetachReason::HunkGone)
        }
        RelocationResult::Lost => outside_hunks(anchor, text),
    }
}

fn outside_hunks(anchor: &CommentAnchor, text: Option<Vec<&str>>) -> Place {
    let (Some(stored), Some(lines), Side::New) = (anchor.line_start, text, anchor.side) else {
        return Place::detached(DetachReason::LineGone);
    };
    match relocate_in_text(anchor, &lines) {
        TextMatch::Same => Place::OutsideHunks { line_start: stored },
        TextMatch::Moved { line } => Place::OutsideHunks { line_start: line },
        TextMatch::Gone => Place::detached(DetachReason::LineGone),
        TextMatch::Ambiguous { near } => {
            Place::detached(DetachReason::Ambiguous { near: Some(near) })
        }
    }
}

fn new_side_line_in(file: &DiffFile, line: usize) -> bool {
    file.hunks.iter().any(|hunk| {
        hunk.lines
            .iter()
            .any(|dl| dl.line_type != LineType::Delete && dl.new_num == Some(line))
    })
}

// ADR 0142
fn place_checked_line(
    finding: &Finding,
    checked: CheckedLine,
    file: &DiffFile,
    text: Option<Vec<&str>>,
) -> Place {
    let hunk_index = hunk_holding(file, checked.line);
    let length = finding
        .line_end
        .zip(finding.line_start)
        .map(|(end, start)| end.saturating_sub(start));
    let anchor = CommentAnchor {
        hunk_index: hunk_index.or(finding.hunk_index),
        line_start: Some(checked.line),
        line_end: length.map(|length| checked.line + length),
        ..finding_anchor(finding)
    };
    let held = hunk_index
        .is_some_and(|hunk| holds_content(file, hunk, checked.line, &anchor.line_content));
    let place = if checked.exact && held {
        Place::Original
    } else {
        place_finding_line(&anchor, file, text)
    };
    if place != Place::Original {
        return place;
    }
    if finding.line_start == Some(checked.line) && finding.hunk_index == anchor.hunk_index {
        return Place::Original;
    }
    Place::Moved {
        hunk_index: anchor.hunk_index,
        line_start: checked.line,
        line_end: anchor.line_end,
    }
}

fn finding_anchor(finding: &Finding) -> CommentAnchor {
    CommentAnchor {
        hunk_index: finding.hunk_index,
        line_start: finding.line_start,
        line_end: finding.line_end,
        side: Side::New,
        line_content: finding.line_content.clone(),
        context_before: finding.context_before.clone(),
        context_after: finding.context_after.clone(),
        old_line_start: None,
        hunk_header: String::new(),
    }
}

fn place_finding_in(
    finding: &Finding,
    file: &DiffFile,
    text: Option<Vec<&str>>,
    unchanged: bool,
) -> Place {
    if let Some(checked) = finding.checked_line {
        return place_checked_line(finding, checked, file, text);
    }
    match (finding.hunk_index, finding.line_start) {
        (_, Some(_)) if !finding.line_content.is_empty() => {
            place_finding_line(&finding_anchor(finding), file, text)
        }
        (_, Some(_)) if unchanged => Place::Original,
        (_, Some(line)) if new_side_line_in(file, line) => Place::Unverified,
        (_, Some(_)) => Place::detached(DetachReason::LineGone),
        (Some(hunk), None) if hunk >= file.hunks.len() => Place::detached(DetachReason::HunkGone),
        (Some(_), None) if unchanged => Place::Original,
        (Some(_), None) => Place::Unverified,
        (None, None) => Place::Original,
    }
}

pub fn attach_findings<F: Borrow<DiffFile>>(
    review: &mut ErReview,
    files: &[F],
    lazy: bool,
    facts: &FileFacts,
) {
    let diff = DiffIndex::new(files, lazy);
    let moved = facts.moved(&review.file_hashes);
    let recorded = &review.file_hashes;
    for (path, file_review) in &mut review.files {
        let unchanged_file = !facts.review_stale
            || moved
                .as_ref()
                .is_some_and(|moved| recorded.contains_key(path) && !moved.contains(path));
        for finding in &mut file_review.findings {
            let unchanged = unchanged_file && !finding.earlier_review;
            let placed = first_place(diff.candidates(path), |file, current| {
                place_finding_in(finding, file, facts.text(current), unchanged)
            });
            if let Some(place) = placed {
                finding.place = place;
            }
        }
    }
}

struct Row<'a> {
    id: &'a str,
    file: &'a str,
    hunk_index: Option<usize>,
    line_start: Option<usize>,
    line_end: Option<usize>,
    anchor_status: &'a str,
    relocated_at_hash: &'a str,
    blob_id: Option<&'a str>,
    in_reply_to: Option<&'a str>,
    document: bool,
    file_level: bool,
    anchor: CommentAnchor,
}

impl<'a> Row<'a> {
    fn private(row: &'a PrivateAnnotation) -> Self {
        Self {
            id: &row.id,
            file: &row.file,
            hunk_index: row.hunk_index,
            line_start: row.line_start,
            line_end: row.line_end,
            anchor_status: &row.anchor_status,
            relocated_at_hash: &row.relocated_at_hash,
            blob_id: row.blob_id.as_deref(),
            in_reply_to: row.in_reply_to.as_deref(),
            document: row.is_document_anchor(),
            file_level: row.is_file_level(),
            anchor: CommentAnchor {
                hunk_index: row.hunk_index,
                line_start: row.line_start,
                line_end: row.line_end,
                side: Side::of(&row.side),
                line_content: row.line_content.clone(),
                context_before: row.context_before.clone(),
                context_after: row.context_after.clone(),
                old_line_start: row.old_line_start,
                hunk_header: row.hunk_header.clone(),
            },
        }
    }

    fn github(row: &'a GithubComment) -> Self {
        Self {
            id: &row.id,
            file: &row.file,
            hunk_index: row.hunk_index,
            line_start: row.line_start,
            line_end: row.line_end,
            anchor_status: &row.anchor_status,
            relocated_at_hash: &row.relocated_at_hash,
            blob_id: None,
            in_reply_to: row.in_reply_to.as_deref(),
            document: false,
            file_level: row.hunk_index.is_none()
                && row.line_start.is_none()
                && row.hunk_header.is_empty(),
            anchor: CommentAnchor {
                hunk_index: row.hunk_index,
                line_start: row.line_start,
                line_end: row.line_end,
                side: Side::of(&row.side),
                line_content: row.line_content.clone(),
                context_before: row.context_before.clone(),
                context_after: row.context_after.clone(),
                old_line_start: row.old_line_start,
                hunk_header: row.hunk_header.clone(),
            },
        }
    }

    fn update(
        &self,
        place: Place,
        current_hash: &str,
        blob_id: Option<&str>,
    ) -> Option<AnchorUpdate> {
        let (hunk_index, line_start, line_end, status) = match place {
            Place::Original => (self.hunk_index, self.line_start, self.line_end, ORIGINAL),
            Place::Moved {
                hunk_index,
                line_start,
                line_end,
            } => (hunk_index, Some(line_start), line_end, RELOCATED),
            Place::Detached { .. } => (self.hunk_index, self.line_start, self.line_end, LOST),
            Place::OutsideHunks { .. } | Place::Unverified => return None,
        };
        let unchanged = self.hunk_index == hunk_index
            && self.line_start == line_start
            && self.line_end == line_end
            && self.anchor_status == status
            && self.relocated_at_hash == current_hash
            && self.blob_id == blob_id;
        (!unchanged).then(|| AnchorUpdate {
            hunk_index,
            line_start,
            line_end,
            anchor_status: status.to_string(),
            relocated_at_hash: current_hash.to_string(),
            stale: place.is_detached(),
            blob_id: blob_id.map(str::to_string),
        })
    }
}

struct Planner<'a> {
    diff: DiffIndex<'a>,
    facts: &'a FileFacts,
    current_hash: &'a str,
}

impl Planner<'_> {
    fn plan(&self, row: &Row<'_>) -> Option<PlannedAnchor> {
        if row.document {
            return Some(self.plan_document(row));
        }
        if row.relocated_at_hash == self.current_hash && row.anchor_status != LOST {
            return None;
        }
        let place = first_place(self.diff.candidates(row.file), |file, current| {
            if row.file_level {
                Place::Original
            } else {
                place_line(&row.anchor, file, self.facts.text(current))
            }
        })?;
        let update = if row.file_level {
            None
        } else {
            row.update(place, self.current_hash, None)
        };
        Some(PlannedAnchor { place, update })
    }

    fn document_checked(&self, file: &str) -> Option<&str> {
        self.diff
            .candidates(file)
            .into_iter()
            .find(|(lookup, _)| !matches!(lookup, DiffLookup::Absent))
            .map(|(_, current)| current)
            .filter(|current| self.facts.texts.contains_key(*current))
    }

    fn plan_document(&self, row: &Row<'_>) -> PlannedAnchor {
        let present = self
            .diff
            .candidates(row.file)
            .into_iter()
            .find(|(lookup, _)| !matches!(lookup, DiffLookup::Absent));
        let place = match present {
            None => {
                return PlannedAnchor {
                    place: Place::detached(DetachReason::FileLeftDiff),
                    update: None,
                };
            }
            Some((_, current)) if self.facts.knows_blob(current, row.blob_id) => {
                return PlannedAnchor {
                    place: if row.anchor_status == LOST {
                        Place::detached(DetachReason::LineGone)
                    } else {
                        Place::Original
                    },
                    update: None,
                };
            }
            Some((_, current)) => match self.facts.text(current) {
                None if row.anchor_status == LOST => {
                    return PlannedAnchor {
                        place: Place::detached(DetachReason::LineGone),
                        update: None,
                    };
                }
                None => Place::Unverified,
                Some(lines) => match relocate_in_text(&row.anchor, &lines) {
                    TextMatch::Same => Place::Original,
                    TextMatch::Moved { line } => Place::Moved {
                        hunk_index: None,
                        line_start: line,
                        line_end: row
                            .line_start
                            .and_then(|start| shifted_end(start, row.line_end, line)),
                    },
                    TextMatch::Gone => Place::detached(DetachReason::LineGone),
                    TextMatch::Ambiguous { near } => {
                        Place::detached(DetachReason::Ambiguous { near: Some(near) })
                    }
                },
            },
        };
        PlannedAnchor {
            place,
            update: row.update(
                place,
                self.current_hash,
                present.and_then(|(_, current)| self.facts.text_id(current)),
            ),
        }
    }

    fn plan_rows(&self, rows: &[Row<'_>], github: bool) -> HashMap<String, PlannedAnchor> {
        let mut planned: HashMap<String, PlannedAnchor> = HashMap::new();
        let documents: HashSet<&str> = rows
            .iter()
            .filter(|row| row.document && row.in_reply_to.is_none())
            .map(|row| row.id)
            .collect();
        for row in rows {
            if row.in_reply_to.is_some() && (github || row.document) {
                continue;
            }
            if let Some(plan) = self.plan(row) {
                planned.insert(row.id.to_string(), plan);
            }
        }
        for row in rows {
            let Some(parent) = row.in_reply_to else {
                continue;
            };
            if github || !row.document {
                continue;
            }
            let plan = match planned.get(parent) {
                Some(parent_plan) if documents.contains(parent) => PlannedAnchor {
                    place: parent_plan.place,
                    update: self.document_checked(row.file).and_then(|current| {
                        row.update(
                            parent_plan.place,
                            self.current_hash,
                            self.facts.text_id(current),
                        )
                    }),
                },
                _ => self.plan_document(row),
            };
            planned.insert(row.id.to_string(), plan);
        }
        planned
    }
}

pub fn plan_anchor_updates<F: Borrow<DiffFile>>(
    state: &AiState,
    files: &[F],
    lazy: bool,
    facts: &FileFacts,
    current_hash: &str,
) -> AnchorPlan {
    let planner = Planner {
        diff: DiffIndex::new(files, lazy),
        facts,
        current_hash,
    };
    let questions: Vec<Row<'_>> = state
        .questions
        .iter()
        .flat_map(|qs| &qs.questions)
        .map(Row::private)
        .collect();
    let notes: Vec<Row<'_>> = state
        .notes
        .iter()
        .flat_map(|ns| &ns.notes)
        .map(Row::private)
        .collect();
    let comments: Vec<Row<'_>> = state
        .github_comments
        .iter()
        .flat_map(|gc| &gc.comments)
        .map(Row::github)
        .collect();
    AnchorPlan {
        questions: planner.plan_rows(&questions, false),
        notes: planner.plan_rows(&notes, false),
        comments: planner.plan_rows(&comments, true),
    }
}

fn draw_only(planned: &mut HashMap<String, PlannedAnchor>, lost: &HashSet<&str>) {
    for (id, plan) in planned.iter_mut() {
        plan.update = None;
        if plan.place.is_detached() {
            plan.place = if lost.contains(id.as_str()) {
                Place::detached(DetachReason::LineGone)
            } else {
                Place::Unverified
            };
        }
    }
}

fn lost_ids<'a>(rows: impl Iterator<Item = (&'a str, &'a str)>) -> HashSet<&'a str> {
    rows.filter(|(_, status)| *status == LOST)
        .map(|(id, _)| id)
        .collect()
}

fn lost_private(rows: Option<&[PrivateAnnotation]>) -> HashSet<&str> {
    lost_ids(
        rows.unwrap_or_default()
            .iter()
            .map(|row| (row.id.as_str(), row.anchor_status.as_str())),
    )
}

pub fn keep_unowned(plan: &mut AnchorPlan, state: &AiState, private: bool, comments: bool) {
    if !private {
        let questions = state.questions.as_ref().map(|qs| qs.questions.as_slice());
        let notes = state.notes.as_ref().map(|ns| ns.notes.as_slice());
        draw_only(&mut plan.questions, &lost_private(questions));
        draw_only(&mut plan.notes, &lost_private(notes));
    }
    if !comments {
        let rows = state.github_comments.iter().flat_map(|gc| &gc.comments);
        let lost = lost_ids(rows.map(|row| (row.id.as_str(), row.anchor_status.as_str())));
        draw_only(&mut plan.comments, &lost);
    }
}

fn apply_to_private(
    rows: &mut [PrivateAnnotation],
    planned: &HashMap<String, PlannedAnchor>,
    kind: AnnotationKind,
    places: &mut CommentPlaces,
) {
    for row in rows {
        let Some(plan) = planned.get(&row.id) else {
            continue;
        };
        places.insert((kind, row.id.clone()), plan.place);
        row.stale = plan.place.is_detached();
        if let Some(update) = &plan.update {
            row.hunk_index = update.hunk_index;
            row.line_start = update.line_start;
            row.line_end = update.line_end;
            row.anchor_status.clone_from(&update.anchor_status);
            row.relocated_at_hash.clone_from(&update.relocated_at_hash);
            row.blob_id.clone_from(&update.blob_id);
        }
    }
}

pub fn apply_anchor_plan(state: &mut AiState, plan: &AnchorPlan) {
    let mut places = std::mem::take(&mut state.comment_places);
    if let Some(qs) = state.questions.as_mut() {
        apply_to_private(
            &mut qs.questions,
            &plan.questions,
            AnnotationKind::Question,
            &mut places,
        );
    }
    if let Some(ns) = state.notes.as_mut() {
        apply_to_private(
            &mut ns.notes,
            &plan.notes,
            AnnotationKind::Note,
            &mut places,
        );
    }
    if let Some(gc) = state.github_comments.as_mut() {
        for row in &mut gc.comments {
            let Some(planned) = plan.comments.get(&row.id) else {
                continue;
            };
            places.insert((AnnotationKind::Comment, row.id.clone()), planned.place);
            row.stale = planned.place.is_detached();
            if let Some(update) = &planned.update {
                row.hunk_index = update.hunk_index;
                row.line_start = update.line_start;
                row.line_end = update.line_end;
                row.anchor_status.clone_from(&update.anchor_status);
                row.relocated_at_hash.clone_from(&update.relocated_at_hash);
            }
        }
    }
    state.comment_places = places;
    state.rebuild_comment_index();
}

fn first_line(text: &str) -> String {
    text.lines().next().unwrap_or_default().trim().to_string()
}

pub fn detached_items(state: &AiState) -> Vec<DetachedItem> {
    let mut items = Vec::new();
    if let Some(review) = &state.review {
        for (path, file_review) in &review.files {
            for finding in &file_review.findings {
                let Some(reason) = finding.place.detach_reason() else {
                    continue;
                };
                if !finding.is_active() {
                    continue;
                }
                items.push(DetachedItem {
                    kind: AnnotationKind::Finding,
                    id: finding.id.clone(),
                    file: path.clone(),
                    original_line: finding.line_start,
                    reason,
                    title: finding.title.clone(),
                });
            }
        }
    }
    let mut push_comment = |comment: crate::comments::CommentRef<'_>, kind, resolved: bool| {
        if resolved || comment.in_reply_to().is_some() {
            return;
        }
        let Some(reason) = state.comment_place(&comment).detach_reason() else {
            return;
        };
        items.push(DetachedItem {
            kind,
            id: comment.id().to_string(),
            file: comment.file().to_string(),
            original_line: comment.line_start(),
            reason,
            title: first_line(comment.text()),
        });
    };
    for q in state.questions.iter().flat_map(|qs| &qs.questions) {
        push_comment(
            crate::comments::CommentRef::Question(q),
            AnnotationKind::Question,
            q.resolved,
        );
    }
    for n in state.notes.iter().flat_map(|ns| &ns.notes) {
        push_comment(
            crate::comments::CommentRef::Note(n),
            AnnotationKind::Note,
            n.resolved,
        );
    }
    for c in state.github_comments.iter().flat_map(|gc| &gc.comments) {
        push_comment(
            crate::comments::CommentRef::GithubComment(c),
            AnnotationKind::Comment,
            c.resolved,
        );
    }
    items.sort_by(|a, b| {
        (&a.file, a.original_line, a.kind, &a.id).cmp(&(&b.file, b.original_line, b.kind, &b.id))
    });
    items
}

#[cfg(test)]
mod tests;
