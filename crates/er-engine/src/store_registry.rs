pub use er_store::layout::{app_key, app_modified, app_path, read_found, store};

#[cfg(test)]
pub(crate) fn registry() -> er_store::Registry {
    let mut registry = er_store::Registry::new();
    er_store::kinds::register(&mut registry).unwrap();
    registry
}
