#[tauri::command]
pub fn github_usage_report() -> String {
    er_service::front_end::github::usage_report_json()
}

#[tauri::command]
pub fn set_github_call_log(on: bool) {
    er_service::front_end::github::set_call_log(on);
    log::info!("[er-github] call log {}", if on { "on" } else { "off" });
}

pub fn spawn_minute_summary() {
    let _ = std::thread::Builder::new().spawn(|| loop {
        std::thread::sleep(std::time::Duration::from_secs(60));
        if let Some(line) = er_service::front_end::github::usage_minute() {
            log::info!("[er-github] {line}");
        }
    });
}
