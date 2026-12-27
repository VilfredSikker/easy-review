//! ADR 0069

use er_protocol::{
    Ack, AppUpdate, Command, ErError, NoticeLevel, Panel, ResourceChanged, ResourceKey,
    ResourceVersion,
};
use er_service::front_end::uninstall::UninstallResult;
use er_service::SettingsReply;

use super::routed::{Effects, Routed};
use crate::state::DesktopState;

#[derive(Debug)]
pub struct Applied {
    pub ack: Ack,
    pub uninstalled: Option<UninstallResult>,
}

pub fn apply(
    desktop: &DesktopState,
    command: Command,
    effects: &Effects<'_>,
) -> Result<Applied, ErError> {
    let command = match super::tabs::apply(desktop, command, effects) {
        Routed::Applied(ack) => {
            return ack.map(|ack| Applied {
                ack,
                uninstalled: None,
            })
        }
        Routed::Other(command) => command,
    };
    let command = match super::diff::apply(desktop, command, effects) {
        Routed::Applied(ack) => {
            return ack.map(|ack| Applied {
                ack,
                uninstalled: None,
            })
        }
        Routed::Other(command) => command,
    };
    let command = match super::reviewed::apply(desktop, command) {
        Routed::Applied(ack) => {
            return ack.map(|ack| Applied {
                ack,
                uninstalled: None,
            })
        }
        Routed::Other(command) => command,
    };
    let command = match super::annotation_writes::apply(desktop, command) {
        Routed::Applied(ack) => {
            return ack.map(|ack| Applied {
                ack,
                uninstalled: None,
            })
        }
        Routed::Other(command) => command,
    };
    let command = match super::arena::apply(desktop, command) {
        Routed::Applied(ack) => {
            return ack.map(|ack| Applied {
                ack,
                uninstalled: None,
            })
        }
        Routed::Other(command) => command,
    };
    let command = match super::ai_asks::apply(desktop, command) {
        Routed::Applied(ack) => {
            return ack.map(|ack| Applied {
                ack,
                uninstalled: None,
            })
        }
        Routed::Other(command) => command,
    };
    let command = match super::setup::apply(desktop, command) {
        Routed::Applied(ack) => {
            return ack.map(|ack| Applied {
                ack,
                uninstalled: None,
            })
        }
        Routed::Other(command) => command,
    };
    let command = match super::runs::apply(desktop, command) {
        Routed::Applied(ack) => {
            return ack.map(|ack| Applied {
                ack,
                uninstalled: None,
            })
        }
        Routed::Other(command) => command,
    };
    let command = match super::flows::apply(desktop, command) {
        Routed::Applied(ack) => {
            return ack.map(|ack| Applied {
                ack,
                uninstalled: None,
            })
        }
        Routed::Other(command) => command,
    };
    let command = match super::browser_drafts::apply(desktop, command) {
        Routed::Applied(ack) => {
            return ack.map(|ack| Applied {
                ack,
                uninstalled: None,
            })
        }
        Routed::Other(command) => command,
    };
    let command = match super::browser_annotation_writes::apply(desktop, command) {
        Routed::Applied(ack) => {
            return ack.map(|ack| Applied {
                ack,
                uninstalled: None,
            })
        }
        Routed::Other(command) => command,
    };
    let command = match super::github_writes::apply(desktop, command) {
        Routed::Applied(ack) => {
            return ack.map(|ack| Applied {
                ack,
                uninstalled: None,
            })
        }
        Routed::Other(command) => command,
    };
    let command = match super::pr::apply(desktop, command) {
        Routed::Applied(ack) => {
            return ack.map(|ack| Applied {
                ack,
                uninstalled: None,
            })
        }
        Routed::Other(command) => command,
    };
    let refreshed = match &command {
        Command::RefreshAiModels {
            provider_id: Some(id),
            ..
        } => Some(id.clone()),
        _ => None,
    };
    let settings_command = match er_service::settings_command(command) {
        Ok(command) => command,
        Err(command) => return apply_elsewhere(desktop, *command, effects),
    };
    let settings = desktop.service.settings();
    let reply = settings.send_and_wait(settings_command)?;
    let mut uninstalled = None;
    match reply {
        SettingsReply::ConfigChanged { warnings, .. } => {
            for warning in warnings {
                (effects.notify)(NoticeLevel::Info, warning);
            }
        }
        SettingsReply::ModelsRefreshed { errors, .. } => {
            if errors.is_empty() {
                if let Some(id) = refreshed {
                    if let Some(count) = model_count(&settings.view(), &id) {
                        (effects.notify)(NoticeLevel::Success, count);
                    }
                }
            }
            for error in errors {
                (effects.notify)(NoticeLevel::Error, error);
            }
        }
        SettingsReply::Uninstalled(result) => uninstalled = Some(result),
        SettingsReply::RiskRulesLoaded { key, version } => {
            return Ok(Applied {
                ack: Ack {
                    changed: vec![ResourceChanged {
                        key: ResourceKey::Risk { key: key.clone() },
                        version: ResourceVersion(version),
                    }],
                    created: Some(key),
                },
                uninstalled: None,
            });
        }
        SettingsReply::AiSelectionSaved { .. } | SettingsReply::UninstallPreviewed(_) => {}
    }
    let view = settings.view();
    Ok(Applied {
        ack: Ack {
            changed: vec![
                ResourceChanged {
                    key: ResourceKey::Settings,
                    version: ResourceVersion(view.revision),
                },
                ResourceChanged {
                    key: ResourceKey::Session,
                    version: ResourceVersion(super::session::session_version(desktop, Some(&view))),
                },
            ],
            created: None,
        },
        uninstalled,
    })
}

fn apply_elsewhere(
    desktop: &DesktopState,
    command: Command,
    effects: &Effects<'_>,
) -> Result<Applied, ErError> {
    match command {
        Command::TogglePanel { panel } => Ok(toggle_panel(desktop, panel)),
        Command::CheckAppUpdate => Ok(check_update(desktop, effects.check_update)),
        command => super::host::send(desktop, command).map(|ack| Applied {
            ack,
            uninstalled: None,
        }),
    }
}

fn model_count(view: &er_service::SettingsView, provider_id: &str) -> Option<String> {
    let provider = view.hub.providers.iter().find(|p| p.id == provider_id)?;
    Some(format!(
        "{}: {} models",
        provider.label,
        provider.models.len()
    ))
}

fn toggle_panel(desktop: &DesktopState, panel: Panel) -> Applied {
    let name = match panel {
        Panel::Left => "left",
        Panel::Tree => "tree",
        Panel::Right => "right",
    };
    let version = match desktop.view.lock() {
        Ok(mut view) => {
            view.toggle_panel(name);
            view.panels_revision()
        }
        Err(_) => super::session::panels_version(desktop),
    };
    desktop.session.wake();
    Applied {
        ack: Ack {
            changed: vec![ResourceChanged {
                key: ResourceKey::Panels,
                version: ResourceVersion(version),
            }],
            created: None,
        },
        uninstalled: None,
    }
}

fn check_update(desktop: &DesktopState, check: fn() -> AppUpdate) -> Applied {
    let session = desktop.session.clone();
    let _ = std::thread::Builder::new()
        .name("er-update-check".into())
        .spawn(move || {
            let update = check();
            if let Ok(mut held) = session.update.lock() {
                *held = Some(update);
            }
            session.bump();
        });
    Applied {
        ack: Ack::default(),
        uninstalled: None,
    }
}
