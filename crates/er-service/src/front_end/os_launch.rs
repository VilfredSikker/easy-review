use std::sync::Arc;

pub use crate::os_launch::{copy_to_clipboard, open_editor, EditorCommand};

// ADR 0073
pub fn open_pr(github: Arc<dyn er_github::GitHub>, root: &str, number: u64, slug: Option<String>) {
    let root = root.to_string();
    std::thread::spawn(move || github.open_pr_in_browser(&root, number, slug.as_deref()));
}
