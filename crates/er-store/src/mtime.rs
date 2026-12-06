use std::path::{Path, PathBuf};
use std::time::SystemTime;

const SIDECARS: [&str; 10] = [
    "review.json",
    "order.json",
    "tour.json",
    "summary.md",
    "checklist.json",
    "questions.json",
    "notes.json",
    "github-comments.json",
    "triage.json",
    "professor.json",
];

pub fn er_mtimes(er_dir: &str) -> Vec<(PathBuf, SystemTime)> {
    let er_dir = Path::new(er_dir);
    let mtime = |path: PathBuf| {
        Some((
            path.clone(),
            std::fs::metadata(&path).ok()?.modified().ok()?,
        ))
    };
    let mut found: Vec<_> = SIDECARS
        .iter()
        .filter_map(|name| mtime(er_dir.join(name)))
        .collect();
    for sub in ["experts", "diagrams"] {
        if let Ok(entries) = std::fs::read_dir(er_dir.join(sub)) {
            found.extend(entries.flatten().filter_map(|entry| mtime(entry.path())));
        }
    }
    found
}
