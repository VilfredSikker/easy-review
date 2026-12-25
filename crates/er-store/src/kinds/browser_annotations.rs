use std::path::{Path, PathBuf};

use er_core::browser_annotations::{
    import_legacy, Added, AnchorUpdate, AssetError, AssetId, BrowserAnnotation, BrowserAnnotations,
    ImageEvidence, NewBrowserAnnotation, PageIdentity, PngAsset, Resolution, RuleError, ASSETS_DIR,
    MAX_PNG_BYTES, V1_FILE,
};

use crate::kinds::ui_annotations::{
    is_v1_id, load_ui_annotations_strict, ui_annotations_present, UiAnnotation, UI_SCREENSHOTS_DIR,
};
use crate::recovery::checked_below;
use crate::store::{file_state, FileState};
use crate::{
    Artifact, ArtifactKey, ArtifactStore, Loaded, Registry, RelPath, Scope, ScopeGuard, StoreError,
    Unreadable, DEFAULT_LOCK_TIMEOUT,
};

#[derive(Debug)]
pub enum BrowserAnnotationsError {
    Store(StoreError),
    Unreadable(Unreadable),
    Invalid(RuleError),
    Asset(AssetError),
    AssetExists(AssetId),
    ImageMismatch,
    Legacy(String),
    ImportPending,
    ImportWrite(Box<BrowserAnnotationsError>),
}

impl std::fmt::Display for BrowserAnnotationsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let file = BrowserAnnotations::FILE;
        match self {
            Self::Store(error) => write!(f, "{file}: {error}"),
            Self::Unreadable(Unreadable::NewerVersion { found }) => write!(
                f,
                "{file} is version {found}, newer than this build reads ({}); nothing is written over it",
                BrowserAnnotations::VERSION
            ),
            Self::Unreadable(Unreadable::Malformed(reason)) => write!(
                f,
                "{file} is damaged ({reason}); nothing is written over it until it is fixed"
            ),
            Self::Unreadable(Unreadable::TooLarge { bytes }) => write!(
                f,
                "{file} is {bytes} bytes, over the store's limit; nothing is written over it"
            ),
            Self::Unreadable(reason) => write!(
                f,
                "{file} cannot be read ({reason:?}); nothing is written over it"
            ),
            Self::Invalid(error) => write!(f, "{file}: {error}"),
            Self::Asset(error) => write!(f, "browser annotation image: {error}"),
            Self::AssetExists(id) => write!(f, "browser annotation image {id} already exists"),
            Self::ImageMismatch => {
                f.write_str("the annotation's image evidence does not name the asset saved with it")
            }
            Self::Legacy(reason) => write!(
                f,
                "{reason}. Fix or move {V1_FILE} and reopen the tab; it stays on disk as it is, and nothing is written to {file} until it imports"
            ),
            Self::ImportWrite(error) => write!(
                f,
                "the browser notes in {V1_FILE} could not be imported: {error}"
            ),
            Self::ImportPending => write!(
                f,
                "the browser notes here are still in {V1_FILE} and have not been imported; nothing is written to {file} until they are"
            ),
        }
    }
}

impl std::error::Error for BrowserAnnotationsError {}

impl From<StoreError> for BrowserAnnotationsError {
    fn from(error: StoreError) -> Self {
        Self::Store(error)
    }
}

impl From<RuleError> for BrowserAnnotationsError {
    fn from(error: RuleError) -> Self {
        Self::Invalid(error)
    }
}

impl From<AssetError> for BrowserAnnotationsError {
    fn from(error: AssetError) -> Self {
        Self::Asset(error)
    }
}

type Result<T> = std::result::Result<T, BrowserAnnotationsError>;

pub fn register(registry: &mut Registry) -> std::result::Result<(), StoreError> {
    registry.register::<BrowserAnnotations>()
}

fn key(scope: &Scope) -> std::result::Result<ArtifactKey<BrowserAnnotations>, StoreError> {
    ArtifactKey::<BrowserAnnotations>::new(scope.clone(), ())
}

fn checked(loaded: Loaded<BrowserAnnotations>) -> Result<Option<BrowserAnnotations>> {
    match loaded {
        Loaded::Absent => Ok(None),
        Loaded::Found(stored) => stored
            .value
            .checked()
            .map(Some)
            .map_err(|error| match error {
                RuleError::InvalidRecord { id, reason } => BrowserAnnotationsError::Unreadable(
                    Unreadable::Malformed(format!("record `{id}`: {reason}")),
                ),
                RuleError::InvalidFile { reason } => {
                    BrowserAnnotationsError::Unreadable(Unreadable::Malformed(reason))
                }
                RuleError::NumbersExhausted => BrowserAnnotationsError::Invalid(error),
            }),
        Loaded::Unreadable(reason) => Err(BrowserAnnotationsError::Unreadable(reason)),
    }
}

