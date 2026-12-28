#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirEntry {
    pub name: String,
    pub is_dir: bool,
    pub is_git_repo: bool,
}

pub const LISTED_ENTRIES: usize = 1_000;

pub struct Listing {
    pub entries: Vec<DirEntry>,
    pub left_out: usize,
}

pub fn read_directory(path: &str) -> Listing {
    let mut entries = Vec::new();
    if let Ok(read_dir) = std::fs::read_dir(path) {
        for entry in read_dir.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with('.') {
                continue;
            }
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let is_dir = if kind.is_symlink() {
                std::fs::metadata(entry.path()).is_ok_and(|target| target.is_dir())
            } else {
                kind.is_dir()
            };
            entries.push(DirEntry {
                name,
                is_dir,
                is_git_repo: false,
            });
        }
    }
    entries.sort_by(|a, b| match (a.is_dir, b.is_dir) {
        (true, false) => std::cmp::Ordering::Less,
        (false, true) => std::cmp::Ordering::Greater,
        _ => a.name.cmp(&b.name),
    });
    let left_out = entries.len().saturating_sub(LISTED_ENTRIES);
    entries.truncate(LISTED_ENTRIES);
    for entry in entries.iter_mut().filter(|entry| entry.is_dir) {
        entry.is_git_repo = std::path::Path::new(path)
            .join(&entry.name)
            .join(".git")
            .exists();
    }
    Listing { entries, left_out }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn a_symlinked_folder_lists_as_a_folder() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let root = dir.path();
        std::fs::create_dir_all(root.join("ledger/.git")).expect("a repo");
        std::os::unix::fs::symlink(root.join("ledger"), root.join("link")).expect("a link");
        let listing = read_directory(&root.to_string_lossy());
        let linked = listing.entries.iter().find(|entry| entry.name == "link");
        assert!(linked.is_some_and(|entry| entry.is_dir && entry.is_git_repo));
    }

    #[test]
    fn a_long_folder_lists_its_first_entries_and_counts_the_rest() {
        let dir = tempfile::tempdir().expect("a temp dir");
        for n in 0..LISTED_ENTRIES + 3 {
            std::fs::write(dir.path().join(format!("f{n:05}")), "").expect("a file");
        }
        let listing = read_directory(&dir.path().to_string_lossy());
        assert_eq!(listing.entries.len(), LISTED_ENTRIES);
        assert_eq!(listing.left_out, 3);
    }
}
