//! PTY sessions for the in-app terminal drawer, one per tab.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};

use portable_pty::{native_pty_system, CommandBuilder, MasterPty, PtySize};

pub type Terminals = Arc<Mutex<HashMap<String, PtySession>>>;

// ADR 0019
const IN_FLIGHT_LIMIT: usize = 256 * 1024;

pub enum Output<'a> {
    Bytes(&'a [u8]),
    Exit,
}

pub struct PtySession {
    master: Box<dyn MasterPty + Send>,
    input: Sender<Vec<u8>>,
    flow: Arc<Flow>,
    child: Box<dyn portable_pty::Child + Send + Sync>,
    folder: String,
}

impl PtySession {
    fn spawn(cmd: CommandBuilder) -> anyhow::Result<(Self, Box<dyn Read + Send>)> {
        let pair = native_pty_system().openpty(PtySize {
            rows: 24,
            cols: 80,
            pixel_width: 0,
            pixel_height: 0,
        })?;
        let folder = cmd
            .get_cwd()
            .map(|cwd| cwd.to_string_lossy().into_owned())
            .unwrap_or_default();
        let child = pair.slave.spawn_command(cmd)?;
        drop(pair.slave);
        let reader = pair.master.try_clone_reader()?;
        let mut writer = pair.master.take_writer()?;
        let (input, queued) = mpsc::channel::<Vec<u8>>();
        std::thread::Builder::new()
            .name("er-pty-write".into())
            .spawn(move || {
                for bytes in queued {
                    if writer
                        .write_all(&bytes)
                        .and_then(|()| writer.flush())
                        .is_err()
                    {
                        break;
                    }
                }
            })?;
        let session = Self {
            master: pair.master,
            input,
            flow: Arc::default(),
            child,
            folder,
        };
        Ok((session, reader))
    }

    pub fn write(&self, bytes: Vec<u8>) -> anyhow::Result<()> {
        self.input
            .send(bytes)
            .map_err(|_| anyhow::anyhow!("the shell has ended"))
    }

    pub fn resize(&self, rows: u16, cols: u16) -> anyhow::Result<()> {
        self.master.resize(PtySize {
            rows,
            cols,
            pixel_width: 0,
            pixel_height: 0,
        })?;
        Ok(())
    }

    pub fn acknowledge(&self, bytes: usize) {
        self.flow.acknowledge(bytes);
    }

    pub fn detach(&self) {
        self.flow.set_attached(false);
    }
}

