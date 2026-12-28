mod agents;
#[cfg(test)]
mod catalog_tests;
pub mod hub_edits;
pub mod provider_view;
#[cfg(test)]
mod settings_coverage;
#[cfg(test)]
mod tests;
mod unread;

use anyhow::Result;
use er_core::config::{AiHubConfig, ErConfig};
use serde::Deserialize;

pub use agents::{agents_path, load_agents_from, save_agents_to, AgentsConfig};
pub use hub_edits::{HubEdit, ModelUpsert, ProviderUpsert};
pub use provider_view::{
    config_hub_view, map_ai_providers, AiModelInfo, AiProviderInfo, ConfigHubView,
};

#[derive(Deserialize)]
struct AiHubCatalogFile {
    ai_hub: AiHubConfig,
}

pub fn ai_hub_catalog() -> AiHubConfig {
    toml::from_str::<AiHubCatalogFile>(include_str!("ai_hub_catalog.toml"))
        .map(|f| f.ai_hub)
        .unwrap_or_default()
}

pub fn supplement_ai_hub(hub: &mut AiHubConfig) {
    er_core::config::supplement_ai_hub(hub, &ai_hub_catalog());
}

pub fn remove_ai_provider(hub: &mut AiHubConfig, id: &str) {
    er_core::config::remove_ai_provider(hub, id, &ai_hub_catalog());
}

pub fn remove_ai_model(
    hub: &mut AiHubConfig,
    provider_id: &str,
    model_id: &str,
) -> Result<(), String> {
    er_core::config::remove_ai_model(hub, provider_id, model_id, &ai_hub_catalog())
}

pub fn persisted_config(config: &ErConfig) -> ErConfig {
    er_core::config::persisted_config(config, &ai_hub_catalog())
}

pub use er_store::config_home::{global_config_dir, managed_config_path};

#[cfg(test)]
pub(crate) use er_store::config_home::with_managed_config_path;

pub const CONFIG_LOAD_BANNER: &str =
    "config.toml failed to load; saving is disabled until it is reloaded";

static FAILED_CONFIG_LOADS: std::sync::OnceLock<
    std::sync::Mutex<std::collections::HashSet<std::path::PathBuf>>,
> = std::sync::OnceLock::new();

fn failed_config_loads() -> &'static std::sync::Mutex<std::collections::HashSet<std::path::PathBuf>>
{
    FAILED_CONFIG_LOADS.get_or_init(|| std::sync::Mutex::new(std::collections::HashSet::new()))
}

fn record_config_load_failure(path: &std::path::Path) {
    if let Ok(mut failed) = failed_config_loads().lock() {
        failed.insert(path.to_path_buf());
    }
}

fn clear_config_load_failure(path: &std::path::Path) {
    if let Ok(mut failed) = failed_config_loads().lock() {
        failed.remove(path);
    }
}

fn config_load_failed(path: &std::path::Path) -> bool {
    failed_config_loads()
        .lock()
        .map(|failed| failed.contains(path))
        .unwrap_or(false)
}

pub fn config_pair_load_failed(config_path: &std::path::Path) -> bool {
    config_load_failed(config_path) || agents::agents_load_failed(&agents_path(config_path))
}

pub fn config_pair_load_banner(config_path: &std::path::Path) -> Option<String> {
    let agents = agents_path(config_path);
    let failed = if config_load_failed(config_path) {
        config_path
    } else if agents::agents_load_failed(&agents) {
        agents.as_path()
    } else {
        return None;
    };
    Some(load_banner(failed))
}

fn load_banner(path: &std::path::Path) -> String {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("config.toml");
    format!("{name} failed to load; saving is disabled until it is reloaded")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigLoadError {
    path: std::path::PathBuf,
    message: String,
    backup: Option<std::path::PathBuf>,
    backup_error: Option<String>,
}

impl std::fmt::Display for ConfigLoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{} could not be loaded: {}. Saving is disabled until the file is fixed or removed and the config is reloaded (reopen Settings or restart).",
            self.path.display(),
            self.message
        )?;
        if let Some(backup) = &self.backup {
            write!(f, " A copy was saved to {}.", backup.display())?;
        }
        if let Some(error) = &self.backup_error {
            write!(f, " The backup copy failed: {error}.")?;
        }
        Ok(())
    }
}

