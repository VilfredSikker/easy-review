use er_service::front_end::ai::{detached_items, DetachedItem};
use er_service::TabContent;

#[derive(Default)]
pub struct DetachedRows {
    built_for: Option<u64>,
    pub(super) arrived: bool,
    pub items: Vec<DetachedItem>,
}

impl DetachedRows {
    pub fn follow(&mut self, content: &TabContent) {
        if self.built_for == Some(content.ai.revision) {
            return;
        }
        self.built_for = Some(content.ai.revision);
        let was_empty = self.items.is_empty();
        self.items = detached_items(&content.ai.state);
        self.arrived |= was_empty && !self.items.is_empty();
    }
}
