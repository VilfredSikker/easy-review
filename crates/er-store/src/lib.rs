pub mod arena_runs;
pub mod artifact;
pub mod atomic;
pub mod audit;
pub mod config_home;
pub mod envelope;
pub mod error;
pub mod event;
pub mod key;
pub mod kinds;
pub mod layout;
pub mod legacy_projects;
pub mod lock;
pub mod model_discovery;
pub mod mtime;
pub mod recovery;
pub mod registry;
pub mod root;
pub mod scratch;
#[cfg(any(test, feature = "test-support"))]
pub mod sidecar_fixtures;
pub mod snapshot;
pub mod store;
pub mod time;
pub mod tree;

pub use artifact::Artifact;
pub use envelope::{EnvelopeMeta, Loaded, Stored, Unreadable};
pub use error::{StoreError, UpdateError};
pub use event::{event_for_path, StoreEvent};
pub use key::{
    ArtifactKey, BranchView, BucketDir, DiagramId, ExpertId, RelPath, Scope, SlotName, Slug,
};
pub use lock::{
    HolderInfo, LeaseGuard, LockKind, ScopeGuard, DEFAULT_LOCK_TIMEOUT, LOCK_POLL_INTERVAL,
};
pub use recovery::{ArtifactSnapshot, BackupSnapshot};
pub use registry::{Pattern, Registry};
pub use store::{ArtifactStore, MAX_ARTIFACT_BYTES};
pub use time::format_rfc3339_utc;

pub fn ignore_patterns() -> Vec<crate::registry::Pattern> {
    [
        "*.tmp",
        "*.tmp.*",
        "*.prev.json",
        ".diff-tmp.sha256",
        ".diff-annotated.sha256",
        "diff-tmp",
        "diff-annotated",
        "change-facts.md",
        "review-md.md",
        "review-files.txt",
        "debug-agent.log",
        "snapshots/**",
        "arena/**",
        "tour-input/**",
        "flow-backups/**",
        "ui-annotations.json",
        "finding-promotions.json",
        "browser-annotations.json",
        "browser-assets/**",
        ".lock",
        ".lease",
    ]
    .into_iter()
    .map(crate::registry::Pattern::new)
    .collect()
}

#[cfg(test)]
pub(crate) mod test_support {
    use schemars::JsonSchema;
    use serde::{Deserialize, Serialize};

    use super::Artifact;
    use crate::artifact::MigrateError;
    use crate::key::{ExpertId, SlotName};

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
    pub struct TestEnveloped {
        pub value: u32,
    }

    impl Artifact for TestEnveloped {
        const KIND: &'static str = "test-enveloped";
        const VERSION: u32 = 2;
        const FILE: &'static str = "test-enveloped.json";
        type Slot = ();
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
    pub struct TestPayload {
        pub version: u32,
        pub diff_hash: String,
        pub value: u32,
    }

    impl Artifact for TestPayload {
        const KIND: &'static str = "test-payload";
        const VERSION: u32 = 2;
        const FILE: &'static str = "test-payload.json";
        type Slot = ();
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
    pub struct TestExpert {
        pub version: u32,
        pub diff_hash: String,
        pub value: u32,
    }

    impl Artifact for TestExpert {
        const KIND: &'static str = "test-expert";
        const VERSION: u32 = 1;
        const FILE: &'static str = "experts/{slot}.json";
        type Slot = ExpertId;
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
    pub struct TestCounter {
        pub version: u32,
        pub diff_hash: String,
        pub value: u32,
    }

    impl Artifact for TestCounter {
        const KIND: &'static str = "test-counter";
        const VERSION: u32 = 1;
        const FILE: &'static str = "counter.json";
        type Slot = ();
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
    pub struct TestExpertSingleton {
        pub value: u32,
    }

    impl Artifact for TestExpertSingleton {
        const KIND: &'static str = "test-expert-singleton";
        const VERSION: u32 = 1;
        const FILE: &'static str = "experts/security.json";
        type Slot = ();
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
    pub struct TestMigrateErr {
        pub version: u32,
        pub value: u32,
    }

    impl Artifact for TestMigrateErr {
        const KIND: &'static str = "test-migrate-err";
        const VERSION: u32 = 2;
        const FILE: &'static str = "test-migrate-err.json";
        type Slot = ();

        fn migrate(from: u32, _raw: serde_json::Value) -> Result<serde_json::Value, MigrateError> {
            Err(MigrateError::Failed {
                reason: from.to_string(),
            })
        }
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
    pub struct TestBig {
        pub version: u32,
        pub diff_hash: String,
        pub blob: String,
    }

    impl Artifact for TestBig {
        const KIND: &'static str = "test-big";
        const VERSION: u32 = 1;
        const FILE: &'static str = "test-big.json";
        type Slot = ();
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
    pub struct TestBigEnveloped {
        pub blob: String,
    }

    impl Artifact for TestBigEnveloped {
        const KIND: &'static str = "test-big-enveloped";
        const VERSION: u32 = 1;
        const FILE: &'static str = "test-big-enveloped.json";
        type Slot = ();
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
    pub struct TestEnvelopedHash {
        pub value: u32,
        pub diff_hash: String,
    }