pub fn load(store: &ArtifactStore, scope: &Scope) -> Result<Option<BrowserAnnotations>> {
    checked(store.read(&key(scope)?)?)
}

pub fn load_or_import(
    store: &ArtifactStore,
    scope: &Scope,
    next_hex: &mut dyn FnMut() -> String,
) -> Result<BrowserAnnotations> {
    let key = key(scope)?;
    if let Some(file) = checked(store.read(&key)?)? {
        return Ok(file);
    }
    if !ui_annotations_present(&store.scope_dir(scope)) {
        return Ok(BrowserAnnotations::default());
    }
    let guard = store.lock_scope(scope, DEFAULT_LOCK_TIMEOUT)?;
    if let Some(file) = checked(store.read(&key)?)? {
        return Ok(file);
    }
    let Some(records) =
        load_ui_annotations_strict(guard.scope_dir()).map_err(BrowserAnnotationsError::Legacy)?
    else {
        return Ok(BrowserAnnotations::default());
    };
    let mut written = Vec::new();
    let imported =
        import_records(store, &guard, records, next_hex, &mut written).and_then(|file| {
            store
                .write_durable_locked(&guard, &key, &file)
                .map_err(|error| import_write(error.into()))?;
            Ok(file)
        });
    if imported.is_err() {
        for id in &written {
            let _ = delete_asset_locked(store, &guard, id);
        }
    }
    imported
}

pub fn load_or_preview(
    store: &ArtifactStore,
    scope: &Scope,
    next_hex: &mut dyn FnMut() -> String,
) -> Result<BrowserAnnotations> {
    if let Some(file) = load(store, scope)? {
        return Ok(file);
    }
    let Some(records) = load_ui_annotations_strict(&store.scope_dir(scope))
        .map_err(BrowserAnnotationsError::Legacy)?
    else {
        return Ok(BrowserAnnotations::default());
    };
    legacy_rows(records, next_hex, |record, _| {
        Ok(if record.screenshot_path.is_some() {
            ImageEvidence::Unavailable {
                reason: "the screenshot is not imported yet".to_string(),
            }
        } else {
            ImageEvidence::None
        })
    })
}

fn import_records(
    store: &ArtifactStore,
    guard: &ScopeGuard,
    records: Vec<UiAnnotation>,
    next_hex: &mut dyn FnMut() -> String,
    written: &mut Vec<AssetId>,
) -> Result<BrowserAnnotations> {
    legacy_rows(records, next_hex, |record, next_hex| {
        legacy_image(store, guard, record, next_hex, written).map_err(import_write)
    })
}

fn legacy_rows(
    records: Vec<UiAnnotation>,
    next_hex: &mut dyn FnMut() -> String,
    mut image: impl FnMut(&UiAnnotation, &mut dyn FnMut() -> String) -> Result<ImageEvidence>,
) -> Result<BrowserAnnotations> {
    let mut rows = Vec::with_capacity(records.len());
    for record in records {
        let evidence = image(&record, next_hex)?;
        rows.push((record.into(), evidence));
    }
    import_legacy(rows, || format!("ba-{}", next_hex()))
        .map_err(|error| BrowserAnnotationsError::Legacy(error.to_string()))
}

