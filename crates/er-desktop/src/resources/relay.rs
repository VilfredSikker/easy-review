use std::collections::BTreeMap;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use er_protocol::{ResourceChanged, ResourceVersion};

use super::{watched, Watched};
use crate::state::DesktopState;

pub const COALESCE: Duration = Duration::from_millis(40);

pub type Moved = Vec<(Watched, u64)>;

pub fn spawn(desktop: DesktopState, wake: Receiver<()>, emit: impl Fn(Moved) + Send + 'static) {
    let last = watched(&desktop);
    let _ = std::thread::Builder::new()
        .name("er-resource-relay".into())
        .spawn(move || run(&desktop, last, &wake, &emit));
}

fn run(
    desktop: &DesktopState,
    mut last: BTreeMap<Watched, u64>,
    wake: &Receiver<()>,
    emit: &dyn Fn(Moved),
) {
    while wake.recv().is_ok() {
        let deadline = Instant::now() + COALESCE;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            match wake.recv_timeout(left) {
                Ok(()) => {}
                Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => break,
            }
        }
        let moved = moved(&mut last, watched(desktop));
        if !moved.is_empty() {
            emit(moved);
        }
    }
}

pub fn moved(last: &mut BTreeMap<Watched, u64>, now: BTreeMap<Watched, u64>) -> Moved {
    let moved = now
        .iter()
        .filter(|(key, version)| last.get(key) != Some(version))
        .map(|(key, version)| (key.clone(), *version))
        .collect();
    *last = now;
    moved
}

pub fn wire(moved: &[(Watched, u64)]) -> Vec<ResourceChanged> {
    moved
        .iter()
        .filter_map(|(watched, version)| {
            Some(ResourceChanged {
                key: watched.wire()?,
                version: ResourceVersion(*version),
            })
        })
        .collect()
}