impl Drop for PtySession {
    fn drop(&mut self) {
        self.detach();
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[derive(Default)]
struct Flow {
    state: Mutex<FlowState>,
    moved: Condvar,
}

#[derive(Default)]
struct FlowState {
    attached: bool,
    in_flight: usize,
}

impl Flow {
    fn lock(&self) -> MutexGuard<'_, FlowState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn set_attached(&self, attached: bool) {
        *self.lock() = FlowState {
            attached,
            in_flight: 0,
        };
        self.moved.notify_all();
    }

    fn acknowledge(&self, bytes: usize) {
        let mut state = self.lock();
        state.in_flight = state.in_flight.saturating_sub(bytes);
        self.moved.notify_all();
    }

    fn admit(&self, bytes: usize) -> bool {
        let mut state = self
            .moved
            .wait_while(self.lock(), |state| {
                state.attached && state.in_flight + bytes > IN_FLIGHT_LIMIT
            })
            .unwrap_or_else(PoisonError::into_inner);
        if state.attached {
            state.in_flight += bytes;
        }
        state.attached
    }
}

fn pump(mut reader: impl Read, flow: &Flow, emit: impl Fn(&[u8])) {
    let mut buf = [0u8; 8192];
    while let Ok(read @ 1..) = reader.read(&mut buf) {
        if flow.admit(read) {
            emit(&buf[..read]);
        }
    }
}

fn lock(terminals: &Terminals) -> MutexGuard<'_, HashMap<String, PtySession>> {
    terminals.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn tab_of(session_id: &str) -> Option<u64> {
    session_id.strip_prefix("tab-")?.parse().ok()
}

pub fn is_open(terminals: &Terminals, session_id: &str) -> bool {
    lock(terminals).contains_key(session_id)
}

pub fn open(
    terminals: &Terminals,
    session_id: &str,
    shell: impl FnOnce() -> CommandBuilder,
    listed: impl FnOnce(u64) -> bool,
    emit: impl Fn(Output<'_>) + Send + 'static,
) -> anyhow::Result<String> {
    let mut sessions = lock(terminals);
    if let Some(session) = sessions.get(session_id) {
        session.flow.set_attached(true);
        return Ok(session.folder.clone());
    }
    anyhow::ensure!(
        tab_of(session_id).is_some_and(listed),
        "no open tab has the terminal {session_id}"
    );
    let (session, reader) = PtySession::spawn(shell())?;
    session.flow.set_attached(true);
    let flow = Arc::clone(&session.flow);
    let id = session_id.to_string();
    let ending = Arc::clone(terminals);
    std::thread::Builder::new()
        .name("er-pty-read".into())
        .spawn(move || {
            pump(reader, &flow, |bytes| emit(Output::Bytes(bytes)));
            if forget(&ending, &id, &flow) {
                emit(Output::Exit);
            }
        })?;
    let folder = session.folder.clone();
    sessions.insert(session_id.to_string(), session);
    Ok(folder)
}

fn forget(terminals: &Terminals, session_id: &str, flow: &Arc<Flow>) -> bool {
    let mut sessions = lock(terminals);
    if sessions
        .get(session_id)
        .is_some_and(|session| !Arc::ptr_eq(&session.flow, flow))
    {
        return false;
    }
    let ended = sessions.remove(session_id);
    drop(sessions);
    drop(ended);
    true
}

pub fn close(terminals: &Terminals, session_id: &str) {
    let ended = lock(terminals).remove(session_id);
    std::thread::spawn(move || drop(ended));
}

pub fn close_unlisted(terminals: &Terminals, listed: impl Fn() -> Vec<u64>) {
    let mut sessions = lock(terminals);
    let listed = listed();
    let gone: Vec<String> = sessions
        .keys()
        .filter(|id| tab_of(id).is_none_or(|tab| !listed.contains(&tab)))
        .cloned()
        .collect();
    let ended: Vec<PtySession> = gone.iter().filter_map(|id| sessions.remove(id)).collect();
    drop(sessions);
    drop(ended);
}

#[cfg(test)]
pub(crate) mod tests {
    use std::path::Path;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::time::{Duration, Instant};

    use super::*;

    pub(crate) fn sh(cwd: &Path) -> CommandBuilder {
        let mut cmd = CommandBuilder::new("/bin/sh");
        cmd.cwd(cwd);
        cmd
    }

    pub(crate) fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !done() {
            assert!(Instant::now() < deadline, "timed out waiting for {what}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn write(terminals: &Terminals, id: &str, text: &str) {
        let sessions = lock(terminals);
        let session = sessions.get(id).unwrap_or_else(|| panic!("no {id}"));
        session
            .write(text.as_bytes().to_vec())
            .unwrap_or_else(|e| panic!("{e}"));
    }

    fn held(terminals: &Terminals) -> Vec<String> {
        lock(terminals).keys().cloned().collect()
    }

    #[test]
    fn a_large_paste_into_a_program_that_reads_nothing_returns_at_once() {
        let mut cmd = CommandBuilder::new("/bin/sleep");
        cmd.arg("30");
        let (session, _reader) = PtySession::spawn(cmd).unwrap_or_else(|e| panic!("{e}"));
        let (done, finished) = mpsc::channel();
        std::thread::spawn(move || {
            let pasted = "a pasted line\n".repeat(5000);
            let written = session.write(pasted.into_bytes());
            let _ = done.send(written.is_ok());
            drop(session);
            let _ = done.send(true);
        });
        assert_eq!(finished.recv_timeout(Duration::from_secs(1)), Ok(true));
        assert_eq!(
            finished.recv_timeout(Duration::from_secs(5)),
            Ok(true),
            "ending the session waited on the paste"
        );
    }

    struct Endless {
        read: Arc<AtomicUsize>,
        stop: Arc<AtomicBool>,
    }

    impl Read for Endless {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            if self.stop.load(Ordering::SeqCst) {
                return Ok(0);
            }
            self.read.fetch_add(buf.len(), Ordering::SeqCst);
            Ok(buf.len())
        }
    }

    #[test]
    fn output_the_page_has_not_drawn_stops_at_the_limit_until_it_acknowledges() {
        let flow = Arc::new(Flow::default());
        let (read, stop) = (Arc::new(AtomicUsize::new(0)), Arc::default());
        let sent = Arc::new(AtomicUsize::new(0));
        flow.set_attached(true);
        let reader = Endless {
            read: Arc::clone(&read),
            stop: Arc::clone(&stop),
        };
        let pumping = {
            let (flow, sent) = (Arc::clone(&flow), Arc::clone(&sent));
            std::thread::spawn(move || {
                pump(reader, &flow, |bytes| {
                    sent.fetch_add(bytes.len(), Ordering::SeqCst);
                });
            })
        };
        let sent_bytes = || sent.load(Ordering::SeqCst);

        wait_until("the limit", || sent_bytes() >= IN_FLIGHT_LIMIT);
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(sent_bytes(), IN_FLIGHT_LIMIT, "sent past the limit");

        flow.acknowledge(IN_FLIGHT_LIMIT / 2);
        let resumed = IN_FLIGHT_LIMIT + IN_FLIGHT_LIMIT / 2;
        wait_until("the resumed output", || sent_bytes() >= resumed);
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(sent_bytes(), resumed);

        flow.set_attached(false);
        let before = read.load(Ordering::SeqCst);
        wait_until("a detached session to keep reading", || {
            read.load(Ordering::SeqCst) > before + 4 * IN_FLIGHT_LIMIT
        });
        assert_eq!(sent_bytes(), resumed, "a detached session still sent");

        flow.set_attached(true);
        wait_until("output after a new attach", || sent_bytes() > resumed);
        stop.store(true, Ordering::SeqCst);
        flow.set_attached(false);
        assert!(pumping.join().is_ok());
    }

    #[test]
    fn a_closed_tabs_shell_ends_and_the_others_keep_their_own_folder() {
        let dirs = [(); 2].map(|()| tempfile::tempdir().unwrap_or_else(|e| panic!("{e}")));
        let terminals = Terminals::default();
        for (id, dir) in ["tab-10", "tab-11"].iter().zip(&dirs) {
            open(&terminals, id, || sh(dir.path()), |_| true, |_| {})
                .unwrap_or_else(|e| panic!("{e}"));
        }

        close_unlisted(&terminals, || vec![11]);
        assert_eq!(held(&terminals), ["tab-11"]);

        open(
            &terminals,
            "tab-11",
            || sh(dirs[0].path()),
            |_| true,
            |_| {},
        )
        .unwrap_or_else(|e| panic!("{e}"));
        write(&terminals, "tab-11", "touch here\n");
        wait_until("the command", || dirs[1].path().join("here").exists());
        assert!(!dirs[0].path().join("here").exists());
    }

    #[test]
    fn a_tab_that_is_not_listed_gets_no_shell() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let terminals = Terminals::default();
        for id in ["tab-7", "tab-", "7"] {
            let opened = open(&terminals, id, || sh(dir.path()), |tab| tab != 7, |_| {});
            assert!(opened.is_err(), "{id}");
        }
        assert!(held(&terminals).is_empty());
    }

    #[test]
    fn the_end_of_a_closed_shell_leaves_the_one_opened_after_it() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let terminals = Terminals::default();
        let exits = Arc::new(AtomicUsize::new(0));
        let start = || {
            let exits = Arc::clone(&exits);
            let count = move |output: Output<'_>| {
                if matches!(output, Output::Exit) {
                    exits.fetch_add(1, Ordering::SeqCst);
                }
            };
            open(&terminals, "tab-1", || sh(dir.path()), |_| true, count)
                .unwrap_or_else(|e| panic!("{e}"));
        };
        start();
        let first = lock(&terminals)
            .remove("tab-1")
            .unwrap_or_else(|| panic!("no session"));
        start();
        drop(first);
        std::thread::sleep(Duration::from_millis(500));
        assert_eq!(held(&terminals), ["tab-1"]);
        assert_eq!(exits.load(Ordering::SeqCst), 0);

        write(&terminals, "tab-1", "exit\n");
        wait_until("the exit", || exits.load(Ordering::SeqCst) == 1);
        assert!(held(&terminals).is_empty());
    }
}
