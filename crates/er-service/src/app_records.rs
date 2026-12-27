pub mod app_owner;
pub mod auto_triage;
pub mod gh_status_cache;
pub mod inbox;
pub mod meta_refresh;
pub mod pr_cache;
pub mod projects;
pub mod remote_pr_open_cache;
pub mod sidebar;
pub mod status_fetch;

pub use app_owner::{AppOwner, SidebarOwner};
pub use sidebar::ChangeHook;

pub fn register_desktop_kinds(
    registry: &mut er_store::Registry,
) -> Result<(), er_store::StoreError> {
    gh_status_cache::register(registry)?;
    inbox::register(registry)?;
    pr_cache::register(registry)?;
    Ok(())
}

#[cfg(test)]
mod tests;
