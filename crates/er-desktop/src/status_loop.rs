//! The 30 s GitHub status loop's pick of the PR it refreshes.

/// The active tab's PR, as its card shows it. Read from the registry, the
/// tab's content and the PR cache.
pub fn pick(state: &crate::state::DesktopState) -> Option<(String, String, u64)> {
    crate::resources::pr::active_status_key(state)
}
