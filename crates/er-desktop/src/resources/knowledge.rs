use er_protocol::{ErError, Knowledge, KnowledgeEdit, Resource};

use super::host::not_available_yet;
use crate::state::DesktopState;

pub fn knowledge(_desktop: &DesktopState, remote: &str, _root: &str) -> (u64, Resource) {
    let value = Knowledge {
        repo: remote.to_owned(),
        ..Knowledge::default()
    };
    (0, Resource::Knowledge(Box::new(value)))
}

pub fn version(_desktop: &DesktopState, _remote: &str, _root: &str) -> u64 {
    0
}

pub fn edit(_desktop: &DesktopState, _remote: &str, _edit: KnowledgeEdit) -> Result<(), ErError> {
    Err(not_available_yet("knowledge edits"))
}

pub fn refresh(
    _desktop: &DesktopState,
    _remote: &str,
    _root: &str,
    _doc_ids: &[String],
) -> Result<(), ErError> {
    Err(not_available_yet("knowledge refresh"))
}
