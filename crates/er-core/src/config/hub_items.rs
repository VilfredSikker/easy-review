use super::settings::{SettingsScope, THEME_OPTIONS};
use super::shell_args::split_shell_args;
use super::{effort_levels_for_hub_model, normalize_effort, ErConfig, AUTO_EFFORT};

#[derive(Clone)]
pub enum ConfigItem {
    SectionHeader(String),
    BoolToggle {
        key: &'static str,
        label: String,
        description: String,
        get: fn(&ErConfig) -> bool,
        set: fn(&mut ErConfig, bool),
    },
    StringCycle {
        key: &'static str,
        label: String,
        description: String,
        options: &'static [&'static str],
        get: fn(&ErConfig) -> String,
        set: fn(&mut ErConfig, String),
    },
    DynamicStringCycle {
        part: AiSelectionPart,
        label: String,
        description: String,
        options: fn(&ErConfig) -> Vec<String>,
        get: fn(&ErConfig) -> String,
        set: fn(&mut ErConfig, String),
    },
    StringEdit {
        key: &'static str,
        label: String,
        description: String,
        placeholder: String,
        get: fn(&ErConfig) -> String,
        set: fn(&mut ErConfig, String),
    },
    NumberEdit {
        key: &'static str,
        label: String,
        description: String,
        min: u8,
        max: u8,
        get: fn(&ErConfig) -> u8,
        set: fn(&mut ErConfig, u8),
    },
    ListEntry {
        key: &'static str,
        label: String,
        index: usize,
    },
    ListAdd {
        key: &'static str,
        label: String,
        section: String,
    },
    Action {
        label: String,
        description: String,
        action_id: &'static str,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AiSelectionPart {
    Provider,
    Model,
    Effort,
}

impl std::fmt::Debug for ConfigItem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::SectionHeader(s) => write!(f, "SectionHeader({:?})", s),
            Self::BoolToggle { label, .. } => write!(f, "BoolToggle({:?})", label),
            Self::StringCycle { label, .. } => write!(f, "StringCycle({:?})", label),
            Self::DynamicStringCycle { label, .. } => {
                write!(f, "DynamicStringCycle({:?})", label)
            }
            Self::StringEdit { label, .. } => write!(f, "StringEdit({:?})", label),
            Self::NumberEdit { label, .. } => write!(f, "NumberEdit({:?})", label),
            Self::ListEntry { label, index, .. } => {
                write!(f, "ListEntry({:?}, {})", label, index)
            }
            Self::ListAdd { label, section, .. } => {
                write!(f, "ListAdd({:?}, {:?})", label, section)
            }
            Self::Action { label, .. } => write!(f, "Action({:?})", label),
        }
    }
}

pub fn config_hub_items_for_scope(config: &ErConfig, scope: SettingsScope) -> Vec<ConfigItem> {
    match scope {
        SettingsScope::General => general_config_hub_items(config),
        SettingsScope::App => Vec::new(),
        SettingsScope::Terminal => terminal_config_hub_items(config),
    }
}

pub fn config_hub_items(config: &ErConfig) -> Vec<ConfigItem> {
    let mut items = config_hub_items_for_scope(config, SettingsScope::General);
    items.extend(config_hub_items_for_scope(config, SettingsScope::Terminal));
    items
}

