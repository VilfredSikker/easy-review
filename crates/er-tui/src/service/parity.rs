use std::cell::{Cell, RefCell};
use std::fmt::Write as _;
use std::path::PathBuf;

use ratatui::buffer::{Buffer, Cell as BufferCell};

thread_local! {
    static ORDER: Cell<usize> = const { Cell::new(0) };
}

type Rule = fn(&[char], usize) -> usize;

// ADR 0189
const RULES: [Rule; 4] = [temp_dir, arena_id, clock, elapsed];

fn temp_dir(chars: &[char], at: usize) -> usize {
    if !starts(chars, at, ".tmp") {
        return 0;
    }
    let name = chars[at + 4..]
        .iter()
        .take(6)
        .take_while(|c| c.is_ascii_alphanumeric())
        .count();
    let key = at + 4 + name;
    let hash = chars
        .get(key + 1..key + 9)
        .is_some_and(|hash| chars[key] == '-' && hash.iter().all(char::is_ascii_hexdigit));
    match (name, hash) {
        (0, _) => 0,
        (6, true) => 4 + 6 + 9,
        _ => 4 + name,
    }
}

fn arena_id(chars: &[char], at: usize) -> usize {
    if !starts(chars, at, "arena-") {
        return 0;
    }
    let id = chars[at + 6..]
        .iter()
        .take_while(|c| c.is_ascii_digit() || **c == '-')
        .count();
    if id == 0 {
        0
    } else {
        6 + id
    }
}

fn elapsed(chars: &[char], at: usize) -> usize {
    if chars.get(at) != Some(&'[') {
        return 0;
    }
    let digits = |from: usize| {
        chars[from.min(chars.len())..]
            .iter()
            .take_while(|c| c.is_ascii_digit())
            .count()
    };
    let mut end = at + 1;
    end += chars[end..].iter().take_while(|c| **c == ' ').count();
    if chars.get(end) != Some(&'+') {
        return 0;
    }
    end += 1;
    let count = digits(end);
    if count == 0 {
        return 0;
    }
    end += count;
    if chars.get(end) == Some(&'m') {
        let seconds = digits(end + 1);
        if seconds == 0 {
            return 0;
        }
        end += 1 + seconds;
    }
    if chars.get(end..end + 2) == Some(&['s', ']'][..]) {
        end + 2 - at
    } else {
        0
    }
}

fn clock(chars: &[char], at: usize) -> usize {
    let pair = |from: usize| {
        chars
            .get(from..from + 2)
            .is_some_and(|two| two.iter().all(char::is_ascii_digit))
    };
    let colon = |from: usize| chars.get(from) == Some(&':');
    let joined = |c: &char| c.is_ascii_digit() || *c == ':';
    if at > 0 && chars[at - 1].is_ascii_digit() {
        return 0;
    }
    if at > 0 && chars[at - 1] == ':' {
        return 0;
    }
    if !(pair(at) && colon(at + 2) && pair(at + 3)) {
        return 0;
    }
    let len = if colon(at + 5) && pair(at + 6) { 8 } else { 5 };
    if chars.get(at + len).is_some_and(joined) {
        return 0;
    }
    len
}

fn age(chars: &[char], at: usize) -> usize {
    if at > 0 && chars[at - 1].is_ascii_alphanumeric() {
        return 0;
    }
    let units = ["second", "minute", "hour", "day", "week", "month", "year"];
    let count_and_unit = |from: usize| -> usize {
        let digits = chars[from.min(chars.len())..]
            .iter()
            .take_while(|c| c.is_ascii_digit())
            .count();
        if digits == 0 || chars.get(from + digits) != Some(&' ') {
            return 0;
        }
        let word = from + digits + 1;
        units
            .iter()
            .find(|unit| starts(chars, word, unit))
            .map_or(0, |unit| {
                let end = word + unit.len();
                digits + 1 + unit.len() + usize::from(chars.get(end) == Some(&'s'))
            })
    };
    let mut len = count_and_unit(at);
    if len == 0 {
        return 0;
    }
    if starts(chars, at + len, ", ") {
        let more = count_and_unit(at + len + 2);
        if more > 0 {
            len += 2 + more;
        }
    }
    if starts(chars, at + len, " ago") {
        len + 4
    } else {
        0
    }
}

