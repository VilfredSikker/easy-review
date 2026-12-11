use super::*;
use crate::content::ParsedAi;

fn stub(path: &str) -> er_core::diff::DiffFile {
    er_core::diff::DiffFile {
        path: path.to_string(),
        status: er_git::FileStatus::Modified,
        hunks: Vec::new(),
        adds: 1,
        dels: 1,
        compacted: false,
        raw_hunk_count: 1,
        similarity: None,
    }
}

fn loaded_branch(
    state: &mut WorkspaceState,
    key: TabKey,
) -> anyhow::Result<Arc<crate::TabContent>> {
    let mut loaded = loaded_tab("/repo");
    loaded
        .diff
        .set_files(vec![stub("src/a.rs"), stub("src/b.rs")]);
    loaded.diff.meta_mut().lazy = true;
    let first = ContentPatch::Loaded {
        key,
        since: None,
        loaded,
    };
    state
        .apply_patch(first)
        .map_err(|refused| anyhow::anyhow!("{refused}"))?;
    content_of(state.view(), key)
}

fn parse(started: &crate::TabContent, expanded: Vec<String>) -> ContentPatch {
    let mut parsed = stub("src/a.rs");
    parsed.raw_hunk_count = 0;
    ContentPatch::Parsed {
        key: started.key,
        since: started.diff.revision,
        files: vec![(0, parsed)],
        expanded,
        ai: Box::new(ParsedAi {
            since: started.ai.revision,
            ai: None,
        }),
    }
}

fn tour_over(started: &crate::TabContent) -> ContentPatch {
    let mut loaded = loaded_tab("/repo");
    loaded.tab.mode = DiffMode::Tour;
    loaded.diff = LoadedDiff::Kept(Arc::clone(&started.diff));
    ContentPatch::Loaded {
        key: started.key,
        since: Some(started.generation()),
        loaded,
    }
}

#[test]
fn a_lazy_parse_landing_under_a_tour_switch_keeps_the_switch_and_the_parse() -> anyhow::Result<()> {
    let mut state = WorkspaceState::new();
    let key = TabKey::next();
    let started = loaded_branch(&mut state, key)?;
    state
        .apply_patch(parse(&started, Vec::new()))
        .map_err(|refused| anyhow::anyhow!("{refused}"))?;
    let parsed = content_of(state.view(), key)?;

    let switched = state.apply_patch(tour_over(&started));

    assert!(switched.is_ok(), "the switch was refused: {switched:?}");
    let toured = content_of(state.view(), key)?;
    assert_eq!(toured.tab.mode, DiffMode::Tour);
    assert!(
        Arc::ptr_eq(&toured.diff.files[0], &parsed.diff.files[0]),
        "the switch dropped the parsed file"
    );
    assert!(
        toured.diff.revision >= parsed.diff.revision,
        "the diff went back from {} to {}",
        parsed.diff.revision,
        toured.diff.revision
    );
    Ok(())
}

#[test]
fn an_expanding_parse_landing_under_a_tour_switch_still_refuses_it() -> anyhow::Result<()> {
    let mut state = WorkspaceState::new();
    let key = TabKey::next();
    let started = loaded_branch(&mut state, key)?;
    state
        .apply_patch(parse(&started, vec!["src/a.rs".to_string()]))
        .map_err(|refused| anyhow::anyhow!("{refused}"))?;

    let switched = state.apply_patch(tour_over(&started));

    assert_eq!(switched.err(), Some(PatchRefused::Moved));
    let held = content_of(state.view(), key)?;
    assert_eq!(held.tab.mode, DiffMode::Branch);
    assert!(held.diff.expanded.contains("src/a.rs"));
    Ok(())
}
