use er_core::setup_digest::{
    MAX_RULE_KEY_CHARS, MAX_SETUP_ENTRIES, MAX_SETUP_TEXT_CHARS, SETUP_DIGEST_JSON_BEGIN,
    SETUP_DIGEST_JSON_END,
};

pub const SETUP_TASK_KIND: &str = "setup";
pub const SETUP_DIGEST_TASK_KIND: &str = "setup-digest";

pub fn build_setup_digest_prompt(repo: &str, files: &[String]) -> String {
    let mut prompt = format!(
        "You are reading the instruction files of the repository `{repo}` so that a code \
         reviewer can be reminded of its conventions. The working directory holds a copy of \
         these files as of the default branch, at their repository paths, each written \
         below as a JSON string:\n\n"
    );
    for file in files {
        prompt.push_str("- ");
        prompt.push_str(&serde_json::Value::String(file.clone()).to_string());
        prompt.push('\n');
    }
    prompt.push_str(&format!(
        "\n## Steps\n\
         1. Read each file listed above with the file-reading tools. Read nothing else.\n\
         2. Pick the rules a reviewer should hold a change to: conventions, forbidden patterns, \
         required checks, naming. Skip history, rationale and anything a reviewer cannot check \
         in a diff.\n\
         3. Emit the JSON block below in your **final reply text**. Do **not** use Write, Edit, \
         or a shell redirect: the harness validates the entries and stores them itself.\n\n\
         ## Each entry\n\
         - `file`: the path of the file the rule comes from, exactly as listed above.\n\
         - `rule_key`: a short name for the rule, unique within its file, in lowercase \
         kebab-case (letters, digits and `-`, at most {MAX_RULE_KEY_CHARS} characters). Keep it \
         stable: the same rule gets the same key when the file is read again.\n\
         - `text`: the rule as one plain sentence or two, at most {MAX_SETUP_TEXT_CHARS} \
         characters, written as an instruction to the reviewer.\n\n\
         At most {MAX_SETUP_ENTRIES} entries, the most important first. An entry that breaks \
         these rules is dropped. When the files hold no reviewable rule, emit an empty list.\n\n"
    ));
    prompt.push_str(SETUP_DIGEST_JSON_BEGIN);
    prompt.push_str(
        r#"
{
  "entries": [
    { "file": "CLAUDE.md", "rule_key": "no-code-comments", "text": "Flag new code comments: reasons belong in an ADR, cited as `// ADR NNNN`." }
  ]
}
"#,
    );
    prompt.push_str(SETUP_DIGEST_JSON_END);
    prompt.push('\n');
    prompt
}