fn general_config_hub_items(config: &ErConfig) -> Vec<ConfigItem> {
    let mut items: Vec<ConfigItem> = vec![
        ConfigItem::SectionHeader("Commands".into()),
        ConfigItem::StringEdit {
            label: "Test".into(),
            key: "commands.test",
            description: "Run tests".into(),
            placeholder: "e.g. cargo test".into(),
            get: |c| c.commands.test.clone().unwrap_or_default(),
            set: |c, v| c.commands.test = if v.is_empty() { None } else { Some(v) },
        },
        ConfigItem::StringEdit {
            label: "Lint".into(),
            key: "commands.lint",
            description: "Run linter".into(),
            placeholder: "e.g. cargo clippy".into(),
            get: |c| c.commands.lint.clone().unwrap_or_default(),
            set: |c, v| c.commands.lint = if v.is_empty() { None } else { Some(v) },
        },
        ConfigItem::StringEdit {
            label: "Typecheck".into(),
            key: "commands.typecheck",
            description: "Run type checker".into(),
            placeholder: "e.g. tsc --noEmit".into(),
            get: |c| c.commands.typecheck.clone().unwrap_or_default(),
            set: |c, v| c.commands.typecheck = if v.is_empty() { None } else { Some(v) },
        },
        ConfigItem::StringEdit {
            label: "Security".into(),
            key: "commands.security",
            description: "Run security scan".into(),
            placeholder: "e.g. cargo audit".into(),
            get: |c| c.commands.security.clone().unwrap_or_default(),
            set: |c, v| c.commands.security = if v.is_empty() { None } else { Some(v) },
        },
        ConfigItem::BoolToggle {
            label: "Push summary to PR body".into(),
            key: "summary.push_to_pr",
            description: "Auto-push summary to GitHub PR".into(),
            get: |c| c.summary.push_to_pr,
            set: |c, v| c.summary.push_to_pr = v,
        },
        ConfigItem::SectionHeader("Agent".into()),
        ConfigItem::StringEdit {
            label: "Command".into(),
            key: "agent.command",
            description: "Agent executable".into(),
            placeholder: "e.g. claude".into(),
            get: |c| c.agent.command.clone(),
            set: |c, v| {
                if !v.is_empty() {
                    c.agent.command = v;
                }
            },
        },
        ConfigItem::StringEdit {
            label: "Args".into(),
            key: "agent.args",
            description: "Agent arguments (space-separated)".into(),
            placeholder: "e.g. --print -p {prompt}".into(),
            get: |c| c.agent.args.join(" "),
            set: |c, v| c.agent.args = split_shell_args(&v),
        },
        ConfigItem::SectionHeader("AI Hub".into()),
        ConfigItem::DynamicStringCycle {
            label: "Provider".into(),
            part: AiSelectionPart::Provider,
            description: "Global AI Hub provider".into(),
            options: hub_provider_options,
            get: hub_provider_value,
            set: set_hub_provider,
        },
        ConfigItem::DynamicStringCycle {
            label: "Model".into(),
            part: AiSelectionPart::Model,
            description: "Model for the selected provider".into(),
            options: hub_model_options,
            get: hub_model_value,
            set: set_hub_model,
        },
        ConfigItem::DynamicStringCycle {
            label: "Effort / reasoning".into(),
            part: AiSelectionPart::Effort,
            description: "Auto uses the provider default".into(),
            options: hub_effort_options,
            get: hub_effort_value,
            set: set_hub_effort,
        },
        ConfigItem::BoolToggle {
            label: "Model discovery".into(),
            key: "features.model_discovery",
            description: "List models from provider CLIs".into(),
            get: |c| c.features.model_discovery,
            set: |c, v| c.features.model_discovery = v,
        },
        ConfigItem::SectionHeader("Watched Paths".into()),
        ConfigItem::StringCycle {
            label: "Diff mode".into(),
            key: "watched.diff_mode",
            description: "How to diff watched files".into(),
            options: &["content", "snapshot"],
            get: |c| c.watched.diff_mode.clone(),
            set: |c, v| c.watched.diff_mode = v,
        },
    ];

    for (i, path) in config.watched.paths.iter().enumerate() {
        items.push(ConfigItem::ListEntry {
            key: "watched.paths.remove",
            label: path.clone(),
            index: i,
        });
    }

    items.push(ConfigItem::ListAdd {
        key: "watched.paths.add",
        label: "Add pattern...".into(),
        section: "watched".into(),
    });

    items
}

fn hub_provider_options(config: &ErConfig) -> Vec<String> {
    config.ai_hub.provider_ids()
}

fn hub_provider_value(config: &ErConfig) -> String {
    config
        .ai_hub
        .resolve_default_selection(&config.agent)
        .provider_id
        .unwrap_or_else(|| "Auto".into())
}

fn hub_model_options(config: &ErConfig) -> Vec<String> {
    let selection = config.ai_hub.resolve_default_selection(&config.agent);
    let Some(provider_id) = selection.provider_id else {
        return vec!["Auto".into()];
    };
    let Some(provider) = config.ai_hub.providers.get(&provider_id) else {
        return vec!["Auto".into()];
    };
    provider
        .models
        .iter()
        .map(|model| model.id.clone())
        .collect()
}

fn hub_model_value(config: &ErConfig) -> String {
    config
        .ai_hub
        .resolve_default_selection(&config.agent)
        .model_id
        .unwrap_or_else(|| "Auto".into())
}

