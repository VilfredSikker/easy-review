use std::path::Path;

pub fn write_sidecar<T: crate::Artifact<Slot = ()>>(dir: &Path, value: &T) {
    write_sidecar_slot(dir, (), value);
}

pub fn write_sidecar_slot<T: crate::Artifact>(dir: &Path, slot: T::Slot, value: &T) {
    let store = crate::ArtifactStore::new(dir);
    let scope = match crate::Scope::dir(dir) {
        Ok(scope) => scope,
        Err(error) => panic!("test fixture bucket: {error}"),
    };
    let key = match crate::ArtifactKey::<T>::new(scope, slot) {
        Ok(key) => key,
        Err(error) => panic!("test fixture key: {error}"),
    };
    store
        .write(&key, value)
        .unwrap_or_else(|error| panic!("test fixture write: {error}"));
}

pub fn write_sidecar_json<T: crate::Artifact<Slot = ()>>(dir: &Path, payload: serde_json::Value) {
    write_sidecar(dir, &typed_fixture::<T>(payload));
}

pub fn write_sidecar_json_slot<T: crate::Artifact>(
    dir: &Path,
    slot: T::Slot,
    payload: serde_json::Value,
) {
    write_sidecar_slot(dir, slot, &typed_fixture::<T>(payload));
}

fn typed_fixture<T: crate::Artifact>(payload: serde_json::Value) -> T {
    serde_json::from_value(payload).unwrap_or_else(|error| panic!("test fixture payload: {error}"))
}

pub fn read_sidecar<T: crate::Artifact<Slot = ()>>(dir: &Path) -> T {
    read_sidecar_slot(dir, ())
}

pub fn read_sidecar_slot<T: crate::Artifact>(dir: &Path, slot: T::Slot) -> T {
    let store = crate::ArtifactStore::new(dir);
    let scope = match crate::Scope::dir(dir) {
        Ok(scope) => scope,
        Err(error) => panic!("test fixture bucket: {error}"),
    };
    let key = match crate::ArtifactKey::<T>::new(scope, slot) {
        Ok(key) => key,
        Err(error) => panic!("test fixture key: {error}"),
    };
    match store.read(&key) {
        Ok(crate::Loaded::Found(stored)) => stored.value,
        Ok(crate::Loaded::Absent) => panic!("expected a stored fixture, found none"),
        Ok(crate::Loaded::Unreadable(reason)) => {
            panic!("expected a stored fixture, read as unreadable: {reason:?}")
        }
        Err(error) => panic!("test fixture read: {error}"),
    }
}
