use er_protocol::{Ack, AppUpdate, Command, ErError, NoticeLevel};

pub enum Routed {
    Applied(Result<Ack, ErError>),
    Other(Command),
}

pub struct Effects<'a> {
    pub notify: &'a dyn Fn(NoticeLevel, String),
    pub check_update: fn() -> AppUpdate,
    pub webviews: &'a dyn crate::browser_webview::TabWebviews,
    pub pick_folder: &'a dyn Fn() -> Option<String>,
}