impl std::error::Error for ConfigLoadError {}

impl ConfigLoadError {
    pub fn banner(&self) -> String {
        load_banner(&self.path)
    }
}

enum ConfigReadError {
    Read(std::io::Error),
    Parse(toml::de::Error),
}

impl std::fmt::Display for ConfigReadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Read(error) => write!(f, "{error}"),
            Self::Parse(error) => write!(f, "{error}"),
        }
    }
}

fn read_config_table(path: &std::path::Path) -> Result<toml::Table, ConfigReadError> {
    let content = er_store::config_home::read_text(path).map_err(ConfigReadError::Read)?;
    content
        .parse::<toml::Table>()
        .map_err(ConfigReadError::Parse)
}

fn parse_config_from_path(path: &std::path::Path) -> Result<ErConfig, ConfigReadError> {
    let table = read_config_table(path)?;
    toml::Value::Table(table)
        .try_into::<ErConfig>()
        .map_err(ConfigReadError::Parse)
}

fn parse_config_document(
    path: &std::path::Path,
) -> Result<(toml::Table, ErConfig), ConfigReadError> {
    let table = read_config_table(path)?;
    let config = toml::Value::Table(table.clone())
        .try_into::<ErConfig>()
        .map_err(ConfigReadError::Parse)?;
    Ok((table, config))
}

fn load_pair(
    path: &std::path::Path,
    adopt: bool,
) -> (ErConfig, Option<ConfigLoadError>, Option<String>) {
    let (table, mut config) = match parse_config_document(path) {
        Ok(pair) => {
            if adopt {
                clear_config_load_failure(path);
            }
            pair
        }
        Err(ConfigReadError::Read(error)) if error.kind() == std::io::ErrorKind::NotFound => {
            if adopt {
                clear_config_load_failure(path);
            }
            (toml::Table::new(), ErConfig::default())
        }
        Err(error) => {
            record_config_load_failure(path);
            let (backup, backup_error) = er_store::config_home::backup_copy(path, "invalid");
            return (
                ErConfig::default(),
                Some(ConfigLoadError {
                    path: path.to_path_buf(),
                    message: error.to_string(),
                    backup,
                    backup_error,
                }),
                None,
            );
        }
    };
    let notice = unread::unread_notice(path, &table);
    let error = agents::reconcile_on_load(path, table, &mut config, adopt);
    supplement_ai_hub(&mut config.ai_hub);
    (config, error, notice)
}

pub fn load_config_from(path: &std::path::Path) -> (ErConfig, Option<ConfigLoadError>) {
    let (config, error, _) = load_pair(path, false);
    (config, error)
}

pub fn adopt_config_from(path: &std::path::Path) -> (ErConfig, Option<ConfigLoadError>) {
    let (config, error, _) = load_pair(path, true);
    (config, error)
}

pub fn adopt_config_noting(
    path: &std::path::Path,
) -> (ErConfig, Option<ConfigLoadError>, Option<String>) {
    load_pair(path, true)
}

pub fn load_global_config() -> ErConfig {
    let (config, _error) = load_config_from(&managed_config_path());
    config
}

pub fn load_global_config_checked() -> (ErConfig, Option<ConfigLoadError>) {
    adopt_config_from(&managed_config_path())
}

pub fn save_config(config: &ErConfig) -> Result<()> {
    save_config_pair_to(&managed_config_path(), config)
}

pub fn save_config_pair_to(config_path: &std::path::Path, config: &ErConfig) -> Result<()> {
    ensure_config_saveable(config_path)?;
    agents::save_agents_to(&agents::agents_path(config_path), config)?;
    save_config_to(config_path, config)
}

fn ensure_config_saveable(path: &std::path::Path) -> Result<()> {
    if config_load_failed(path) {
        anyhow::bail!(
            "Refusing to save: {} failed to load earlier in this session. Fix or remove the file, then reopen Settings or restart to reload it.",
            path.display()
        );
    }
    match parse_config_from_path(path) {
        Ok(_) => Ok(()),
        Err(ConfigReadError::Read(error)) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => {
            record_config_load_failure(path);
            anyhow::bail!(
                "Refusing to save: {} could not be loaded: {error}. Fix or remove the file, then reopen Settings or restart to reload it.",
                path.display()
            );
        }
    }
}

