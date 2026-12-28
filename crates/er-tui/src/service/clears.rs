use er_service::{Command, ReviewArtifact, TabContent};

use super::tui_view::Ask;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Clear {
    QuestionsAndNotes,
    Reviews,
}

pub fn ask(clear: Clear, content: &TabContent, from_key: bool) -> Option<Ask> {
    if from_key && content.tab.identity().is_remote() {
        return None;
    }
    let ai = &content.ai.state;
    Some(match clear {
        Clear::QuestionsAndNotes => Ask::CleanupQuestions {
            count: ai.local_draft_count(),
        },
        Clear::Reviews => Ask::CleanupReviews {
            count: ai.review.as_ref().map_or(0, |review| review.files.len()),
        },
    })
}

pub fn command(clear: Clear, content: &TabContent) -> Command {
    let context = content.context.clone();
    match clear {
        Clear::QuestionsAndNotes => Command::ClearQuestionsAndNotes { context },
        Clear::Reviews => Command::DeleteReviewArtifact {
            context,
            artifact: ReviewArtifact::Review,
        },
    }
}

pub const fn landed(clear: Clear) -> &'static str {
    match clear {
        Clear::QuestionsAndNotes => "Questions & notes cleared",
        Clear::Reviews => "Review cleared",
    }
}

pub fn refused(clear: Clear, error: &str) -> String {
    match clear {
        Clear::QuestionsAndNotes => format!("Questions & notes clear skipped: {error}"),
        Clear::Reviews => format!("Review clear skipped: {error}"),
    }
}
