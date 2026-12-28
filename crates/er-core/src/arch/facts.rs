use crate::routes::RouteTable;
use serde_json::Value;
use std::fmt;

pub const FORMAT: &str = "er-arch/1";
const MAX_EDGE_LINES: usize = 3;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArchError {
    Json(String),
    Format,
}

impl fmt::Display for ArchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Json(reason) => write!(f, "the er-arch file is not JSON: {reason}"),
            Self::Format => write!(f, "not a {FORMAT} file from er-arch-extract"),
        }
    }
}

impl std::error::Error for ArchError {}

#[derive(Debug, Clone)]
pub(super) struct Part {
    pub id: String,
    pub name: String,
    pub group: String,
    pub layer: String,
    pub inferred_layer: usize,
    pub tool: bool,
    pub paths: Vec<String>,
}

#[derive(Debug, Clone)]
pub(super) struct Group {
    pub id: String,
    pub parent: String,
    pub layer: String,
}

#[derive(Debug, Clone, Default)]
pub(super) struct SourceFile {
    pub path: String,
    pub part: String,
    pub lines: u64,
    pub non_functional: u64,
    pub language: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Target {
    File(usize),
    External(String),
}

#[derive(Debug, Clone)]
pub(super) struct Edge {
    pub from: usize,
    pub to: Target,
    pub kind: &'static str,
    pub non_functional: bool,
    pub weight: u64,
    pub lines: Vec<u64>,
}

#[derive(Debug, Clone)]
pub(super) struct Exception {
    pub from: String,
    pub to: String,
    pub kind: Option<String>,
    pub path: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ArchFacts {
    pub extractor_version: String,
    pub commit: String,
    pub(super) declared_layers: Vec<String>,
    pub(super) inferred_layers: Vec<String>,
    pub(super) parts: Vec<Part>,
    pub(super) groups: Vec<Group>,
    pub(super) files: Vec<SourceFile>,
    pub(super) externals: Vec<String>,
    pub(super) external_names: Vec<(String, String)>,
    pub(super) edges: Vec<Edge>,
    pub(super) entries: Option<Vec<usize>>,
    pub(super) ports: Vec<(String, String)>,
    pub(super) exceptions: Vec<Exception>,
    pub(super) change: Option<Change>,
    pub warnings: Vec<String>,
    routes: RouteTable<usize>,
}

#[derive(Debug, Clone)]
pub(super) struct ChangedFile {
    pub file: Option<usize>,
    pub path: String,
}

#[derive(Debug, Clone)]
pub(super) struct DepDelta {
    pub from: usize,
    pub to: Target,
    pub non_functional: bool,
    pub delta: i64,
}

#[derive(Debug, Clone, Default)]
pub(super) struct Change {
    pub merge_base: String,
    pub files: Vec<ChangedFile>,
    pub deps: Vec<DepDelta>,
}

impl ArchFacts {
    pub fn parse(json: &str) -> Result<Self, ArchError> {
        let doc: Value =
            serde_json::from_str(json).map_err(|error| ArchError::Json(error.to_string()))?;
        if str_of(&doc, "format") != FORMAT {
            return Err(ArchError::Format);
        }
        let (Some(files), Some(edges), Some(parts)) = (
            doc.get("files").and_then(Value::as_array),
            doc.get("edges").and_then(Value::as_array),
            doc.get("parts").and_then(Value::as_array),
        ) else {
            return Err(ArchError::Format);
        };
        let model = doc.get("model").unwrap_or(&Value::Null);
        let rules = model.get("rules").unwrap_or(&Value::Null);
        let declared_layers = match str_of(model, "source") {
            "declared" => strings(model.get("layers")),
            _ => Vec::new(),
        };
        let files: Vec<SourceFile> = files.iter().map(source_file).collect();
        let parts: Vec<Part> = parts.iter().filter(|p| p.is_object()).map(part).collect();
        let routes = RouteTable::from_owners(
            parts
                .iter()
                .enumerate()
                .map(|(index, part)| (index, part.paths.as_slice())),
        );
        Ok(Self {
            extractor_version: nested(&doc, "extractor", "version"),
            commit: nested(&doc, "repo", "commit"),
            declared_layers,
            inferred_layers: strings(doc.get("inferredLayers")),
            parts,
            groups: list(model.get("groups")).iter().filter_map(group).collect(),
            externals: list(doc.get("externals"))
                .iter()
                .filter_map(|external| external.get("id").and_then(Value::as_str))
                .map(str::to_string)
                .collect(),
            external_names: list(doc.get("externals"))
                .iter()
                .filter_map(|external| {
                    let id = external.get("id").and_then(Value::as_str)?;
                    let name = external.get("name").and_then(Value::as_str)?.trim();
                    (!name.is_empty()).then(|| (id.to_string(), name.to_string()))
                })
                .collect(),
            edges: edges
                .iter()
                .filter_map(|row| edge(row, files.len()))
                .collect(),
            entries: doc.get("entries").filter(|e| !e.is_null()).map(|entries| {
                list(Some(entries))
                    .iter()
                    .filter_map(index)
                    .filter(|&i| i < files.len())
                    .collect()
            }),
            ports: rules
                .get("ports")
                .and_then(Value::as_object)
                .map(|ports| {
                    ports
                        .iter()
                        .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string())))
                        .collect()
                })
                .unwrap_or_default(),
            exceptions: list(rules.get("exceptions"))
                .iter()
                .map(exception)
                .collect(),
            change: doc
                .get("change")
                .filter(|change| change.is_object())
                .map(|change| parse_change(change, files.len())),
            warnings: strings(doc.get("warnings")),
            files,
            routes,
        })
    }

    pub fn add_exceptions(&mut self, model: &str) {
        let Ok(doc) = serde_json::from_str::<Value>(model) else {
            return;
        };
        let rules = doc.get("rules").unwrap_or(&Value::Null);
        self.exceptions
            .extend(list(rules.get("exceptions")).iter().map(exception));
    }

    #[must_use]
    pub fn owner_of(&self, path: &str) -> Option<&str> {
        let &index = self.routes.owner_of(path)?;
        self.parts.get(index).map(|part| part.id.as_str())
    }
}

