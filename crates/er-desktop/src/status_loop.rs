pub fn pick(state: &crate::state::DesktopState) -> Option<(String, String, u64)> {
    crate::resources::pr::active_status_key(state)
}
