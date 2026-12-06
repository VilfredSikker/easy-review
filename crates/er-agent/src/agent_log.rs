use crate::job::JobProgress;

#[derive(Debug, Clone)]
pub enum AgentLogSource {
    Stdout,
    Stderr,
    Status,
}

#[derive(Debug, Clone)]
pub struct AgentLogEntry {
    pub timestamp: std::time::Instant,
    pub command_name: std::sync::Arc<str>,
    pub source: AgentLogSource,
    pub text: String,
}

pub fn stdout_log_text(line: &str, is_stream_json: bool) -> Option<String> {
    let display = if is_stream_json {
        parse_stream_json_line(line)
    } else {
        Some(line.trim().to_string())
    };
    display.filter(|text| !text.is_empty())
}

pub fn log_job_progress(
    event: JobProgress,
    is_stream_json: bool,
    name_stdout: &std::sync::Arc<str>,
    name_stderr: &std::sync::Arc<str>,
    sender: &std::sync::mpsc::Sender<AgentLogEntry>,
) {
    let (command_name, source, text) = match event {
        JobProgress::StdoutLine(line) => {
            let line = line.trim_end_matches(['\r', '\n']);
            let Some(text) = stdout_log_text(line, is_stream_json) else {
                return;
            };
            (name_stdout.clone(), AgentLogSource::Stdout, text)
        }
        JobProgress::StderrLine(line) => (
            name_stderr.clone(),
            AgentLogSource::Stderr,
            line.trim_end_matches(['\r', '\n']).to_string(),
        ),
    };
    let _ = sender.send(AgentLogEntry {
        timestamp: std::time::Instant::now(),
        command_name,
        source,
        text,
    });
}

pub fn parse_stream_json_line(line: &str) -> Option<String> {
    use crate::decode::{LogEvent, LogPart};

    match crate::decode::decode_log_line(line)? {
        LogEvent::Assistant(parts) => {
            let rendered: Vec<String> = parts
                .into_iter()
                .map(|part| match part {
                    LogPart::Text(text) => text,
                    LogPart::ToolUse { name, input } => render_tool_use(&name, input.as_ref()),
                })
                .collect();
            (!rendered.is_empty()).then(|| rendered.join("  "))
        }
        LogEvent::SystemNote(text) => Some(format!("⊘ {}", text)),
    }
}

fn render_tool_use(name: &str, input: Option<&serde_json::Value>) -> String {
    let input = input.and_then(|input| input.as_object());
    let detail = match name {
        "Read" | "Write" | "Edit" => input
            .and_then(|input| input.get("file_path"))
            .and_then(|path| path.as_str())
            .map(shorten_path)
            .unwrap_or_default(),
        "Bash" => input
            .and_then(|input| input.get("command"))
            .and_then(|command| command.as_str())
            .map(str::to_string)
            .unwrap_or_default(),
        "Glob" | "Grep" => input
            .and_then(|input| input.get("pattern"))
            .and_then(|pattern| pattern.as_str())
            .map(str::to_string)
            .unwrap_or_default(),
        _ => String::new(),
    };
    if detail.is_empty() {
        format!("→ {}", name)
    } else {
        format!("→ {} {}", name, detail)
    }
}

pub fn shorten_path(path: &str) -> String {
    let parts: Vec<&str> = path.rsplit('/').take(2).collect();
    if parts.len() == 2 {
        format!("{}/{}", parts[1], parts[0])
    } else {
        parts[0].to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_line_of_a_run_shares_one_command_name_allocation() {
        let (sender, receiver) = std::sync::mpsc::channel();
        let name: std::sync::Arc<str> = std::sync::Arc::from("review");
        for line in ["one", "two"] {
            log_job_progress(
                JobProgress::StdoutLine(line.to_string()),
                false,
                &name,
                &name,
                &sender,
            );
        }
        let entries: Vec<AgentLogEntry> = receiver.try_iter().collect();
        assert_eq!(entries.len(), 2);
        assert!(entries
            .iter()
            .all(|entry| std::sync::Arc::ptr_eq(&entry.command_name, &name)));
    }

    #[test]
    fn shorten_path_keeps_the_last_two_components() {
        assert_eq!(shorten_path("/a/b/c.rs"), "b/c.rs");
        assert_eq!(shorten_path("c.rs"), "c.rs");
    }
}
