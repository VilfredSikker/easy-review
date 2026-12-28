use er_protocol::{
    Ack, Command, ErError, ErErrorKind, PaintedView, ResourceChanged, ResourceKey, ResourceVersion,
};
use er_service::front_end::browser_annotations::{AnchorUpdate, Resolution};
use er_service::{BrowserAnnotationWrite, Reply};

use super::browser_annotations::{core_page, core_rect, core_status};
use super::content_routes;
use super::routed::Routed;
use crate::state::DesktopState;

pub fn apply(desktop: &DesktopState, command: Command) -> Routed {
    let (tab, view, write) = match command {
        Command::DeleteBrowserAnnotation { tab, view, id } => {
            (tab, view, BrowserAnnotationWrite::Delete { id })
        }
        Command::ClearBrowserAnnotations { tab, view, page } => (
            tab,
            view,
            BrowserAnnotationWrite::Clear {
                page: page.map(core_page),
            },
        ),
        Command::UpdateBrowserAnnotationAnchors { tab, view, updates } => {
            let updates = updates
                .into_iter()
                .map(|update| AnchorUpdate {
                    id: update.id,
                    resolution: Resolution {
                        status: core_status(update.status),
                        current_rect: update.current_rect.as_ref().map(core_rect),
                    },
                })
                .collect();
            (tab, view, BrowserAnnotationWrite::Anchors(updates))
        }
        other => return Routed::Other(other),
    };
    Routed::Applied(written(desktop, tab, &view, write))
}

pub fn written(
    desktop: &DesktopState,
    wire: er_protocol::TabKey,
    view: &PaintedView,
    write: BrowserAnnotationWrite,
) -> Result<Ack, ErError> {
    let key = er_service::resolve_tab_key(&desktop.service.registry().tabs_view(), wire)?;
    let (reply, tab) = content_routes::write_on_key(desktop, key, Some(view), |content| {
        Ok(er_service::Command::WriteBrowserAnnotations {
            context: content.context.clone(),
            write,
        })
    })
    .map_err(refused)?;
    let Reply::BrowserAnnotationsWritten { row } = reply else {
        return Err(refused(format!("unexpected reply: {reply:?}")));
    };
    let version = super::browser_annotations::version(desktop, key, &tab);
    Ok(Ack {
        changed: vec![ResourceChanged {
            key: ResourceKey::BrowserAnnotations { tab: wire },
            version: ResourceVersion(version),
        }],
        created: row.map(|row| row.id),
    })
}

fn refused(message: String) -> ErError {
    ErError {
        kind: ErErrorKind::Refused,
        message,
    }
}