fn hub_effort_options(config: &ErConfig) -> Vec<String> {
    let selection = config.ai_hub.resolve_default_selection(&config.agent);
    let mut options = vec![AUTO_EFFORT.into()];
    options.extend(
        effort_levels_for_hub_model(
            &config.ai_hub,
            selection.provider_id.as_deref(),
            selection.model_id.as_deref(),
        )
        .iter()
        .cloned(),
    );
    options
}

fn hub_effort_value(config: &ErConfig) -> String {
    config
        .ai_hub
        .resolve_default_selection(&config.agent)
        .effort
        .unwrap_or_else(|| AUTO_EFFORT.into())
}

fn set_hub_provider(config: &mut ErConfig, provider: String) {
    let agent = config.agent.clone();
    let _ = config.ai_hub.set_default_selection(&provider, None, &agent);
}

fn set_hub_model(config: &mut ErConfig, model: String) {
    let Some(provider) = config
        .ai_hub
        .resolve_default_selection(&config.agent)
        .provider_id
    else {
        return;
    };
    let agent = config.agent.clone();
    let _ = config
        .ai_hub
        .set_default_selection(&provider, Some(&model), &agent);
}

fn set_hub_effort(config: &mut ErConfig, effort: String) {
    let selection = config.ai_hub.resolve_default_selection(&config.agent);
    config.ai_hub.default_effort = normalize_effort(
        &config.ai_hub,
        selection.provider_id.as_deref(),
        selection.model_id.as_deref(),
        Some(&effort),
    );
}

