use std::collections::HashSet;

use er_service::front_end::ai::{
    project_visible_findings, AiState, DetachReason, DetachedItem, ErFileReview, Finding,
    InlineLayers, RiskLevel,
};

pub fn sorted_file_findings(fr: &ErFileReview) -> Vec<&Finding> {
    let mut sorted_findings: Vec<&Finding> = fr.findings.iter().collect();
    sorted_findings.sort_by(|a, b| {
        let sev_ord = |r: &RiskLevel| match r {
            RiskLevel::High => 0,
            RiskLevel::Medium => 1,
            RiskLevel::Low => 2,
            RiskLevel::Info => 3,
        };
        a.resolved
            .cmp(&b.resolved)
            .then_with(|| a.confidence.trust_rank().cmp(&b.confidence.trust_rank()))
            .then_with(|| a.hunk_index.cmp(&b.hunk_index))
            .then_with(|| a.line_start.cmp(&b.line_start))
            .then_with(|| sev_ord(&a.severity).cmp(&sev_ord(&b.severity)))
    });
    sorted_findings
}

pub fn drawn_file_findings<'a>(
    ai: &'a AiState,
    layers: &InlineLayers,
    path: &'a str,
) -> Vec<&'a Finding> {
    let Some(fr) = ai.file_review(path).filter(|_| layers.show_ai_findings) else {
        return Vec::new();
    };
    file_finding_rows(ai, layers, path, fr).drawn()
}

pub fn file_finding_rows<'a>(
    ai: &'a AiState,
    layers: &InlineLayers,
    path: &'a str,
    fr: &'a ErFileReview,
) -> FindingGroups<'a> {
    let passing = sorted_file_findings(fr)
        .into_iter()
        .filter(|f| f.passes(layers) && !f.place.is_detached());
    let visible = project_file_findings(path, passing, &ai.arbiter_graded_keys);
    FindingGroups::of(&visible)
}

pub struct FindingGroups<'a> {
    pub security: Vec<&'a Finding>,
    pub own: Vec<&'a Finding>,
    pub pre_existing: Vec<&'a Finding>,
}

impl<'a> FindingGroups<'a> {
    fn of(findings: &[&'a Finding]) -> Self {
        let (security, rest) = security_first(findings);
        let (pre_existing, own) = rest.into_iter().partition(|finding| finding.pre_existing);
        Self {
            security,
            own,
            pre_existing,
        }
    }

    pub fn len(&self) -> usize {
        self.security.len() + self.own.len() + self.pre_existing.len()
    }

    pub fn pre_existing_count(&self) -> usize {
        self.security.iter().filter(|f| f.pre_existing).count() + self.pre_existing.len()
    }

    fn drawn(self) -> Vec<&'a Finding> {
        self.security
            .into_iter()
            .chain(self.own)
            .chain(self.pre_existing)
            .collect()
    }
}

pub fn project_file_findings<'a>(
    path: &'a str,
    findings: impl IntoIterator<Item = &'a Finding>,
    graded_keys: &HashSet<String>,
) -> Vec<&'a Finding> {
    project_visible_findings(
        findings.into_iter().map(|finding| (path, finding)),
        graded_keys,
    )
    .into_iter()
    .map(|(_, finding)| finding)
    .collect()
}

pub fn security_first<'a>(findings: &[&'a Finding]) -> (Vec<&'a Finding>, Vec<&'a Finding>) {
    findings
        .iter()
        .copied()
        .partition(|finding| finding.is_security_stage())
}

pub fn on_file(ai: &AiState, item: &DetachedItem, path: &str) -> bool {
    item.file == path || ai.renamed_from.get(path) == Some(&item.file)
}

pub fn reason_label(reason: DetachReason) -> String {
    match reason {
        DetachReason::FileLeftDiff => "file left the diff".to_string(),
        DetachReason::LineGone => "line gone".to_string(),
        DetachReason::Ambiguous { near: Some(near) } => format!("ambiguous, near line {near}"),
        DetachReason::Ambiguous { near: None } => "ambiguous".to_string(),
        DetachReason::HunkGone => "hunk gone".to_string(),
    }
}
