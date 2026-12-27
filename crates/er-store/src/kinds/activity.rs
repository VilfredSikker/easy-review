use er_core::activity::{ActivityEntry, ActivityError, ActivityJournal, ReadTally};
use er_core::agent_text;
use er_core::slug::{repo_name, repo_storage_slug};

use crate::{
    Artifact, ArtifactKey, ArtifactStore, Loaded, Scope, ScopeGuard, Slug, StoreError, Unreadable,
    DEFAULT_LOCK_TIMEOUT,
};

#[derive(Debug, Clone, PartialEq)]
pub enum JournalDamage {
    ForeignRepo { repo: String, stored: String },
    Unreadable(Unreadable),
}

#[derive(Debug)]
pub enum JournalError {
    Store(StoreError),
    JournalDamaged(JournalDamage),
    Invalid(ActivityError),
    NotDamaged,
}

impl std::fmt::Display for JournalDamage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let file = ActivityJournal::FILE;
        match self {
            Self::ForeignRepo { repo, stored } => write!(
                f,
                "{file} for {repo} holds repo {}; nothing is read from it or written over it",
                agent_text::shown(stored)
            ),
            Self::Unreadable(Unreadable::NewerVersion { found }) => write!(
                f,
                "{file} is version {found}, newer than this build reads ({})",
                ActivityJournal::VERSION
            ),
            Self::Unreadable(Unreadable::Malformed(reason)) => {
                write!(f, "{file} is damaged ({reason})")
            }
            Self::Unreadable(Unreadable::TooLarge { bytes }) => {
                write!(f, "{file} is {bytes} bytes, over the store's limit")
            }
            Self::Unreadable(Unreadable::WrongKind { found }) => write!(
                f,
                "{file} holds kind {}, not {}",
                agent_text::shown(found),
                ActivityJournal::KIND
            ),
            Self::Unreadable(Unreadable::UnknownVersion { found }) => write!(
                f,
                "{file} is version {found}, which this build does not know"
            ),
        }
    }
}

impl std::fmt::Display for JournalError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let file = ActivityJournal::FILE;
        match self {
            Self::Store(error) => write!(f, "{file}: {error}"),
            Self::JournalDamaged(damage) => write!(
                f,
                "{damage}; no entry is written to it until a new journal is started"
            ),
            Self::Invalid(error) => write!(f, "{file}: {error}"),
            Self::NotDamaged => write!(
                f,
                "{file} can be read, so it is kept; a new journal is started only over a damaged one"
            ),
        }
    }
}

impl std::error::Error for JournalError {}

impl From<StoreError> for JournalError {
    fn from(error: StoreError) -> Self {
        Self::Store(error)
    }
}

type Result<T> = std::result::Result<T, JournalError>;

pub fn journal_key(
    owner: &str,
    repo: &str,
) -> std::result::Result<ArtifactKey<ActivityJournal>, StoreError> {
    let slug = Slug::new(&repo_storage_slug(owner, repo))?;
    ArtifactKey::<ActivityJournal>::new(Scope::Repo { repo: slug }, ())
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
    loaded: Loaded<ActivityJournal>,
) -> Result<Option<ActivityJournal>> {
    let damaged = |damage| Err(JournalError::JournalDamaged(damage));
    match loaded {
        Loaded::Absent => Ok(None),
        Loaded::Unreadable(reason) => damaged(JournalDamage::Unreadable(reason)),
        Loaded::Found(stored) if !repo_matches(owner, repo, &stored.value.repo) => {
            damaged(JournalDamage::ForeignRepo {
                repo: repo_name(owner, repo),
                stored: stored.value.repo,
            })
        }
        Loaded::Found(stored) => match stored.value.check() {
            Ok(()) => Ok(Some(stored.value)),
            Err(error) => damaged(JournalDamage::Unreadable(Unreadable::Malformed(
                error.to_string(),
            ))),
        },
    }
}

pub fn read_journal(
    owner: &str,
    repo: &str,
    store: &ArtifactStore,
) -> Result<Option<ActivityJournal>> {
    strict(owner, repo, store.read(&journal_key(owner, repo)?)?)
}

pub fn load_journal(owner: &str, repo: &str, store: &ArtifactStore) -> Option<ActivityJournal> {
    let key = journal_key(owner, repo).ok()?;
    match store.read(&key).ok()? {
        Loaded::Found(stored) if repo_matches(owner, repo, &stored.value.repo) => {
            Some(stored.value)
        }
        _ => None,
    }
}

pub fn append_journal_locked(
    store: &ArtifactStore,
    guard: &ScopeGuard,
    owner: &str,
    repo: &str,
    entry: ActivityEntry,
) -> Result<String> {
    let key = journal_key(owner, repo)?;
    let mut journal = strict(owner, repo, store.read(&key)?)?
        .unwrap_or_else(|| ActivityJournal::empty(repo_name(owner, repo)));
    let id = journal.append(entry).map_err(JournalError::Invalid)?;
    store.write_durable_locked(guard, &key, &journal)?;
    Ok(id)
}

pub fn record_reads_locked(
    store: &ArtifactStore,
    guard: &ScopeGuard,
    owner: &str,
    repo: &str,
    tally: ReadTally,
) -> Result<()> {
    let key = journal_key(owner, repo)?;
    let mut journal = strict(owner, repo, store.read(&key)?)?
        .unwrap_or_else(|| ActivityJournal::empty(repo_name(owner, repo)));
    journal.record_reads(tally).map_err(JournalError::Invalid)?;
    store.write_durable_locked(guard, &key, &journal)?;
    Ok(())
}

pub fn start_new_journal(owner: &str, repo: &str, store: &ArtifactStore) -> Result<()> {
    let key = journal_key(owner, repo)?;
    let guard = store.lock_scope(key.scope(), DEFAULT_LOCK_TIMEOUT)?;
    match strict(owner, repo, store.read(&key)?) {
        Err(JournalError::JournalDamaged(_)) => {}
        Err(error) => return Err(error),
        Ok(_) => return Err(JournalError::NotDamaged),
    }
    store.write_durable_locked(
        &guard,
        &key,
        &ActivityJournal::empty(repo_name(owner, repo)),
    )?;
    Ok(())
}

#[cfg(test)]
mod tests;
