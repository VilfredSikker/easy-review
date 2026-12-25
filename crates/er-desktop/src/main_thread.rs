use std::sync::mpsc;

pub type MainWork = Box<dyn FnOnce() + Send>;

pub fn on_main_thread<T: Send + 'static>(
    on_main: bool,
    dispatch: impl FnOnce(MainWork) -> Result<(), String>,
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, String> {
    if on_main {
        return Ok(work());
    }
    let (tx, rx) = mpsc::sync_channel(1);
    dispatch(Box::new(move || {
        let _ = tx.send(work());
    }))?;
    rx.recv()
        .map_err(|_| "the main thread dropped the work without running it".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAIN: &str = "northwind-main";

    fn on_named_thread(work: MainWork) -> Result<(), String> {
        std::thread::Builder::new()
            .name(MAIN.into())
            .spawn(work)
            .map(drop)
            .map_err(|e| e.to_string())
    }

    fn thread_name() -> Option<String> {
        std::thread::current().name().map(str::to_owned)
    }

    #[test]
    fn work_from_another_thread_runs_on_the_main_thread_and_waits_for_it() {
        let ran = std::thread::Builder::new()
            .name("northwind-blocking".into())
            .spawn(|| on_main_thread(false, on_named_thread, thread_name))
            .map_err(|e| e.to_string())
            .and_then(|worker| worker.join().map_err(|_| "panicked".to_string()))
            .and_then(|ran| ran);
        assert_eq!(ran, Ok(Some(MAIN.to_string())));
    }

    #[test]
    fn work_on_the_main_thread_runs_in_place_without_dispatching() {
        let here = thread_name();
        let ran = on_main_thread(true, |_| Err("dispatched".into()), thread_name);
        assert_eq!(ran, Ok(here));
    }

    #[test]
    fn a_dispatch_that_fails_or_drops_the_work_is_an_error() {
        assert_eq!(
            on_main_thread(false, |_| Err("no event loop".into()), || 1),
            Err("no event loop".to_string())
        );
        assert!(on_main_thread(
            false,
            |work| {
                drop(work);
                Ok(())
            },
            || 1
        )
        .is_err());
    }
}
