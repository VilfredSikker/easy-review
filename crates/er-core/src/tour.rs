use crate::artifact::Artifact;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ErTour {
    pub version: u32,
    pub diff_hash: String,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub title: String,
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
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub order: u32,
    #[serde(default)]
    pub importance: u32,
    #[serde(default)]
    pub foundation: bool,
    #[serde(default)]
    pub files: Vec<TourFile>,
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct TourFile {
    pub path: String,
    #[serde(default)]
    pub reason: String,
    #[serde(default)]
    pub finding_ids: Vec<String>,
    #[serde(default)]
    pub related: Vec<TourRelatedFile>,
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct TourRelatedFile {
    pub path: String,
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
