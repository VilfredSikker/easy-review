use er_protocol::{ErError, ErErrorKind, KnowledgeEdit, Resource};
use er_service::app_records::SidebarOwner;
use er_service::knowledge::refresh::{start_refresh, RefreshRequest};
use er_service::knowledge::resource::{knowledge_resource, HeadAt};
use er_service::knowledge::KnowledgeEditError;
use er_service::repo_marks::read_head;

use crate::state::DesktopState;

pub fn knowledge(desktop: &DesktopState, remote: &str, root: &str) -> (u64, Resource) {
    let version = version(desktop, remote, root);
    let git = &*desktop.ports.git;
    let head = desktop
        .app_owner
        .repo_head(remote, root)
        .or_else(|| read_head(git, root, None));
    let at = HeadAt {
        root,
        sha: head.as_ref().map(|head| head.sha.as_str()),
        generation: desktop.app_owner.freshness_generation(remote),
    };
    let value = knowledge_resource(git, &desktop.knowledge_freshness, remote, &at);
    (version, Resource::Knowledge(Box::new(value)))
}

pub fn version(desktop: &DesktopState, remote: &str, root: &str) -> u64 {
    desktop.app_owner.knowledge_version(remote, root)
}

pub fn edit(desktop: &DesktopState, remote: &str, edit: KnowledgeEdit) -> Result<(), ErError> {
    let root = desktop.app_owner.knowledge_root(remote);
    let missed = desktop
        .service
        .knowledge_edit(&*desktop.ports.git, root.as_deref(), remote, edit)
        .map_err(edit_error)?;
    if let Some(missed) = missed {
        super::notice::tell_error(desktop, missed);
    }
    Ok(())
}

fn edit_error(error: KnowledgeEditError) -> ErError {
    let kind = match error {
        KnowledgeEditError::NoDoc(_) | KnowledgeEditError::NoPending(_) => ErErrorKind::NotFound,
        KnowledgeEditError::NotGithub(_) => ErErrorKind::Invalid,
        KnowledgeEditError::Store(_)
        | KnowledgeEditError::NoHead(_)
        | KnowledgeEditError::Refused(_) => ErErrorKind::Refused,
    };
    ErError {
        kind,
        message: error.to_string(),
    }
}

pub fn refresh(
    desktop: &DesktopState,
    remote: &str,
    root: &str,
    doc_ids: &[String],
) -> Result<(), ErError> {
    let hooks = crate::task_hooks::hooks(desktop);
    start_refresh(
        desktop.service.tasks(),
        &hooks,
        RefreshRequest {
            remote: remote.to_string(),
            root: root.to_string(),
            doc_ids: doc_ids.to_vec(),
        },
    )
    .map(drop)
}
