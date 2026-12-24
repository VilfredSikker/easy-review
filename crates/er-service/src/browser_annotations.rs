use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use er_core::browser_annotations::{
    AnchorUpdate, AssetId, BrowserAnnotation, BrowserAnnotations, NewBrowserAnnotation,
    PageIdentity, PngAsset, Resolution,
};
use er_store::kinds::browser_annotations as store;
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

pub fn new_hex() -> String {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let entropy = format!(
        "{}-{}-{}",
        er_core::clock::now_epoch_ms(),
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    );
    er_core::hash::compute_diff_hash(&entropy)
        .chars()
        .take(24)
        .collect()
}

pub fn new_annotation_id() -> String {
    format!("ba-{}", new_hex())
}

pub fn new_asset_id() -> AssetId {
    match AssetId::from_hex(&new_hex()) {
        Ok(id) => id,
        Err(_) => unreachable!("a sha256 prefix is lowercase hex"),
    }
}

fn scope(er_dir: &str) -> Result<Scope, String> {
    Scope::dir(er_dir).map_err(|error| error.to_string())
}

fn loaded(er_dir: &str) -> BrowserState {
    let store = er_store::ArtifactStore::new(er_dir);
    let file = scope(er_dir).and_then(|scope| {
        store::load_or_import(&store, &scope, &mut new_hex).map_err(|error| error.to_string())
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
    result.map_err(|error| error.to_string())
}

pub fn read_asset_data_url(er_dir: &str, asset_id: &str) -> Result<String, String> {
    let id = AssetId::new(asset_id).map_err(|error| error.to_string())?;
    let store = er_store::ArtifactStore::new(er_dir);
    let scope = scope(er_dir)?;
    match store::read_asset(&store, &scope, &id) {
        Ok(Some(asset)) => Ok(format!(
            "data:image/png;base64,{}",
            crate::ui_annotations::base64_encode(asset.bytes())
        )),
        Ok(None) => Err(format!("browser annotation image {id} is not saved")),
        Err(error) => Err(error.to_string()),
    }
}

#[cfg(test)]
mod tests;
