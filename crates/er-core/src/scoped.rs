use crate::artifact::Artifact;
use crate::experts::{ExpertFileReview, ExpertReview};
use crate::identity::finding_key;
use crate::professor::{ProfessorFileReview, ProfessorReview};
use crate::review::{ErFileReview, ErReview};
use crate::slot::ExpertId;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ScopedReview {
    pub version: u32,
    #[serde(default)]
    pub diff_hash: String,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub base_branch: String,
    #[serde(default)]
    pub head_branch: String,
    #[serde(default)]
    pub files: HashMap<String, ErFileReview>,
    #[serde(default)]
    pub file_hashes: HashMap<String, String>,
    #[serde(default)]
    pub scope_paths: Vec<String>,
    #[schemars(description = "The base file's `diff_hash` and `created_at` at run start.")]
    #[serde(default)]
    pub base_diff_hash: String,
    #[serde(default)]
    pub base_created_at: String,
    #[schemars(
        description = "A completed-run marker, set only by `stamp_scoped_overlay`. It tells a\nfinished run from a crash leftover; it is not a forgery guard."
    )]
    #[serde(default)]
    pub host_stamped: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ScopedProfessorReview {
    pub version: u32,
    #[serde(default)]
    pub diff_hash: String,
    #[serde(default)]
    pub diff_scope: String,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub focus_prompt: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub files: HashMap<String, ProfessorFileReview>,
    #[serde(default)]
    pub scope_paths: Vec<String>,
    #[serde(default)]
    pub base_diff_hash: String,
    #[serde(default)]
    pub base_created_at: String,
    #[serde(default)]
    pub host_stamped: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ScopedExpertReview {
    pub version: u32,
    pub expert_id: String,
    #[serde(default)]
    pub diff_hash: String,
    #[serde(default)]
    pub diff_scope: String,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub files: HashMap<String, ExpertFileReview>,
    #[serde(default)]
    pub scope_paths: Vec<String>,
    #[serde(default)]
    pub base_diff_hash: String,
    #[serde(default)]
    pub base_created_at: String,
    #[serde(default)]
    pub host_stamped: bool,
}

impl Artifact for ScopedReview {
    const KIND: &'static str = "scoped-general";
    const VERSION: u32 = 1;
    const FILE: &'static str = "scoped/general.json";
    type Slot = ();

    fn diff_hash(&self) -> Option<&str> {
        Some(&self.diff_hash)
    }
}

impl Artifact for ScopedProfessorReview {
    const KIND: &'static str = "scoped-professor";
    const VERSION: u32 = 1;
    const FILE: &'static str = "scoped/professor.json";
    type Slot = ();

    fn diff_hash(&self) -> Option<&str> {
        Some(&self.diff_hash)
    }
}

impl Artifact for ScopedExpertReview {
    const KIND: &'static str = "scoped-expert";
    const VERSION: u32 = 1;
    const FILE: &'static str = "scoped/experts/{slot}.json";
    type Slot = ExpertId;

    fn diff_hash(&self) -> Option<&str> {
        Some(&self.diff_hash)
    }
}

pub fn scope_set(paths: &[String]) -> HashSet<&str> {
    paths.iter().map(String::as_str).collect()
}

fn identity_matches(
    overlay_base_diff_hash: &str,
    overlay_base_created_at: &str,
    base: Option<(&str, &str)>,
) -> bool {
    match base {
        Some((diff_hash, created_at)) => {
            overlay_base_diff_hash == diff_hash && overlay_base_created_at == created_at
        }
        None => overlay_base_diff_hash.is_empty() && overlay_base_created_at.is_empty(),
    }
}

pub fn apply_scoped_review(base: &mut Option<ErReview>, overlay: &ScopedReview) -> bool {
    if !overlay.host_stamped || overlay.scope_paths.is_empty() {
        return false;
    }
    let identity = base
        .as_ref()
        .map(|review| (review.diff_hash.as_str(), review.created_at.as_str()));
    if !identity_matches(&overlay.base_diff_hash, &overlay.base_created_at, identity) {
        return false;
    }
    let scope = scope_set(&overlay.scope_paths);
    match base {
        Some(review) => {
            for path in &scope {
                review.files.remove(*path);
                review.file_hashes.remove(*path);
            }
            for (path, file) in &overlay.files {
                if scope.contains(path.as_str()) {
                    review.files.insert(path.clone(), file.clone());
                }
            }
            for (path, hash) in &overlay.file_hashes {
                if scope.contains(path.as_str()) {
                    review.file_hashes.insert(path.clone(), hash.clone());
                }
            }
            if !overlay.base_branch.is_empty() {
                review.base_branch.clone_from(&overlay.base_branch);
            }
            if !overlay.head_branch.is_empty() {
                review.head_branch.clone_from(&overlay.head_branch);
            }
            true
        }
        None => {
            let mut review = ErReview {
                version: overlay.version,
                diff_hash: overlay.diff_hash.clone(),
                created_at: overlay.created_at.clone(),
                base_branch: overlay.base_branch.clone(),
                head_branch: overlay.head_branch.clone(),
                files: HashMap::new(),
                file_hashes: HashMap::new(),
            };
            for (path, file) in &overlay.files {
                if scope.contains(path.as_str()) {
                    review.files.insert(path.clone(), file.clone());
                }
            }
            for (path, hash) in &overlay.file_hashes {
                if scope.contains(path.as_str()) {
                    review.file_hashes.insert(path.clone(), hash.clone());
                }
            }
            if review.files.is_empty() {
                return false;
            }
            *base = Some(review);
            true
        }
    }
}

pub fn apply_scoped_professor(
    base: &mut Option<ProfessorReview>,
    overlay: &ScopedProfessorReview,
) -> bool {
    if !overlay.host_stamped || overlay.scope_paths.is_empty() {
        return false;
    }
    let identity = base
        .as_ref()
        .map(|review| (review.diff_hash.as_str(), review.created_at.as_str()));
    if !identity_matches(&overlay.base_diff_hash, &overlay.base_created_at, identity) {
        return false;
    }
    let scope = scope_set(&overlay.scope_paths);
    match base {
        Some(review) => {
            for path in &scope {
                review.files.remove(*path);
            }
            for (path, file) in &overlay.files {
                if scope.contains(path.as_str()) {
                    review.files.insert(path.clone(), file.clone());
                }
            }
            if !overlay.diff_scope.is_empty() {
                review.diff_scope.clone_from(&overlay.diff_scope);
            }
            if !overlay.summary.is_empty() {
                review.summary.clone_from(&overlay.summary);
            }
            if !overlay.focus_prompt.is_empty() {
                review.focus_prompt.clone_from(&overlay.focus_prompt);
            }
            true
        }
        None => {
            let mut review = ProfessorReview {
                version: overlay.version,
                diff_hash: overlay.diff_hash.clone(),
                diff_scope: overlay.diff_scope.clone(),
                created_at: overlay.created_at.clone(),
                focus_prompt: overlay.focus_prompt.clone(),
                summary: overlay.summary.clone(),
                files: HashMap::new(),
            };
            for (path, file) in &overlay.files {
                if scope.contains(path.as_str()) {
                    review.files.insert(path.clone(), file.clone());
                }
            }
            if review.files.is_empty() {
                return false;
            }
            *base = Some(review);
            true
        }
    }
}

pub fn apply_scoped_expert(experts: &mut Vec<ExpertReview>, overlay: &ScopedExpertReview) -> bool {
    if !overlay.host_stamped || overlay.scope_paths.is_empty() {
        return false;
    }
    let scope = scope_set(&overlay.scope_paths);
    if let Some(review) = experts
        .iter_mut()
        .find(|expert| expert.expert_id == overlay.expert_id)
    {
        if !identity_matches(
            &overlay.base_diff_hash,
            &overlay.base_created_at,
            Some((&review.diff_hash, &review.created_at)),
        ) {
            return false;
        }
        for path in &scope {
            review.files.remove(*path);
        }
        for (path, file) in &overlay.files {
            if scope.contains(path.as_str()) {
                review.files.insert(path.clone(), file.clone());
            }
        }
        if !overlay.diff_scope.is_empty() {
            review.diff_scope.clone_from(&overlay.diff_scope);
        }
        if !overlay.summary.is_empty() {
            review.summary.clone_from(&overlay.summary);
        }
        return true;
    }
    if !identity_matches(&overlay.base_diff_hash, &overlay.base_created_at, None) {
        return false;
    }
    let mut review = ExpertReview {
        version: overlay.version,
        expert_id: overlay.expert_id.clone(),
        diff_hash: overlay.diff_hash.clone(),
        diff_scope: overlay.diff_scope.clone(),
        created_at: overlay.created_at.clone(),
        summary: overlay.summary.clone(),
        files: HashMap::new(),
    };
    for (path, file) in &overlay.files {
        if scope.contains(path.as_str()) {
            review.files.insert(path.clone(), file.clone());
        }
    }
    if review.files.is_empty() {
        return false;
    }
    experts.push(review);
    true
}

fn next_unique_id(used: &mut HashSet<String>, key: &str) -> String {
    let base = format!("scoped-{key}");
    let mut id = base.clone();
    let mut suffix = 2;
    while !used.insert(id.clone()) {
        id = format!("{base}-{suffix}");
        suffix += 1;
    }
    id
}

fn re_id_review_files(files: &mut HashMap<String, ErFileReview>) {
    let mut paths: Vec<String> = files.keys().cloned().collect();
    paths.sort();
    let mut used = HashSet::new();
    for path in paths {
        let target_path = path.clone();
        if let Some(file) = files.get_mut(&path) {
            for finding in &mut file.findings {
                let key = finding_key(
                    &target_path,
                    finding.line_start,
                    finding.hunk_index,
                    &finding.title,
                );
                finding.id = next_unique_id(&mut used, &key);
            }
        }
    }
}

fn re_id_professor_files(files: &mut HashMap<String, ProfessorFileReview>) {
    let mut paths: Vec<String> = files.keys().cloned().collect();
    paths.sort();
    let mut used = HashSet::new();
    for path in paths {
        let target_path = path.clone();
        if let Some(file) = files.get_mut(&path) {
            for finding in &mut file.findings {
                let key = finding_key(
                    &target_path,
                    finding.line_start,
                    finding.hunk_index,
                    &finding.title,
                );
                finding.id = next_unique_id(&mut used, &key);
            }
        }
    }
}

fn re_id_expert_files(files: &mut HashMap<String, ExpertFileReview>) {
    let mut paths: Vec<String> = files.keys().cloned().collect();
    paths.sort();
    let mut used = HashSet::new();
    for path in paths {
        let target_path = path.clone();
        if let Some(file) = files.get_mut(&path) {
            for finding in &mut file.findings {
                let key = finding_key(
                    &target_path,
                    finding.line_start,
                    finding.hunk_index,
                    &finding.title,
                );
                finding.id = next_unique_id(&mut used, &key);
            }
        }
    }
}

fn sorted_unique(mut paths: Vec<String>) -> Vec<String> {
    paths.sort();
    paths.dedup();
    paths
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScopedRunStamp {
    pub scope_paths: Vec<String>,
    pub base_diff_hash: String,
    pub base_created_at: String,
    pub previous_overlay: Option<Vec<u8>>,
    pub advances_to: Option<String>,
}

// ADR 0107
pub fn changes_only_advances(
    review_hashes: &HashMap<String, String>,
    scope_paths: &[String],
    current_hashes: &HashMap<String, String>,
) -> bool {
    if review_hashes.is_empty() {
        return false;
    }
    let scope = scope_set(scope_paths);
    review_hashes
        .keys()
        .chain(current_hashes.keys())
        .filter(|path| !scope.contains(path.as_str()))
        .all(|path| review_hashes.get(path) == current_hashes.get(path))
}

// ADR 0107
pub fn base_survives_outside_scope<'a>(
    base_hashes: &HashMap<String, String>,
    base_files: impl IntoIterator<Item = &'a String>,
    scope_paths: &[String],
    current_hashes: &HashMap<String, String>,
) -> bool {
    let scope = scope_set(scope_paths);
    changes_only_advances(base_hashes, scope_paths, current_hashes)
        && base_files
            .into_iter()
            .filter(|path| !scope.contains(path.as_str()))
            .all(|path| current_hashes.contains_key(path))
}

fn stamped_diff_hash(agent: String, stamp: &ScopedRunStamp) -> String {
    stamp.advances_to.clone().unwrap_or(agent)
}

pub fn previous_identity_matches(
    stamp: &ScopedRunStamp,
    base_diff_hash: &str,
    base_created_at: &str,
) -> bool {
    base_diff_hash == stamp.base_diff_hash && base_created_at == stamp.base_created_at
}

fn merge_scope_paths(previous: &[String], new: &[String]) -> Vec<String> {
    sorted_unique(previous.iter().chain(new).cloned().collect())
}

pub fn merge_review(
    agent: ScopedReview,
    previous: Option<&ScopedReview>,
    stamp: &ScopedRunStamp,
) -> ScopedReview {
    let previous_scope = previous
        .map(|p| scope_set(&p.scope_paths))
        .unwrap_or_default();
    let mut files = previous.map(|p| p.files.clone()).unwrap_or_default();
    let mut file_hashes = previous.map(|p| p.file_hashes.clone()).unwrap_or_default();
    for (path, file) in &agent.files {
        if previous_scope.contains(path.as_str()) {
            files.insert(path.clone(), file.clone());
        }
    }
    for (path, hash) in &agent.file_hashes {
        if previous_scope.contains(path.as_str()) {
            file_hashes.insert(path.clone(), hash.clone());
        }
    }
    let mut merged = ScopedReview {
        version: agent.version,
        diff_hash: stamped_diff_hash(agent.diff_hash.clone(), stamp),
        created_at: previous
            .map(|p| p.created_at.clone())
            .unwrap_or_else(|| agent.created_at.clone()),
        base_branch: if agent.base_branch.is_empty() {
            previous.map(|p| p.base_branch.clone()).unwrap_or_default()
        } else {
            agent.base_branch.clone()
        },
        head_branch: if agent.head_branch.is_empty() {
            previous.map(|p| p.head_branch.clone()).unwrap_or_default()
        } else {
            agent.head_branch.clone()
        },
        files,
        file_hashes,
        scope_paths: merge_scope_paths(
            previous
                .map(|p| p.scope_paths.as_slice())
                .unwrap_or_default(),
            &stamp.scope_paths,
        ),
        base_diff_hash: stamp.base_diff_hash.clone(),
        base_created_at: stamp.base_created_at.clone(),
        host_stamped: true,
    };
    for path in &stamp.scope_paths {
        merged.files.remove(path);
        merged.file_hashes.remove(path);
    }
    let manifest = scope_set(&stamp.scope_paths);
    for (path, file) in agent.files {
        if manifest.contains(path.as_str()) {
            merged.files.insert(path, file);
        }
    }
    for (path, hash) in agent.file_hashes {
        if manifest.contains(path.as_str()) {
            merged.file_hashes.insert(path, hash);
        }
    }
    re_id_review_files(&mut merged.files);
    merged
}

pub fn merge_professor(
    agent: ScopedProfessorReview,
    previous: Option<&ScopedProfessorReview>,
    stamp: &ScopedRunStamp,
) -> ScopedProfessorReview {
    let previous_scope = previous
        .map(|p| scope_set(&p.scope_paths))
        .unwrap_or_default();
    let mut files = previous.map(|p| p.files.clone()).unwrap_or_default();
    for (path, file) in &agent.files {
        if previous_scope.contains(path.as_str()) {
            files.insert(path.clone(), file.clone());
        }
    }
    let mut merged = ScopedProfessorReview {
        version: agent.version,
        diff_hash: stamped_diff_hash(agent.diff_hash.clone(), stamp),
        diff_scope: if agent.diff_scope.is_empty() {
            previous.map(|p| p.diff_scope.clone()).unwrap_or_default()
        } else {
            agent.diff_scope.clone()
        },
        created_at: previous
            .map(|p| p.created_at.clone())
            .unwrap_or_else(|| agent.created_at.clone()),
        focus_prompt: if agent.focus_prompt.is_empty() {
            previous.map(|p| p.focus_prompt.clone()).unwrap_or_default()
        } else {
            agent.focus_prompt.clone()
        },
        summary: if agent.summary.is_empty() {
            previous.map(|p| p.summary.clone()).unwrap_or_default()
        } else {
            agent.summary.clone()
        },
        files,
        scope_paths: merge_scope_paths(
            previous
                .map(|p| p.scope_paths.as_slice())
                .unwrap_or_default(),
            &stamp.scope_paths,
        ),
        base_diff_hash: stamp.base_diff_hash.clone(),
        base_created_at: stamp.base_created_at.clone(),
        host_stamped: true,
    };
    for path in &stamp.scope_paths {
        merged.files.remove(path);
    }
    let manifest = scope_set(&stamp.scope_paths);
    for (path, file) in agent.files {
        if manifest.contains(path.as_str()) {
            merged.files.insert(path, file);
        }
    }
    re_id_professor_files(&mut merged.files);
    merged
}

pub fn merge_expert(
    agent: ScopedExpertReview,
    previous: Option<&ScopedExpertReview>,
    stamp: &ScopedRunStamp,
) -> ScopedExpertReview {
    let previous_scope = previous
        .map(|p| scope_set(&p.scope_paths))
        .unwrap_or_default();
    let mut files = previous.map(|p| p.files.clone()).unwrap_or_default();
    for (path, file) in &agent.files {
        if previous_scope.contains(path.as_str()) {
            files.insert(path.clone(), file.clone());
        }
    }
    let mut merged = ScopedExpertReview {
        version: agent.version,
        expert_id: agent.expert_id.clone(),
        diff_hash: stamped_diff_hash(agent.diff_hash.clone(), stamp),
        diff_scope: if agent.diff_scope.is_empty() {
            previous.map(|p| p.diff_scope.clone()).unwrap_or_default()
        } else {
            agent.diff_scope.clone()
        },
        created_at: previous
            .map(|p| p.created_at.clone())
            .unwrap_or_else(|| agent.created_at.clone()),
        summary: if agent.summary.is_empty() {
            previous.map(|p| p.summary.clone()).unwrap_or_default()
        } else {
            agent.summary.clone()
        },
        files,
        scope_paths: merge_scope_paths(
            previous
                .map(|p| p.scope_paths.as_slice())
                .unwrap_or_default(),
            &stamp.scope_paths,
        ),
        base_diff_hash: stamp.base_diff_hash.clone(),
        base_created_at: stamp.base_created_at.clone(),
        host_stamped: true,
    };
    for path in &stamp.scope_paths {
        merged.files.remove(path);
    }
    let manifest = scope_set(&stamp.scope_paths);
    for (path, file) in agent.files {
        if manifest.contains(path.as_str()) {
            merged.files.insert(path, file);
        }
    }
    re_id_expert_files(&mut merged.files);
    merged
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::review::{Confidence, Finding, RiskLevel};

    fn finding(id: &str, title: &str, line: usize) -> Finding {
        Finding {
            id: id.to_string(),
            severity: RiskLevel::Medium,
            lens: String::new(),
            category: "correctness".to_string(),
            raised_by: Vec::new(),
            providers: Vec::new(),
            title: title.to_string(),
            description: String::new(),
            hunk_index: Some(0),
            line_start: Some(line),
            line_end: None,
            line_content: String::new(),
            place: crate::attach::Place::Original,
            suggestion: String::new(),
            existing_code: None,
            improved_code: None,
            fix_anchor: crate::review::FixAnchor::NoFix,
            related_files: vec![],
            outside_diff: false,
            pre_existing: false,
            confidence: Confidence::Confirmed,
            verification_plan: String::new(),
            evidence: vec![],
            responses: vec![],
            resolved: false,
            resolved_note: String::new(),
            resolved_at: String::new(),
            promoted_to: None,
            pattern: String::new(),
            sites: Vec::new(),
            recurring: false,
            earlier_review: false,
            checked_line: None,
            context_before: Vec::new(),
            context_after: Vec::new(),
        }
    }

    fn er_file(findings: Vec<Finding>) -> ErFileReview {
        ErFileReview {
            risk: RiskLevel::Medium,
            risk_reason: String::new(),
            summary: String::new(),
            findings,
        }
    }

    fn base_review(files: Vec<(&str, Vec<Finding>)>) -> ErReview {
        ErReview {
            version: 1,
            diff_hash: "hash".to_string(),
            created_at: "t0".to_string(),
            base_branch: "main".to_string(),
            head_branch: "feat".to_string(),
            files: files
                .into_iter()
                .map(|(path, findings)| (path.to_string(), er_file(findings)))
                .collect(),
            file_hashes: HashMap::new(),
        }
    }

    fn scoped(files: Vec<(&str, Vec<Finding>)>, scope: &[&str]) -> ScopedReview {
        ScopedReview {
            version: 1,
            diff_hash: "hash".to_string(),
            created_at: "t1".to_string(),
            base_branch: "main".to_string(),
            head_branch: "feat".to_string(),
            files: files
                .into_iter()
                .map(|(path, findings)| (path.to_string(), er_file(findings)))
                .collect(),
            file_hashes: HashMap::new(),
            scope_paths: scope.iter().map(|path| path.to_string()).collect(),
            base_diff_hash: "hash".to_string(),
            base_created_at: "t0".to_string(),
            host_stamped: true,
        }
    }

    #[test]
    fn scoped_overlay_replaces_only_its_paths() {
        let mut review = Some(base_review(vec![
            ("src/a.rs", vec![finding("a1", "Old A", 1)]),
            ("src/b.rs", vec![finding("b1", "Old B", 2)]),
        ]));
        let overlay = scoped(
            vec![("src/a.rs", vec![finding("n1", "New A", 5)])],
            &["src/a.rs"],
        );
        assert!(apply_scoped_review(&mut review, &overlay));
        let review = review.unwrap();
        let a = &review.files["src/a.rs"].findings;
        assert_eq!(a.len(), 1);
        assert_eq!(a[0].title, "New A");
        assert_eq!(review.files["src/b.rs"].findings[0].title, "Old B");
    }

    #[test]
    fn scoped_overlay_hashes_replace_only_scope_paths() {
        let mut base = base_review(vec![]);
        for (path, hash) in [("src/a.rs", "a0"), ("src/b.rs", "b0"), ("src/c.rs", "c0")] {
            base.file_hashes.insert(path.to_string(), hash.to_string());
        }
        let mut review = Some(base);
        let mut overlay = scoped(vec![], &["src/a.rs", "src/c.rs"]);
        overlay
            .file_hashes
            .insert("src/a.rs".to_string(), "a1".to_string());
        overlay
            .file_hashes
            .insert("src/b.rs".to_string(), "outside the scope".to_string());
        assert!(apply_scoped_review(&mut review, &overlay));
        let hashes = review.unwrap().file_hashes;
        assert_eq!(hashes["src/a.rs"], "a1");
        assert_eq!(hashes["src/b.rs"], "b0");
        assert!(!hashes.contains_key("src/c.rs"));
    }

    #[test]
    fn scoped_overlay_with_no_entry_clears_the_path() {
        let mut review = Some(base_review(vec![
            ("src/a.rs", vec![finding("a1", "Old A", 1)]),
            ("src/b.rs", vec![finding("b1", "Old B", 2)]),
        ]));
        let overlay = scoped(vec![], &["src/a.rs"]);
        assert!(apply_scoped_review(&mut review, &overlay));
        let review = review.unwrap();
        assert!(!review.files.contains_key("src/a.rs"));
        assert!(review.files.contains_key("src/b.rs"));
    }

    #[test]
    fn scoped_overlay_keeps_the_full_diff_hash_and_stays_fresh() {
        let mut review = Some(base_review(vec![(
            "src/a.rs",
            vec![finding("a1", "Old A", 1)],
        )]));
        let mut overlay = scoped(
            vec![("src/a.rs", vec![finding("n1", "New A", 5)])],
            &["src/a.rs"],
        );
        overlay.diff_hash = "scoped-filtered-hash".to_string();
        overlay.created_at = "t9".to_string();
        assert!(apply_scoped_review(&mut review, &overlay));
        let review = review.unwrap();
        assert_eq!(review.diff_hash, "hash");
        assert_eq!(review.created_at, "t0");
    }

    #[test]
    fn scoped_overlay_for_professor_and_expert_lenses() {
        let mut professor = Some(ProfessorReview {
            version: 1,
            diff_hash: "hash".to_string(),
            diff_scope: String::new(),
            created_at: "t0".to_string(),
            focus_prompt: String::new(),
            summary: "old summary".to_string(),
            files: [(
                "src/a.rs".to_string(),
                ProfessorFileReview {
                    findings: vec![finding("p1", "Old P", 1)],
                },
            )]
            .into_iter()
            .collect(),
        });
        let professor_overlay = ScopedProfessorReview {
            version: 1,
            diff_hash: "hash".to_string(),
            diff_scope: String::new(),
            created_at: "t1".to_string(),
            focus_prompt: String::new(),
            summary: "new summary".to_string(),
            files: [(
                "src/a.rs".to_string(),
                ProfessorFileReview {
                    findings: vec![finding("n2", "New P", 7)],
                },
            )]
            .into_iter()
            .collect(),
            scope_paths: vec!["src/a.rs".to_string()],
            base_diff_hash: "hash".to_string(),
            base_created_at: "t0".to_string(),
            host_stamped: true,
        };
        assert!(apply_scoped_professor(&mut professor, &professor_overlay));
        let professor = professor.unwrap();
        assert_eq!(professor.files["src/a.rs"].findings[0].title, "New P");
        assert_eq!(professor.summary, "new summary");
        assert_eq!(professor.diff_hash, "hash");

        let mut experts = vec![ExpertReview {
            version: 1,
            expert_id: "security".to_string(),
            diff_hash: "hash".to_string(),
            diff_scope: String::new(),
            created_at: "t0".to_string(),
            summary: String::new(),
            files: [(
                "src/a.rs".to_string(),
                ExpertFileReview {
                    findings: vec![finding("s1", "Old S", 1)],
                },
            )]
            .into_iter()
            .collect(),
        }];
        let expert_overlay = ScopedExpertReview {
            version: 1,
            expert_id: "security".to_string(),
            diff_hash: "hash".to_string(),
            diff_scope: String::new(),
            created_at: "t1".to_string(),
            summary: String::new(),
            files: [(
                "src/a.rs".to_string(),
                ExpertFileReview {
                    findings: vec![finding("n3", "New S", 3)],
                },
            )]
            .into_iter()
            .collect(),
            scope_paths: vec!["src/a.rs".to_string()],
            base_diff_hash: "hash".to_string(),
            base_created_at: "t0".to_string(),
            host_stamped: true,
        };
        assert!(apply_scoped_expert(&mut experts, &expert_overlay));
        assert_eq!(experts[0].files["src/a.rs"].findings[0].title, "New S");

        let fresh = ScopedExpertReview {
            base_diff_hash: String::new(),
            base_created_at: String::new(),
            ..expert_overlay.clone()
        };
        let mut empty: Vec<ExpertReview> = Vec::new();
        assert!(apply_scoped_expert(&mut empty, &fresh));
        assert_eq!(empty.len(), 1);
    }

    #[test]
    fn scoped_overlay_without_a_base_becomes_the_review() {
        let mut review = None;
        let overlay = scoped(
            vec![("src/a.rs", vec![finding("n1", "New A", 5)])],
            &["src/a.rs"],
        );
        let empty_identity = ScopedReview {
            base_diff_hash: String::new(),
            base_created_at: String::new(),
            ..overlay.clone()
        };
        assert!(apply_scoped_review(&mut review, &empty_identity));
        let review = review.unwrap();
        assert_eq!(review.diff_hash, "hash");
        assert_eq!(review.created_at, "t1");
        assert_eq!(review.files["src/a.rs"].findings[0].title, "New A");

        let mut unmatched = None;
        assert!(!apply_scoped_review(&mut unmatched, &overlay));
        assert!(unmatched.is_none());
    }

    #[test]
    fn scoped_overlay_with_a_changed_base_is_ignored() {
        let mut review = Some(base_review(vec![(
            "src/a.rs",
            vec![finding("a1", "Old A", 1)],
        )]));
        let mut overlay = scoped(
            vec![("src/a.rs", vec![finding("n1", "New A", 5)])],
            &["src/a.rs"],
        );
        overlay.base_created_at = "t-new".to_string();
        assert!(!apply_scoped_review(&mut review, &overlay));
        assert_eq!(review.unwrap().files["src/a.rs"].findings[0].title, "Old A");
    }

    #[test]
    fn scoped_overlay_without_a_host_stamp_is_ignored() {
        let mut review = Some(base_review(vec![(
            "src/a.rs",
            vec![finding("a1", "Old A", 1)],
        )]));
        let mut overlay = scoped(
            vec![("src/a.rs", vec![finding("n1", "New A", 5)])],
            &["src/a.rs"],
        );
        overlay.host_stamped = false;
        assert!(!apply_scoped_review(&mut review, &overlay));
        assert_eq!(review.unwrap().files["src/a.rs"].findings[0].title, "Old A");
    }

    fn hashes(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(path, hash)| ((*path).to_string(), (*hash).to_string()))
            .collect()
    }

    #[test]
    fn changes_only_overlay_advances_hash_only_when_unscoped_hashes_match() {
        let reviewed = hashes(&[("src/a.rs", "a0"), ("src/b.rs", "b0")]);
        let scope = vec!["src/a.rs".to_string()];

        let only_a_moved = hashes(&[("src/a.rs", "a1"), ("src/b.rs", "b0")]);
        assert!(changes_only_advances(&reviewed, &scope, &only_a_moved));

        let b_moved_too = hashes(&[("src/a.rs", "a1"), ("src/b.rs", "b1")]);
        assert!(!changes_only_advances(&reviewed, &scope, &b_moved_too));

        let c_appeared = hashes(&[("src/a.rs", "a1"), ("src/b.rs", "b0"), ("src/c.rs", "c0")]);
        assert!(!changes_only_advances(&reviewed, &scope, &c_appeared));

        let b_left = hashes(&[("src/a.rs", "a1")]);
        assert!(!changes_only_advances(&reviewed, &scope, &b_left));

        assert!(!changes_only_advances(
            &HashMap::new(),
            &scope,
            &only_a_moved
        ));

        let rows = ["src/a.rs".to_string(), "src/x.rs".to_string()];
        assert!(base_survives_outside_scope(
            &reviewed,
            &rows[..1],
            &scope,
            &only_a_moved
        ));
        assert!(!base_survives_outside_scope(
            &reviewed,
            &rows,
            &scope,
            &only_a_moved
        ));

        let stamp = |advances_to: Option<&str>| ScopedRunStamp {
            scope_paths: scope.clone(),
            base_diff_hash: "hash".to_string(),
            base_created_at: "t0".to_string(),
            previous_overlay: None,
            advances_to: advances_to.map(str::to_string),
        };
        let agent = scoped(
            vec![("src/a.rs", vec![finding("n1", "New A", 5)])],
            &["src/a.rs"],
        );
        let filtered = ScopedReview {
            diff_hash: "filtered".to_string(),
            ..agent
        };
        assert_eq!(
            merge_review(filtered.clone(), None, &stamp(Some("full"))).diff_hash,
            "full"
        );
        assert_eq!(
            merge_review(filtered, None, &stamp(None)).diff_hash,
            "filtered"
        );
    }
}
