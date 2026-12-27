use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use std::thread::ThreadId;

static SCREEN_UP: AtomicBool = AtomicBool::new(false);
static BACKGROUND: Mutex<Vec<String>> = Mutex::new(Vec::new());

#[derive(Debug, PartialEq, Eq)]
pub enum Verdict {
    Caught,
    LeaveScreen,
    Record,
    Print,
}

pub struct Screen(());

pub fn screen_up() -> Screen {
    SCREEN_UP.store(true, Ordering::SeqCst);
    Screen(())
}

impl Drop for Screen {
    fn drop(&mut self) {
        SCREEN_UP.store(false, Ordering::SeqCst);
    }
}

pub fn verdict(ui: ThreadId, screen_up: bool) -> Verdict {
    if er_service::catching_panics() {
        Verdict::Caught
    } else if std::thread::current().id() == ui {
        Verdict::LeaveScreen
    } else if screen_up {
        Verdict::Record
    } else {
        Verdict::Print
    }
}

pub fn is_screen_up() -> bool {
    SCREEN_UP.load(Ordering::SeqCst)
}

pub fn record(text: String) {
    BACKGROUND
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(text);
}

pub fn take() -> Vec<String> {
    std::mem::take(&mut *BACKGROUND.lock().unwrap_or_else(PoisonError::into_inner))
}
