// ADR 0164
pub(crate) struct DataFence {
    pub begin: String,
    pub end: String,
    pub text: String,
}

impl DataFence {
    pub(crate) fn new(label: &str, text: &str) -> Self {
        let text = defang(label, text);
        let nonce: String = er_core::hash::compute_diff_hash(&text)
            .chars()
            .take(16)
            .collect();
        Self {
            begin: format!("BEGIN {label} {nonce}"),
            end: format!("END {label} {nonce}"),
            text,
        }
    }

    pub(crate) fn block(&self) -> String {
        format!("{}\n{}\n{}", self.begin, self.text, self.end)
    }
}

fn defang(label: &str, text: &str) -> String {
    let (begin, end) = (format!("BEGIN {label}"), format!("END {label}"));
    text.lines()
        .map(|line| {
            let head = line.trim_start();
            if head.starts_with(&begin) || head.starts_with(&end) {
                format!("(quoted) {line}")
            } else {
                line.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}
