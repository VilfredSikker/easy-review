use er_core::ai_state::AiState;
use er_core::review_export::{ExportOpts, ExportSource as CoreSource, ExportUiAnnotation};
use er_store::kinds::ui_annotations::load_ui_annotations;

pub struct ExportSource<'a> {
    pub branch: &'a str,
    pub ai: &'a AiState,
    pub er_dir: &'a str,
}

pub fn render(source: &ExportSource<'_>, opts: &ExportOpts) -> String {
    let ui_annotations: Vec<ExportUiAnnotation> = if opts.include_annotations {
        load_ui_annotations(source.er_dir)
            .into_iter()
            .map(|a| ExportUiAnnotation {
                url: a.url,
                selector: a.selector,
                box_x: a.box_x,
                box_y: a.box_y,
                text: a.text,
                stale: a.stale,
                element_context: a.element_context,
                dom_context: a.dom_context,
            })
            .collect()
    } else {
        Vec::new()
    };
    er_core::review_export::render(
        &CoreSource {
            branch: source.branch,
            ai: source.ai,
            ui_annotations: &ui_annotations,
        },
        opts,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use er_core::annotations::{ErQuestions, PrivateAnnotation};

    struct Tab {
        ai: AiState,
        er_dir: String,
    }

    fn tab_with_ai(ai: AiState) -> Tab {
        Tab {
            ai,
            er_dir: "/tmp/test/.er".into(),
        }
    }

    fn render_markdown(tab: &Tab, opts: &ExportOpts) -> String {
        let source = ExportSource {
            branch: "feature",
            ai: &tab.ai,
            er_dir: &tab.er_dir,
        };
        render(&source, opts)
    }

    fn make_question(
        id: &str,
        file: &str,
        line: usize,
        text: &str,
        resolved: bool,
    ) -> PrivateAnnotation {
        PrivateAnnotation {
            id: id.into(),
            timestamp: String::new(),
            file: file.into(),
            hunk_index: Some(0),
            line_start: Some(line),
            line_end: None,
            line_content: String::new(),
            commit: None,
            line_text: Vec::new(),
            text: text.into(),
            resolved,
            resolved_at: None,
            resolved_by_commit: None,
            stale: false,
            context_before: Vec::new(),
            context_after: Vec::new(),
            old_line_start: None,
            side: "RIGHT".to_string(),
            hunk_header: String::new(),
            anchor_status: "original".into(),
            relocated_at_hash: String::new(),
            in_reply_to: None,
            author: "you".into(),
            promoted_to: None,
            finding_ref: None,
            ai_action: None,
            blob_id: None,
        }
    }

    #[test]
    fn includes_ui_annotations() {
        use er_store::kinds::ui_annotations::{save_ui_annotations, UiAnnotation};

        let empty_dir =
            std::env::temp_dir().join(format!("er-export-anns-empty-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&empty_dir);
        std::fs::create_dir_all(&empty_dir).unwrap();
        let mut ai = AiState::default();
        ai.questions = Some(ErQuestions {
            version: 1,
            diff_hash: String::new(),
            questions: vec![make_question("q-1", "src/a.ts", 1, "Why?", false)],
        });
        let mut tab = tab_with_ai(ai);
        tab.er_dir = format!("{}/.er", empty_dir.to_string_lossy());
        let out = render_markdown(&tab, &ExportOpts::default());
        assert!(
            !out.contains("## UI annotations"),
            "empty case must not emit UI annotations section:\n{out}"
        );
        assert!(
            out.contains("Why?"),
            "other content should still render:\n{out}"
        );

        let pop_dir =
            std::env::temp_dir().join(format!("er-export-anns-pop-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&pop_dir);
        std::fs::create_dir_all(&pop_dir).unwrap();
        let er_dir = format!("{}/.er", pop_dir.to_string_lossy());
        std::fs::create_dir_all(&er_dir).unwrap();
        let anns = vec![
            UiAnnotation {
                id: "a1".into(),
                url: "/dashboard".into(),
                selector: Some("button.primary".into()),
                box_x: 240.0,
                box_y: 380.0,
                box_w: 80.0,
                box_h: 32.0,
                viewport_w: 1440,
                viewport_h: 900,
                text: "Padding looks off vs design.".into(),
                timestamp: String::new(),
                author: "you".into(),
                screenshot_path: None,
                stale: false,
                element_context: Some("button: Save".into()),
                dom_context: Some(serde_json::json!({
                    "summary": "button: Save",
                    "node": {
                        "tag": "button",
                        "text": "Save",
                        "attrs": { "class": "primary" }
                    },
                    "outer_html": "<button class=\"primary\">Save</button>"
                })),
            },
            UiAnnotation {
                id: "a2".into(),
                url: "/dashboard".into(),
                selector: None,
                box_x: 12.0,
                box_y: 14.0,
                box_w: 0.0,
                box_h: 0.0,
                viewport_w: 1440,
                viewport_h: 900,
                text: "Missing loading state.".into(),
                timestamp: String::new(),
                author: "you".into(),
                screenshot_path: None,
                stale: false,
                element_context: None,
                dom_context: None,
            },
            UiAnnotation {
                id: "a3".into(),
                url: "/settings".into(),
                selector: Some("input#email".into()),
                box_x: 100.0,
                box_y: 200.0,
                box_w: 200.0,
                box_h: 24.0,
                viewport_w: 1440,
                viewport_h: 900,
                text: "Validation hint cut off.".into(),
                timestamp: String::new(),
                author: "you".into(),
                screenshot_path: None,
                stale: false,
                element_context: None,
                dom_context: None,
            },
        ];
        save_ui_annotations(&er_dir, &anns).unwrap();
        let mut tab = tab_with_ai(AiState::default());
        tab.er_dir.clone_from(&er_dir);
        let out = render_markdown(&tab, &ExportOpts::default());
        assert!(
            out.contains("## UI annotations"),
            "expected UI annotations section:\n{out}"
        );
        assert!(
            out.contains("### `/dashboard`"),
            "missing /dashboard header:\n{out}"
        );
        assert!(
            out.contains("### `/settings`"),
            "missing /settings header:\n{out}"
        );
        assert!(
            out.contains("**Pin #1** — Padding looks off vs design.")
                && out.contains("Element: `<button class=\"primary\">Save</button>`")
                && out.contains("Where: `button.primary`"),
            "missing compact pin:\n{out}"
        );
        assert!(
            !out.contains("DOM context:") && !out.contains("outer_html") && !out.contains("@ ("),
            "pin must not dump raw context or coordinates:\n{out}"
        );
        assert!(
            out.contains("**Pin #2** — Approximate location — Missing loading state."),
            "missing approximate-location pin row:\n{out}"
        );
        assert!(
            out.contains("**Pin #1** — Validation hint cut off.")
                && out.contains("Where: `input#email`"),
            "settings pin should restart numbering at 1:\n{out}"
        );

        let opts = ExportOpts {
            include_annotations: false,
            ..ExportOpts::default()
        };
        let out = render_markdown(&tab, &opts);
        assert!(
            !out.contains("## UI annotations"),
            "include_annotations=false must suppress section:\n{out}"
        );

        let _ = std::fs::remove_dir_all(&empty_dir);
        let _ = std::fs::remove_dir_all(&pop_dir);
    }
}
