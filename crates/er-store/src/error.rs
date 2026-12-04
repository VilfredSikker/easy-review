use std::path::PathBuf;

use er_core::artifact::MigrateError;

use crate::lock::HolderInfo;
use crate::store::MAX_ARTIFACT_BYTES;

#[derive(Debug)]
pub enum StoreError {
    Io(std::io::Error),
    Serialize(serde_json::Error),
    InvalidComponent {
        what: &'static str,
        value: String,
    },
    InvalidPath {
        value: String,
    },
    DuplicateRegistration {
        kind: &'static str,
    },
    UnsupportedVersion {
        found: u32,
    },
    MigrationFailed {
        reason: String,
    },
    NewerVersion {
        path: PathBuf,
        found: u32,
        expected: u32,
    },
    TooLarge {
        bytes: u64,
    },
    NotARegularFile {
        path: PathBuf,
    },
    SymlinkedPath {
        path: PathBuf,
    },
    BackupExists {
        path: PathBuf,
    },
    Locked {
        path: PathBuf,
        holder: Option<HolderInfo>,
    },
    LeaseHeld {
        path: PathBuf,
        holder: Option<HolderInfo>,
    },
    WrongScope {
        guard: PathBuf,
        key: PathBuf,
    },
    AlreadyLocked {
        path: PathBuf,
    },
}

impl std::fmt::Display for StoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(error) => write!(f, "store I/O: {error}"),
            Self::Serialize(error) => write!(f, "serialize artifact: {error}"),
            Self::InvalidComponent { what, value } => write!(f, "invalid {what} `{value}`"),
            Self::InvalidPath { value } => write!(f, "invalid artifact path `{value}`"),
            Self::DuplicateRegistration { kind } => {
                write!(f, "artifact kind `{kind}` is already registered")
            }
            Self::UnsupportedVersion { found } => {
                write!(f, "no migration from artifact version {found}")
            }
            Self::MigrationFailed { reason } => {
                write!(f, "artifact migration failed: {reason}")
            }
            Self::NewerVersion {
                path,
                found,
                expected,
            } => write!(
                f,
                "{} is version {found}; this build reads version {expected}",
                path.display()
            ),
            Self::TooLarge { bytes } => write!(
                f,
                "artifact is {bytes} bytes, over the {MAX_ARTIFACT_BYTES} limit"
            ),
            Self::NotARegularFile { path } => {
                write!(f, "{} is not a regular file", path.display())
            }
            Self::SymlinkedPath { path } => write!(f, "{} contains a symlink", path.display()),
            Self::BackupExists { path } => {
                write!(f, "backup already exists at {}", path.display())
            }
            Self::Locked { path, holder } => {
                write!(f, "{} is locked", path.display())?;
                write_holder(f, holder.as_ref())
            }
            Self::LeaseHeld { path, holder } => {
                write!(f, "{} has a lease", path.display())?;
                write_holder(f, holder.as_ref())
            }
            Self::WrongScope { guard, key } => write!(
                f,
                "lock guard for {} does not cover {}",
                guard.display(),
                key.display()
            ),
            Self::AlreadyLocked { path } => {
                write!(f, "the current thread already holds {}", path.display())
            }
        }
    }
}

fn write_holder(f: &mut std::fmt::Formatter<'_>, holder: Option<&HolderInfo>) -> std::fmt::Result {
    if let Some(holder) = holder {
        write!(f, " by pid {} ({})", holder.pid, holder.label)?;
    }
    Ok(())
}

impl std::error::Error for StoreError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Serialize(error) => Some(error),
            _ => None,
        }
    }
}

impl From<std::io::Error> for StoreError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<serde_json::Error> for StoreError {
    fn from(error: serde_json::Error) -> Self {
        Self::Serialize(error)
    }
}

impl From<MigrateError> for StoreError {
    fn from(error: MigrateError) -> Self {
        match error {
            MigrateError::UnsupportedVersion { found } => Self::UnsupportedVersion { found },
            MigrateError::Failed { reason } => Self::MigrationFailed { reason },
        }
    }
}

#[derive(Debug)]
pub enum UpdateError<E> {
    Store(StoreError),
    Apply(E),
}

impl<E: std::fmt::Display> std::fmt::Display for UpdateError<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Store(error) => write!(f, "{error}"),
            Self::Apply(error) => write!(f, "{error}"),
        }
    }
}

impl<E: std::error::Error + 'static> std::error::Error for UpdateError<E> {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Store(error) => Some(error),
            Self::Apply(error) => Some(error),
        }
    }
}

impl<E> From<StoreError> for UpdateError<E> {
    fn from(error: StoreError) -> Self {
        Self::Store(error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migration_errors_map_onto_the_store_error() {
        assert!(matches!(
            StoreError::from(MigrateError::UnsupportedVersion { found: 3 }),
            StoreError::UnsupportedVersion { found: 3 }
        ));
        assert!(matches!(
            StoreError::from(MigrateError::Failed {
                reason: "bad rule".to_string(),
            }),
            StoreError::MigrationFailed { reason } if reason == "bad rule"
        ));
    }
}
