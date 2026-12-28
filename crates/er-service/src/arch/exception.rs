use std::path::{Path, PathBuf};

use er_core::arch::{exception_names, ArchFacts, ExceptionNames};
use er_git::RepoText;

pub const MODEL_FILES: [&str; 2] = ["architecture.json", ".architecture.json"];
pub const MAX_MODEL_BYTES: u64 = 1_000_000;
pub const WHY: &str = "Marked as on purpose from the er Map.";
const UNIT: &str = "  ";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MarkError {
    NoMap,
    NotOnMap { from: String, to: String },
    TooBig(String),
    Unreadable(String),
    Shape(String),
    Write(String),
}

impl std::fmt::Display for MarkError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoMap => write!(f, "There is no stored map to mark a call on"),
            Self::NotOnMap { from, to } => write!(
                f,
                "{} → {} is not a call on the stored map",
                er_core::agent_text::shown(from),
                er_core::agent_text::shown(to)
            ),
            Self::TooBig(file) => write!(f, "{file} is too big to edit from the map"),
            Self::Unreadable(error) => write!(f, "architecture.json could not be read: {error}"),
            Self::Shape(what) => write!(
                f,
                "architecture.json was left as it is: {what}. Add the exception by hand."
            ),
            Self::Write(error) => write!(f, "architecture.json could not be written: {error}"),
        }
    }
}

impl std::error::Error for MarkError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Marked {
    pub path: PathBuf,
    pub added: bool,
}

fn model_file(root: &Path) -> Result<Option<(&'static str, String)>, MarkError> {
    let repo = root.to_string_lossy();
    for name in MODEL_FILES {
        match er_git::read_repo_text(&repo, name, MAX_MODEL_BYTES) {
            Ok(RepoText::Missing) => {}
            Ok(RepoText::TooBig) => return Err(MarkError::TooBig(name.to_string())),
            Ok(RepoText::Text(text)) => return Ok(Some((name, text))),
            Err(error) => return Err(MarkError::Unreadable(format!("{error:#}"))),
        }
    }
    Ok(None)
}

// ADR 0214
pub fn mark_on_purpose(
    root: &Path,
    facts: &ArchFacts,
    from: &str,
    to: &str,
) -> Result<Marked, MarkError> {
    let names = exception_names(facts, from, to).ok_or_else(|| MarkError::NotOnMap {
        from: from.to_string(),
        to: to.to_string(),
    })?;
    let Some((name, text)) = model_file(root)? else {
        let path = root.join(MODEL_FILES[0]);
        write(&path, &fresh_model(&names))?;
        return Ok(Marked { path, added: true });
    };
    let path = root.join(name);
    match with_exception(&text, &names)? {
        Some(next) => {
            write(&path, &next)?;
            Ok(Marked { path, added: true })
        }
        None => Ok(Marked { path, added: false }),
    }
}

fn write(path: &Path, text: &str) -> Result<(), MarkError> {
    er_store::atomic::write_atomic(path, text.as_bytes())
        .map_err(|error| MarkError::Write(error.to_string()))
}

fn quoted(text: &str) -> String {
    serde_json::to_string(text).unwrap_or_else(|_| "\"\"".to_string())
}

fn entry(names: &ExceptionNames) -> String {
    let path = names
        .path
        .as_ref()
        .map(|path| format!(", \"path\": {}", quoted(path)))
        .unwrap_or_default();
    format!(
        "{{ \"from\": {}, \"to\": {}{path}, \"why\": {} }}",
        quoted(&names.from),
        quoted(&names.to),
        quoted(WHY)
    )
}

fn fresh_model(names: &ExceptionNames) -> String {
    format!(
        "{{\n{UNIT}\"rules\": {{\n{UNIT}{UNIT}\"exceptions\": [\n{UNIT}{UNIT}{UNIT}{}\n{UNIT}{UNIT}]\n{UNIT}}}\n}}\n",
        entry(names)
    )
}

