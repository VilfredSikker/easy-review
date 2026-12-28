use super::{InstructionFile, InstructionKind, RepoProfile};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StaleFiles {
    pub added: Vec<String>,
    pub removed: Vec<String>,
    pub changed: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SetupStaleness {
    NeverSetUp,
    Current,
    Stale(StaleFiles),
}

impl SetupStaleness {
    pub fn is_stale(&self) -> bool {
        matches!(self, Self::Stale(_))
    }
}

pub fn setup_staleness(
    stored: Option<&RepoProfile>,
    current: &[InstructionFile],
) -> SetupStaleness {
    let Some(stored) = stored else {
        return SetupStaleness::NeverSetUp;
    };
    let known = |file: &&InstructionFile| !matches!(file.kind, InstructionKind::Unknown(_));
    let held: BTreeMap<&str, &str> = stored
        .instruction_files
        .iter()
        .filter(known)
        .map(|f| (f.path.as_str(), f.hash.as_str()))
        .collect();
    let now: BTreeMap<&str, &str> = current
        .iter()
        .filter(known)
        .map(|f| (f.path.as_str(), f.hash.as_str()))
        .collect();
    let mut stale = StaleFiles::default();
    for (path, hash) in &now {
        match held.get(path) {
            None => stale.added.push((*path).to_string()),
            Some(old) if old != hash => stale.changed.push((*path).to_string()),
            Some(_) => {}
        }
    }
    for path in held.keys() {
        if !now.contains_key(path) {
            stale.removed.push((*path).to_string());
        }
    }
    if stale == StaleFiles::default() {
        SetupStaleness::Current
    } else {
        SetupStaleness::Stale(stale)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &str, hash: &str) -> InstructionFile {
        InstructionFile {
            path: path.into(),
            kind: InstructionKind::Claude,
            hash: hash.into(),
            extra: Default::default(),
        }
    }

    fn profile(files: Vec<InstructionFile>) -> RepoProfile {
        RepoProfile {
            instruction_files: files,
            ..Default::default()
        }
    }

    #[test]
    fn no_stored_profile_is_never_set_up_and_not_stale() {
        let verdict = setup_staleness(None, &[file("CLAUDE.md", "a")]);
        assert_eq!(verdict, SetupStaleness::NeverSetUp);
        assert!(!verdict.is_stale());
    }

    #[test]
    fn identical_files_are_current_in_any_order() {
        let stored = profile(vec![file("A.md", "1"), file("B.md", "2")]);
        let now = [file("B.md", "2"), file("A.md", "1")];
        assert_eq!(
            setup_staleness(Some(&stored), &now),
            SetupStaleness::Current
        );
    }

    #[test]
    fn an_empty_profile_and_an_empty_head_are_current() {
        assert_eq!(
            setup_staleness(Some(&profile(vec![])), &[]),
            SetupStaleness::Current
        );
    }

    #[test]
    fn added_removed_and_changed_files_are_each_named() {
        let stored = profile(vec![
            file("keep.md", "1"),
            file("edit.md", "2"),
            file("gone.md", "3"),
        ]);
        let now = [
            file("keep.md", "1"),
            file("edit.md", "9"),
            file("new.md", "4"),
        ];
        let verdict = setup_staleness(Some(&stored), &now);
        assert!(verdict.is_stale());
        assert_eq!(
            verdict,
            SetupStaleness::Stale(StaleFiles {
                added: vec!["new.md".into()],
                removed: vec!["gone.md".into()],
                changed: vec!["edit.md".into()],
            })
        );
    }

    #[test]
    fn a_kind_this_build_does_not_know_is_not_a_removal() {
        let mut unknown = file("future.md", "7");
        unknown.kind = InstructionKind::Unknown(serde_json::json!("skill"));
        let stored = profile(vec![file("CLAUDE.md", "1"), unknown]);
        let now = [file("CLAUDE.md", "1")];
        assert_eq!(
            setup_staleness(Some(&stored), &now),
            SetupStaleness::Current
        );
    }
}
