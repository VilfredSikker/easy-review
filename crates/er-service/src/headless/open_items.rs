use serde::{Deserialize, Serialize};

use er_core::annotations::PrivateAnnotation;
use er_core::file_rows::severity_str;
use er_core::log::{code_at_the_time, in_time_order, StoredCode};
use er_core::review::Finding;
use er_store::kinds::loader::load_ai_state;

use super::pr_review_feedback::pr_diff_hash;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OpenItemKind {
    Question,
    Note,
    Finding,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodeLine {
    pub text: String,
    pub own: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemReply {
    pub id: String,
    pub author: String,
    pub at: String,
    pub body: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenItem {
    pub id: String,
    pub kind: OpenItemKind,
    pub file: String,
    pub line_start: Option<usize>,
    pub line_end: Option<usize>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub side: String,
    pub author: String,
    pub at: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    pub body: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub severity: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
    pub code_at_the_time: Vec<CodeLine>,
    pub replies: Vec<ItemReply>,
    pub resolvable: bool,
}

pub fn open_items_in_dir(er_dir: &str, branch_scope: Option<&str>) -> Vec<OpenItem> {
    let ai = load_ai_state(er_dir, &pr_diff_hash(er_dir), branch_scope);
    let mut items = Vec::new();
    if let Some(questions) = &ai.questions {
        items.extend(threads(&questions.questions, OpenItemKind::Question));
    }
    if let Some(notes) = &ai.notes {
        items.extend(threads(&notes.notes, OpenItemKind::Note));
    }
    let created_at = ai.review.as_ref().map_or("", |r| r.created_at.as_str());
    let (active, _, _) = crate::annotations_resource::projected_findings(&ai);
    items.extend(
        active
            .into_iter()
            .map(|(path, finding)| finding_item(created_at, path, finding)),
    );
    in_time_order(&mut items, |item| &item.at);
    items
}

fn code(stored: &StoredCode<'_>) -> Vec<CodeLine> {
    code_at_the_time(stored)
        .into_iter()
        .map(|(text, own)| CodeLine {
            text: text.to_string(),
            own,
        })
        .collect()
}

fn threads(rows: &[PrivateAnnotation], kind: OpenItemKind) -> Vec<OpenItem> {
    rows.iter()
        .filter(|row| row.in_reply_to.is_none() && !row.resolved)
        .map(|root| {
            let mut replies: Vec<ItemReply> = rows
                .iter()
                .filter(|row| row.in_reply_to.as_deref() == Some(root.id.as_str()))
                .map(|row| ItemReply {
                    id: row.id.clone(),
                    author: row.author.clone(),
                    at: row.timestamp.clone(),
                    body: row.text.clone(),
                })
                .collect();
            in_time_order(&mut replies, |reply| &reply.at);
            OpenItem {
                id: root.id.clone(),
                kind,
                file: root.file.clone(),
                line_start: root.line_start,
                line_end: root.line_end,
                side: root.side.clone(),
                author: root.author.clone(),
                at: root.timestamp.clone(),
                title: String::new(),
                body: root.text.clone(),
                severity: None,
                commit: root.commit.clone(),
                code_at_the_time: code(&StoredCode {
                    line_text: &root.line_text,
                    context_before: &root.context_before,
                    line_content: &root.line_content,
                    context_after: &root.context_after,
                }),
                replies,
                resolvable: true,
            }
        })
        .collect()
}

fn finding_item(created_at: &str, path: &str, finding: &Finding) -> OpenItem {
    let mut replies: Vec<ItemReply> = finding
        .responses
        .iter()
        .map(|response| ItemReply {
            id: response.id.clone(),
            author: "AI".to_string(),
            at: response.timestamp.clone(),
            body: response.text.clone(),
        })
        .collect();
    in_time_order(&mut replies, |reply| &reply.at);
    let (line_start, line_end) = finding.current_lines();
    OpenItem {
        id: finding.id.clone(),
        kind: OpenItemKind::Finding,
        file: path.to_string(),
        line_start,
        line_end,
        side: String::new(),
        author: "AI".to_string(),
        at: created_at.to_string(),
        title: finding.title.clone(),
        body: finding.description.clone(),
        severity: Some(severity_str(finding.severity).to_string()),
        commit: None,
        code_at_the_time: code(&StoredCode {
            line_text: &[],
            context_before: &finding.context_before,
            line_content: &finding.line_content,
            context_after: &finding.context_after,
        }),
        replies,
        resolvable: false,
    }
}

#[cfg(test)]
mod tests;
