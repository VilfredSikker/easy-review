pub mod dev_log;
pub mod export;
pub mod github_usage;
pub mod line_commits;
pub mod os;
pub mod terminal;
pub mod window;

use er_protocol::{ErError, ErErrorKind};

pub(crate) fn content_of(
    desktop: &crate::state::DesktopState,
    wire: er_protocol::TabKey,
) -> Result<std::sync::Arc<er_service::TabContent>, ErError> {
    let key = er_service::resolve_tab_key(&desktop.service.registry().tabs_view(), wire)?;
    crate::resources::content_routes::keyed_content(desktop, key, None)
        .map(|(content, _)| content)
        .map_err(failed)
}

pub(crate) fn failed(message: impl std::fmt::Display) -> ErError {
    ErError {
        kind: ErErrorKind::Internal,
        message: message.to_string(),
    }
}
