use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread::ThreadId;

static SCREEN_UP: AtomicBool = AtomicBool::new(false);
static BACKGROUND: Mutex<Background> = Mutex::new(Background {
    panics: Vec::new(),
    said: 0,
});

struct Background {
    panics: Vec<String>,
    said: usize,
}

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

// ADR 0188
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

fn background() -> MutexGuard<'static, Background> {
    BACKGROUND.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn record(text: String) {
    background().panics.push(text);
}

pub fn unsaid() -> Vec<String> {
    let mut background = background();
    let unsaid = background
        .panics
        .get(background.said..)
        .unwrap_or_default()
        .to_vec();
    background.said = background.panics.len();
    unsaid
}

#[cfg(test)]
pub fn recorded() -> Vec<String> {
    background().panics.clone()
}

pub fn print_recorded() {
    let mut background = background();
    background.said = 0;
    for panic in std::mem::take(&mut background.panics) {
        eprintln!("{panic}");
    }
}