fn collapse_ages(row: &[BufferCell]) -> Vec<BufferCell> {
    const TOKEN: [&str; 5] = ["<", "a", "g", "e", ">"];
    let chars: Vec<char> = row
        .iter()
        .map(|cell| {
            let mut symbol = cell.symbol().chars();
            match (symbol.next(), symbol.next()) {
                (Some(c), None) => c,
                _ => '\u{0}',
            }
        })
        .collect();
    let mut out = Vec::with_capacity(row.len());
    let mut at = 0;
    while at < row.len() {
        let len = if after_short_hash(&chars, at) {
            age(&chars, at)
        } else {
            0
        };
        if len == 0 {
            out.push(row[at].clone());
            at += 1;
            continue;
        }
        for symbol in TOKEN {
            let mut cell = row[at].clone();
            cell.set_symbol(symbol);
            out.push(cell);
        }
        at += len;
    }
    let pad = row.last().cloned().map(|mut cell| {
        cell.set_symbol(" ");
        cell
    });
    while out.len() < row.len() {
        out.extend(pad.clone());
    }
    out.truncate(row.len());
    out
}

fn after_short_hash(chars: &[char], at: usize) -> bool {
    let sep: Vec<char> = " · ".chars().collect();
    let Some(hash_end) = at.checked_sub(sep.len()) else {
        return false;
    };
    if chars[hash_end..at] != sep[..] {
        return false;
    }
    let hash = chars[..hash_end]
        .iter()
        .rev()
        .take_while(|c| c.is_ascii_hexdigit())
        .count();
    hash >= 7
        && hash_end
            .checked_sub(hash + sep.len())
            .is_some_and(|from| chars[from..hash_end - hash] == sep[..])
}

fn starts(chars: &[char], at: usize, text: &str) -> bool {
    let want: Vec<char> = text.chars().collect();
    chars.get(at..at + want.len()) == Some(&want[..])
}

pub(super) fn mask(row: &str) -> String {
    let chars: Vec<char> = row.chars().collect();
    let mut out = String::with_capacity(row.len());
    let mut at = 0;
    while at < chars.len() {
        let covered = RULES.iter().map(|rule| rule(&chars, at)).max().unwrap_or(0);
        if covered == 0 {
            out.push(chars[at]);
            at += 1;
        } else {
            out.extend(std::iter::repeat_n('#', covered));
            at += covered;
        }
    }
    out
}

pub(super) fn tmp_rooted(text: &str) -> String {
    let dir = std::env::temp_dir();
    let mut roots: Vec<String> = [Some(dir.clone()), std::fs::canonicalize(&dir).ok()]
        .into_iter()
        .flatten()
        .map(|root| root.to_string_lossy().trim_end_matches('/').to_string())
        .filter(|root| !root.is_empty() && root != "/tmp")
        .collect();
    roots.sort_by_key(|root| std::cmp::Reverse(root.len()));
    roots.iter().fold(text.to_string(), |out, root| {
        out.replace(&format!("{root}/"), "/tmp/")
    })
}

pub(super) fn stable_text(frame: &Buffer) -> String {
    let width = usize::from(frame.area.width).max(1);
    let rows: Vec<Vec<BufferCell>> = frame.content.chunks(width).map(collapse_ages).collect();
    crate::golden::rows_text(rows.iter().map(Vec::as_slice), mask)
}

const FROZEN: [&str; 23] = [
    "copy_tests",
    "open_tests",
    "duties_tests",
    "config_hub_tests",
    "pr_stack_tests",
    "flows_tests",
    "ai_runs_tests",
    "tour_tests",
    "findings_tests",
    "clears_tests",
    "history_tests",
    "modes_tests",
    "context_tests",
    "tests",
    "filter_tests",
    "reviewed_tests",
    "settings_tests",
    "github_tests",
    "threads_tests",
    "thread_writes_tests",
    "worktree_tests",
    "watched_tests",
    "chrome_tests",
];

fn frozen(module: &str, name: &str) -> bool {
    FROZEN
        .iter()
        .any(|entry| *entry == module || entry.split_once("::") == Some((module, name)))
}

