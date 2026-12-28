use crate::artifact::Artifact;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ErTour {
    pub version: u32,
    pub diff_hash: String,
    #[serde(default)]
    pub created_at: String,
    #[schemars(
        description = "Short title for the whole tour, e.g. \"Tour: OAuth token refresh\"."
    )]
    #[serde(default)]
    pub title: String,
    #[schemars(description = "Markdown intro shown above the first pillar.")]
    #[serde(default)]
    pub overview: String,
    #[serde(default)]
    pub pillars: Vec<TourPillar>,
}

impl Artifact for ErTour {
    const KIND: &'static str = "tour";
    const VERSION: u32 = 1;
    const FILE: &'static str = "tour.json";
    type Slot = ();

    fn diff_hash(&self) -> Option<&str> {
        Some(&self.diff_hash)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct TourPillar {
    pub id: String,
    pub title: String,
    #[schemars(description = "Markdown description — the sticky header body for this pillar.")]
    #[serde(default)]
    pub description: String,
    #[schemars(
        description = "One-line pillar summary for the overview's pillar list. Absent in older\nversion-1 tours, which stay readable and fall back to `description`."
    )]
    #[serde(default)]
    pub summary: String,
    #[schemars(description = "Lower sorts earlier.")]
    #[serde(default)]
    pub order: u32,
    #[schemars(
        description = "0..=100 reviewer-attention weight; tie-break for ordering and a badge."
    )]
    #[serde(default)]
    pub importance: u32,
    #[schemars(description = "Foundational pillars sort before non-foundation at equal `order`.")]
    #[serde(default)]
    pub foundation: bool,
    #[schemars(description = "Files in this pillar, in intended reading order.")]
    #[serde(default)]
    pub files: Vec<TourFile>,
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct TourFile {
    #[schemars(description = "New-side path; matches `DiffFile.path`.")]
    pub path: String,
    #[serde(default)]
    pub reason: String,
    #[schemars(
        description = "Optional links to `review.json` finding ids surfaced for this file."
    )]
    #[serde(default)]
    pub finding_ids: Vec<String>,
    #[schemars(
        description = "Co-located files that belong with this one (its tests, styles, stories,\nsnapshots). They render nested beneath the parent in the guide instead of\nas standalone rows, so a reviewer sees a file and its tests together."
    )]
    #[serde(default)]
    pub related: Vec<TourRelatedFile>,
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
#[schemars(
    description = "A file co-located with a `TourFile` (a test, style, story, or snapshot for\nit). Rendered as an indented child row under its parent in the guide."
)]
pub struct TourRelatedFile {
    #[schemars(
        description = "New-side path; matches `DiffFile.path`. Only rendered when present in the\ncurrent diff."
    )]
    pub path: String,
    #[schemars(
        description = "Relationship kind: `\"test\"`, `\"style\"`, `\"story\"`, `\"snapshot\"`, or\n`\"other\"`. Drives the small label shown next to the nested row."
    )]
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub reason: String,
}

impl TourFile {
    pub fn all_paths(&self) -> impl Iterator<Item = &str> {
        std::iter::once(self.path.as_str()).chain(self.related.iter().map(|r| r.path.as_str()))
    }
}

impl TourPillar {
    pub fn all_file_paths(&self) -> impl Iterator<Item = &str> {
        self.files.iter().flat_map(|f| f.all_paths())
    }
}

impl ErTour {
    pub fn ordered_pillars(&self) -> Vec<&TourPillar> {
        let mut pillars: Vec<&TourPillar> = self.pillars.iter().collect();
        pillars.sort_by(|a, b| {
            a.order
                .cmp(&b.order)
                .then((!a.foundation).cmp(&(!b.foundation)))
                .then(b.importance.cmp(&a.importance))
                .then(a.title.cmp(&b.title))
        });
        pillars
    }

    pub fn pillar_ownership<F>(&self, in_diff: F) -> Vec<(String, Vec<String>)>
    where
        F: Fn(&str) -> bool,
    {
        let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
        let mut out = Vec::new();
        for p in self.ordered_pillars() {
            let mut owned = Vec::new();
            for f in &p.files {
                if !in_diff(&f.path) || !seen.insert(f.path.clone()) {
                    continue;
                }
                owned.push(f.path.clone());
                for r in &f.related {
                    if in_diff(&r.path) && seen.insert(r.path.clone()) {
                        owned.push(r.path.clone());
                    }
                }
            }
            out.push((p.id.clone(), owned));
        }
        out
    }

    pub fn file_pillar(&self, path: &str) -> Option<&TourPillar> {
        self.pillars
            .iter()
            .find(|p| p.all_file_paths().any(|fp| fp == path))
    }
}
