//! The content of each open tab, as the Workspace publishes it.
//!
//! A tab's content is four sections behind their own `Arc`s: the diff, the
//! reviewed marks, the AI state and the PR. Each section carries the revision that
//! last replaced it, so a publish copies pointers and a reader rebuilds only
//! the sections whose revision moved (ADR 0071).
//!
//! This module holds the types and the patch steps, which run on the actor
//! thread and touch no port. The loads that fill a section run as effects.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use crate::tab_key::TabKey;
use er_core::ai_state::AiState;
use er_core::annotations::WrittenPayload;
use er_core::diff::{DiffFile, DiffFileHeader};
use er_core::freshness::Freshness;
use er_core::preview_key::{file_preview_key, file_text_key, PreviewKeyInputs, PreviewStamps};
use er_core::status::FileStatus;
use er_core::tab_identity::{DiffMode, ResolvedTab};
use er_git::history::ScrollerCommit;
use er_git::CommitInfo;
use er_github::PrOverviewData;

use crate::ai_extras::AiExtras;
use crate::file_texts::{
    current_path, kept_bytes, KeptText, KeptTexts, TextSource, MAX_KEPT_BYTES,
};
use crate::pr_stack::{still_reads, viewed_branch, StackRead};
use crate::protocol::TabContext;
use crate::tab_refresh::{AnchorOwner, Attach, Reattachment};
use er_github::ports::Ports;
use er_store::kinds::ui_annotations::UiAnnotation;
use er_store::mtime::modified;

#[derive(Clone)]
pub struct TabContent {
    pub key: TabKey,
    pub tab: ResolvedTab,
    pub context: TabContext,
    pub pr_refs_fetched: bool,
    pub mode_revision: u64,
    pub diff: Arc<DiffSection>,
    pub reviewed: Arc<ReviewedSection>,
    pub ai: Arc<AiSection>,
    pub pr: Arc<PrSection>,
    pub freshness: Arc<FreshnessSection>,
    /// History's commits once the tab has shown History, carried across
    /// loads in the other views.
    pub history: Option<Arc<HistorySection>>,
    pub ui: Arc<UiSection>,
    pub browser: Arc<crate::browser_annotations::BrowserSection>,
}

/// How far origin has moved past what the tab shows. A probe's post moves
/// it without a load, so a load over it is never refused.
pub struct FreshnessSection {
    pub revision: u64,
    pub value: Freshness,
}

impl TabContent {
    /// The latest revision of any section. A load is applied only over the
    /// content it started from, so a write that landed meanwhile survives. A
    /// sidecar reload is no write: the load reads the sidecars too.
    /// Nor is a stack lookup or a lazy parse that expands nothing (ADR 0129).
    pub fn generation(&self) -> u64 {
        self.diff
            .load_revision
            .max(self.reviewed.revision)
            .max(self.ai.written)
            .max(self.mode_revision)
            .max(self.history.as_ref().map_or(0, |history| history.revision))
    }