struct Golden {
    path: PathBuf,
    module: String,
    held: Vec<Entry>,
    recorded: Vec<Entry>,
}

#[derive(Clone)]
struct Entry {
    head: String,
    lines: Vec<String>,
}

thread_local! {
    static GOLDEN: RefCell<Option<Golden>> = const { RefCell::new(None) };
    static GUARDED: Cell<bool> = const { Cell::new(false) };
}

pub(super) struct Guard(());

#[must_use = "the guard checks the golden when it drops"]
pub(super) fn guard() -> Guard {
    let (module, name) = test_name();
    assert!(
        frozen(&module, &name),
        "{module}::{name} holds a guard, but neither it nor {module} is in FROZEN"
    );
    GUARDED.with(|guarded| guarded.set(true));
    Guard(())
}

impl Drop for Guard {
    fn drop(&mut self) {
        GUARDED.with(|guarded| guarded.set(false));
        if std::thread::panicking() || std::env::var_os("ER_UPDATE_GOLDENS").is_some() {
            return;
        }
        let (module, name) = test_name();
        let ran = ORDER.with(Cell::get);
        let golden = GOLDEN
            .with(|cell| cell.borrow_mut().take())
            .unwrap_or_else(|| Golden::open(&module, &name));
        assert!(
            golden.held.len() <= ran,
            "{}: the golden holds {} checks, and the test ran {ran}; the next is {}",
            golden.path.display(),
            golden.held.len(),
            golden.held[ran].head
        );
    }
}

pub(super) fn assert_frame(step: &str, frame: &Buffer) {
    let order = next_order();
    let text = stable_text(frame);
    dump(order, step, &text);
    check(order, "frame", step, &text);
}

pub(super) fn assert_json<T: serde::Serialize>(step: &str, result: &T) {
    let value = serde_json::to_value(result).unwrap_or_else(|e| panic!("{e}"));
    let text = serde_json::to_string_pretty(&value).unwrap_or_else(|e| panic!("{e}"));
    let json = text
        .lines()
        .map(|line| mask(line) + "\n")
        .collect::<String>();
    check(next_order(), "json", step, &json);
}

fn next_order() -> usize {
    ORDER.with(|order| {
        order.set(order.get() + 1);
        order.get()
    })
}

fn test_name() -> (String, String) {
    let thread = std::thread::current();
    let test = thread.name().unwrap_or("unnamed");
    let mut parts = test.rsplit("::");
    let name = parts.next().unwrap_or(test).to_string();
    let module = parts.next().unwrap_or("tests").to_string();
    (module, name)
}

fn check(order: usize, kind: &str, step: &str, got: &str) {
    let (module, name) = test_name();
    if !frozen(&module, &name) {
        return;
    }
    assert!(
        GUARDED.with(Cell::get),
        "{module}::{name} is frozen: hold `parity::guard()` for the whole test"
    );
    let step: String = short_step(step)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    assert!(
        !step.contains(" < "),
        "{module}::{name}: step `{step}` holds ` < `, which a golden reads as a base"
    );
    let head = format!("{order:02} {kind} {step}");
    let update = std::env::var_os("ER_UPDATE_GOLDENS").is_some();
    assert!(
        !(update && std::env::var_os("CI").is_some()),
        "ER_UPDATE_GOLDENS is refused under CI: record goldens locally"
    );
    GOLDEN.with(|cell| {
        let mut cell = cell.borrow_mut();
        let golden = cell.get_or_insert_with(|| Golden::open(&module, &name));
        assert_eq!(golden.module, module, "one thread ran two tests");
        if update {
            golden.record(head, got);
            return;
        }
        let path = golden.path.display().to_string();
        let held = golden.held.get(order - 1).unwrap_or_else(|| {
            panic!("{path} has no check {head}; record it with ER_UPDATE_GOLDENS=1")
        });
        assert_eq!(held.head, head, "{path}: check {order} is another step");
        let want = held.lines.iter().fold(String::new(), |mut want, line| {
            let _ = writeln!(want, "{line}");
            want
        });
        assert!(
            got == want,
            "{path}: {head}: the result is not the golden\n--- golden\n{want}--- drawn\n{got}"
        );
    });
}

