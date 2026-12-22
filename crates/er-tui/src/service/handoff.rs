//! The clipboard, editor and browser handoffs. The clipboard and editor run
//! on the loop at the key press, behind a trait so a test records them and no
//! test reaches a real clipboard or editor. The browser open goes through the
//! GitHub port on a thread of its own, so a test scripts it as any port call.

use std::io;
use std::path::Path;
use std::sync::Arc;

use crossterm::cursor::Show;
use crossterm::execute;
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};

/// Opens PR `number` in the browser; the key never waits on it (ADR 0073).
pub fn open_pr(
    github: &Arc<dyn er_service::front_end::github::GitHub>,
    root: &str,
    number: u64,
    slug: Option<String>,
) {
    er_service::front_end::os_launch::open_pr(Arc::clone(github), root, number, slug);
}

pub trait Launch {
    fn clipboard(&self, text: &str) -> anyhow::Result<()>;
    fn editor(&self, repo_root: &str, path: &Path, line: usize) -> Edited;
}

pub struct Edited {
    pub used_the_screen: bool,
    pub result: anyhow::Result<()>,
}

trait Console {
    fn release(&mut self) -> io::Result<()>;
    fn take_back(&mut self) -> io::Result<()>;
}

#[cfg_attr(test, expect(dead_code, reason = "tests hold no terminal"))]
struct Tty;

impl Console for Tty {
    fn release(&mut self) -> io::Result<()> {
        disable_raw_mode()?;
        execute!(io::stdout(), LeaveAlternateScreen, Show)
    }

    fn take_back(&mut self) -> io::Result<()> {
        enable_raw_mode()?;
        execute!(io::stdout(), EnterAlternateScreen)
    }
}

fn lend(
    console: &mut impl Console,
    run: impl FnOnce() -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    let ran = match console.release() {
        Ok(()) => run(),
        Err(error) => Err(error.into()),
    };
    console.take_back()?;
    ran
}

#[cfg(unix)]
mod interrupts {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, OnceLock};

    use signal_hook::consts::{SIGINT, SIGQUIT};
    use signal_hook::flag::register_conditional_default;

    static END_ER: OnceLock<Arc<AtomicBool>> = OnceLock::new();

    pub struct Held(Arc<AtomicBool>);

    pub fn hold() -> Held {
        let end_er = END_ER.get_or_init(|| {
            let end_er = Arc::new(AtomicBool::new(true));
            for signal in [SIGINT, SIGQUIT] {
                let _ = register_conditional_default(signal, Arc::clone(&end_er));
            }
            end_er
        });
        end_er.store(false, Ordering::SeqCst);
        Held(Arc::clone(end_er))
    }

    impl Drop for Held {
        fn drop(&mut self) {
            self.0.store(true, Ordering::SeqCst);
        }
    }
}

#[cfg_attr(test, expect(dead_code, reason = "tests launch through the recorder"))]
struct Os;

impl Launch for Os {
    fn clipboard(&self, text: &str) -> anyhow::Result<()> {
        er_service::front_end::os_launch::copy_to_clipboard(text)
    }

    fn editor(&self, repo_root: &str, path: &Path, line: usize) -> Edited {
        let editor =
            er_service::front_end::os_launch::EditorCommand::from_env(repo_root, path, line);
        let used_the_screen = editor.takes_terminal();
        let result = if used_the_screen {
            lend(&mut Tty, || {
                #[cfg(unix)]
                let _held = interrupts::hold();
                editor.run()
            })
        } else {
            editor.spawn()
        };
        Edited {
            used_the_screen,
            result,
        }
    }
}

#[cfg(not(test))]
pub fn launcher() -> Box<dyn Launch> {
    Box::new(Os)
}

#[cfg(test)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Launched {
    Clipboard(String),
    Editor {
        repo_root: String,
        path: std::path::PathBuf,
        line: usize,
    },
}

#[cfg(test)]
#[derive(Clone, Default)]
pub struct Recorder {
    pub launched: std::sync::Arc<std::sync::Mutex<Vec<Launched>>>,
    pub fail: std::sync::Arc<std::sync::Mutex<Option<String>>>,
    pub uses_the_screen: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

#[cfg(test)]
impl Recorder {
    fn record(&self, launched: Launched) -> anyhow::Result<()> {
        if let Some(error) = self.fail.lock().map_or(None, |fail| fail.clone()) {
            anyhow::bail!(error);
        }
        if let Ok(mut all) = self.launched.lock() {
            all.push(launched);
        }
        Ok(())
    }

    pub fn taken(&self) -> Vec<Launched> {
        self.launched
            .lock()
            .map(|mut all| std::mem::take(&mut *all))
            .unwrap_or_default()
    }
}

#[cfg(test)]
impl Launch for Recorder {
    fn clipboard(&self, text: &str) -> anyhow::Result<()> {
        self.record(Launched::Clipboard(text.to_string()))
    }

    fn editor(&self, repo_root: &str, path: &Path, line: usize) -> Edited {
        let result = self.record(Launched::Editor {
            repo_root: repo_root.to_string(),
            path: path.to_path_buf(),
            line,
        });
        Edited {
            used_the_screen: self
                .uses_the_screen
                .load(std::sync::atomic::Ordering::SeqCst),
            result,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[cfg(unix)]
    #[test]
    fn ctrl_c_in_the_editor_does_not_end_er() {
        let held = interrupts::hold();
        for signal in [signal_hook::consts::SIGINT, signal_hook::consts::SIGQUIT] {
            signal_hook::low_level::raise(signal).unwrap_or_else(|e| panic!("{e}"));
        }
        drop(held);
    }

    struct Steps<'a>(&'a RefCell<Vec<&'static str>>);

    impl Console for Steps<'_> {
        fn release(&mut self) -> io::Result<()> {
            self.0.borrow_mut().push("release");
            Ok(())
        }

        fn take_back(&mut self) -> io::Result<()> {
            self.0.borrow_mut().push("take back");
            Ok(())
        }
    }

    #[test]
    fn a_terminal_editor_runs_between_giving_up_the_screen_and_taking_it_back() {
        for fails in [false, true] {
            let steps = RefCell::new(Vec::new());

            let ran = lend(&mut Steps(&steps), || {
                steps.borrow_mut().push("edit");
                anyhow::ensure!(!fails, "no such editor");
                Ok(())
            });

            assert_eq!(ran.is_err(), fails);
            assert_eq!(*steps.borrow(), ["release", "edit", "take back"]);
        }
    }
}
