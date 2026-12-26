use std::cmp::Ordering;
use std::fmt;
use std::sync::Arc;

use er_core::agent_text::shown;
use er_core::arch::{self, ArchFacts, Comparison};
use er_core::knowledge::is_commit;
use er_git::Git;
use er_protocol as wire;
use er_store::kinds::arch_map::load_arch_map;
use er_store::ArtifactStore;

use super::{branch_name, edge, ArchResources, Wake, NO_RUNTIME};

pub const RELEASES: &str = "refs/remotes/origin/release/v*";
pub const NO_MAIN_MAP: &str = "Extract the map before comparing it with the release";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseAt {
    pub name: String,
    pub commit: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CompareError {
    NoRelease,
    NotTheRelease { asked: String, newest: String },
}

impl fmt::Display for CompareError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoRelease => write!(f, "This repository has no release branch here"),
            Self::NotTheRelease { asked, newest } => write!(
                f,
                "{} is not the newest release branch; that is {}",
                shown(asked),
                shown(newest)
            ),
        }
    }
}

impl std::error::Error for CompareError {}

#[derive(Debug, Default)]
pub(super) struct CompareState {
    release: Option<ReleaseAt>,
    value: Option<wire::ArchCompare>,
    running: bool,
}

fn chunks(name: &str) -> Vec<(bool, String)> {
    let mut out: Vec<(bool, String)> = Vec::new();
    for c in name.chars() {
        let digit = c.is_ascii_digit();
        match out.last_mut() {
            Some((was, chunk)) if *was == digit => chunk.push(c),
            _ => out.push((digit, c.to_string())),
        }
    }
    out
}

fn by_version(a: &str, b: &str) -> Ordering {
    let (left, right) = (chunks(a), chunks(b));
    for ((l_digits, l), (r_digits, r)) in left.iter().zip(&right) {
        let order = if *l_digits && *r_digits {
            let (l, r) = (l.trim_start_matches('0'), r.trim_start_matches('0'));
            l.len().cmp(&r.len()).then_with(|| l.cmp(r))
        } else {
            l.cmp(r)
        };
        if order != Ordering::Equal {
            return order;
        }
    }
    left.len().cmp(&right.len()).then_with(|| a.cmp(b))
}

#[must_use]
pub fn newest_release(listing: &str) -> Option<ReleaseAt> {
    listing
        .lines()
        .filter_map(|line| {
            let (commit, name) = line.trim().split_once(' ')?;
            (is_commit(commit) && branch_name(name)).then(|| ReleaseAt {
                name: name.to_string(),
                commit: commit.to_string(),
            })
        })
        .max_by(|a, b| by_version(&a.name, &b.name))
}

pub fn release_here(git: &dyn Git, root: &str) -> Option<ReleaseAt> {
    let listing = git
        .for_each_ref(root, "%(objectname) %(refname:short)", None, RELEASES)
        .ok()?;
    newest_release(&listing)
}

fn main_map(store: &ArtifactStore, remote: &str) -> Option<(String, ArchFacts)> {
    let slug = er_github::RepoSlug::parse(remote.trim())?;
    let run = load_arch_map(&slug.owner, &slug.repo, store)?
        .latest()
        .cloned()?;
    let facts = ArchFacts::parse(&run.map).ok()?;
    Some((run.commit, facts))
}

fn wire_compare(found: Comparison, base: wire::ArchCompare) -> wire::ArchCompare {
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
        new_edges: found.new_links.into_iter().map(edge).collect(),
        gone_edges: found.gone_links.into_iter().map(edge).collect(),
        new_bypasses: found.new_bypasses.into_iter().map(edge).collect(),
        gone_bypasses: found.gone_bypasses.into_iter().map(edge).collect(),
        ..base
    }
}

pub fn compare_of(
    text: &str,
    release: &ReleaseAt,
    main: &ArchFacts,
    base: wire::ArchCompare,
) -> wire::ArchCompare {
    let facts = match ArchFacts::parse(text) {
        Ok(facts) if facts.commit == release.commit => facts,
        Ok(facts) => {
            return wire::ArchCompare {
                error: Some(format!(
                    "The release map is of commit {}, not {}",
                    shown(&facts.commit),
                    shown(&release.commit)
                )),
                ..base
            }
        }
        Err(error) => {
            return wire::ArchCompare {
                error: Some(format!("The release map was not read: {error}")),
                ..base
            }
        }
    };
    wire_compare(arch::compare(&facts, main), base)
}

impl ArchResources {
    pub fn see_release(&self, remote: &str, release: Option<ReleaseAt>) {
        let mut held = self.held();
        let state = held.compares.entry(remote.to_string()).or_default();
        if state.release == release {
            return;
        }
        let kept = release.as_ref().map(|at| at.commit.as_str());
        if state
            .value
            .as_ref()
            .is_some_and(|value| Some(value.other_commit.as_str()) != kept)
        {
            state.value = None;
        }
        state.release = release;
        held.bump_map(remote);
    }

    pub fn release_held(
        &self,
        remote: &str,
        main_commit: Option<&str>,
    ) -> (Option<String>, Option<wire::ArchCompare>) {
        let held = self.held();
        let Some(state) = held.compares.get(remote) else {
            return (None, None);
        };
        let value = state
            .value
            .clone()
            .filter(|value| value.commit.as_deref() == main_commit);
        (state.release.as_ref().map(|at| at.name.clone()), value)
    }

