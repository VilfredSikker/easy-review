use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use er_core::diagram::{is_safe_diagram_id, ErDiagram};

use crate::layout::store;
use crate::{ArtifactKey, DiagramId, Scope};

pub fn diagram_sidecar_path(er_dir: &str, file_name: &str) -> Option<PathBuf> {
    let id = file_name.strip_suffix(".json")?;
    if !is_safe_diagram_id(id) {
        return None;
    }
    Some(Path::new(er_dir).join("diagrams").join(file_name))
}

pub fn write_diagram_atomic(path: &Path, diagram: &ErDiagram) -> Result<()> {
    let file_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| anyhow::anyhow!("diagram path has no file name"))?;
    let id = file_name
        .strip_suffix(".json")
        .ok_or_else(|| anyhow::anyhow!("diagram path must end in .json: {file_name}"))?;
    if !is_safe_diagram_id(id) {
        bail!("diagram id is not safe: {id}");
    }
    let diagrams_dir = path
        .parent()
        .ok_or_else(|| anyhow::anyhow!("diagram path has no parent"))?;
    if diagrams_dir.file_name().and_then(|s| s.to_str()) != Some("diagrams") {
        bail!("diagram path must be inside a diagrams directory");
    }
    let bucket = diagrams_dir
        .parent()
        .ok_or_else(|| anyhow::anyhow!("diagram directory has no parent"))?;
    let scope = Scope::dir(bucket).with_context(|| format!("bucket for {}", path.display()))?;
    let slot = DiagramId::new(id).map_err(|error| anyhow::anyhow!("{error}"))?;
    let key =
        ArtifactKey::<ErDiagram>::new(scope, slot).map_err(|error| anyhow::anyhow!("{error}"))?;
    store()
        .write(&key, diagram)
        .with_context(|| format!("write {}", path.display()))?;
    Ok(())
}