impl Golden {
    fn open(module: &str, name: &str) -> Self {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("goldens/parity")
            .join(module)
            .join(format!("{name}.txt"));
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        let held = decode(&path.display().to_string(), &text);
        Self {
            path,
            module: module.to_string(),
            held,
            recorded: Vec::new(),
        }
    }

    fn record(&mut self, head: String, text: &str) {
        let lines = text.lines().map(str::to_string).collect();
        self.recorded.push(Entry { head, lines });
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir).unwrap_or_else(|e| panic!("{e}"));
        }
        std::fs::write(&self.path, encode(&self.recorded)).unwrap_or_else(|e| panic!("{e}"));
    }
}

fn encode(entries: &[Entry]) -> String {
    let mut out = String::new();
    for (at, entry) in entries.iter().enumerate() {
        let changed = |base: &Entry| -> Option<Vec<usize>> {
            let same_shape = base.lines.len() == entry.lines.len()
                && base.head.split(' ').nth(1) == entry.head.split(' ').nth(1);
            same_shape.then(|| {
                (0..entry.lines.len())
                    .filter(|&line| base.lines[line] != entry.lines[line])
                    .collect()
            })
        };
        let base = entries[..at]
            .iter()
            .enumerate()
            .filter_map(|(order, base)| changed(base).map(|lines| (order + 1, lines)))
            .min_by_key(|(_, lines)| lines.len());
        match base {
            Some((order, lines)) if lines.len() < entry.lines.len() => {
                let _ = writeln!(out, "@@@ {} < {order:02}", entry.head);
                for line in lines {
                    let _ = writeln!(out, "{line:02}|{}", entry.lines[line]);
                }
            }
            _ => {
                let _ = writeln!(out, "@@@ {}", entry.head);
                for line in &entry.lines {
                    let _ = writeln!(out, "|{line}");
                }
            }
        }
    }
    out
}

fn decode(path: &str, text: &str) -> Vec<Entry> {
    let mut entries: Vec<Entry> = Vec::new();
    for (at, line) in text.lines().enumerate() {
        let at = at + 1;
        if let Some(head) = line.strip_prefix("@@@ ") {
            let (head, lines) = match head.rsplit_once(" < ") {
                Some((head, base)) => {
                    let earlier = base
                        .parse::<usize>()
                        .ok()
                        .filter(|base| (1..=entries.len()).contains(base));
                    let Some(base) = earlier else {
                        panic!(
                            "{path}:{at}: base `< {base}` is not an earlier check (1 to {})",
                            entries.len()
                        );
                    };
                    (head, entries[base - 1].lines.clone())
                }
                None => (head, Vec::new()),
            };
            entries.push(Entry {
                head: head.to_string(),
                lines,
            });
            continue;
        }
        let Some(entry) = entries.last_mut() else {
            panic!("{path}:{at}: a line before the first `@@@` check");
        };
        match line.split_once('|') {
            Some(("", rest)) => entry.lines.push(rest.to_string()),
            Some((index, rest)) => match index.parse::<usize>() {
                Ok(index) if index < entry.lines.len() => entry.lines[index] = rest.to_string(),
                _ => panic!(
                    "{path}:{at}: row `{index}` is past its base's {} rows",
                    entry.lines.len()
                ),
            },
            None => panic!("{path}:{at}: a line with no `|`"),
        }
    }
    entries
}

fn dump(order: usize, step: &str, text: &str) {
    let Some(dir) = std::env::var_os("ER_PARITY_DUMP") else {
        return;
    };
    let (module, name) = test_name();
    let step: String = short_step(step)
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let dir = std::path::Path::new(&dir).join(module);
    std::fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("{e}"));
    let file = dir.join(format!("{name}.{order:02}.{step}.txt"));
    std::fs::write(&file, text).unwrap_or_else(|e| panic!("{e}"));
}