fn str_of<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or_default()
}

fn nested(value: &Value, key: &str, inner: &str) -> String {
    value
        .get(key)
        .map(|v| str_of(v, inner).to_string())
        .unwrap_or_default()
}

fn list(value: Option<&Value>) -> &[Value] {
    value.and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

fn strings(value: Option<&Value>) -> Vec<String> {
    list(value)
        .iter()
        .filter_map(Value::as_str)
        .map(str::to_string)
        .collect()
}

fn index(value: &Value) -> Option<usize> {
    usize::try_from(value.as_u64()?).ok()
}

fn part(value: &Value) -> Part {
    Part {
        id: str_of(value, "id").to_string(),
        name: str_of(value, "name").to_string(),
        group: str_of(value, "group").to_string(),
        layer: str_of(value, "layer").to_string(),
        inferred_layer: value.get("inferredLayer").and_then(index).unwrap_or(0),
        tool: str_of(value, "kind") == "tool",
        paths: strings(value.get("paths")),
    }
}

fn group(value: &Value) -> Option<Group> {
    Some(Group {
        id: value.get("id")?.as_str()?.to_string(),
        parent: str_of(value, "group").to_string(),
        layer: str_of(value, "layer").to_string(),
    })
}

fn source_file(row: &Value) -> SourceFile {
    let Some(cells) = row.as_array() else {
        return SourceFile::default();
    };
    let text = |i: usize| cells.get(i).and_then(Value::as_str).unwrap_or_default();
    let count = |i: usize| cells.get(i).and_then(Value::as_u64).unwrap_or(0);
    SourceFile {
        path: text(0).to_string(),
        part: text(1).to_string(),
        lines: count(2),
        non_functional: count(3),
        language: text(5).to_string(),
    }
}

fn edge(row: &Value, files: usize) -> Option<Edge> {
    let cells = row.as_array()?;
    let from = cells.first().and_then(index).filter(|&i| i < files)?;
    let to = target(cells.get(1)?, files)?;
    let kind = match cells.get(2).and_then(Value::as_str) {
        Some("ipc") => "ipc",
        Some("event") => "event",
        Some("net") => "net",
        Some("spawn") => "spawn",
        Some("fs") => "fs",
        _ => "import",
    };
    Some(Edge {
        from,
        to,
        kind,
        non_functional: cells.get(3).and_then(Value::as_u64).unwrap_or(0) != 0,
        weight: cells.get(4).and_then(Value::as_u64).unwrap_or(0),
        lines: list(cells.get(6))
            .iter()
            .filter_map(Value::as_u64)
            .filter(|&line| line > 0)
            .take(MAX_EDGE_LINES)
            .collect(),
    })
}

fn target(value: &Value, files: usize) -> Option<Target> {
    match value {
        Value::String(external) => Some(Target::External(external.clone())),
        other => Some(Target::File(index(other).filter(|&i| i < files)?)),
    }
}

fn parse_change(value: &Value, files: usize) -> Change {
    let changed = list(value.get("files")).iter().filter_map(|row| {
        let cells = row.as_array()?;
        Some(ChangedFile {
            file: cells.first().and_then(index).filter(|&i| i < files),
            path: cells.get(1)?.as_str()?.to_string(),
        })
    });
    let deps = list(value.get("deps")).iter().filter_map(|row| {
        let cells = row.as_array()?;
        Some(DepDelta {
            from: cells.first().and_then(index).filter(|&i| i < files)?,
            to: target(cells.get(1)?, files)?,
            non_functional: cells.get(3).and_then(Value::as_u64).unwrap_or(0) != 0,
            delta: cells.get(4).and_then(Value::as_i64).unwrap_or(0),
        })
    });
    Change {
        merge_base: str_of(value, "mergeBase").to_string(),
        files: changed.collect(),
        deps: deps.collect(),
    }
}

fn exception(value: &Value) -> Exception {
    let optional = |key: &str| Some(str_of(value, key).to_string()).filter(|s| !s.is_empty());
    Exception {
        from: str_of(value, "from").to_string(),
        to: str_of(value, "to").to_string(),
        kind: optional("kind"),
        path: optional("path"),
    }
}
