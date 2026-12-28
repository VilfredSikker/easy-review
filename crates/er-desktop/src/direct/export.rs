use er_protocol::{ErError, ExportOptions, HandoffPacket};
use tauri::State;

use super::failed;
use crate::state::run_blocking;
use crate::state::DesktopState;

#[tauri::command]
pub async fn export_review(
    tab: er_protocol::TabKey,
    opts: ExportOptions,
    desktop: State<'_, DesktopState>,
) -> Result<String, ErError> {
    let desktop = desktop.inner().clone();
    run_blocking(move || Ok(render_tab(&desktop, tab, &opts)))
        .await
        .map_err(failed)?
}

#[tauri::command]
pub async fn export_review_to_file(
    tab: er_protocol::TabKey,
    opts: ExportOptions,
    path: String,
    desktop: State<'_, DesktopState>,
) -> Result<String, ErError> {
    let desktop = desktop.inner().clone();
    run_blocking(move || Ok(write_tab(&desktop, tab, &opts, &path)))
        .await
        .map_err(failed)?
}

#[tauri::command]
pub async fn export_to_agent(
    tab: er_protocol::TabKey,
    desktop: State<'_, DesktopState>,
) -> Result<String, ErError> {
    let desktop = desktop.inner().clone();
    run_blocking(move || Ok(write_tab(&desktop, tab, &ExportOptions::default(), "")))
        .await
        .map_err(failed)?
}

#[tauri::command]
pub async fn handoff_packet(
    tab: er_protocol::TabKey,
    ids: Vec<String>,
    desktop: State<'_, DesktopState>,
) -> Result<HandoffPacket, ErError> {
    let desktop = desktop.inner().clone();
    run_blocking(move || Ok(packet_of_tab(&desktop, tab, &ids)))
        .await
        .map_err(failed)?
}

pub(crate) fn packet_of_tab(
    desktop: &DesktopState,
    wire: er_protocol::TabKey,
    ids: &[String],
) -> Result<HandoffPacket, ErError> {
    let content = super::content_of(desktop, wire)?;
    let packet =
        er_service::front_end::handoff::build(&content.tab.current_branch, &content.ai.state, ids);
    Ok(HandoffPacket {
        text: packet.text,
        included: u32::try_from(packet.included).unwrap_or(u32::MAX),
        left_out: u32::try_from(packet.left_out).unwrap_or(u32::MAX),
    })
}

pub(crate) fn render_tab(
    desktop: &DesktopState,
    wire: er_protocol::TabKey,
    options: &ExportOptions,
) -> Result<String, ErError> {
    let content = super::content_of(desktop, wire)?;
    Ok(crate::export::render_content(&content, options))
}

pub(crate) fn write_tab(
    desktop: &DesktopState,
    wire: er_protocol::TabKey,
    options: &ExportOptions,
    path: &str,
) -> Result<String, ErError> {
    let content = super::content_of(desktop, wire)?;
    let body = crate::export::render_content(&content, options);
    write_export(&body, path, &content.context.er_dir).map_err(failed)
}

fn write_export(body: &str, path: &str, dir: &str) -> Result<String, String> {
    let target = if path.trim().is_empty() {
        std::fs::create_dir_all(dir).map_err(|e| format!("Failed to create {dir}: {e}"))?;
        format!("{dir}/export.md")
    } else {
        path.to_owned()
    };
    std::fs::write(&target, body).map_err(|e| format!("Failed to write {target}: {e}"))?;
    Ok(target)
}

#[cfg(test)]
mod tests {
    // ADR 0015
    #[test]
    fn the_export_commands_run_off_the_main_thread() {
        let src = include_str!("export.rs");
        for name in [
            "export_review",
            "export_review_to_file",
            "export_to_agent",
            "handoff_packet",
        ] {
            let sig = format!("pub async fn {name}(");
            let bodies: Vec<&str> = src
                .split("\n#[")
                .filter(|item| item.contains(&sig))
                .collect();
            assert_eq!(bodies.len(), 1, "{name} must be `pub async fn`");
            for body in bodies {
                assert!(
                    body.contains("run_blocking("),
                    "{name} must run its body with run_blocking"
                );
            }
        }
    }
}