fn legacy_image(
    store: &ArtifactStore,
    guard: &ScopeGuard,
    record: &UiAnnotation,
    next_hex: &mut dyn FnMut() -> String,
    written: &mut Vec<AssetId>,
) -> Result<ImageEvidence> {
    let unavailable = |reason: &str| ImageEvidence::Unavailable {
        reason: reason.to_string(),
    };
    let had_path = record.screenshot_path.is_some();
    if !is_v1_id(&record.id) {
        return Ok(if had_path {
            unavailable("the old screenshot's id is not a safe file name")
        } else {
            ImageEvidence::None
        });
    }
    let path = guard
        .scope_dir()
        .join(UI_SCREENSHOTS_DIR)
        .join(format!("{}.png", record.id));
    let scope = Scope::dir(guard.scope_dir())?;
    let read = store.read_file_below(&scope, &path, MAX_PNG_BYTES as u64);
    let bytes = match read {
        Ok(Loaded::Found(stored)) => stored.value,
        Ok(Loaded::Absent) => {
            return Ok(if had_path {
                unavailable("the old screenshot is not in this bucket")
            } else {
                ImageEvidence::None
            })
        }
        Ok(Loaded::Unreadable(Unreadable::TooLarge { .. })) => {
            return Ok(unavailable("the old screenshot is over 4 MiB"))
        }
        Ok(Loaded::Unreadable(_)) | Err(_) => {
            return Ok(unavailable("the old screenshot cannot be read"))
        }
    };
    let id = AssetId::from_hex(&next_hex())?;
    let asset = match PngAsset::validate(id, bytes) {
        Ok(asset) => asset,
        Err(error) => return Ok(unavailable(&error.to_string())),
    };
    write_asset_locked(guard, &asset)?;
    written.push(asset.id().clone());
    Ok(ImageEvidence::Captured {
        asset_id: asset.id().clone(),
        capture: None,
    })
}

fn import_write(error: BrowserAnnotationsError) -> BrowserAnnotationsError {
    match error {
        BrowserAnnotationsError::Legacy(_) | BrowserAnnotationsError::ImportWrite(_) => error,
        other => BrowserAnnotationsError::ImportWrite(Box::new(other)),
    }
}

fn current(
    store: &ArtifactStore,
    guard: &ScopeGuard,
    key: &ArtifactKey<BrowserAnnotations>,
) -> Result<BrowserAnnotations> {
    match checked(store.read(key)?)? {
        Some(file) => Ok(file),
        None if ui_annotations_present(guard.scope_dir()) => {
            Err(BrowserAnnotationsError::ImportPending)
        }
        None => Ok(BrowserAnnotations::default()),
    }
}

fn change<R>(
    store: &ArtifactStore,
    scope: &Scope,
    f: impl FnOnce(&mut BrowserAnnotations) -> Result<Option<R>>,
) -> Result<(BrowserAnnotations, Option<R>)> {
    let key = key(scope)?;
    let guard = store.lock_scope(scope, DEFAULT_LOCK_TIMEOUT)?;
    let mut file = current(store, &guard, &key)?;
    let changed = f(&mut file)?;
    if changed.is_some() {
        file.validate()?;
        store.write_durable_locked(&guard, &key, &file)?;
    }
    Ok((file, changed))
}

pub fn add(
    store: &ArtifactStore,
    scope: &Scope,
    id: String,
    new: NewBrowserAnnotation,
    asset: Option<&PngAsset>,
) -> Result<(BrowserAnnotations, Added)> {
    add_with(store, scope, id, new, asset, None, |guard, key, file| {
        store.write_durable_locked(guard, key, file)
    })
}

pub fn add_drawn(
    store: &ArtifactStore,
    scope: &Scope,
    id: String,
    new: NewBrowserAnnotation,
    asset: &PngAsset,
    drawn: u32,
    otherwise: ImageEvidence,
) -> Result<(BrowserAnnotations, Added)> {
    add_with(
        store,
        scope,
        id,
        new,
        Some(asset),
        Some((drawn, otherwise)),
        |guard, key, file| store.write_durable_locked(guard, key, file),
    )
}

fn add_with(
    store: &ArtifactStore,
    scope: &Scope,
    id: String,
    mut new: NewBrowserAnnotation,
    mut asset: Option<&PngAsset>,
    drawn: Option<(u32, ImageEvidence)>,
    write: impl FnOnce(
        &ScopeGuard,
        &ArtifactKey<BrowserAnnotations>,
        &BrowserAnnotations,
    ) -> std::result::Result<(), StoreError>,
) -> Result<(BrowserAnnotations, Added)> {
    let key = key(scope)?;
    let guard = store.lock_scope(scope, DEFAULT_LOCK_TIMEOUT)?;
    let mut file = current(store, &guard, &key)?;
    if let Some(stored) = file.by_client_id(&new.client_id) {
        let stored = Added::Stored(stored.clone());
        return Ok((file, stored));
    }
    if let Some((number, otherwise)) = drawn {
        if number != file.next_number {
            new.image = otherwise;
            asset = None;
        }
    }
    if asset.map(PngAsset::id) != new.image.asset_id() {
        return Err(BrowserAnnotationsError::ImageMismatch);
    }
    let added = file.add(id, new)?;
    if let Some(asset) = asset {
        write_asset_locked(&guard, asset)?;
    }
    if let Err(error) = write(&guard, &key, &file) {
        if let Some(asset) = asset {
            let _ = delete_asset_locked(store, &guard, asset.id());
        }
        return Err(error.into());
    }
    Ok((file, added))
}

