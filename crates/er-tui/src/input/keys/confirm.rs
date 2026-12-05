use super::{ConfirmKey, TuiAction, Write};
use crate::screen::view::ConfirmAction;
use crossterm::event::{KeyCode, KeyEvent};
use er_service::front_end::ai::DispositionKind;

/// A y/n prompt. `y` confirms the write the prompt asked about; `k` runs an
/// agent but keeps what its last run left; `n` and Esc cancel.
pub fn action(key: KeyEvent, asked: ConfirmAction) -> TuiAction {
    if asked == ConfirmAction::DismissFinding {
        return dismissal(key);
    }
    match key.code {
        KeyCode::Char('y') => TuiAction::Write(match asked {
            ConfirmAction::DeleteComment => Write::DeleteComment,
            ConfirmAction::DismissFinding => return TuiAction::Noop,
            ConfirmAction::DeleteWatchedFile { .. } => Write::DeleteWatchedFile,
            ConfirmAction::Push => Write::Push,
            ConfirmAction::CleanupQuestions { .. } => Write::ClearQuestionsAndNotes,
            ConfirmAction::CleanupReviews { .. } => Write::ClearReviews,
            ConfirmAction::RunAgentReview => Write::ClearReviewAndRun,
            ConfirmAction::RunAgentQuestions => Write::ClearAnswersAndRunQuestions,
            ConfirmAction::RunAgentNotes => Write::ClearRepliesAndRunNotes,
            ConfirmAction::ApprovePR => Write::ApprovePr,
            ConfirmAction::RemoveReviewComment => Write::RemoveReviewComment,
        }),
        KeyCode::Char('k') => match asked {
            ConfirmAction::RunAgentReview => TuiAction::Confirm(ConfirmKey::KeepAndRunReview),
            ConfirmAction::RunAgentQuestions => TuiAction::Confirm(ConfirmKey::KeepAndRunQuestions),
            ConfirmAction::RunAgentNotes => TuiAction::Confirm(ConfirmKey::KeepAndRunNotes),
            _ => TuiAction::Noop,
        },
        KeyCode::Char('n') | KeyCode::Esc => TuiAction::Confirm(ConfirmKey::Cancel),
        _ => TuiAction::Noop,
    }
}

fn dismissal(key: KeyEvent) -> TuiAction {
    let answer = match key.code {
        KeyCode::Char('f') => DispositionKind::Fixed,
        KeyCode::Char('w') => DispositionKind::Wrong,
        KeyCode::Char('i') => DispositionKind::Intentional,
        KeyCode::Char('m') => DispositionKind::DoesNotMatter,
        KeyCode::Esc => return TuiAction::Confirm(ConfirmKey::Cancel),
        _ => return TuiAction::Noop,
    };
    TuiAction::Write(Write::DismissFinding(answer))
}