    pub fn compare(
        self: &Arc<Self>,
        git: &dyn Git,
        remote: &str,
        root: &str,
        other_ref: &str,
        wake: Wake,
    ) -> Result<bool, CompareError> {
        self.start_compare(
            git,
            er_store::layout::store(),
            remote,
            root,
            other_ref,
            wake,
        )
    }

    pub fn start_compare(
        self: &Arc<Self>,
        git: &dyn Git,
        store: ArtifactStore,
        remote: &str,
        root: &str,
        other_ref: &str,
        wake: Wake,
    ) -> Result<bool, CompareError> {
        let release = release_here(git, root);
        self.see_release(remote, release.clone());
        let release = release.ok_or(CompareError::NoRelease)?;
        if other_ref != release.name {
            return Err(CompareError::NotTheRelease {
                asked: other_ref.to_string(),
                newest: release.name,
            });
        }
        let main = main_map(&store, remote);
        let base = wire::ArchCompare {
            other_ref: release.name.clone(),
            other_commit: release.commit.clone(),
            commit: main.as_ref().map(|(commit, _)| commit.clone()),
            ..wire::ArchCompare::default()
        };
        let mut held = self.held();
        let state = held.compares.entry(remote.to_string()).or_default();
        let current = state.value.as_ref().is_some_and(|value| {
            value.other_commit == base.other_commit
                && value.commit == base.commit
                && value.error.is_none()
        });
        if state.running || current {
            return Ok(false);
        }
        let Some((_, main)) = main else {
            state.value = Some(wire::ArchCompare {
                error: Some(NO_MAIN_MAP.to_string()),
                ..base
            });
            held.bump_map(remote);
            return Ok(false);
        };
        state.running = true;
        state.value = Some(wire::ArchCompare {
            extracting: true,
            ..base.clone()
        });
        held.bump_map(remote);
        drop(held);
        let this = Arc::clone(self);
        let (remote, root) = (remote.to_string(), root.to_string());
        std::thread::spawn(move || {
            let value = match this.runner.extract_unstored(&root, &release.commit) {
                Ok(Some(text)) => compare_of(&text, &release, &main, base),
                Ok(None) => wire::ArchCompare {
                    error: Some(NO_RUNTIME.to_string()),
                    ..base
                },
                Err(error) => wire::ArchCompare {
                    error: Some(error.to_string()),
                    ..base
                },
            };
            {
                let mut held = this.held();
                let state = held.compares.entry(remote.clone()).or_default();
                state.running = false;
                let still = state
                    .release
                    .as_ref()
                    .is_some_and(|at| at.commit == value.other_commit);
                if still {
                    state.value = Some(value);
                }
                held.bump_map(&remote);
            }
            wake();
        });
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RELEASE: &str =
        include_str!("../../../../er-core/src/arch/fixtures/release.er-arch.json");
    const MAIN: &str = include_str!("../../../../er-core/src/arch/fixtures/main.er-arch.json");

    fn line(commit: char, name: &str) -> String {
        format!("{} {name}\n", commit.to_string().repeat(40))
    }

    #[test]
    fn the_newest_release_sorts_by_version_not_by_text() {
        let listing = [
            line('a', "origin/release/v0.9.0"),
            line('b', "origin/release/v0.10.0"),
            line('c', "origin/release/v0.10.0-rc1"),
            line('d', "origin/release/v0.2.11"),
        ]
        .concat();
        assert_eq!(
            newest_release(&listing),
            Some(ReleaseAt {
                name: "origin/release/v0.10.0-rc1".into(),
                commit: "c".repeat(40),
            })
        );
        let plain = [
            line('a', "origin/release/v1.9.0"),
            line('b', "origin/release/v1.10.0"),
        ]
        .concat();
        assert_eq!(
            newest_release(&plain).map(|at| at.name),
            Some("origin/release/v1.10.0".into())
        );
    }

    #[test]
    fn no_release_or_a_hostile_name_gives_no_release() {
        assert_eq!(newest_release(""), None);
        assert_eq!(newest_release(&line('a', "--upload-pack=x")), None);
        assert_eq!(newest_release("nothex origin/release/v1.0.0\n"), None);
    }

    #[test]
    fn a_compare_reads_the_release_map_against_main() {
        let main = ArchFacts::parse(MAIN).unwrap();
        let release = ReleaseAt {
            name: "origin/release/v1.0.0".into(),
            commit: ArchFacts::parse(RELEASE).unwrap().commit,
        };
        let base = wire::ArchCompare {
            other_ref: release.name.clone(),
            other_commit: release.commit.clone(),
            commit: Some(main.commit.clone()),
            ..wire::ArchCompare::default()
        };

        let found = compare_of(RELEASE, &release, &main, base.clone());

        assert_eq!(found.error, None);
        assert_eq!(found.parts_added, ["audit"]);
        assert_eq!(found.parts_removed, ["reports"]);
        assert_eq!(
            found.layer_moves,
            [wire::ArchLayerMove {
                part: "core".into(),
                from: "Core".into(),
                to: "Adapters".into(),
            }]
        );
        assert_eq!(found.new_bypasses.len(), 1);
        assert_eq!(found.gone_bypasses[0].from, "ledger");
        assert_eq!(found.other_ref, "origin/release/v1.0.0");

        let wrong = compare_of(MAIN, &release, &main, base.clone());
        assert!(wrong
            .error
            .unwrap()
            .starts_with("The release map is of commit"));
        let broken = compare_of("{}", &release, &main, base);
        assert!(broken.error.is_some() && broken.parts_added.is_empty());
    }
}