    impl Artifact for TestEnvelopedHash {
        const KIND: &'static str = "test-enveloped-hash";
        const VERSION: u32 = 1;
        const FILE: &'static str = "test-enveloped-hash.json";
        type Slot = ();

        fn diff_hash(&self) -> Option<&str> {
            Some(&self.diff_hash)
        }
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
    pub struct TestBadSingleton {
        pub value: u32,
    }

    impl Artifact for TestBadSingleton {
        const KIND: &'static str = "test-bad-singleton";
        const VERSION: u32 = 1;
        const FILE: &'static str = "bad/{slot}.json";
        type Slot = ();
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
    pub struct TestBadMulti {
        pub value: u32,
    }

    impl Artifact for TestBadMulti {
        const KIND: &'static str = "test-bad-multi";
        const VERSION: u32 = 1;
        const FILE: &'static str = "bad.json";
        type Slot = ExpertId;
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
    pub struct TestAbsoluteTemplate {
        pub value: u32,
    }

    impl Artifact for TestAbsoluteTemplate {
        const KIND: &'static str = "test-absolute-template";
        const VERSION: u32 = 1;
        const FILE: &'static str = "/absolute.json";
        type Slot = ();
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
    pub struct TestDotDotTemplate {
        pub value: u32,
    }

    impl Artifact for TestDotDotTemplate {
        const KIND: &'static str = "test-dotdot-template";
        const VERSION: u32 = 1;
        const FILE: &'static str = "nested/../escape.json";
        type Slot = ();
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
    pub struct TestGeneral {
        pub value: u32,
    }

    impl Artifact for TestGeneral {
        const KIND: &'static str = "test-general";
        const VERSION: u32 = 1;
        const FILE: &'static str = "general.json";
        type Slot = ();
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
    pub struct TestExpertAlt {
        pub version: u32,
        pub diff_hash: String,
        pub value: u32,
    }

    impl Artifact for TestExpertAlt {
        const KIND: &'static str = "test-expert";
        const VERSION: u32 = 1;
        const FILE: &'static str = "experts-alt/{slot}.json";
        type Slot = ExpertId;
    }

    #[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
    pub struct BadSlot(pub String);

    impl SlotName for BadSlot {
        fn as_str(&self) -> &str {
            &self.0
        }

        fn parse(stem: &str) -> Option<Self> {
            Some(Self(stem.to_string()))
        }
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
    pub struct TestBadSlotKind {
        pub value: u32,
    }

    impl Artifact for TestBadSlotKind {
        const KIND: &'static str = "test-bad-slot";
        const VERSION: u32 = 1;
        const FILE: &'static str = "bad-slot/{slot}.json";
        type Slot = BadSlot;
    }

    pub(crate) use crate::ignore_patterns;

    pub fn write_sidecar_json<T: Artifact<Slot = ()>>(
        dir: &std::path::Path,
        payload: serde_json::Value,
    ) {
        write_sidecar_json_slot::<T>(dir, (), payload);
    }

    pub fn write_sidecar_json_slot<T: Artifact>(
        dir: &std::path::Path,
        slot: T::Slot,
        payload: serde_json::Value,
    ) {
        let value: T = serde_json::from_value(payload)
            .unwrap_or_else(|error| panic!("test fixture payload: {error}"));
        let scope =
            crate::Scope::dir(dir).unwrap_or_else(|error| panic!("test fixture bucket: {error}"));
        let key = crate::ArtifactKey::<T>::new(scope, slot)
            .unwrap_or_else(|error| panic!("test fixture key: {error}"));
        crate::ArtifactStore::new(dir)
            .write(&key, &value)
            .unwrap_or_else(|error| panic!("test fixture write: {error}"));
    }

    pub fn write_sidecar<T: Artifact<Slot = ()>>(dir: &std::path::Path, value: &T) {
        write_sidecar_slot(dir, (), value);
    }

    pub fn write_sidecar_slot<T: Artifact>(dir: &std::path::Path, slot: T::Slot, value: &T) {
        let scope =
            crate::Scope::dir(dir).unwrap_or_else(|error| panic!("test fixture bucket: {error}"));
        let key = crate::ArtifactKey::<T>::new(scope, slot)
            .unwrap_or_else(|error| panic!("test fixture key: {error}"));
        crate::ArtifactStore::new(dir)
            .write(&key, value)
            .unwrap_or_else(|error| panic!("test fixture write: {error}"));
    }

    pub fn read_sidecar<T: Artifact<Slot = ()>>(dir: &std::path::Path) -> T {
        read_sidecar_slot(dir, ())
    }

    pub fn read_sidecar_slot<T: Artifact>(dir: &std::path::Path, slot: T::Slot) -> T {
        let scope =
            crate::Scope::dir(dir).unwrap_or_else(|error| panic!("test fixture bucket: {error}"));
        let key = crate::ArtifactKey::<T>::new(scope, slot)
            .unwrap_or_else(|error| panic!("test fixture key: {error}"));
        match crate::ArtifactStore::new(dir).read(&key) {
            Ok(crate::Loaded::Found(stored)) => stored.value,
            Ok(crate::Loaded::Absent) => panic!("expected a stored fixture, found none"),
            Ok(crate::Loaded::Unreadable(reason)) => {
                panic!("expected a stored fixture, read as unreadable: {reason:?}")
            }
            Err(error) => panic!("test fixture read: {error}"),
        }
    }
}
