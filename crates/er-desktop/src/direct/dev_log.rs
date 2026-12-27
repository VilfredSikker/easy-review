#[tauri::command]
pub fn dev_log_filter() -> Option<Vec<String>> {
    crate::dev_log::filter_groups()
}
