use er_store::{Registry, StoreError};

pub fn register(registry: &mut Registry) -> Result<(), StoreError> {
    registry.register::<er_engine::projects_pins::ProjectsFile>()?;
    registry.register::<er_engine::release_update::CheckCache>()?;
    registry.register::<er_engine::tabs_record::TabsFile>()?;
    registry.register::<er_engine::pr_open_cache::PersistedPrOpenFile>()?;
    Ok(())
}
