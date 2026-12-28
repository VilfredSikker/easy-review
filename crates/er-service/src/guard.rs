use std::cell::Cell;

thread_local! {
    static ON_ACTOR: Cell<bool> = const { Cell::new(false) };
}

pub fn on_actor_thread() -> bool {
    ON_ACTOR.with(Cell::get)
}

pub(crate) struct ActorThread;

impl ActorThread {
    pub(crate) fn enter() -> Self {
        ON_ACTOR.with(|flag| flag.set(true));
        Self
    }
}

impl Drop for ActorThread {
    fn drop(&mut self) {
        ON_ACTOR.with(|flag| flag.set(false));
    }
}

#[cfg(test)]
pub(crate) static TRIPS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

pub(crate) fn assert_off_actor() {
    if !on_actor_thread() {
        return;
    }
    #[cfg(test)]
    TRIPS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    panic!("port call on the workspace actor thread");
}
