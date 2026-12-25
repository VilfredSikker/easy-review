use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use er_core::browser_annotations::{
    import_legacy, AnchorUpdate, AssetId, BrowserAnnotation, BrowserAnnotations, ImageEvidence,
    NewBrowserAnnotation, PageIdentity, PngAsset, Resolution,
};
use er_store::kinds::browser_annotations as store;
use er_store::kinds::ui_annotations::{load_ui_annotations_strict, UiAnnotation};
use er_store::Scope;

use crate::annotations::Written;
use crate::content::ContentPatch;
use crate::deps::WorkspaceDeps;
use crate::error::WorkspaceError;

#[derive(Clone, Debug, PartialEq)]
pub enum BrowserAnnotationWrite {
    Add {
        new: Box<NewBrowserAnnotation>,
        asset: Option<PngAsset>,
    },
    Delete {
        id: String,
    },
    Clear {
        page: Option<PageIdentity>,
    },
    Anchors(Vec<AnchorUpdate>),
    Resolution {
        id: String,
        resolution: Resolution,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub enum BrowserState {
    Rows(Arc<BrowserAnnotations>),
    Failed(String),
}

impl Default for BrowserState {
    fn default() -> Self {
        Self::Rows(Arc::default())
    }
}

#[derive(Clone, Debug, Default)]
pub struct BrowserSection {
    pub revision: u64,
    pub seq: u64,
    pub state: BrowserState,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct BrowserRows {
    pub state: BrowserState,
    pub seq: u64,
}

pub fn browser_annotations_version(content: &crate::content::TabContent) -> u64 {
    content.browser.revision.max(content.mode_revision)
}

static BROWSER_SEQ: AtomicU64 = AtomicU64::new(0);

fn entropy() -> String {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    format!(
        "{}-{}-{}",
        er_core::clock::now_epoch_ms(),
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )
}

pub fn new_hex() -> String {
    er_core::hash::compute_diff_hash(&entropy())
        .chars()
        .take(24)
        .collect()
}

pub fn new_annotation_id() -> String {
    format!("ba-{}", new_hex())
}

pub fn new_asset_id() -> AssetId {
    AssetId::derived(&entropy())
}

fn scope(er_dir: &str) -> Result<Scope, String> {
    Scope::dir(er_dir).map_err(|_| "the view bucket's path is not usable".to_string())
}

fn loaded(er_dir: &str) -> BrowserState {
    let store = er_store::ArtifactStore::new(er_dir);
    let file = Scope::dir(er_dir)
        .map_err(|_| load_reason(None))
        .and_then(|scope| {
            store::load_or_import(&store, &scope, &mut new_hex)
                .map_err(|error| load_reason(Some(&error)))
        });
    match file {
        Ok(file) => BrowserState::Rows(Arc::new(file)),
        Err(message) => BrowserState::Failed(message),
    }
}

pub(crate) fn read(deps: &WorkspaceDeps, er_dir: &str) -> BrowserRows {
    deps.ui_locks().holding(er_dir, || BrowserRows {
        state: loaded(er_dir),
        seq: BROWSER_SEQ.load(Ordering::SeqCst),
    })
}

pub(crate) fn write(
    deps: &WorkspaceDeps,
    er_dir: &str,
    write: BrowserAnnotationWrite,
) -> Written<Option<BrowserAnnotation>> {
    deps.ui_locks().holding(er_dir, || {
        let (file, row) = written(er_dir, write).map_err(WorkspaceError::Failed)?;
        let seq = BROWSER_SEQ.fetch_add(1, Ordering::SeqCst) + 1;
        let patch = ContentPatch::Browser {
            er_dir: er_dir.to_string(),
            state: BrowserState::Rows(Arc::new(file)),
            seq,
        };
        Ok((row, patch))
    })
}

fn written(
    er_dir: &str,
    write: BrowserAnnotationWrite,
) -> Result<(BrowserAnnotations, Option<BrowserAnnotation>), String> {
    let store = er_store::ArtifactStore::new(er_dir);
    let scope = scope(er_dir)?;
    let result = match write {
        BrowserAnnotationWrite::Add { new, asset } => {
            store::add(&store, &scope, new_annotation_id(), *new, asset.as_ref())
                .map(|(file, added)| (file, Some(added.into_row())))
        }
        BrowserAnnotationWrite::Delete { id } => store::delete(&store, &scope, &id),
        BrowserAnnotationWrite::Clear { page } => {
            store::clear(&store, &scope, page.as_ref()).map(|(file, _)| (file, None))
        }
        BrowserAnnotationWrite::Anchors(updates) => {
            store::update_anchors(&store, &scope, &updates).map(|(file, _)| (file, None))
        }
        BrowserAnnotationWrite::Resolution { id, resolution } => {
            store::set_resolution(&store, &scope, &id, resolution).map(|(file, _)| (file, None))
        }
    };
    result.map_err(|error| save_reason(&error))
}

pub(crate) fn stored_rows(er_dir: &str) -> Result<Vec<BrowserAnnotation>, String> {
    if er_dir.is_empty() {
        return Ok(Vec::new());
    }
    let store = er_store::ArtifactStore::new(er_dir);
    let scope = Scope::dir(er_dir).map_err(|_| load_reason(None))?;
    if let Some(file) = store::load(&store, &scope).map_err(|error| load_reason(Some(&error)))? {
        return Ok(file.annotations);
    }
    match load_ui_annotations_strict(std::path::Path::new(er_dir))? {
        Some(records) => from_v1(records),
        None => Ok(Vec::new()),
    }
}

fn from_v1(records: Vec<UiAnnotation>) -> Result<Vec<BrowserAnnotation>, String> {
    let rows = records
        .into_iter()
        .map(|record| {
            let image = if record.screenshot_path.is_some() {
                ImageEvidence::Unavailable {
                    reason: "the screenshot is not imported yet".to_string(),
                }
            } else {
                ImageEvidence::None
            };
            (record.into(), image)
        })
        .collect();
    let mut next = 0_u64;
    import_legacy(rows, || {
        next += 1;
        format!("ba-{next:016x}")
    })
    .map(|file| file.annotations)
    .map_err(|error| error.to_string())
}

const FILE: &str = <BrowserAnnotations as er_core::artifact::Artifact>::FILE;

fn store_cause(error: &er_store::StoreError) -> &'static str {
    use er_store::StoreError;
    match error {
        StoreError::SymlinkedPath { .. } => "a path in the bucket is a symlink",
        StoreError::NotARegularFile { .. } => "a path in the bucket is not a regular file",
        StoreError::TooLarge { .. } => "it is over the store's limit",
        StoreError::Locked { .. }
        | StoreError::AlreadyLocked { .. }
        | StoreError::LeaseHeld { .. } => "another writer holds the bucket; try again",
        _ => "the disk refused it",
    }
}

fn import_cause(error: &store::BrowserAnnotationsError) -> &'static str {
    use store::BrowserAnnotationsError as Error;
    match error {
        Error::Store(error) => store_cause(error),
        Error::Asset(_) | Error::AssetExists(_) => "a screenshot could not be copied",
        _ => "a write failed",
    }
}

fn load_reason(error: Option<&store::BrowserAnnotationsError>) -> String {
    use er_core::browser_annotations::V1_FILE;
    use er_store::Unreadable;
    use store::BrowserAnnotationsError as Error;
    let file = FILE;
    let version = <BrowserAnnotations as er_core::artifact::Artifact>::VERSION;
    match error {
        Some(Error::Unreadable(Unreadable::Malformed(_))) => {
            format!("{file} is damaged; nothing is written over it until it is fixed")
        }
        Some(Error::Unreadable(Unreadable::NewerVersion { found })) => format!(
            "{file} is version {found}, newer than this build reads ({version}); nothing is written over it"
        ),
        Some(Error::Unreadable(Unreadable::UnknownVersion { found })) => {
            format!("{file} is version {found}, which this build does not know")
        }
        Some(Error::Unreadable(Unreadable::WrongKind { .. })) => {
            format!("{file} holds another kind of record")
        }
        Some(Error::Unreadable(Unreadable::TooLarge { bytes })) => {
            format!("{file} is {bytes} bytes, over the store's limit")
        }
        Some(Error::Invalid(_)) => format!("{file} holds an invalid record"),
        Some(Error::ImportPending) => format!(
            "the notes in {V1_FILE} have not been imported yet; nothing is written to {file} until they are"
        ),
        Some(Error::Legacy(_)) => format!(
            "{V1_FILE} could not be imported; it stays on disk as it is, and nothing is written to {file} until it is fixed or moved"
        ),
        Some(Error::ImportWrite(inner)) => format!(
            "the notes in {V1_FILE} could not be imported: {}; nothing is written to {file} until they are",
            import_cause(inner)
        ),
        Some(Error::Store(error)) => format!("{file} cannot be read: {}", store_cause(error)),
        _ => format!("{file} cannot be read"),
    }
}

fn save_reason(error: &store::BrowserAnnotationsError) -> String {
    use er_core::browser_annotations::RuleError;
    use store::BrowserAnnotationsError as Error;
    let note = "This note could not be saved";
    match error {
        Error::Unreadable(_) | Error::ImportPending | Error::Legacy(_) | Error::ImportWrite(_) => {
            load_reason(Some(error))
        }
        Error::Invalid(RuleError::InvalidRecord { reason, .. }) => format!("{note}: {reason}"),
        Error::Invalid(RuleError::InvalidFile { reason }) => {
            format!("{FILE} could not be saved: {reason}")
        }
        Error::Invalid(RuleError::NumbersExhausted) => {
            format!("{note}: the note numbers are used up")
        }
        Error::Asset(_) => format!("{note}: {}", png_reason(error)),
        Error::AssetExists(_) => format!("{note}: its screenshot id is already taken"),
        Error::ImageMismatch => format!("{note}: its screenshot does not match the note"),
        Error::Store(error) => format!("{FILE} could not be saved: {}", store_cause(error)),
    }
}

fn png_reason(error: &store::BrowserAnnotationsError) -> String {
    use er_core::browser_annotations::{AssetError, MAX_PNG_BYTES};
    use store::BrowserAnnotationsError as Error;
    match error {
        Error::Asset(AssetError::TooLarge { .. }) => format!(
            "the screenshot is over {} MiB",
            MAX_PNG_BYTES / (1024 * 1024)
        ),
        Error::Asset(_) => "the screenshot is not a valid PNG".to_string(),
        Error::Store(er_store::StoreError::SymlinkedPath { .. }) => {
            "the screenshot path is a symlink".to_string()
        }
        _ => "the screenshot cannot be read".to_string(),
    }
}

pub(crate) fn read_png(er_dir: &str, id: &AssetId) -> Result<Option<Vec<u8>>, String> {
    let store = er_store::ArtifactStore::new(er_dir);
    let scope = Scope::dir(er_dir).map_err(|_| "the screenshot cannot be read".to_string())?;
    store::read_asset(&store, &scope, id)
        .map(|asset| asset.map(PngAsset::into_bytes))
        .map_err(|error| png_reason(&error))
}

pub fn read_asset_data_url(er_dir: &str, asset_id: &str) -> Result<String, String> {
    let id = AssetId::new(asset_id).map_err(|error| error.to_string())?;
    let store = er_store::ArtifactStore::new(er_dir);
    let scope = Scope::dir(er_dir).map_err(|_| "the screenshot cannot be read".to_string())?;
    match store::read_asset(&store, &scope, &id) {
        Ok(Some(asset)) => Ok(format!(
            "data:image/png;base64,{}",
            crate::ui_annotations::base64_encode(asset.bytes())
        )),
        Ok(None) => Err(format!("browser annotation image {id} is not saved")),
        Err(error) => Err(png_reason(&error)),
    }
}

#[cfg(test)]
mod tests;
