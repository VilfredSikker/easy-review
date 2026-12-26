use er_service::front_end::quit::{stop_all_for_quit, stop_on_signal, EndSignals};

// ADR 0145
pub struct StopAgents;

impl Drop for StopAgents {
    fn drop(&mut self) {
        stop_all_for_quit();
    }
}

pub fn headless(run: impl FnOnce() -> u8) -> ! {
    let stop = StopAgents;
    stop_on_signal(EndSignals::Command, || {});
    let code = run();
    drop(stop);
    std::process::exit(i32::from(code))
}

pub fn with_the_screen() -> StopAgents {
    stop_on_signal(EndSignals::Terminal, crate::leave_the_screen);
    StopAgents
}