pub(super) fn short_step(step: &str) -> String {
    let (code, modifiers) = match step.strip_prefix("KeyEvent { code: ") {
        Some(rest) => {
            let (code, rest) = rest.split_once(", modifiers: ").unwrap_or((rest, ""));
            let modifiers = rest
                .strip_prefix("KeyModifiers(")
                .and_then(|rest| rest.split_once(')'))
                .map_or("", |(modifiers, _)| modifiers);
            (code, modifiers)
        }
        None => (step, ""),
    };
    let code = match code
        .strip_prefix("Char('")
        .and_then(|c| c.strip_suffix("')"))
    {
        Some(c) => key_name(c),
        None => match code.strip_prefix("F(").and_then(|n| n.strip_suffix(')')) {
            Some(n) => format!("F{n}"),
            None => code.to_string(),
        },
    };
    let bits = u8::from_str_radix(modifiers.trim_start_matches("0x"), 16).unwrap_or(0);
    let held = |name: &str, bit: u8| modifiers.contains(name) || bits & bit != 0;
    let mut short = String::new();
    for (prefix, name, bit) in [
        ("C-", "CONTROL", 0b10),
        ("A-", "ALT", 0b100),
        ("S-", "SHIFT", 0b1),
    ] {
        if held(name, bit) {
            short.push_str(prefix);
        }
    }
    short + &code
}

fn key_name(key: &str) -> String {
    const ESCAPED: [(&str, &str); 6] = [
        ("\\n", "nl"),
        ("\\t", "tab"),
        ("\\r", "cr"),
        ("\\0", "nul"),
        ("\\\\", "backslash"),
        ("\\'", "quote"),
    ];
    const NAMES: [(&str, &str); 33] = [
        (" ", "Space"),
        ("<", "lt"),
        (">", "gt"),
        ("{", "lbrace"),
        ("}", "rbrace"),
        ("[", "lbracket"),
        ("]", "rbracket"),
        ("(", "lparen"),
        (")", "rparen"),
        ("/", "slash"),
        ("\\", "backslash"),
        ("?", "qmark"),
        ("!", "bang"),
        (",", "comma"),
        (".", "dot"),
        (";", "semicolon"),
        (":", "colon"),
        ("'", "quote"),
        ("\"", "dquote"),
        ("`", "backtick"),
        ("~", "tilde"),
        ("|", "pipe"),
        ("-", "minus"),
        ("+", "plus"),
        ("=", "eq"),
        ("_", "underscore"),
        ("@", "at"),
        ("#", "hash"),
        ("$", "dollar"),
        ("%", "percent"),
        ("^", "caret"),
        ("&", "amp"),
        ("*", "star"),
    ];
    if let Some((_, name)) = ESCAPED.iter().find(|(escaped, _)| *escaped == key) {
        return (*name).to_string();
    }
    let key = key.strip_prefix('\\').unwrap_or(key);
    NAMES
        .iter()
        .find(|(punct, _)| *punct == key)
        .map_or_else(|| key.to_string(), |(_, name)| (*name).to_string())
}

#[test]
fn every_golden_directory_is_a_frozen_module() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("goldens/parity");
    let dirs = std::fs::read_dir(&root).unwrap_or_else(|e| panic!("{e}"));
    for dir in dirs {
        let dir = dir.unwrap_or_else(|e| panic!("{e}")).path();
        if !dir.is_dir() {
            continue;
        }
        let module = dir
            .file_name()
            .map(|name| name.to_string_lossy().into_owned());
        let module = module.unwrap_or_default();
        assert!(
            FROZEN
                .iter()
                .any(|entry| entry.split("::").next() == Some(module.as_str())),
            "goldens/parity/{module} is not in FROZEN"
        );
        let source = std::fs::read_to_string(
            dir.with_extension("rs")
                .to_string_lossy()
                .replace("goldens/parity", "src/service"),
        )
        .unwrap_or_else(|e| panic!("{module}.rs: {e}"));
        let files = std::fs::read_dir(&dir).unwrap_or_else(|e| panic!("{e}"));
        for file in files {
            let path = file.unwrap_or_else(|e| panic!("{e}")).path();
            if path.extension().and_then(|ext| ext.to_str()) != Some("txt") {
                continue;
            }
            let test = path
                .file_stem()
                .map(|stem| stem.to_string_lossy().into_owned());
            let test = test.unwrap_or_default();
            assert!(
                frozen(&module, &test),
                "goldens/parity/{module}/{test}.txt is for a test FROZEN does not list"
            );
            assert!(
                source.contains(&format!("#[test]\nfn {test}() {{")),
                "goldens/parity/{module}/{test}.txt names no #[test] fn in {module}.rs"
            );
        }
    }
}