pub fn delete(
    store: &ArtifactStore,
    scope: &Scope,
    id: &str,
) -> Result<(BrowserAnnotations, Option<BrowserAnnotation>)> {
    let (file, removed) = change(store, scope, |file| Ok(file.delete(id)))?;
    remove_assets(store, scope, removed.iter());
    Ok((file, removed))
}

pub fn clear(
    store: &ArtifactStore,
    scope: &Scope,
    page: Option<&PageIdentity>,
) -> Result<(BrowserAnnotations, Vec<BrowserAnnotation>)> {
    let (file, removed) = change(store, scope, |file| {
        let removed = file.clear(page);
        Ok((!removed.is_empty()).then_some(removed))
    })?;
    let removed = removed.unwrap_or_default();
    remove_assets(store, scope, removed.iter());
    Ok((file, removed))
}

pub fn update_anchors(
    store: &ArtifactStore,
    scope: &Scope,
    updates: &[AnchorUpdate],
) -> Result<(BrowserAnnotations, usize)> {
    let (file, changed) = change(store, scope, |file| {
        let changed = file.update_anchors(updates)?;
        Ok((changed > 0).then_some(changed))
    })?;
    Ok((file, changed.unwrap_or(0)))
}

pub fn set_resolution(
    store: &ArtifactStore,
    scope: &Scope,
    id: &str,
    resolution: Resolution,
) -> Result<(BrowserAnnotations, bool)> {
    let (file, changed) = change(store, scope, |file| {
        Ok(file.set_resolution(id, resolution)?.then_some(()))
    })?;
    Ok((file, changed.is_some()))
}

fn remove_assets<'a>(
    store: &ArtifactStore,
    scope: &Scope,
    rows: impl Iterator<Item = &'a BrowserAnnotation>,
) {
    for asset in rows.filter_map(|row| row.image.asset_id()) {
        let _ = delete_asset(store, scope, asset);
    }
}

fn asset_relative(id: &AssetId) -> PathBuf {
    Path::new(ASSETS_DIR).join(id.file_name())
}

pub fn write_asset(store: &ArtifactStore, scope: &Scope, asset: &PngAsset) -> Result<()> {
    let guard = store.lock_scope(scope, DEFAULT_LOCK_TIMEOUT)?;
    write_asset_locked(&guard, asset)
}

fn write_asset_locked(guard: &ScopeGuard, asset: &PngAsset) -> Result<()> {
    let path = checked_below(guard.scope_dir(), &asset_relative(asset.id()))?;
    if !matches!(file_state(&path)?, FileState::Missing) {
        return Err(BrowserAnnotationsError::AssetExists(asset.id().clone()));
    }
    crate::atomic::write_atomic_durable(&path, asset.bytes()).map_err(StoreError::from)?;
    Ok(())
}

pub fn read_asset(store: &ArtifactStore, scope: &Scope, id: &AssetId) -> Result<Option<PngAsset>> {
    let path = store.scope_dir(scope).join(asset_relative(id));
    match store.read_file_below(scope, &path, MAX_PNG_BYTES as u64)? {
        Loaded::Absent => Ok(None),
        Loaded::Found(stored) => Ok(Some(PngAsset::validate(id.clone(), stored.value)?)),
        Loaded::Unreadable(Unreadable::TooLarge { bytes }) => {
            Err(BrowserAnnotationsError::Asset(AssetError::TooLarge {
                bytes: usize::try_from(bytes).unwrap_or(usize::MAX),
            }))
        }
        Loaded::Unreadable(_) => Err(BrowserAnnotationsError::Asset(AssetError::NotPng)),
    }
}

pub fn delete_asset(store: &ArtifactStore, scope: &Scope, id: &AssetId) -> Result<()> {
    let guard = store.lock_scope(scope, DEFAULT_LOCK_TIMEOUT)?;
    delete_asset_locked(store, &guard, id)
}

fn delete_asset_locked(store: &ArtifactStore, guard: &ScopeGuard, id: &AssetId) -> Result<()> {
    let relative = asset_relative(id);
    checked_below(guard.scope_dir(), &relative)?;
    store.delete_text_locked(guard, &RelPath::new(relative)?)?;
    Ok(())
}

#[cfg(test)]
mod tests;
