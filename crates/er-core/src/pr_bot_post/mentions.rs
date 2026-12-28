const ZERO_WIDTH_JOINER: char = '\u{200D}';

pub fn neutralize_mentions(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for (code, segment) in segments(text) {
        if code {
            out.push_str(&neutralize_code(segment));
        } else {
            out.push_str(&neutralize_prose(segment));
        }
    }
    out
}

fn segments(text: &str) -> Vec<(bool, &str)> {
    let mut out = Vec::new();
    let mut fence: Option<(char, usize)> = None;
    for line in text.split_inclusive('\n') {
        match fence {
            Some((mark, len)) => {
                if closes_fence(line, mark, len) {
                    fence = None;
                }
                out.push((true, line));
            }
            None => {
                if let Some(opened) = opens_fence(line) {
                    fence = Some(opened);
                    out.push((true, line));
                } else {
                    inline_segments(line, &mut out);
                }
            }
        }
    }
    out
}

fn fence_run(line: &str) -> Option<(char, usize, &str)> {
    let indent = line.len() - line.trim_start_matches(' ').len();
    if indent > 3 {
        return None;
    }
    let rest = line.get(indent..)?;
    let mark = rest.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let len = rest.len() - rest.trim_start_matches(mark).len();
    (len >= 3).then(|| (mark, len, rest.get(len..).unwrap_or_default()))
}

fn opens_fence(line: &str) -> Option<(char, usize)> {
    let (mark, len, info) = fence_run(line)?;
    (mark == '~' || !info.contains('`')).then_some((mark, len))
}

fn closes_fence(line: &str, mark: char, len: usize) -> bool {
    fence_run(line)
        .is_some_and(|(found, run, rest)| found == mark && run >= len && rest.trim().is_empty())
}

fn backtick_run(text: &str, from: usize) -> usize {
    text.get(from..)
        .map_or(0, |rest| rest.len() - rest.trim_start_matches('`').len())
}

fn inline_segments<'a>(line: &'a str, out: &mut Vec<(bool, &'a str)>) {
    let mut prose_from = 0;
    let mut at = 0;
    while let Some(found) = line.get(at..).and_then(|rest| rest.find('`')) {
        let open = at + found;
        let len = backtick_run(line, open);
        let mut search = open + len;
        let mut close = None;
        while let Some(next) = line.get(search..).and_then(|rest| rest.find('`')) {
            let candidate = search + next;
            let run = backtick_run(line, candidate);
            if run == len {
                close = Some(candidate + run);
                break;
            }
            search = candidate + run;
        }
        match close {
            Some(end) => {
                if open > prose_from {
                    out.push((false, line.get(prose_from..open).unwrap_or_default()));
                }
                out.push((true, line.get(open..end).unwrap_or_default()));
                prose_from = end;
                at = end;
            }
            None => at = open + len,
        }
    }
    if prose_from < line.len() {
        out.push((false, line.get(prose_from..).unwrap_or_default()));
    }
}

fn neutralize_code(code: &str) -> String {
    let mut out = String::with_capacity(code.len());
    let mut at = 0;
    while let Some(current) = code.get(at..).and_then(|rest| rest.chars().next()) {
        let rest = code.get(at..).unwrap_or_default();
        let token = if current == '@' {
            Some(1)
        } else if current == '&' {
            at_entity_len(rest)
        } else {
            None
        };
        if let Some(len) = token {
            let after = rest.get(len..).and_then(|tail| tail.chars().next());
            let exempt = follows_word(&out);
            out.push_str(rest.get(..len).unwrap_or_default());
            if !exempt && after.is_some_and(|c| c.is_ascii_alphanumeric() || c == '&') {
                out.push(ZERO_WIDTH_JOINER);
            }
            at += len;
        } else {
            out.push(current);
            at += current.len_utf8();
        }
    }
    out
}

fn at_entity_len(tail: &str) -> Option<usize> {
    let bytes = tail.as_bytes();
    if bytes.len() >= 8 && bytes[..8].eq_ignore_ascii_case(b"&commat;") {
        return Some(8);
    }
    if bytes.get(1) != Some(&b'#') {
        return None;
    }
    let hex = matches!(bytes.get(2), Some(b'x' | b'X'));
    let start = if hex { 3 } else { 2 };
    let digits = bytes[start..]
        .iter()
        .take_while(|byte| {
            if hex {
                byte.is_ascii_hexdigit()
            } else {
                byte.is_ascii_digit()
            }
        })
        .count();
    if digits == 0 {
        return None;
    }
    let number = std::str::from_utf8(&bytes[start..start + digits]).ok()?;
    let wanted = if hex { "40" } else { "64" };
    if number.trim_start_matches('0') != wanted {
        return None;
    }
    let end = start + digits;
    Some(if bytes.get(end) == Some(&b';') {
        end + 1
    } else {
        end
    })
}

fn decode_at_entities(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('&') {
        out.push_str(before);
        let tail = rest.get(before.len()..).unwrap_or_default();
        match at_entity_len(tail).and_then(|len| tail.get(len..)) {
            Some(next) => {
                out.push('@');
                rest = next;
            }
            None => {
                out.push('&');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

fn neutralize_prose(text: &str) -> String {
    let text = decode_at_entities(text);
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(current) = chars.next() {
        let exempt = current == '@' && follows_word(&out);
        out.push(current);
        if current == '@' && !exempt && chars.peek() != Some(&ZERO_WIDTH_JOINER) {
            out.push(ZERO_WIDTH_JOINER);
        }
    }
    out
}

fn follows_word(before: &str) -> bool {
    let start = before.trim_end_matches(|c: char| c.is_ascii_alphanumeric());
    let word = before.len() - start.len();
    let in_reference = start.ends_with("&#") || (start.ends_with('&') && word > 1);
    word > 0 && !in_reference
}