#[test]
fn a_broken_reference_names_the_file_and_line() {
    let frame = "@@@ 01 frame a\n|x\n|y\n";
    for (bad, said) in [
        ("@@@ 02 frame b < 0x\n00|z\n", "f:4: base `< 0x`"),
        ("@@@ 02 frame b < 00\n00|z\n", "f:4: base `< 00`"),
        ("@@@ 02 frame b < 02\n00|z\n", "f:4: base `< 02`"),
        ("@@@ 02 frame b < 01\n02|z\n", "f:5: row `02`"),
    ] {
        let text = format!("{frame}{bad}");
        let panic = std::panic::catch_unwind(|| decode("f", &text));
        let message = panic
            .err()
            .and_then(|e| e.downcast_ref::<String>().cloned())
            .unwrap_or_default();
        assert!(message.starts_with(said), "{bad}: {message}");
    }
}

#[test]
fn a_base_is_taken_only_from_the_same_kind() {
    let entry = |head: &str| Entry {
        head: head.to_string(),
        lines: vec!["[".to_string(), "  1".to_string(), "]".to_string()],
    };
    let entries = [
        entry("01 frame a"),
        entry("02 json b"),
        entry("03 frame c"),
        entry("04 json d"),
    ];
    let text = encode(&entries);
    assert!(text.contains("@@@ 02 json b\n|[\n"), "{text}");
    assert!(text.contains("@@@ 03 frame c < 01\n"), "{text}");
    assert!(text.contains("@@@ 04 json d < 02\n"), "{text}");
}

#[test]
fn a_delta_golden_decodes_to_the_frames_it_encodes() {
    let entry = |head: &str, lines: &[&str]| Entry {
        head: head.to_string(),
        lines: lines.iter().map(|line| (*line).to_string()).collect(),
    };
    let entries = [
        entry("01 frame start", &["a", "b", "", "styles 1"]),
        entry("02 frame k", &["a", "B", "", "styles 2"]),
        entry("03 json saved", &["{", "  \"x\": 1", "}"]),
        entry("04 frame Esc", &["a", "b", "", "styles 1"]),
        entry("05 frame j", &["x", "y", "z", "w"]),
    ];
    let text = encode(&entries);
    assert!(text.contains("@@@ 04 frame Esc < 01\n"), "{text}");
    let decoded = decode("unit", &text);
    assert_eq!(decoded.len(), entries.len());
    for (decoded, entry) in decoded.iter().zip(&entries) {
        assert_eq!(decoded.head, entry.head);
        assert_eq!(decoded.lines, entry.lines, "{text}");
    }
}

#[test]
fn key_steps_read_short() {
    let event = |code, modifiers| format!("{:?}", crossterm::event::KeyEvent::new(code, modifiers));
    use crossterm::event::{KeyCode, KeyModifiers};
    let cases = [
        (event(KeyCode::Up, KeyModifiers::NONE), "Up"),
        (event(KeyCode::Up, KeyModifiers::SHIFT), "S-Up"),
        (event(KeyCode::Char('k'), KeyModifiers::CONTROL), "C-k"),
        (event(KeyCode::Char('q'), KeyModifiers::NONE), "q"),
        (event(KeyCode::Char(' '), KeyModifiers::NONE), "Space"),
        (event(KeyCode::Char('<'), KeyModifiers::NONE), "lt"),
        (event(KeyCode::Char('>'), KeyModifiers::NONE), "gt"),
        (event(KeyCode::Char('{'), KeyModifiers::NONE), "lbrace"),
        (event(KeyCode::Char('}'), KeyModifiers::NONE), "rbrace"),
        (event(KeyCode::Char('/'), KeyModifiers::NONE), "slash"),
        (event(KeyCode::Char('?'), KeyModifiers::SHIFT), "S-qmark"),
        (event(KeyCode::Char('\''), KeyModifiers::NONE), "quote"),
        (event(KeyCode::Char('\\'), KeyModifiers::NONE), "backslash"),
        (event(KeyCode::Char('\n'), KeyModifiers::NONE), "nl"),
        (event(KeyCode::Char('\t'), KeyModifiers::NONE), "tab"),
        (event(KeyCode::Char('n'), KeyModifiers::NONE), "n"),
        (event(KeyCode::Char('t'), KeyModifiers::NONE), "t"),
        (format!("{:?}", KeyCode::Char('*')), "star"),
        (event(KeyCode::F(5), KeyModifiers::ALT), "A-F5"),
        (format!("{:?}", KeyCode::Char('U')), "U"),
        (format!("{:?}", KeyCode::PageDown), "PageDown"),
        ("start".to_string(), "start"),
    ];
    for (step, short) in cases {
        assert_eq!(short_step(&step), short, "{step}");
    }
}

