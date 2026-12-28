use crate::review_flow::driver::cached_diff_matches_scope;
use er_core::tab_identity::DiffMode;
use er_github::ports::Ports;

use crate::content::TabContent;

pub fn ask_scope(mode: DiffMode) -> &'static str {
    match mode {
        DiffMode::Branch | DiffMode::Unstaged | DiffMode::Staged => mode.git_mode(),
        _ => "branch",
    }
}

pub fn ask_raw_diff(ports: &Ports, content: &TabContent) -> Option<String> {
    let id = content.tab.identity();
    let scope = ask_scope(id.mode);
    let meta = &content.diff.meta;
    if id.mode == DiffMode::History {
        return (!meta.raw.is_empty()).then(|| meta.raw.clone());
    }
    let shows_a_diff = !matches!(id.mode, DiffMode::Conflicts | DiffMode::Hidden);
    if shows_a_diff && !meta.branch_diff_hash.is_empty() && cached_diff_matches_scope(&id, scope) {
        return Some(meta.raw.clone());
    }
    er_github::diff_load::fetch_raw(
        &*ports.git,
        &*ports.github,
        &id,
        scope,
        meta.committed_unpushed,
    )
    .ok()
}