pub fn with_exception(text: &str, names: &ExceptionNames) -> Result<Option<String>, MarkError> {
    let next = edited(text, names)?;
    if let Some(next) = &next {
        serde_json::from_str::<serde_json::Value>(&scan::without_comments(next))
            .map_err(|_| MarkError::Shape("it does not read as JSON".into()))?;
    }
    Ok(next)
}

fn edited(text: &str, names: &ExceptionNames) -> Result<Option<String>, MarkError> {
    let root = scan::document(text).map_err(MarkError::Shape)?;
    let scan::Node::Object(top) = &root else {
        return Err(MarkError::Shape("it does not hold a JSON object".into()));
    };
    let base = indent_at(text, top.open);
    let Some(rules) = top.member("rules") else {
        let unit = unit_of(text, top, &base);
        let rules = format!(
            "\"rules\": {{\n{base}{unit}{unit}\"exceptions\": [\n{base}{unit}{unit}{unit}{}\n{base}{unit}{unit}]\n{base}{unit}}}",
            entry(names)
        );
        return Ok(Some(append(text, top, &base, &unit, &rules)));
    };
    let scan::Node::Object(rules) = rules else {
        return Err(MarkError::Shape("its rules is not an object".into()));
    };
    let inner = indent_at(text, rules.open);
    let Some(exceptions) = rules.member("exceptions") else {
        let unit = unit_of(text, rules, &inner);
        let list = format!(
            "\"exceptions\": [\n{inner}{unit}{unit}{}\n{inner}{unit}]",
            entry(names)
        );
        return Ok(Some(append(text, rules, &inner, &unit, &list)));
    };
    let scan::Node::Array(list) = exceptions else {
        return Err(MarkError::Shape(
            "its rules.exceptions is not a list".into(),
        ));
    };
    let held = list.items.iter().any(|item| {
        let scan::Node::Object(item) = item else {
            return false;
        };
        item.text("from") == Some(names.from.as_str())
            && item.text("to") == Some(names.to.as_str())
            && match &names.path {
                None => item.member("path").is_none(),
                Some(path) => item.text("path") == Some(path.as_str()),
            }
            && item.member("kind").is_none()
    });
    if held {
        return Ok(None);
    }
    let base = indent_at(text, list.open);
    let unit = unit_of(text, list, &base);
    Ok(Some(append(text, list, &base, &unit, &entry(names))))
}

fn indent_at(text: &str, at: usize) -> String {
    let before = text.get(..at).unwrap_or_default();
    let start = before.rfind('\n').map_or(0, |line| line + 1);
    before
        .get(start..)
        .unwrap_or_default()
        .chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .collect()
}

fn unit_of(text: &str, container: &impl scan::Container, base: &str) -> String {
    container
        .last_end()
        .map(|end| indent_at(text, end))
        .and_then(|sibling| {
            sibling
                .strip_prefix(base)
                .filter(|unit| !unit.is_empty())
                .map(str::to_string)
        })
        .unwrap_or_else(|| UNIT.to_string())
}

fn append(
    text: &str,
    container: &impl scan::Container,
    base: &str,
    unit: &str,
    item: &str,
) -> String {
    let (at, piece) = match container.last_end() {
        Some(end) => (end, format!(",\n{base}{unit}{item}")),
        None => (
            container.open() + 1,
            format!("\n{base}{unit}{item}\n{base}"),
        ),
    };
    let mut out = String::with_capacity(text.len() + piece.len());
    let (head, rest) = text.split_at_checked(at).unwrap_or((text, ""));
    out.push_str(head);
    out.push_str(&piece);
    if container.last_end().is_none() {
        out.push_str(rest.trim_start_matches([' ', '\t', '\n', '\r']));
    } else {
        out.push_str(rest);
    }
    out
}

pub fn facts_with_marks(mut facts: ArchFacts, root: &Path) -> ArchFacts {
    if let Ok(Some((_, model))) = model_file(root) {
        facts.add_exceptions(&scan::without_comments(&model));
    }
    facts
}

mod scan;

#[cfg(test)]
mod tests;