#[test]
fn masks_keep_the_width_and_cover_only_the_runs_own_text() {
    let cases = [
        ("┌ /tmp/.tmpMLHFmN (Enter", "┌ /tmp/########## (Enter"),
        ("repos/.tmpAb12Cd-a1da9c47/b", "repos/###################/b"),
        ("· arena-1795569923677-1 · 1", "· ##################### · 1"),
        ("│  You  01:27:07", "│  You  ########"),
        ("at 09:30 ok", "at ##### ok"),
        ("123:45", "123:45"),
        ("12:345", "12:345"),
        ("f000.rs:12:34", "f000.rs:12:34"),
        ("12:34:567", "12:34:567"),
        ("[   +0s] [review] line-a", "######## [review] line-a"),
        ("[  +12s] x", "######## x"),
        ("[+1m05s] x", "######## x"),
        ("[x] [+s] [ 3s]", "[x] [+s] [ 3s]"),
        ("+2 -40 · 12 files · line 3", "+2 -40 · 12 files · line 3"),
    ];
    for (row, masked) in cases {
        assert_eq!(mask(row), masked);
        assert_eq!(mask(row).chars().count(), row.chars().count());
    }
}

#[test]
fn an_age_collapses_to_one_token_and_the_row_moves_up() {
    use ratatui::style::{Color, Modifier, Style};
    let dim = Style::default().add_modifier(Modifier::DIM);
    let history = |age: &str| {
        let mut buffer = Buffer::empty(ratatui::layout::Rect::new(0, 0, 50, 1));
        let (end, _) = buffer.set_stringn(0, 0, " feature · 3b3fb05 · ", 50, Style::default());
        let (end, _) = buffer.set_stringn(end, 0, age, 50, dim);
        buffer.set_string(end, 0, "  +2 -40", Style::default().fg(Color::Red));
        buffer
    };
    let now = stable_text(&history("9 years ago"));
    assert!(
        now.starts_with(" feature · 3b3fb05 · <age>  +2 -40"),
        "{now}"
    );
    for later in ["10 years ago", "1 year, 2 months ago", "3 days ago"] {
        assert_eq!(stable_text(&history(later)), now, "{later}");
    }
    let token = collapse_ages(&history("9 years ago").content);
    let symbols: String = token[21..26].iter().map(BufferCell::symbol).collect();
    assert_eq!(symbols, "<age>");
    for cell in &token[21..26] {
        assert!(
            cell.style().add_modifier.contains(Modifier::DIM),
            "{cell:?}"
        );
    }
    let mut row = Buffer::empty(ratatui::layout::Rect::new(0, 0, 40, 1));
    row.set_string(0, 0, "+ // fixed 3 days ago", Style::default());
    row.set_string(30, 0, "│", Style::default().fg(Color::Blue));
    let kept = collapse_ages(&row.content);
    assert_eq!(kept, row.content);
    let text = stable_text(&row);
    assert!(
        text.starts_with("+ // fixed 3 days ago         │"),
        "{text}"
    );
    for kept in ["1h ago", "12 files", "line 3 ago"] {
        let mut row = Buffer::empty(ratatui::layout::Rect::new(0, 0, 40, 1));
        row.set_string(0, 0, kept, Style::default());
        assert!(stable_text(&row).starts_with(kept), "{kept}");
    }
}
