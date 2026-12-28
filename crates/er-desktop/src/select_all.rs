use tauri::{AppHandle, Manager};

use crate::browser_registry::BrowserRegistry;

pub const MAIN_LABEL: &str = "main";

pub const MAIN_SCRIPT: &str = "(function(){if(!document.hasFocus())return;var a=document.activeElement;if(a&&(a.tagName==='INPUT'||a.tagName==='TEXTAREA')&&typeof a.selectionStart==='number'){a.select();return;}document.execCommand('selectAll');})();";

pub const PAGE_SCRIPT: &str =
    "(function(){if(document.hasFocus())document.execCommand('selectAll');})();";

pub trait ScriptTargets {
    fn eval(&self, label: &str, script: &str);
}

pub fn select_all_in(targets: &dyn ScriptTargets, children: &[String]) {
    targets.eval(MAIN_LABEL, MAIN_SCRIPT);
    for label in children {
        targets.eval(label, PAGE_SCRIPT);
    }
}

struct AppTargets<'a>(&'a AppHandle);

impl ScriptTargets for AppTargets<'_> {
    fn eval(&self, label: &str, script: &str) {
        if let Some(webview) = self.0.get_webview(label) {
            let _ = webview.eval(script);
        }
    }
}

pub fn select_all(app: &AppHandle) {
    let children = app
        .try_state::<BrowserRegistry>()
        .map(|browsers| browsers.labels())
        .unwrap_or_default();
    select_all_in(&AppTargets(app), &children);
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    #[derive(Default)]
    struct Recorder(Mutex<Vec<(String, String)>>);

    impl ScriptTargets for Recorder {
        fn eval(&self, label: &str, script: &str) {
            if let Ok(mut calls) = self.0.lock() {
                calls.push((label.to_string(), script.to_string()));
            }
        }
    }

    #[test]
    fn select_all_reaches_the_main_webview_and_every_child() {
        let recorder = Recorder::default();
        let children = vec![
            "review-browser-1-1".to_string(),
            "review-browser-2-3".to_string(),
        ];
        select_all_in(&recorder, &children);
        let calls = recorder.0.lock().map(|c| c.clone()).unwrap_or_default();
        assert_eq!(
            calls,
            vec![
                (MAIN_LABEL.to_string(), MAIN_SCRIPT.to_string()),
                (children[0].clone(), PAGE_SCRIPT.to_string()),
                (children[1].clone(), PAGE_SCRIPT.to_string()),
            ]
        );
    }

    #[test]
    fn both_scripts_act_only_in_the_webview_that_has_focus() {
        assert!(MAIN_SCRIPT.starts_with("(function(){if(!document.hasFocus())return;"));
        assert!(PAGE_SCRIPT.contains("if(document.hasFocus())"));
    }

    #[test]
    fn the_main_script_selects_a_focused_text_field_itself() {
        assert!(MAIN_SCRIPT.contains("a.select()"));
        assert!(MAIN_SCRIPT.contains("document.execCommand('selectAll')"));
    }
}
