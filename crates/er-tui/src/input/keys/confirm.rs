use super::{ConfirmKey, TuiAction, Write};
use crate::screen::view::ConfirmAction;
use crossterm::event::{KeyCode, KeyEvent};
use er_service::front_end::ai::DispositionKind;

/// A y/n prompt. `y` confirms the write the prompt asked about; `k` runs an
/// agent but keeps what its last run left; `n` and Esc cancel.
pub fn action(key: KeyEvent, asked: ConfirmAction) -> TuiAction {
    let write = match asked {
        ConfirmAction::DismissFinding => return dismissal(key),
        ConfirmAction::DeleteComment { delete, close } => return comment(key, delete, close),
        ConfirmAction::ApplyFix { .. } => Write::ApplyFix,
        ConfirmAction::DeleteWatchedFile { .. } => Write::DeleteWatchedFile,
        ConfirmAction::Push => Write::Push,
        ConfirmAction::CleanupQuestions { .. } => Write::ClearQuestionsAndNotes,
        ConfirmAction::CleanupReviews { .. } => Write::ClearReviews,
        ConfirmAction::RunAgentReview => Write::ClearReviewAndRun,
        ConfirmAction::RunAgentQuestions => Write::ClearAnswersAndRunQuestions,
        ConfirmAction::RunAgentNotes => Write::ClearRepliesAndRunNotes,
        ConfirmAction::ApprovePR => Write::ApprovePr,
        ConfirmAction::RemoveReviewComment => Write::RemoveReviewComment,
        ConfirmAction::DeleteMemory => Write::DeleteMemory,
    };
    match key.code {
        KeyCode::Char('y') => TuiAction::Write(write),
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

fn comment(key: KeyEvent, delete: bool, close: bool) -> TuiAction {
    match key.code {
        KeyCode::Char('y') if delete => TuiAction::Write(Write::DeleteComment),
        KeyCode::Char('c') if close => TuiAction::Write(Write::CloseComment),
        KeyCode::Char('n') | KeyCode::Esc => TuiAction::Confirm(ConfirmKey::Cancel),
        _ => TuiAction::Noop,
    }
}

fn dismissal(key: KeyEvent) -> TuiAction {
    let answer = match key.code {
        KeyCode::Char('f') => {
            return TuiAction::Write(Write::DismissFinding(DispositionKind::Fixed))
        }
        KeyCode::Char('w') => DispositionKind::Wrong,
        KeyCode::Char('i') => DispositionKind::Intentional,
        KeyCode::Char('m') => DispositionKind::DoesNotMatter,
        KeyCode::Char('W') => return remember(DispositionKind::Wrong),
        KeyCode::Char('I') => return remember(DispositionKind::Intentional),
        KeyCode::Char('M') => return remember(DispositionKind::DoesNotMatter),
        KeyCode::Char('n') | KeyCode::Esc => return TuiAction::Confirm(ConfirmKey::Cancel),
        _ => return TuiAction::Noop,
    };
    TuiAction::Confirm(ConfirmKey::DismissReason(answer))
}

const fn remember(answer: DispositionKind) -> TuiAction {
    TuiAction::Confirm(ConfirmKey::RememberReason(answer))
}
