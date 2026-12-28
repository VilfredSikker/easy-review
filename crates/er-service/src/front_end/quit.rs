pub use er_agent::agent_run::stop_all_for_quit;

// ADR 0145
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EndSignals {
    Terminal,
    Command,
}

#[cfg(unix)]
pub fn stop_on_signal(ends: EndSignals, leave: impl FnOnce() + Send + 'static) {
    use signal_hook::consts::{SIGHUP, SIGINT, SIGQUIT, SIGTERM};
    use std::io::IsTerminal;

    let mut ending = vec![SIGTERM];
    if ends == EndSignals::Command {
        ending.extend([SIGINT, SIGQUIT]);
    }
    if ends == EndSignals::Terminal
        || std::io::stdout().is_terminal()
        || std::io::stderr().is_terminal()
    {
        ending.push(SIGHUP);
    }
    let Ok(mut signals) = signal_hook::iterator::Signals::new(ending) else {
        return;
    };
    std::thread::spawn(move || {
        let Some(signal) = signals.forever().next() else {
            return;
        };
        stop_all_for_quit();
        leave();
        let _ = signal_hook::low_level::emulate_default_handler(signal);
    });
}

#[cfg(not(unix))]
pub fn stop_on_signal(_ends: EndSignals, _leave: impl FnOnce() + Send + 'static) {}