    /// The inputs this content's preview keys read. Only History names its
    /// commit, so the other views key the same before and after a visit to it.
    pub fn preview_key_inputs(&self) -> PreviewKeyInputs<'_> {
        preview_inputs(&self.tab, &self.diff.meta, self.history.as_deref())
    }

    pub fn review_diff_hash(&self) -> &str {
        crate::tab_ai::review_diff_hash(
            &self.tab.identity(),
            &self.context.diff_hash,
            &self.context.branch_diff_hash,
        )
    }

    pub(crate) fn from_loaded(key: TabKey, loaded: LoadedTab, revision: u64) -> Self {
        Self {
            key,
            tab: loaded.tab,
            context: loaded.context,
            pr_refs_fetched: loaded.pr_refs_fetched,
            mode_revision: revision,
            diff: loaded.diff.section(revision),
            reviewed: Arc::new(ReviewedSection {
                revision,
                marks: loaded.marks,
                file_hashes: loaded.file_hashes,
            }),
            ai: Arc::new(AiSection {
                revision,
                written: revision,
                state: loaded.ai,
                reattachment: Arc::new(loaded.reattachment),
                stamp: loaded.ai_stamp,
                extras: loaded.ai_extras,
            }),
            pr: Arc::new(PrSection {
                revision,
                pr_number: loaded.pr.pr_number,
                overview: loaded.pr.overview,
                commits: loaded.pr.commits,
                head_oid: loaded.pr.head_oid,
                stack: loaded.pr.stack,
                branch: loaded.pr.branch,
            }),
            freshness: Arc::new(FreshnessSection {
                revision,
                value: loaded.freshness,
            }),
            history: loaded.history,
            ui: Arc::new(UiSection {
                revision,
                seq: loaded.ui.seq,
                rows: Arc::new(loaded.ui.rows),
            }),
            browser: Arc::new(crate::browser_annotations::BrowserSection {
                revision,
                seq: loaded.browser.seq,
                state: loaded.browser.state,
            }),
        }
    }

    pub(crate) fn attach_over<'a>(
        &'a self,
        files: &'a [Arc<DiffFile>],
        ports: Option<&'a Ports>,
    ) -> Attach<'a, Arc<DiffFile>> {
        self.attach_with(files, &self.ai.reattachment.texts, ports)
    }

    pub(crate) fn attach_with<'a>(
        &'a self,
        files: &'a [Arc<DiffFile>],
        kept: &'a KeptTexts,
        ports: Option<&'a Ports>,
    ) -> Attach<'a, Arc<DiffFile>> {
        Attach {
            files,
            lazy: self.diff.meta.lazy,
            current_hash: &self.context.diff_hash,
            file_hashes: self.ai.reattachment.file_hashes.clone(),
            owner: AnchorOwner::of(&self.tab, &self.context.er_dir, &self.context.comments_dir),
            texts: TextSource {
                inputs: self.preview_key_inputs(),
                tab: &self.tab,
                kept,
                ports,
            },
        }
    }

    pub fn needs_document_text(&self, file: &str) -> bool {
        let state = &self.ai.state;
        let documents = state
            .questions
            .iter()
            .flat_map(|questions| &questions.questions)
            .chain(state.notes.iter().flat_map(|notes| &notes.notes))
            .any(|row| {
                row.in_reply_to.is_none()
                    && row.is_document_anchor()
                    && current_path(&self.diff.files, &row.file).as_deref() == Some(file)
            });
        documents
            && self.ai.reattachment.texts.get(file).is_none_or(|kept| {
                kept.text.is_none() || kept.key != file_text_key(&self.preview_key_inputs(), file)
            })
    }

    pub(crate) fn shows_document(&self, file: &str, preview_key: &str) -> bool {
        let key = file_preview_key(&self.preview_key_inputs(), file);
        !key.is_empty() && key == preview_key
    }

    pub(crate) fn placing_document(&self, file: &str, source: &str) -> ContentPatch {
        let mut kept = self.ai.reattachment.texts.clone();
        let handed = self
            .diff
            .files
            .iter()
            .find(|diff_file| diff_file.path == file)
            .map(|diff_file| {
                self.attach_with(&self.diff.files, &kept, None)
                    .texts
                    .kept_text(diff_file, source)
            })
            .unwrap_or_else(|| KeptText {
                key: file_text_key(&self.preview_key_inputs(), file),
                text: Some(Arc::from(source)),
                blob_id: None,
            });
        kept.insert(file.to_string(), handed);
        let mut state = self.ai.state.clone();
        let reattachment = self
            .attach_with(&self.diff.files, &kept, None)
            .in_memory(&mut state);
        ContentPatch::Ai {
            key: self.key,
            since: self.ai.revision,
            ai: Box::new(ReloadedAi {
                state,
                reattachment,
                stamp: self.ai.stamp.clone(),
                extras: self.ai.extras.clone(),
                diff_revision: self.diff.revision,
            }),
        }
    }

    pub(crate) fn reattached_at(
        &self,
        paths: &BTreeSet<String>,
        ports: Option<&Ports>,
    ) -> ReloadedAi {
        let files: Vec<Arc<DiffFile>> = self
            .diff
            .files
            .iter()
            .map(|file| {
                if paths.contains(&file.path) {
                    Arc::clone(file)
                } else {
                    Arc::new(DiffFile {
                        hunks: Vec::new(),
                        compacted: false,
                        ..DiffFile::clone(file)
                    })
                }
            })
            .collect();
        let mut attach = self.attach_over(&files, ports);
        attach.lazy = true;
        let mut state = self.ai.state.clone();
        let mut reattachment = attach.in_memory(&mut state);
        reattachment.plan = self.ai.reattachment.plan.clone().merged(reattachment.plan);
        let mut texts = self.ai.reattachment.texts.clone();
        texts.extend(
            reattachment
                .texts
                .iter()
                .map(|(path, kept)| (path.clone(), kept.clone())),
        );
        if kept_bytes(&texts) <= MAX_KEPT_BYTES {
            reattachment.texts = texts;
        }
        ReloadedAi {
            state,
            reattachment,
            stamp: self.ai.stamp.clone(),
            extras: self.ai.extras.clone(),
            diff_revision: self.diff.revision,
        }
    }

    pub(crate) fn parsed_ai(&self, files: &[(usize, DiffFile)], ports: &Ports) -> Box<ParsedAi> {
        let paths = parsed_paths(files);
        let ai = annotates(&self.ai.state, &paths).then(|| {
            self.with_parsed(files.to_vec(), &[], self.diff.revision)
                .reattached_at(&paths, Some(ports))
        });
        Box::new(ParsedAi {
            since: self.ai.revision,
            ai,
        })
    }

    fn reattached_everywhere(&self) -> ReloadedAi {
        let paths = self
            .diff
            .files
            .iter()
            .map(|file| file.path.clone())
            .collect();
        self.reattached_at(&paths, None)
    }

    pub(crate) fn with_ai(&self, ai: ReloadedAi, revision: u64) -> Self {
        Self {
            ai: Arc::new(AiSection {
                revision,
                written: self.ai.written,
                state: ai.state,
                reattachment: Arc::new(ai.reattachment),
                stamp: ai.stamp,
                extras: ai.extras,
            }),
            ..self.clone()
        }
    }

    /// This content with one stored sidecar adopted, when it reads that
    /// sidecar's bucket. The stamp takes the file's mtime as the write left
    /// it, so the next reload does not read this write back; every other
    /// file keeps the mtime it was read at, so an outside write still shows.
    fn with_sidecar(
        &self,
        dir: &str,
        payload: &WrittenPayload,
        written: Option<SystemTime>,
        revision: u64,
    ) -> Option<Self> {
        let reads = match payload {
            WrittenPayload::Questions(_) | WrittenPayload::Notes(_) => self.context.er_dir == dir,
            WrittenPayload::Comments(_) => self.context.comments_dir == dir,
        };
        if !reads {
            return None;
        }
        let mut state = self.ai.state.clone();
        state.adopt(payload.clone());
        er_core::attach::apply_anchor_plan(&mut state, &self.ai.reattachment.plan);
        let stamp = self
            .ai
            .stamp
            .with_written(&sidecar_path(dir, payload), written);
        Some(Self {
            ai: Arc::new(AiSection {
                revision,
                written: revision,
                state,
                reattachment: Arc::clone(&self.ai.reattachment),
                stamp,
                extras: self.ai.extras.clone(),
            }),
            ..self.clone()
        })
    }

    fn with_marks(
        &self,
        er_dir: &str,
        marks: &HashMap<String, String>,
        revision: u64,
    ) -> Option<Self> {
        if self.context.er_dir != er_dir {
            return None;
        }
        Some(Self {
            reviewed: Arc::new(ReviewedSection {
                revision,
                marks: marks.clone(),
                file_hashes: self.reviewed.file_hashes.clone(),
            }),
            ..self.clone()
        })
    }

    /// This content with lazy files parsed. Only the parsed files get new
    /// `Arc`s; the rest are shared with the previous section. An expanded
    /// file stays expanded across the next loads.
    pub(crate) fn with_parsed(
        &self,
        parsed: Vec<(usize, DiffFile)>,
        expanded: &[String],
        revision: u64,
    ) -> Self {
        let mut files = self.diff.files.clone();
        for (index, file) in parsed {
            if let Some(slot) = files.get_mut(index) {
                *slot = Arc::new(file);
            }
        }
        let mut kept = self.diff.expanded.clone();
        kept.extend(expanded.iter().cloned());
        let load_revision = if expanded.is_empty() {
            self.diff.load_revision
        } else {
            revision
        };
        Self {
            diff: Arc::new(DiffSection {
                revision,
                load_revision,
                files,
                meta: Arc::clone(&self.diff.meta),
                expanded: kept,
                context: self.diff.context.clone(),
            }),
            ..self.clone()
        }
    }

    /// This content with the named files compacted again and no longer
    /// expanded, so a later load parses them compacted. Answers how many it
    /// compacted.
    fn with_compacted(&self, paths: &[String], revision: u64) -> (Self, usize) {
        let mut files = self.diff.files.clone();
        let mut compacted = 0;
        for slot in files.iter_mut().filter(|file| paths.contains(&file.path)) {
            let mut file = DiffFile::clone(slot);
            file.compacted = true;
            file.raw_hunk_count = file.hunks.len();
            file.hunks = Vec::new();
            *slot = Arc::new(file);
            compacted += 1;
        }
        let mut kept = self.diff.expanded.clone();
        kept.retain(|path| !paths.contains(path));
        let next = Self {
            diff: Arc::new(DiffSection {
                revision,
                load_revision: revision,
                files,
                meta: Arc::clone(&self.diff.meta),
                expanded: kept,
                context: self.diff.context.clone(),
            }),
            ..self.clone()
        };
        (next, compacted)
    }

    /// This content with one file fetched again at `lines` of context; the
    /// default count leaves the map.
    fn with_context(&self, file: DiffFile, lines: usize, revision: u64) -> Self {
        let mut files = self.diff.files.clone();
        if let Some(slot) = files.iter_mut().find(|slot| slot.path == file.path) {
            let mut context = self.diff.context.clone();
            if lines == er_core::diff::DEFAULT_CONTEXT_LINES {
                context.remove(&file.path);
            } else {
                context.insert(file.path.clone(), lines);
            }
            *slot = Arc::new(file);
            return Self {
                diff: Arc::new(DiffSection {
                    revision,
                    load_revision: revision,
                    files,
                    meta: Arc::clone(&self.diff.meta),
                    expanded: self.diff.expanded.clone(),
                    context,
                }),
                ..self.clone()
            };
        }
        self.clone()
    }
}

