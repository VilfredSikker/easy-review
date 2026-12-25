use er_protocol::{ErError, MemoryProposalAction};

use super::host::not_available_yet;
use crate::state::DesktopState;

pub fn proposal(
    _desktop: &DesktopState,
    _remote: &str,
    _action: MemoryProposalAction,
) -> Result<(), ErError> {
    Err(not_available_yet("memory proposals"))
}

pub fn condense(_desktop: &DesktopState, _remote: &str) -> Result<(), ErError> {
    Err(not_available_yet("condensing memory by repo"))
}
