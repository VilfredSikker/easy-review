use er_core::config::ErConfig;
use er_core::diff::DiffFileHeader;
use er_core::people_needed::{
    people_needed_for, PeopleNeededInputs, PeopleNeededLabel, PeopleNeededRepoConfig,
};
use er_core::triage::TriageReview;

use crate::content::TabContent;

#[derive(Clone, Copy, Default)]
pub struct PeopleFacts<'a> {
    rules: Option<&'a PeopleNeededRepoConfig>,
    headers: Option<&'a [DiffFileHeader]>,
    author: Option<&'a str>,
}

impl<'a> PeopleFacts<'a> {
    pub fn of(content: &'a TabContent, config: &'a ErConfig) -> Self {
        let meta = &content.diff.meta;
        Self {
            rules: config.people_needed.repo(&meta.rules_key),
            headers: Some(&meta.headers),
            author: content
                .pr
                .overview
                .as_ref()
                .map(|pr| pr.author.as_str())
                .filter(|author| !author.is_empty()),
        }
    }

    pub fn label(&self, triage: &TriageReview, fresh: bool) -> PeopleNeededLabel {
        let paths: Option<Vec<String>> = self
            .headers
            .map(|headers| headers.iter().map(|h| h.path.clone()).collect());
        people_needed_for(
            triage,
            &PeopleNeededInputs {
                fresh,
                changed_paths: paths.as_deref(),
                author: self.author,
                rules: self.rules,
            },
        )
    }
}
