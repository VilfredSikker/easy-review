use er_core::setup_digest::{
    MAX_RULE_KEY_CHARS, MAX_SETUP_DOC_BYTES, MAX_SETUP_ENTRIES, MAX_SETUP_TEXT_CHARS,
    SETUP_DIGEST_JSON_BEGIN, SETUP_DIGEST_JSON_END, SETUP_DOC_TOPICS, SETUP_PART_TOPIC,
};

pub const SETUP_TASK_KIND: &str = "setup";
pub const SETUP_DIGEST_TASK_KIND: &str = "setup-digest";

const SHOWN_PART_PATHS: usize = 8;

#[derive(Debug, Clone, Copy, Default)]
pub struct SetupDocsBrief<'a> {
    pub facts: &'a [String],
    pub parts: &'a [(String, Vec<String>)],
}

fn quoted(text: &str) -> String {
    serde_json::Value::String(text.to_string()).to_string()
}

pub fn build_setup_digest_prompt(
    repo: &str,
    files: &[String],
    docs: &SetupDocsBrief<'_>,
) -> String {
    let mut prompt = format!(
        "You are reading the instruction files of the repository `{repo}` so that a code \
         reviewer can be reminded of its conventions. The working directory holds a copy of \
         these files as of the default branch, at their repository paths, each written \
         below as a JSON string:\n\n"
    );
    for file in files {
        prompt.push_str("- ");
        prompt.push_str(&quoted(file));
        prompt.push('\n');
    }
    if !docs.facts.is_empty() {
        prompt.push_str(
            "\nWhat the repository's manifests say about it, each written as a JSON string:\n\n",
        );
        for fact in docs.facts {
            prompt.push_str("- ");
            prompt.push_str(&quoted(fact));
            prompt.push('\n');
        }
    }
    if !docs.parts.is_empty() {
        prompt.push_str(
            "\nThe parts the repository's architecture map declares, each with its paths, written \
             as JSON strings:\n\n",
        );
        for (part, paths) in docs.parts {
            prompt.push_str("- ");
            prompt.push_str(&quoted(part));
            prompt.push_str(": ");
            let shown: Vec<String> = paths
                .iter()
                .take(SHOWN_PART_PATHS)
                .map(|path| quoted(path))
                .collect();
            prompt.push_str(&shown.join(", "));
            if paths.len() > SHOWN_PART_PATHS {
                prompt.push_str(&format!(", and {} more", paths.len() - SHOWN_PART_PATHS));
            }
            prompt.push('\n');
        }
    }
    prompt.push_str(&format!(
        "\n## Steps\n\
         1. Read each file listed above with the file-reading tools. Read nothing else.\n\
         2. Pick the rules a reviewer should hold a change to: conventions, forbidden patterns, \
         required checks, naming. Skip history, rationale and anything a reviewer cannot check \
         in a diff.\n\
         3. Draft the knowledge docs described below from the same files{facts}{parts}.\n\
         4. Emit the JSON block below in your **final reply text**. Do **not** use Write, Edit, \
         or a shell redirect: the harness validates the entries and docs and stores them itself.\n\n\
         ## Each entry\n\
         - `file`: the path of the file the rule comes from, exactly as listed above.\n\
         - `rule_key`: a short name for the rule, unique within its file, in lowercase \
         kebab-case (letters, digits and `-`, at most {MAX_RULE_KEY_CHARS} characters). Keep it \
         stable: the same rule gets the same key when the file is read again.\n\
         - `text`: the rule as one plain sentence or two, at most {MAX_SETUP_TEXT_CHARS} \
         characters, written as an instruction to the reviewer.\n\n\
         At most {MAX_SETUP_ENTRIES} entries, the most important first. An entry that breaks \
         these rules is dropped. When the files hold no reviewable rule, emit an empty list.\n\n\
         ## Each doc\n\
         A doc is a short Markdown note a reviewer reads when a change touches one of its routes. \
         Write only what the files above say; leave out a doc they say nothing about.\n\
         - `topic`: one of {topics}{part_topic}.\n\
         - `title`: one line naming what the doc covers.\n\
         - `body`: Markdown, at most {MAX_SETUP_DOC_BYTES} bytes.\n\
         - `routes`: the repository paths the doc is about, as path globs such as `src/**` or \
         `tests/**`.{part_routes}\n\n\
         At most one doc per topic{per_part}. A doc that breaks these rules is dropped.\n\n",
        topics = SETUP_DOC_TOPICS
            .iter()
            .map(|topic| format!("`{topic}`"))
            .collect::<Vec<_>>()
            .join(", "),
        part_topic = if docs.parts.is_empty() {
            String::new()
        } else {
            format!(", or `{SETUP_PART_TOPIC}` for a doc about one of the parts listed above")
        },
        part_routes = if docs.parts.is_empty() {
            ""
        } else {
            " A part doc names its part in `part`, exactly as listed, and leaves out `routes`: \
             the part's paths are its routes."
        },
        per_part = if docs.parts.is_empty() {
            ""
        } else {
            ", and at most one per part"
        },
        facts = if docs.facts.is_empty() {
            ""
        } else {
            ", the manifest facts"
        },
        parts = if docs.parts.is_empty() {
            ""
        } else {
            " and the parts listed above"
        },
    ));
    prompt.push_str(SETUP_DIGEST_JSON_BEGIN);
    prompt.push_str(
        r#"
{
  "entries": [
    { "file": "CLAUDE.md", "rule_key": "no-code-comments", "text": "Flag new code comments: reasons belong in an ADR, cited as `// ADR NNNN`." }
  ],
  "docs": [
    { "topic": "testing", "title": "How tests are run", "body": "Run `cargo test` from the root.", "routes": ["tests/**"] }
  ]
}
"#,
    );
    prompt.push_str(SETUP_DIGEST_JSON_END);
    prompt.push('\n');
    prompt
}
