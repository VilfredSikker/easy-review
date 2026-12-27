use er_core::agent_text;
use er_core::knowledge::{KnowledgeArtifact, KnowledgeError};
use er_core::slug::{repo_name, repo_storage_slug};

use crate::{
    Artifact, ArtifactKey, ArtifactStore, Loaded, Scope, ScopeGuard, Slug, StoreError, Unreadable,
    DEFAULT_LOCK_TIMEOUT,
};

#[derive(Debug)]
pub enum KnowledgeStoreError {
    Store(StoreError),
    ForeignRepo { repo: String, stored: String },
    Unreadable(Unreadable),
    Invalid(KnowledgeError),
}

impl std::fmt::Display for KnowledgeStoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let file = KnowledgeArtifact::FILE;
        match self {
            Self::Store(error) => write!(f, "{file}: {error}"),
            Self::ForeignRepo { repo, stored } => write!(
                f,
                "{file} for {repo} holds repo {}; nothing is read from it or written over it",
                agent_text::shown(stored)
            ),
            Self::Unreadable(Unreadable::NewerVersion { found }) => write!(
                f,
                "{file} is version {found}, newer than this build reads ({}); nothing is written over it",
                KnowledgeArtifact::VERSION
            ),
            Self::Unreadable(Unreadable::Malformed(reason)) => write!(
                f,
                "{file} is damaged ({reason}); nothing is written over it until it is fixed"
            ),
            Self::Unreadable(Unreadable::TooLarge { bytes }) => write!(
                f,
                "{file} is {bytes} bytes, over the store's limit; nothing is written over it"
            ),
            Self::Unreadable(Unreadable::WrongKind { found }) => write!(
                f,
                "{file} holds kind {}, not {}; nothing is written over it",
                agent_text::shown(found),
                KnowledgeArtifact::KIND
            ),
            Self::Unreadable(Unreadable::UnknownVersion { found }) => write!(
                f,
                "{file} is version {found}, which this build does not know; nothing is written over it"
            ),
            Self::Invalid(error) => write!(f, "{file}: {error}"),
        }
    }
}

impl std::error::Error for KnowledgeStoreError {}

impl From<StoreError> for KnowledgeStoreError {
    fn from(error: StoreError) -> Self {
        Self::Store(error)
    }
}

type Result<T> = std::result::Result<T, KnowledgeStoreError>;

pub fn knowledge_key(
    owner: &str,
    repo: &str,
) -> std::result::Result<ArtifactKey<KnowledgeArtifact>, StoreError> {
    let slug = Slug::new(&repo_storage_slug(owner, repo))?;
    ArtifactKey::<KnowledgeArtifact>::new(Scope::Repo { repo: slug }, ())
}

fn repo_matches(owner: &str, repo: &str, stored: &str) -> bool {
    let Some((stored_owner, stored_repo)) = stored.split_once('/') else {
        return false;
    };
    repo_name(owner, repo) == repo_name(stored_owner, stored_repo)
}

fn strict(
    owner: &str,
    repo: &str,
    loaded: Loaded<KnowledgeArtifact>,
) -> Result<Option<KnowledgeArtifact>> {
    match loaded {
        Loaded::Absent => Ok(None),
        Loaded::Unreadable(reason) => Err(KnowledgeStoreError::Unreadable(reason)),
        Loaded::Found(stored) if !repo_matches(owner, repo, &stored.value.repo) => {
            Err(KnowledgeStoreError::ForeignRepo {
                repo: repo_name(owner, repo),
                stored: stored.value.repo,
            })
        }
        Loaded::Found(stored) => match stored.value.check() {
            Ok(()) => Ok(Some(stored.value)),
            Err(error) => Err(KnowledgeStoreError::Unreadable(Unreadable::Malformed(
                error.to_string(),
            ))),
        },
    }
}

pub fn read_knowledge(
    owner: &str,
    repo: &str,
    store: &ArtifactStore,
) -> Result<Option<KnowledgeArtifact>> {
    strict(owner, repo, store.read(&knowledge_key(owner, repo)?)?)
}

pub fn load_knowledge(owner: &str, repo: &str, store: &ArtifactStore) -> Option<KnowledgeArtifact> {
    let key = knowledge_key(owner, repo).ok()?;
    match store.read(&key).ok()? {
        Loaded::Found(stored) if repo_matches(owner, repo, &stored.value.repo) => {
            Some(stored.value)
        }
        _ => None,
    }
}

pub fn write_knowledge_locked(
    store: &ArtifactStore,
    guard: &ScopeGuard,
    owner: &str,
    repo: &str,
    mut artifact: KnowledgeArtifact,
) -> Result<bool> {
    let key = knowledge_key(owner, repo)?;
    let held = strict(owner, repo, store.read(&key)?)?;
    match &held {
        Some(held) => artifact.repo.clone_from(&held.repo),
        None => artifact.repo = repo_name(owner, repo),
    }
    artifact.check().map_err(KnowledgeStoreError::Invalid)?;
    if held.as_ref() == Some(&artifact) {
        return Ok(false);
    }
    store.write_durable_locked(guard, &key, &artifact)?;
    Ok(true)
}

pub fn update_knowledge(
    owner: &str,
    repo: &str,
    store: &ArtifactStore,
    change: impl FnOnce(&mut KnowledgeArtifact) -> std::result::Result<(), KnowledgeError>,
) -> Result<bool> {
    let key = knowledge_key(owner, repo)?;
    let guard = store.lock_scope(key.scope(), DEFAULT_LOCK_TIMEOUT)?;
    let mut artifact = strict(owner, repo, store.read(&key)?)?
        .unwrap_or_else(|| KnowledgeArtifact::empty(repo_name(owner, repo)));
    change(&mut artifact).map_err(KnowledgeStoreError::Invalid)?;
    write_knowledge_locked(store, &guard, owner, repo, artifact)
}

#[cfg(test)]
mod tests;
