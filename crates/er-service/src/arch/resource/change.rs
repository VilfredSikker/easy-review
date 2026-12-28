use std::collections::{BTreeMap, BTreeSet};

use er_core::arch::{self, ArchFacts, Comparison, NewUnreferenced, PartView};
use er_core::arch_map::ArchSource;
use er_git::Git;
use er_protocol as wire;
use er_store::kinds::arch_map::load_arch_map;
use er_store::ArtifactStore;

use super::{edge, finding, OverlayAt};
use crate::arch::ArchRunner;

pub const MAX_CHANGED_PATHS: usize = 20;
pub const MAX_UNOWNED: usize = 20;
pub const MAX_BASES: usize = 2;
pub const MERGE_BASE: &str = "merge base";

pub type HeldBase = (String, String, std::sync::Arc<ArchFacts>);

pub fn part_of(view: PartView) -> wire::ArchPart {
    wire::ArchPart {
        label: view.name,
        layer: view.layer,
        rank: u64::try_from(view.rank).unwrap_or(u64::MAX),
        files: view.files,
        paths: view.paths,
        doc_id: None,
        doc_freshness: None,
        doc_commits_since: None,
        id: view.id,
    }
}

fn unreferenced(found: NewUnreferenced) -> wire::ArchFinding {
    let folder = found.folder;
    let parts: BTreeSet<String> = folder.files.iter().map(|file| file.part.clone()).collect();
    let summary = if found.check_first {
        format!(
            "Nothing seems to reach {}; check before deleting it",
            folder.folder
        )
    } else {
        format!("Nothing reaches {}", folder.folder)
    };
    wire::ArchFinding {
        parts: parts.into_iter().collect(),
        paths: folder.files.into_iter().map(|file| file.path).collect(),
        check_first: found.check_first,
        ..finding(wire::ArchFindingKind::UnreferencedFolder, summary)
    }
}

pub fn wire_compare(found: Comparison, base: wire::ArchCompare) -> wire::ArchCompare {
    let edges = |list: Vec<arch::PartLink>| list.into_iter().map(edge).collect();
    wire::ArchCompare {
        parts_added: found.parts_added,
        parts_removed: found.parts_removed,
        layer_moves: found
            .layer_moves
            .into_iter()
            .map(|moved| wire::ArchLayerMove {
                part: moved.part,
                from: moved.from,
                to: moved.to,
            })
            .collect(),
        new_edges: edges(found.new_links),
        gone_edges: edges(found.gone_links),
        new_bypasses: edges(found.new_bypasses),
        gone_bypasses: edges(found.gone_bypasses),
        new_parts: found.new_parts.into_iter().map(part_of).collect(),
        gone_parts: found.gone_parts.into_iter().map(part_of).collect(),
        new_upward: edges(found.new_upward),
        gone_upward: edges(found.gone_upward),
        new_sideways: edges(found.new_sideways),
        new_unreferenced: found
            .new_unreferenced
            .into_iter()
            .map(unreferenced)
            .collect(),
        ..base
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MapAt {
    pub commit: Option<String>,
    pub behind: Option<u64>,
}

pub fn map_behind(git: &dyn Git, root: &str, map: &str, merge_base: &str) -> Option<u64> {
    if map == merge_base {
        return Some(0);
    }
    git.rev_list_count(root, &format!("{map}..{merge_base}"))
        .ok()
        .and_then(|count| count.trim().parse().ok())
}

pub fn changed_paths(git: &dyn Git, root: &str, at: &OverlayAt) -> Option<Vec<String>> {
    git.diff_numstat(root, &at.merge_base, &at.head, &[])
        .ok()
        .map(|stats| stats.into_iter().map(|stat| stat.path).collect())
}

pub fn with_change(
    mut overlay: wire::ArchOverlay,
    head: &ArchFacts,
    base: Result<&ArchFacts, String>,
    at: &OverlayAt,
    paths: Option<&[String]>,
    map: MapAt,
) -> wire::ArchOverlay {
    let frame = wire::ArchCompare {
        other_ref: MERGE_BASE.to_string(),
        other_commit: at.merge_base.clone(),
        commit: Some(at.head.clone()),
        ..wire::ArchCompare::default()
    };
    overlay.change = Some(match base {
        Ok(base) => wire_compare(arch::compare(base, head), frame),
        Err(error) => wire::ArchCompare {
            error: Some(error),
            ..frame
        },
    });
    if let Some(paths) = paths {
        let found = arch::parts_for_paths(head, paths);
        let covered: BTreeSet<&str> = found
            .touched
            .iter()
            .flat_map(|touched| touched.paths.iter().map(String::as_str))
            .collect();
        let per_part: BTreeMap<String, Vec<String>> = found
            .touched
            .iter()
            .map(|touched| (touched.part.id.clone(), touched.paths.clone()))
            .collect();
        overlay.touched = per_part.keys().cloned().collect();
        overlay.changed = changed_parts(per_part);
        let mut outside: Vec<String> = paths
            .iter()
            .filter(|path| !covered.contains(path.as_str()))
            .cloned()
            .collect();
        outside.sort();
        outside.dedup();
        overlay.unowned_more =
            u64::try_from(outside.len().saturating_sub(MAX_UNOWNED)).unwrap_or(0);
        outside.truncate(MAX_UNOWNED);
        overlay.unowned = outside;
    }
    overlay.map_commit = map.commit;
    overlay.map_behind = map.behind;
    overlay
}

pub fn changed_parts(changed: BTreeMap<String, Vec<String>>) -> Vec<wire::ArchChangedPart> {
    changed
        .into_iter()
        .map(|(part, mut paths)| {
            let files = u64::try_from(paths.len()).unwrap_or(u64::MAX);
            paths.truncate(MAX_CHANGED_PATHS);
            wire::ArchChangedPart { part, files, paths }
        })
        .collect()
}

pub fn main_map(store: &ArtifactStore, remote: &str) -> Option<(String, ArchFacts)> {
    let slug = er_github::RepoSlug::parse(remote.trim())?;
    let run = load_arch_map(&slug.owner, &slug.repo, store)?
        .latest()
        .cloned()?;
    let facts = ArchFacts::parse(&run.map).ok()?;
    Some((run.commit, facts))
}

pub fn main_commit(store: &ArtifactStore, remote: &str) -> Option<String> {
    let slug = er_github::RepoSlug::parse(remote.trim())?;
    let cache = load_arch_map(&slug.owner, &slug.repo, store)?;
    cache.latest().map(|run| run.commit.clone())
}

pub fn stored_at(store: &ArtifactStore, remote: &str, commit: &str) -> Option<ArchFacts> {
    let slug = er_github::RepoSlug::parse(remote.trim())?;
    let cache = load_arch_map(&slug.owner, &slug.repo, store)?;
    let run = cache
        .find(commit, &ArchRunner::extractor_sha())
        .filter(|run| run.source == ArchSource::Extract)?;
    ArchFacts::parse(&run.map).ok()
}

pub fn read_base(text: &str, merge_base: &str) -> Result<ArchFacts, String> {
    let facts =
        ArchFacts::parse(text).map_err(|error| format!("The base map was not read: {error}"))?;
    if facts.commit != merge_base {
        return Err(format!(
            "The base map is of commit {}, not {}",
            er_core::agent_text::shown(&facts.commit),
            er_core::agent_text::shown(merge_base)
        ));
    }
    Ok(facts)
}