impl fmt::Debug for TabContent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TabContent")
            .field("key", &self.key)
            .field("mode", &self.tab.mode)
            .field("mode_revision", &self.mode_revision)
            .field("diff", &self.diff.revision)
            .field("reviewed", &self.reviewed.revision)
            .field("ai", &self.ai.revision)
            .field("pr", &self.pr.revision)
            .field("freshness", &self.freshness.revision)
            .field("ui", &self.ui.revision)
            .field("browser", &self.browser.revision)
            .finish_non_exhaustive()
    }
}

pub struct DiffSection {
    pub revision: u64,
    pub load_revision: u64,
    pub files: Vec<Arc<DiffFile>>,
    pub meta: Arc<DiffMeta>,
    pub expanded: BTreeSet<String>,
    /// Each file's context-line count away from the default. A reload in the
    /// same view and base fetches the file with it again; a mode switch or a
    /// base change drops it.
    pub context: HashMap<String, usize>,
}

pub struct DiffMeta {
    pub headers: Vec<DiffFileHeader>,
    /// The raw diff: a lazy file parses from it, and a mark hashes its file
    /// in it.
    pub raw: String,
    pub lazy: bool,
    pub diff_hash: String,
    /// The SHA-256 of the branch diff, which the sidecars are checked against.
    pub branch_diff_hash: String,
    pub preview_head_oid: Option<String>,
    pub stamps: PreviewStamps,
    /// The checkout's unstaged and staged counts, which the scope picker
    /// shows without switching views. Zero for a tab with no live checkout.
    pub scope_stats: ScopeStats,
    /// The key the repo's `[file_kinds]` and risk tables live under, and its
    /// committed risk table, read when the diff loaded.
    pub rules_key: String,
    pub risk_artifact: Option<er_core::risk_rules::RiskRuleTable>,
    pub commits: Vec<ScrollerCommit>,
    /// Staged shows the last commit instead of an empty index: set by a
    /// commit, and cleared by a push, a mode switch, new staged changes, or a
    /// `HEAD~1` that cannot be read.
    pub committed_unpushed: bool,
    /// Whether a merge is in progress, read on every load; the mode bar lists
    /// Conflicts while it holds.
    pub merge_active: bool,
    pub unresolved: usize,
    pub oids: DiffOids,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DiffOids {
    pub head: Option<String>,
    pub base: Option<String>,
}

#[derive(Debug)]
pub struct HistorySection {
    /// Newest first.
    pub commits: Vec<CommitInfo>,
    pub all_loaded: bool,
    pub selected: Option<String>,
    pub return_mode: DiffMode,
    /// The revision of the page that last extended the list, so a load
    /// started before it is refused instead of dropping the page.
    pub revision: u64,
}

/// Files, added and deleted lines in the working tree and in the index.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ScopeStats {
    pub unstaged: (usize, usize, usize),
    pub staged: (usize, usize, usize),
}