#[cfg(test)]
fn config_toml_string(config: &ErConfig) -> Result<String> {
    config_toml_string_over(config, None)
}

fn config_toml_string_over(config: &ErConfig, on_disk: Option<toml::Table>) -> Result<String> {
    let mut value = toml::Value::try_from(persisted_config(config))?;
    if let Some(table) = value.as_table_mut() {
        table.remove("agent");
        table.remove("ai_hub");
        if let Some(mut on_disk) = on_disk {
            on_disk.remove("agent");
            on_disk.remove("ai_hub");
            for (name, raw) in [
                (
                    "people_needed",
                    unchanged_section(&config.people_needed, &mut on_disk, "people_needed"),
                ),
                (
                    "risk",
                    unchanged_section(&config.risk, &mut on_disk, "risk"),
                ),
                (
                    "user_risk",
                    unchanged_section(&config.user_risk, &mut on_disk, "user_risk"),
                ),
            ] {
                if let Some(raw) = raw {
                    table.insert(name.to_string(), raw);
                }
            }
            keep_unknown_keys(table, &on_disk);
        }
    }
    Ok(toml::to_string_pretty(&value)?)
}

// ADR 0005
fn keep_unknown_keys(saved: &mut toml::Table, on_disk: &toml::Table) {
    let (Some(meaning), Some(known)) = (as_loaded(saved), as_loaded(on_disk)) else {
        return;
    };
    let mut unknown = Vec::new();
    collect_unknown(on_disk, &known, &mut Vec::new(), &mut unknown);
    for (path, raw) in unknown {
        let mut kept = saved.clone();
        if insert_missing(&mut kept, &path, raw) && as_loaded(&kept).as_ref() == Some(&meaning) {
            *saved = kept;
        }
    }
}

fn as_loaded(table: &toml::Table) -> Option<toml::Table> {
    let config: ErConfig = table.clone().try_into().ok()?;
    toml::Table::try_from(config).ok()
}

fn collect_unknown(
    on_disk: &toml::Table,
    known: &toml::Table,
    path: &mut Vec<String>,
    unknown: &mut Vec<(Vec<String>, toml::Value)>,
) {
    for (key, raw) in on_disk {
        path.push(key.clone());
        match (raw, known.get(key)) {
            (toml::Value::Table(raw), Some(toml::Value::Table(known))) => {
                collect_unknown(raw, known, path, unknown);
            }
            (_, Some(_)) => {}
            (_, None) => unknown.push((path.clone(), raw.clone())),
        }
        path.pop();
    }
}

fn insert_missing(table: &mut toml::Table, path: &[String], raw: toml::Value) -> bool {
    match path {
        [key] if !table.contains_key(key) => {
            table.insert(key.clone(), raw);
            true
        }
        [section, rest @ ..] if !rest.is_empty() => table
            .get_mut(section)
            .and_then(toml::Value::as_table_mut)
            .is_some_and(|inner| insert_missing(inner, rest, raw)),
        _ => false,
    }
}

fn unchanged_section<T>(current: &T, on_disk: &mut toml::Table, key: &str) -> Option<toml::Value>
where
    T: serde::Serialize + serde::de::DeserializeOwned,
{
    let raw = on_disk.remove(key)?;
    let parsed = raw.clone().try_into::<T>().ok()?;
    let parsed = toml::Value::try_from(&parsed).ok()?;
    (parsed == toml::Value::try_from(current).ok()?).then_some(raw)
}

pub fn save_config_to(path: &std::path::Path, config: &ErConfig) -> Result<()> {
    ensure_config_saveable(path)?;
    let on_disk = read_config_table(path).ok();
    let content = config_toml_string_over(config, on_disk)?;
    er_store::config_home::write_durable(path, content.as_bytes())?;
    Ok(())
}

pub fn ensure_review_inputs_from_config(
    er_dir: &str,
    raw: &str,
    repo_key: &str,
    review_md: Option<&str>,
) -> Result<String, String> {
    let config = load_global_config();
    let rules = er_core::change_facts::OwnedRepoRules::from_config(
        &config,
        repo_key,
        er_store::kinds::risk_rules::load_risk_rules_table(repo_key),
    );
    er_store::kinds::prepared_inputs::ensure_review_inputs(er_dir, raw, rules.as_rules(), review_md)
}