fn terminal_config_hub_items(_config: &ErConfig) -> Vec<ConfigItem> {
    vec![
        ConfigItem::SectionHeader("Views".into()),
        ConfigItem::BoolToggle {
            label: "Branch diff (1)".into(),
            key: "features.view_branch",
            description: "Show branch diff mode".into(),
            get: |c| c.features.view_branch,
            set: |c, v| c.features.view_branch = v,
        },
        ConfigItem::BoolToggle {
            label: "Unstaged changes (2)".into(),
            key: "features.view_unstaged",
            description: "Show unstaged changes mode".into(),
            get: |c| c.features.view_unstaged,
            set: |c, v| c.features.view_unstaged = v,
        },
        ConfigItem::BoolToggle {
            label: "Staged changes (3)".into(),
            key: "features.view_staged",
            description: "Show staged changes mode".into(),
            get: |c| c.features.view_staged,
            set: |c, v| c.features.view_staged = v,
        },
        ConfigItem::BoolToggle {
            label: "History (4)".into(),
            key: "features.view_history",
            description: "Show commit history mode".into(),
            get: |c| c.features.view_history,
            set: |c, v| c.features.view_history = v,
        },
        ConfigItem::BoolToggle {
            label: "Conflicts (5)".into(),
            key: "features.view_conflicts",
            description: "Show merge conflicts mode".into(),
            get: |c| c.features.view_conflicts,
            set: |c, v| c.features.view_conflicts = v,
        },
        ConfigItem::BoolToggle {
            label: "Hidden files (6)".into(),
            key: "features.view_hidden",
            description: "Show hidden files mode".into(),
            get: |c| c.features.view_hidden,
            set: |c, v| c.features.view_hidden = v,
        },
        ConfigItem::BoolToggle {
            label: "Tour".into(),
            key: "features.view_tour",
            description: "Show AI guided tour mode (when a tour exists)".into(),
            get: |c| c.features.view_tour,
            set: |c, v| c.features.view_tour = v,
        },
        ConfigItem::SectionHeader("Display".into()),
        ConfigItem::StringCycle {
            label: "Theme".into(),
            key: "display.theme",
            description: "Color theme".into(),
            options: THEME_OPTIONS,
            get: |c| c.display.theme.clone(),
            set: |c, v| c.display.theme = v,
        },
        ConfigItem::BoolToggle {
            label: "Line numbers".into(),
            key: "display.line_numbers",
            description: "Show line numbers in diff".into(),
            get: |c| c.display.line_numbers,
            set: |c, v| c.display.line_numbers = v,
        },
        ConfigItem::BoolToggle {
            label: "Wrap lines".into(),
            key: "display.wrap_lines",
            description: "Wrap long lines".into(),
            get: |c| c.display.wrap_lines,
            set: |c, v| c.display.wrap_lines = v,
        },
        ConfigItem::BoolToggle {
            label: "Split diff".into(),
            key: "display.split_diff",
            description: "Side-by-side diff view".into(),
            get: |c| c.display.split_diff,
            set: |c, v| c.display.split_diff = v,
        },
        ConfigItem::BoolToggle {
            label: "Auto-expand context".into(),
            key: "display.auto_context",
            description: "Pick unified context per file (small → more, big → less)".into(),
            get: |c| c.display.auto_context_threshold > 0,
            set: |c, v| c.display.auto_context_threshold = if v { 1 } else { 0 },
        },
        ConfigItem::NumberEdit {
            label: "Tab width".into(),
            key: "display.tab_width",
            description: "Spaces per tab stop".into(),
            min: 1,
            max: 16,
            get: |c| c.display.tab_width,
            set: |c, v| c.display.tab_width = v,
        },
        ConfigItem::SectionHeader("Key Hints".into()),
        ConfigItem::BoolToggle {
            label: "Navigation hints".into(),
            key: "hints.navigation",
            description: "Show j/k, n/N, ␣, / hints".into(),
            get: |c| c.hints.navigation,
            set: |c, v| c.hints.navigation = v,
        },
        ConfigItem::BoolToggle {
            label: "Staging hints".into(),
            key: "hints.staging",
            description: "Show s, c commit hints".into(),
            get: |c| c.hints.staging,
            set: |c, v| c.hints.staging = v,
        },
        ConfigItem::BoolToggle {
            label: "Comment hints".into(),
            key: "hints.comments",
            description: "Show r, d comment action hints".into(),
            get: |c| c.hints.comments,
            set: |c, v| c.hints.comments = v,
        },
        ConfigItem::BoolToggle {
            label: "Verbose hints".into(),
            key: "hints.verbose",
            description: "Show all key hints (resize, filters, etc)".into(),
            get: |c| c.hints.verbose,
            set: |c, v| c.hints.verbose = v,
        },
        ConfigItem::SectionHeader("AI".into()),
        ConfigItem::Action {
            label: "Copy review.json".into(),
            description: "Copy review.json to clipboard".into(),
            action_id: "copy_review_json",
        },
        ConfigItem::Action {
            label: "Copy questions.json".into(),
            description: "Copy questions.json to clipboard".into(),
            action_id: "copy_questions_json",
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_hub_items_returns_expected_sections_and_count() {
        let config = ErConfig::default();
        let items = config_hub_items(&config);
        let toggleable: Vec<_> = items
            .iter()
            .filter(|i| !matches!(i, ConfigItem::SectionHeader(_)))
            .collect();
        assert!(
            toggleable.len() >= 18,
            "Expected at least 18 interactive items, got {}",
            toggleable.len()
        );
        assert!(
            items.len() >= 22,
            "Expected at least 22 total items (with headers), got {}",
            items.len()
        );
        assert!(items.iter().any(|i| matches!(
            i,
            ConfigItem::StringEdit { label, .. } if label == "Test"
        )));
        assert!(items.iter().any(|i| matches!(
            i,
            ConfigItem::SectionHeader(title) if title == "Views"
        )));
    }

    #[test]
    fn config_hub_items_section_headers_present_in_correct_order() {
        let config = ErConfig::default();
        let items = config_hub_items(&config);
        let headers: Vec<&str> = items
            .iter()
            .filter_map(|i| match i {
                ConfigItem::SectionHeader(title) => Some(title.as_str()),
                _ => None,
            })
            .collect();
        assert!(headers.contains(&"Views"));
        assert!(headers.contains(&"Display"));
        assert!(headers.contains(&"Key Hints"));
        assert!(headers.contains(&"Commands"));
        assert!(headers.contains(&"Agent"));
        assert!(headers.contains(&"Watched Paths"));
        let views_pos = headers.iter().position(|h| *h == "Views").unwrap();
        let display_pos = headers.iter().position(|h| *h == "Display").unwrap();
        assert!(views_pos < display_pos);
    }

    #[test]
    fn config_hub_items_bool_toggle_get_set_round_trip() {
        let mut config = ErConfig::default();
        let items = config_hub_items_for_scope(&config, SettingsScope::Terminal);

        let branch_toggle = items.iter().find(|i| match i {
            ConfigItem::BoolToggle { label, .. } => label.contains("Branch"),
            _ => false,
        });
        if let Some(ConfigItem::BoolToggle { get, set, .. }) = branch_toggle {
            assert!(get(&config));
            set(&mut config, false);
            assert!(!config.features.view_branch);
            assert!(!get(&config));
        } else {
            panic!("Branch diff toggle not found");
        }
    }

    #[test]
    fn config_hub_items_per_scope_partition() {
        let config = ErConfig::default();
        let general = config_hub_items_for_scope(&config, SettingsScope::General);
        let app = config_hub_items_for_scope(&config, SettingsScope::App);
        let terminal = config_hub_items_for_scope(&config, SettingsScope::Terminal);

        assert!(!general.iter().any(|i| matches!(
            i,
            ConfigItem::BoolToggle { label, .. } if label.contains("Branch")
        )));
        assert!(general.iter().any(|i| matches!(
            i,
            ConfigItem::BoolToggle { label, .. } if label == "Model discovery"
        )));
        assert!(!terminal.iter().any(|i| matches!(
            i,
            ConfigItem::BoolToggle { label, .. } if label == "Model discovery"
        )));
        assert!(terminal.iter().any(|i| matches!(
            i,
            ConfigItem::BoolToggle { label, .. } if label.contains("Branch")
        )));
        assert!(!terminal.is_empty());
        assert!(app.is_empty());
        assert!(terminal.iter().any(|i| matches!(
            i,
            ConfigItem::StringCycle { label, .. } if label == "Theme"
        )));
    }

    #[test]
    fn config_hub_items_string_cycle_get_set_round_trip() {
        let mut config = ErConfig::default();
        let items = config_hub_items_for_scope(&config, SettingsScope::Terminal);

        let theme_cycle = items.iter().find(|i| match i {
            ConfigItem::StringCycle { label, .. } => label == "Theme",
            _ => false,
        });
        if let Some(ConfigItem::StringCycle {
            get, set, options, ..
        }) = theme_cycle
        {
            assert_eq!(get(&config), "graphite");
            set(&mut config, options[1].to_string());
            assert_eq!(get(&config), options[1]);
        } else {
            panic!("Theme cycle not found");
        }
    }

    #[test]
    fn config_hub_items_string_edit_get_set_round_trip() {
        let mut config = ErConfig::default();
        let items = config_hub_items_for_scope(&config, SettingsScope::General);

        let cmd_edit = items.iter().find(|i| match i {
            ConfigItem::StringEdit { label, .. } => label == "Command",
            _ => false,
        });
        if let Some(ConfigItem::StringEdit { get, set, .. }) = cmd_edit {
            assert_eq!(get(&config), "claude");
            set(&mut config, "my-agent".to_string());
            assert_eq!(config.agent.command, "my-agent");
        } else {
            panic!("Agent command edit not found");
        }
    }

    #[test]
    fn config_hub_items_number_edit_get_set_round_trip() {
        let mut config = ErConfig::default();
        let items = config_hub_items_for_scope(&config, SettingsScope::Terminal);

        let tab_width = items.iter().find(|i| match i {
            ConfigItem::NumberEdit { label, .. } => label == "Tab width",
            _ => false,
        });
        if let Some(ConfigItem::NumberEdit {
            get, set, min, max, ..
        }) = tab_width
        {
            assert_eq!(get(&config), 4);
            assert_eq!(*min, 1);
            assert_eq!(*max, 16);
            set(&mut config, 8);
            assert_eq!(config.display.tab_width, 8);
        } else {
            panic!("Tab width number edit not found");
        }
    }

    #[test]
    fn config_hub_items_watched_paths_generate_list_entries() {
        let mut config = ErConfig::default();
        config.watched.paths = vec![".work/**".to_string(), "logs/*.log".to_string()];
        let items = config_hub_items_for_scope(&config, SettingsScope::General);

        let list_entries: Vec<_> = items
            .iter()
            .filter(|i| matches!(i, ConfigItem::ListEntry { .. }))
            .collect();
        assert_eq!(list_entries.len(), 2);
        if let ConfigItem::ListEntry { label, index, .. } = &list_entries[0] {
            assert_eq!(label, ".work/**");
            assert_eq!(*index, 0);
        }
        if let ConfigItem::ListEntry { label, index, .. } = &list_entries[1] {
            assert_eq!(label, "logs/*.log");
            assert_eq!(*index, 1);
        }
    }

    #[test]
    fn config_hub_items_includes_list_add_for_watched() {
        let config = ErConfig::default();
        let items = config_hub_items_for_scope(&config, SettingsScope::General);
        let has_add = items
            .iter()
            .any(|i| matches!(i, ConfigItem::ListAdd { .. }));
        assert!(has_add, "Should include a ListAdd item for watched paths");
    }
}