pub struct ReviewedSection {
    pub revision: u64,
    /// Path to the file's diff hash when it was marked.
    pub marks: HashMap<String, String>,
    pub file_hashes: HashMap<String, String>,
}

pub struct AiSection {
    pub revision: u64,
    /// The revision of the last load or write, which a reload keeps.
    pub written: u64,
    pub state: AiState,
    pub reattachment: Arc<Reattachment>,
    pub stamp: SidecarStamp,
    pub extras: AiExtras,
}

pub struct PrSection {
    pub revision: u64,
    /// The PR this section was filled for; a tab that gains a PR fills again.
    pub pr_number: Option<u64>,
    pub overview: Option<PrOverviewData>,
    /// Newest first.
    pub commits: Vec<CommitInfo>,
    /// The PR head the diff was taken at, which the stale pill compares with
    /// the newest head.
    pub head_oid: Option<String>,
    /// The tab's `gh stack` as the last lookup read it; none until one ran.
    /// A load keeps it while the tab reads its stack from the same place.
    pub stack: Option<StackRead>,
    /// On a working tab, the viewed branch whose PR `LoadBranchPr` read here;
    /// none on a PR tab. A load applied while the branch holds carries it.
    pub branch: Option<String>,
}

impl PrSection {
    fn with_stack(&self, stack: StackRead, revision: u64) -> Self {
        Self {
            revision,
            pr_number: self.pr_number,
            overview: self.overview.clone(),
            commits: self.commits.clone(),
            head_oid: self.head_oid.clone(),
            stack: Some(stack),
            branch: self.branch.clone(),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct UiSection {
    pub revision: u64,
    pub seq: u64,
    pub rows: Arc<Vec<UiAnnotation>>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct UiRows {
    pub rows: Vec<UiAnnotation>,
    pub seq: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SidecarStamp {
    /// The buckets read, the view's own first: the GitHub-comment bucket and
    /// the tour buckets follow, each once.
    pub dirs: Vec<String>,
    pub files: BTreeMap<PathBuf, SystemTime>,
    pub arbiter: Option<Vec<u8>>,
}

/// Files a bucket holds beside the sidecars `er_mtimes` lists. An arena
/// accept answers no patch, so the tick reads `accepted-findings.json` into
/// the AI section; the arena's run files stay out, so a run's progress moves
/// nothing.
const STAMPED_BESIDE: [&str; 6] = [
    "arbiter.json",
    "finding-promotions.json",
    "accepted-findings.json",
    "accepted-validation.json",
    "review-rounds.json",
    "finding-dispositions.json",
];

impl SidecarStamp {
    fn read(dirs: Vec<String>) -> Self {
        let mut files = BTreeMap::new();
        for dir in &dirs {
            files.extend(er_store::mtime::er_mtimes(dir));
            files.extend(STAMPED_BESIDE.iter().filter_map(|name| {
                let path = Path::new(dir).join(name);
                let mtime = modified(&path)?;
                Some((path, mtime))
            }));
        }
        let arbiter = dirs
            .first()
            .and_then(|dir| er_store::kinds::arbiter::arbiter_overlay_stamp(dir));
        Self {
            dirs,
            files,
            arbiter,
        }
    }

    pub(crate) fn moved_to(&self, now: &Self) -> bool {
        self != now
    }

    fn with_written(&self, path: &Path, written: Option<SystemTime>) -> Self {
        let mut next = self.clone();
        if self
            .dirs
            .iter()
            .any(|dir| path.parent() == Some(Path::new(dir)))
        {
            match written {
                Some(mtime) => next.files.insert(path.to_path_buf(), mtime),
                None => next.files.remove(path),
            };
        }
        next
    }
}

/// Reads the stamp of `dirs`, then runs `read` under it. The stamp comes
/// first, so a write landing during the read leaves the stamp behind the
/// files and the next reload reads it; never the other way round, where the
/// stamp would take a write the read missed.
pub(crate) fn read_stamped<T>(
    dirs: Vec<String>,
    read: impl FnOnce(&SidecarStamp) -> T,
) -> (SidecarStamp, T) {
    let stamp = SidecarStamp::read(dirs);
    let read = read(&stamp);
    (stamp, read)
}

pub(crate) fn sidecar_path(dir: &str, payload: &WrittenPayload) -> PathBuf {
    let name = match payload {
        WrittenPayload::Questions(_) => "questions.json",
        WrittenPayload::Notes(_) => "notes.json",
        WrittenPayload::Comments(_) => "github-comments.json",
    };
    Path::new(dir).join(name)
}

pub(crate) struct LoadedTab {
    pub tab: ResolvedTab,
    pub context: TabContext,
    pub pr_refs_fetched: bool,
    pub diff: LoadedDiff,
    pub marks: HashMap<String, String>,
    pub file_hashes: HashMap<String, String>,
    pub ai: AiState,
    pub reattachment: Reattachment,
    pub ai_stamp: SidecarStamp,
    pub ai_extras: AiExtras,
    pub pr: LoadedPr,
    pub freshness: Freshness,
    pub history: Option<Arc<HistorySection>>,
    pub cleared: usize,
    pub marks_seq: Option<u64>,
    pub ui: UiRows,
    pub browser: crate::browser_annotations::BrowserRows,
}

pub(crate) enum LoadedDiff {
    Fresh {
        files: Vec<Arc<DiffFile>>,
        meta: Arc<DiffMeta>,
        expanded: BTreeSet<String>,
        context: HashMap<String, usize>,
    },
    Kept(Arc<DiffSection>),
}

impl LoadedDiff {
    pub(crate) fn meta(&self) -> &DiffMeta {
        match self {
            Self::Fresh { meta, .. } => meta,
            Self::Kept(diff) => &diff.meta,
        }
    }

    pub(crate) fn files(&self) -> &[Arc<DiffFile>] {
        match self {
            Self::Fresh { files, .. } => files,
            Self::Kept(diff) => &diff.files,
        }
    }

    #[cfg(test)]
    pub(crate) fn set_files(&mut self, next: Vec<DiffFile>) {
        if let Self::Fresh { files, .. } = self {
            *files = next.into_iter().map(Arc::new).collect();
        }
    }

    #[cfg(test)]
    pub(crate) fn meta_mut(&mut self) -> &mut DiffMeta {
        match self {
            Self::Fresh { meta, .. } => {
                Arc::get_mut(meta).unwrap_or_else(|| panic!("a shared meta"))
            }
            Self::Kept(_) => panic!("a kept diff has no meta of its own"),
        }
    }

    fn carry_parses(&mut self, held: &Arc<DiffSection>) -> BTreeSet<String> {
        let Self::Kept(kept) = self else {
            return BTreeSet::new();
        };
        if !Arc::ptr_eq(&kept.meta, &held.meta) || kept.load_revision != held.load_revision {
            return BTreeSet::new();
        }
        let carried = kept
            .files
            .iter()
            .zip(&held.files)
            .filter(|(kept, held)| !Arc::ptr_eq(kept, held))
            .map(|(_, held)| held.as_ref());
        let paths = annotated_paths(carried);
        *kept = Arc::clone(held);
        paths
    }

    fn section(self, revision: u64) -> Arc<DiffSection> {
        match self {
            Self::Fresh {
                files,
                meta,
                expanded,
                context,
            } => Arc::new(DiffSection {
                revision,
                load_revision: revision,
                files,
                meta,
                expanded,
                context,
            }),
            Self::Kept(diff) => diff,
        }
    }
}

#[derive(Default)]
pub(crate) struct LoadedPr {
    pub pr_number: Option<u64>,
    pub overview: Option<PrOverviewData>,
    pub commits: Vec<CommitInfo>,
    pub head_oid: Option<String>,
    pub stack: Option<StackRead>,
    pub branch: Option<String>,
}

pub(crate) struct ReloadedAi {
    pub state: AiState,
    pub reattachment: Reattachment,
    pub stamp: SidecarStamp,
    pub extras: AiExtras,
    pub diff_revision: u64,
}

pub(crate) struct ParsedAi {
    pub since: u64,
    pub ai: Option<ReloadedAi>,
}

/// What an effect changed in the tabs' content. The actor applies it after
/// the effect returns, on its own thread.
pub(crate) enum ContentPatch {
    /// A load or refresh of one tab. `since` is the generation the load
    /// started from, `None` for a tab not loaded yet.
    Loaded {
        key: TabKey,
        since: Option<u64>,
        loaded: Box<LoadedTab>,
    },
    /// Lazy files parsed from the diff section at revision `since`;
    /// `expanded` names the compacted ones the parse expanded.
    Parsed {
        key: TabKey,
        since: u64,
        files: Vec<(usize, DiffFile)>,
        expanded: Vec<String>,
        ai: Box<ParsedAi>,
    },
    /// Parsed or expanded files compacted again, over the diff section at
    /// revision `since`.
    Compacted {
        key: TabKey,
        since: u64,
        paths: Vec<String>,
    },
    /// The tab's AI state read again from its sidecars, over the AI section
    /// at revision `since`. A section that moved meanwhile keeps the newer
    /// state, and the patch drops without an error: the read was a refresh,
    /// and the next one reads again.
    Ai {
        key: TabKey,
        since: u64,
        ai: Box<ReloadedAi>,
    },
    /// A sidecar a write stored in `dir`, with the file's mtime after the
    /// write; none when the file is gone.
    Sidecar {
        dir: String,
        payload: WrittenPayload,
        written: Option<SystemTime>,
    },
    /// The reviewed marks a write saved in `er_dir`. `seq` was taken under
    /// the bucket's lock, so a write that finishes late drops behind a newer
    /// one already applied.
    Reviewed {
        er_dir: String,
        marks: HashMap<String, String>,
        seq: u64,
    },
    /// One file fetched again with `lines` of context, over the load at
    /// `since` (the content's `mode_revision`).
    Context {
        key: TabKey,
        since: u64,
        file: DiffFile,
        lines: usize,
    },
    /// What a probe's tips show against the tab, measured off the actor.
    Freshness {
        key: TabKey,
        freshness: Box<Freshness>,
    },
    /// A stack lookup for one tab, read off the actor.
    Stack {
        key: TabKey,
        stack: Box<StackRead>,
    },
    /// A working tab's branch PR, read off the actor for `branch`.
    BranchPr {
        key: TabKey,
        number: u64,
        branch: String,
        overview: Box<PrOverviewData>,
    },
    /// History's next page, read after the first `since` commits.
    History {
        key: TabKey,
        since: usize,
        more: Vec<CommitInfo>,
    },
    /// The browser annotations a write saved in `er_dir`. `seq` was taken
    /// under the bucket's lock, so a write that finishes late, or a load read
    /// before it, leaves the rows of a newer one.
    Ui {
        er_dir: String,
        rows: Vec<UiAnnotation>,
        seq: u64,
    },
    Browser {
        er_dir: String,
        state: crate::browser_annotations::BrowserState,
        seq: u64,
    },
    Dropped {
        key: TabKey,
    },
    Several(Vec<ContentPatch>),
}

impl ContentPatch {
    /// A load, with the marks its clear saved beside it: the sequence orders
    /// it against the reviewed writes, and the other tabs on the bucket take
    /// the saved marks.
    pub(crate) fn loaded(key: TabKey, since: Option<u64>, loaded: Box<LoadedTab>) -> Self {
        let saved = loaded.marks_seq.map(|seq| Self::Reviewed {
            er_dir: loaded.context.er_dir.clone(),
            marks: loaded.marks.clone(),
            seq,
        });
        let load = Self::Loaded { key, since, loaded };
        match saved {
            Some(saved) => Self::Several(vec![load, saved]),
            None => load,
        }
    }

    /// The patch for a sidecar just stored in `dir`, with the file's mtime
    /// as the store left it. Built on the effect thread that wrote it.
    pub(crate) fn stored_sidecar(dir: &str, payload: WrittenPayload) -> Self {
        let written = modified(&sidecar_path(dir, &payload));
        Self::Sidecar {
            dir: dir.to_string(),
            payload,
            written,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum PatchRefused {
    Moved,
}

impl fmt::Display for PatchRefused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Moved => write!(f, "the tab changed while it loaded; refresh it again"),
        }
    }
}

pub fn refused_as_moved(message: &str) -> bool {
    message == PatchRefused::Moved.to_string()
}

pub(crate) fn lifecycle_keys(
    patch: &ContentPatch,
    loads: &mut Vec<TabKey>,
    drops: &mut Vec<TabKey>,
) {
    match patch {
        ContentPatch::Loaded { key, .. } => loads.push(*key),
        ContentPatch::Dropped { key } => drops.push(*key),
        ContentPatch::Several(patches) => {
            for patch in patches {
                lifecycle_keys(patch, loads, drops);
            }
        }
        ContentPatch::Parsed { .. }
        | ContentPatch::Compacted { .. }
        | ContentPatch::Context { .. }
        | ContentPatch::Ai { .. }
        | ContentPatch::Freshness { .. }
        | ContentPatch::Stack { .. }
        | ContentPatch::BranchPr { .. }
        | ContentPatch::History { .. }
        | ContentPatch::Sidecar { .. }
        | ContentPatch::Reviewed { .. }
        | ContentPatch::Ui { .. }
        | ContentPatch::Browser { .. } => {}
    }
}

/// Checks that `patch` still applies to `tabs`, before any revision moves.
pub(crate) fn check(
    tabs: &BTreeMap<TabKey, Arc<TabContent>>,
    patch: &ContentPatch,
) -> Result<(), PatchRefused> {
    match patch {
        ContentPatch::Loaded { key, since, .. } => {
            if tabs.get(key).map(|content| content.generation()) == *since {
                Ok(())
            } else {
                Err(PatchRefused::Moved)
            }
        }
        ContentPatch::Parsed { key, since, .. } | ContentPatch::Compacted { key, since, .. } => {
            match tabs.get(key) {
                Some(content) if content.diff.revision == *since => Ok(()),
                _ => Err(PatchRefused::Moved),
            }
        }
        ContentPatch::Context { key, since, .. } => match tabs.get(key) {
            Some(content) if content.mode_revision == *since => Ok(()),
            _ => Err(PatchRefused::Moved),
        },
        ContentPatch::History { key, since, .. } => {
            let held = tabs.get(key).and_then(|content| content.history.as_ref());
            match held {
                Some(history) if history.commits.len() == *since => Ok(()),
                _ => Err(PatchRefused::Moved),
            }
        }
        ContentPatch::Several(patches) => patches.iter().try_for_each(|patch| check(tabs, patch)),
        ContentPatch::Ai { .. }
        | ContentPatch::Freshness { .. }
        | ContentPatch::Stack { .. }
        | ContentPatch::BranchPr { .. }
        | ContentPatch::Sidecar { .. }
        | ContentPatch::Reviewed { .. }
        | ContentPatch::Ui { .. }
        | ContentPatch::Browser { .. }
        | ContentPatch::Dropped { .. } => Ok(()),
    }
}

/// Drops each reviewed patch older than the last one applied on its bucket,
/// and records the newer ones: two writes publish in the order they finish,
/// which is not always the order they took the lock in.
pub(crate) fn drop_stale_marks(patch: &mut ContentPatch, applied: &mut HashMap<String, u64>) {
    match patch {
        ContentPatch::Reviewed { er_dir, seq, .. } => {
            let last = applied.entry(er_dir.clone()).or_default();
            if *seq < *last {
                *patch = ContentPatch::Several(Vec::new());
            } else {
                *last = *seq;
            }
        }
        ContentPatch::Several(patches) => {
            for patch in patches {
                drop_stale_marks(patch, applied);
            }
        }
        _ => {}
    }
}

pub(crate) fn saved_marks(patch: ContentPatch) -> Vec<ContentPatch> {
    match patch {
        ContentPatch::Reviewed { .. } => vec![patch],
        ContentPatch::Several(patches) => patches.into_iter().flat_map(saved_marks).collect(),
        _ => Vec::new(),
    }
}

/// Applies a checked patch at `revision`. A sidecar or reviewed patch reaches
/// every tab that reads its bucket, duplicate tabs included. Answers how many
/// reviewed marks a load cleared.
pub(crate) fn apply(
    tabs: &mut BTreeMap<TabKey, Arc<TabContent>>,
    patch: ContentPatch,
    revision: u64,
) -> usize {
    match patch {
        ContentPatch::Loaded { key, loaded, .. } => {
            let cleared = loaded.cleared;
            let mut loaded = loaded;
            // A working tab's branch PR is carried from the section held now,
            // so a load that began before `LoadBranchPr` landed keeps it.
            let branch = viewed_branch(&loaded.tab);
            let branch_pr = tabs.get(&key).map(|content| &content.pr).filter(|held| {
                loaded.tab.pr_number.is_none() && held.branch.as_deref() == Some(branch.as_str())
            });
            if let Some(held) = branch_pr {
                loaded.pr.pr_number = held.pr_number;
                loaded.pr.overview.clone_from(&held.overview);
                loaded.pr.branch.clone_from(&held.branch);
            }
            let held = tabs.get(&key).and_then(|content| content.pr.stack.clone());
            loaded.pr.stack =
                held.filter(|read| still_reads(&loaded.tab, loaded.pr.overview.as_ref(), read));
            // Rows a write saved after this load read its bucket stay.
            let newer_rows = tabs.get(&key).map(|content| &content.ui).filter(|held| {
                held.seq > loaded.ui.seq && tabs[&key].context.er_dir == loaded.context.er_dir
            });
            let newer_rows = newer_rows.cloned();
            let newer_browser = tabs
                .get(&key)
                .map(|content| &content.browser)
                .filter(|held| {
                    held.seq > loaded.browser.seq
                        && tabs[&key].context.er_dir == loaded.context.er_dir
                })
                .cloned();
            let carried = tabs
                .get(&key)
                .map(|content| loaded.diff.carry_parses(&content.diff))
                .unwrap_or_default();
            let mut content = TabContent::from_loaded(key, *loaded, revision);
            if annotates(&content.ai.state, &carried) {
                content = content.with_ai(content.reattached_at(&carried, None), revision);
            }
            if let Some(held) = newer_rows {
                content.ui = held;
            }
            if let Some(held) = newer_browser {
                content.browser = held;
            }
            tabs.insert(key, Arc::new(content));
            cleared
        }
        ContentPatch::Parsed {
            key,
            files,
            expanded,
            ai,
            ..
        } => {
            if let Some(content) = tabs.get_mut(&key) {
                let paths = parsed_paths(&files);
                let parsed = content.with_parsed(files, &expanded, revision);
                let ParsedAi { since, ai } = *ai;
                let parsed = match ai {
                    Some(ai) if since == content.ai.revision => parsed.with_ai(ai, revision),
                    None if since == content.ai.revision => parsed,
                    _ if annotates(&parsed.ai.state, &paths) => {
                        parsed.with_ai(parsed.reattached_at(&paths, None), revision)
                    }
                    _ => parsed,
                };
                *content = Arc::new(parsed);
            }
            0
        }
        ContentPatch::Compacted { key, paths, .. } => {
            if let Some(content) = tabs.get_mut(&key) {
                *content = Arc::new(content.with_compacted(&paths, revision).0);
            }
            0
        }
        ContentPatch::Ai { key, since, ai } => {
            if let Some(content) = tabs.get_mut(&key).filter(|c| c.ai.revision == since) {
                let moved = ai.diff_revision != content.diff.revision;
                let next = content.with_ai(*ai, revision);
                *content = Arc::new(if moved {
                    next.with_ai(next.reattached_everywhere(), revision)
                } else {
                    next
                });
            }
            0
        }
        ContentPatch::Sidecar {
            dir,
            payload,
            written,
        } => {
            for content in tabs.values_mut() {
                if let Some(next) = content.with_sidecar(&dir, &payload, written, revision) {
                    *content = Arc::new(next);
                }
            }
            0
        }
        ContentPatch::Context {
            key, file, lines, ..
        } => {
            if let Some(content) = tabs.get_mut(&key) {
                *content = Arc::new(content.with_context(file, lines, revision));
            }
            0
        }
        ContentPatch::Reviewed { er_dir, marks, .. } => {
            for content in tabs.values_mut() {
                if let Some(next) = content.with_marks(&er_dir, &marks, revision) {
                    *content = Arc::new(next);
                }
            }
            0
        }
        ContentPatch::Freshness { key, freshness } => {
            if let Some(content) = tabs.get_mut(&key) {
                // An unchanged measure keeps its revision, so the diff's
                // version moves only when what it shows does.
                if content.freshness.value != *freshness {
                    let mut next = TabContent::clone(content);
                    next.freshness = Arc::new(FreshnessSection {
                        revision,
                        value: *freshness,
                    });
                    *content = Arc::new(next);
                }
            }
            0
        }
        ContentPatch::Stack { key, stack } => {
            if let Some(content) = tabs.get_mut(&key) {
                // A load that moved the tab elsewhere since reads its stack
                // from another place, so this lookup no longer describes it.
                if still_reads(&content.tab, content.pr.overview.as_ref(), &stack) {
                    let mut next = TabContent::clone(content);
                    next.pr = Arc::new(next.pr.with_stack(*stack, revision));
                    *content = Arc::new(next);
                }
            }
            0
        }
        ContentPatch::BranchPr {
            key,
            number,
            branch,
            overview,
        } => {
            // A tab that became a PR tab, or moved to another branch, since
            // the read began is no longer described by it.
            let holds = |content: &TabContent| {
                content.tab.pr_number.is_none() && viewed_branch(&content.tab) == branch
            };
            if let Some(content) = tabs.get_mut(&key).filter(|content| holds(content)) {
                let mut next = TabContent::clone(content);
                next.pr = Arc::new(PrSection {
                    revision,
                    pr_number: Some(number),
                    overview: Some(*overview),
                    commits: Vec::new(),
                    head_oid: None,
                    stack: content.pr.stack.clone(),
                    branch: Some(branch),
                });
                *content = Arc::new(next);
            }
            0
        }
        ContentPatch::History { key, more, .. } => {
            if let Some(content) = tabs.get_mut(&key) {
                let mut next = TabContent::clone(content);
                if let Some(held) = next.history.as_deref() {
                    let mut commits = held.commits.clone();
                    let all_loaded = more.is_empty();
                    commits.extend(more);
                    next.history = Some(Arc::new(HistorySection {
                        commits,
                        all_loaded,
                        selected: held.selected.clone(),
                        return_mode: held.return_mode,
                        revision,
                    }));
                }
                *content = Arc::new(next);
            }
            0
        }
        ContentPatch::Ui { er_dir, rows, seq } => {
            let rows = Arc::new(rows);
            for content in tabs.values_mut() {
                if content.context.er_dir == er_dir && content.ui.seq < seq {
                    let mut next = TabContent::clone(content);
                    next.ui = Arc::new(UiSection {
                        revision,
                        seq,
                        rows: Arc::clone(&rows),
                    });
                    *content = Arc::new(next);
                }
            }
            0
        }
        ContentPatch::Browser { er_dir, state, seq } => {
            for content in tabs.values_mut() {
                if content.context.er_dir == er_dir && content.browser.seq < seq {
                    let mut next = TabContent::clone(content);
                    next.browser = Arc::new(crate::browser_annotations::BrowserSection {
                        revision,
                        seq,
                        state: state.clone(),
                    });
                    *content = Arc::new(next);
                }
            }
            0
        }
        ContentPatch::Dropped { key } => {
            tabs.remove(&key);
            0
        }
        ContentPatch::Several(patches) => patches
            .into_iter()
            .map(|patch| apply(tabs, patch, revision))
            .sum(),
    }
}

fn parsed_paths(files: &[(usize, DiffFile)]) -> BTreeSet<String> {
    annotated_paths(files.iter().map(|(_, file)| file))
}

fn annotated_paths<'a>(files: impl Iterator<Item = &'a DiffFile>) -> BTreeSet<String> {
    files
        .flat_map(|file| match &file.status {
            FileStatus::Renamed(old) => vec![file.path.clone(), old.clone()],
            _ => vec![file.path.clone()],
        })
        .collect()
}

fn annotates(state: &AiState, paths: &BTreeSet<String>) -> bool {
    let AiState {
        questions,
        notes,
        github_comments,
        review,
        ..
    } = state;
    let private = questions
        .iter()
        .flat_map(|questions| &questions.questions)
        .chain(notes.iter().flat_map(|notes| &notes.notes))
        .any(|row| paths.contains(&row.file));
    let comments = github_comments
        .iter()
        .flat_map(|comments| &comments.comments)
        .any(|comment| paths.contains(&comment.file));
    let findings = review
        .iter()
        .flat_map(|review| review.files.keys())
        .any(|path| paths.contains(path));
    private || comments || findings
}

pub(crate) fn preview_inputs<'a>(
    tab: &'a ResolvedTab,
    meta: &'a DiffMeta,
    history: Option<&'a HistorySection>,
) -> PreviewKeyInputs<'a> {
    let history_commit = history
        .filter(|_| tab.mode == DiffMode::History)
        .and_then(|history| history.selected.as_deref());
    PreviewKeyInputs {
        repo_root: &tab.repo_root,
        remote_repo: tab.remote_repo.as_deref(),
        mode: tab.mode,
        checkout_root: tab.checkout_root.as_deref(),
        preview_head_oid: meta.preview_head_oid.as_deref(),
        history_commit,
        raw: Some(&meta.raw),
        diff_hash: &meta.diff_hash,
        headers: &meta.headers,
        mtimes: &meta.stamps.mtimes,
        blob_ids: &meta.stamps.blob_ids,
    }
}
