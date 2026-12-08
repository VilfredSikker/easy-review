use serde_json::Value;

use super::ExportUiAnnotation;

const ELEMENT_CAP: usize = 200;
const INNER_CAP: usize = 80;
const NEARBY_CAP: usize = 160;
const VALUE_CAP: usize = 60;
const URL_CAP: usize = 80;
const KEPT_CLASSES: usize = 3;
const WHERE_STEPS: usize = 5;
const WHERE_SHORT: usize = 100;
const KEPT_ATTRS: [&str; 12] = [
    "href",
    "src",
    "id",
    "role",
    "aria-label",
    "data-testid",
    "alt",
    "name",
    "placeholder",
    "title",
    "for",
    "type",
];

pub(super) fn render_pin(out: &mut String, idx: usize, a: &ExportUiAnnotation) {
    let ctx = a.dom_context.as_ref();
    let where_line = where_line(a, ctx);
    let stale = if a.stale { " [stale]" } else { "" };
    let text = if a.text.is_empty() {
        "(no note)"
    } else {
        a.text.as_str()
    };
    let approx = if where_line.is_none() {
        "Approximate location — "
    } else {
        ""
    };
    out.push_str(&format!("- **Pin #{idx}** — {approx}{text}{stale}\n"));

    let outer = ctx.and_then(|c| str_at(c, "outer_html"));
    let (element, own_text) = match outer.and_then(compact_element) {
        Some((el, inner)) => (Some(el), Some(inner)),
        None => {
            let summary = ctx
                .and_then(|c| str_at(c, "summary"))
                .or(a.element_context.as_deref())
                .map(squash)
                .filter(|s| !s.is_empty());
            (summary.map(|s| cap(&s, ELEMENT_CAP)), None)
        }
    };
    let own_text = own_text
        .filter(|t| !t.is_empty())
        .or_else(|| {
            ctx.and_then(|c| c.get("node"))
                .and_then(|n| str_at(n, "text"))
                .map(squash)
        })
        .unwrap_or_default();
    if let Some(el) = element {
        out.push_str(&format!("  - Element: `{}`\n", tick(&el)));
    }

    let nearby = ctx
        .and_then(|c| str_at(c, "nearby_text"))
        .map(squash)
        .filter(|n| !n.is_empty() && *n != own_text);
    if let Some(n) = nearby {
        out.push_str(&format!(
            "  - Text around it: \"{}\"\n",
            window(&n, &own_text, NEARBY_CAP)
        ));
    }
    if let Some(w) = where_line {
        out.push_str(&format!("  - Where: `{}`\n", tick(&w)));
    }
}

fn str_at<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str)
}

fn squash(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn tick(s: &str) -> String {
    s.replace('`', "'")
}

fn cap(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

fn window(text: &str, own: &str, max: usize) -> String {
    let total = text.chars().count();
    if total <= max {
        return text.to_string();
    }
    let found = if own.is_empty() {
        None
    } else {
        text.find(own)
            .map(|b| text.char_indices().take_while(|(i, _)| *i < b).count())
    };
    let Some(own_start) = found else {
        return cap(text, max);
    };
    let own_len = own.chars().count();
    let start = own_start
        .saturating_sub(max.saturating_sub(own_len) / 2)
        .min(total - max);
    let body: String = text.chars().skip(start).take(max).collect();
    let lead = if start > 0 { "…" } else { "" };
    let trail = if start + max < total { "…" } else { "" };
    format!("{lead}{}{trail}", body.trim())
}

fn compact_element(outer: &str) -> Option<(String, String)> {
    let s = outer.trim();
    let rest = s.strip_prefix('<')?;
    if !rest.chars().next()?.is_ascii_alphabetic() {
        return None;
    }
    let chars: Vec<char> = rest.chars().collect();
    let mut i = 0;
    let mut quote: Option<char> = None;
    while i < chars.len() {
        let c = chars[i];
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None if c == '"' || c == '\'' => quote = Some(c),
            None if c == '>' => break,
            None => {}
        }
        i += 1;
    }
    let head: String = chars[..i.min(chars.len())].iter().collect();
    let tail: String = chars.get(i + 1..).unwrap_or(&[]).iter().collect();

    let name_end = head
        .find(|c: char| c.is_whitespace() || c == '/')
        .unwrap_or(head.len());
    let (tag, attr_src) = head.split_at(name_end);
    let attrs = parse_attrs(attr_src);

    let mut kept = String::new();
    let mut dropped = false;
    for (name, value) in &attrs {
        let lname = name.to_ascii_lowercase();
        if lname == "class" {
            let classes: Vec<&str> = value.split_whitespace().collect();
            if classes.is_empty() {
                continue;
            }
            dropped |= classes.len() > KEPT_CLASSES;
            let shown = classes[..classes.len().min(KEPT_CLASSES)].join(" ");
            kept.push_str(&format!(" class=\"{}\"", clip_value(&shown, VALUE_CAP)));
        } else if KEPT_ATTRS.contains(&lname.as_str()) {
            let limit = if lname == "href" || lname == "src" {
                URL_CAP
            } else {
                VALUE_CAP
            };
            kept.push_str(&format!(" {lname}=\"{}\"", clip_value(value, limit)));
        } else {
            dropped = true;
        }
    }
    let more = if dropped { " …" } else { "" };
    let inner = squash(&tail);
    let own = inner
        .split('<')
        .next()
        .map(str::trim)
        .unwrap_or_default()
        .to_string();
    let inner = cap(&inner, INNER_CAP);
    let el = format!("<{tag}{kept}{more}>{inner}");
    Some((cap(&el, ELEMENT_CAP), own))
}

fn clip_value(v: &str, max: usize) -> String {
    cap(&squash(v), max).replace('"', "'")
}

fn parse_attrs(s: &str) -> Vec<(String, String)> {
    let chars: Vec<char> = s.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        while i < chars.len() && (chars[i].is_whitespace() || chars[i] == '/') {
            i += 1;
        }
        let start = i;
        while i < chars.len() && !chars[i].is_whitespace() && chars[i] != '=' && chars[i] != '/' {
            i += 1;
        }
        if start == i {
            break;
        }
        let name: String = chars[start..i].iter().collect();
        let mut value = String::new();
        if i < chars.len() && chars[i] == '=' {
            i += 1;
            if i < chars.len() && (chars[i] == '"' || chars[i] == '\'') {
                let q = chars[i];
                i += 1;
                while i < chars.len() && chars[i] != q {
                    value.push(chars[i]);
                    i += 1;
                }
                i += 1;
            } else {
                while i < chars.len() && !chars[i].is_whitespace() {
                    value.push(chars[i]);
                    i += 1;
                }
            }
        }
        out.push((name, value));
    }
    out
}

fn where_line(a: &ExportUiAnnotation, ctx: Option<&Value>) -> Option<String> {
    let selector = a
        .selector
        .as_deref()
        .or_else(|| ctx.and_then(|c| str_at(c, "selector")))
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if let Some(sel) = selector {
        return Some(squash(&breadcrumb_from_selector(sel)));
    }
    let ctx = ctx?;
    let mut steps: Vec<String> = ctx
        .get("parent_chain")
        .and_then(Value::as_array)
        .map(|chain| chain.iter().rev().filter_map(node_step).collect())
        .unwrap_or_default();
    steps.extend(ctx.get("node").and_then(node_step));
    if steps.is_empty() {
        return None;
    }
    Some(join_steps(&steps))
}

fn node_step(node: &Value) -> Option<String> {
    let tag = str_at(node, "tag")?;
    let mut step = tag.to_string();
    if let Some(id) = str_at(node, "id").filter(|i| !i.is_empty()) {
        step.push('#');
        step.push_str(id);
    }
    if let Some(classes) = node.get("classes").and_then(Value::as_array) {
        for c in classes.iter().filter_map(Value::as_str).take(2) {
            step.push('.');
            step.push_str(c);
        }
    }
    Some(step)
}

fn breadcrumb_from_selector(sel: &str) -> String {
    let steps = split_steps(sel);
    if steps.len() <= WHERE_STEPS && sel.chars().count() <= WHERE_SHORT {
        return sel.to_string();
    }
    let trimmed: Vec<String> = steps.iter().map(|s| trim_step(s)).collect();
    join_steps(&trimmed)
}

fn split_steps(sel: &str) -> Vec<&str> {
    let mut steps = Vec::new();
    let mut depth = 0usize;
    let mut quote: Option<char> = None;
    let mut start = 0;
    for (i, c) in sel.char_indices() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None if depth > 0 && (c == '"' || c == '\'') => quote = Some(c),
            None if c == '[' => depth += 1,
            None if c == ']' => depth = depth.saturating_sub(1),
            None if depth == 0 && sel.get(i..).is_some_and(|r| r.starts_with(" > ")) => {
                steps.push(sel.get(start..i).unwrap_or_default());
                start = i + 3;
            }
            None => {}
        }
    }
    steps.push(sel.get(start..).unwrap_or_default());
    steps
}

fn trim_step(step: &str) -> String {
    if step.contains('[') {
        return step.to_string();
    }
    let (base, nth) = match step.find(":nth-of-type(") {
        Some(p) => step.split_at(p),
        None => (step, ""),
    };
    let mut out = String::new();
    let mut dots = 0;
    let mut escaped = false;
    for c in base.chars() {
        if escaped {
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else if c == '.' {
            dots += 1;
            if dots > 2 {
                break;
            }
        }
        out.push(c);
    }
    out.push_str(nth);
    out
}

fn join_steps<S: AsRef<str>>(steps: &[S]) -> String {
    let start = steps.len().saturating_sub(WHERE_STEPS);
    let body = steps[start..]
        .iter()
        .map(AsRef::as_ref)
        .collect::<Vec<_>>()
        .join(" > ");
    if start > 0 {
        format!("… > {body}")
    } else {
        body
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn pin(
        selector: Option<&str>,
        ctx: Option<Value>,
        summary: Option<&str>,
    ) -> ExportUiAnnotation {
        ExportUiAnnotation {
            url: "http://localhost:5173/docs/".into(),
            selector: selector.map(Into::into),
            box_x: 240.0,
            box_y: 380.0,
            text: "Should not look like a link".into(),
            stale: false,
            element_context: summary.map(Into::into),
            dom_context: ctx,
        }
    }

    fn render_one(a: &ExportUiAnnotation) -> String {
        let mut out = String::new();
        render_pin(&mut out, 1, a);
        out
    }

    fn rich_ctx() -> Value {
        json!({
            "selector": "main > section.hero.wide.extra > div.grid > p.mono > a.link",
            "summary": "a: Docs",
            "node": {"tag": "a", "text": "Docs", "classes": ["link"], "attrs": {"href": "https://example.test/docs"}},
            "rect": {"left": 1.0, "top": 2.0, "width": 3.0, "height": 4.0},
            "parent_chain": [
                {"tag": "p", "classes": ["mono"], "attrs": {"data-x": "y"}},
                {"tag": "div", "classes": ["grid"], "attrs": {}}
            ],
            "nearby_text": "See the Docs and the Guide for details",
            "outer_html": "<a class=\"link text-primary underline hover:x extra\" href=\"https://example.test/docs\" target=\"_blank\" data-foo=\"1\">Docs</a>"
        })
    }

    #[test]
    fn snapshot_of_one_pin() {
        let out = render_one(&pin(None, Some(rich_ctx()), None));
        assert_eq!(
            out,
            "- **Pin #1** — Should not look like a link\n\
             \x20 - Element: `<a class=\"link text-primary underline\" href=\"https://example.test/docs\" …>Docs</a>`\n\
             \x20 - Text around it: \"See the Docs and the Guide for details\"\n\
             \x20 - Where: `main > section.hero.wide.extra > div.grid > p.mono > a.link`\n"
        );
    }

    #[test]
    fn drops_rect_attrs_and_json() {
        let out = render_one(&pin(None, Some(rich_ctx()), None));
        for gone in [
            "rect",
            "left",
            "data-x",
            "```",
            "outer_html",
            "DOM context",
            "@ (",
        ] {
            assert!(!out.contains(gone), "{gone} leaked:\n{out}");
        }
        assert!(out.lines().count() <= 4);
    }

    #[test]
    fn long_values_and_text_are_trimmed() {
        let long = "x".repeat(400);
        let ctx = json!({
            "outer_html": format!("<a href=\"https://example.test/{long}\" id=\"top\" aria-label=\"{long}\">{long}</a>"),
            "nearby_text": format!("around {long}"),
            "node": {"tag": "a", "text": "other"}
        });
        let out = render_one(&pin(None, Some(ctx), None));
        let element = out.lines().find(|l| l.contains("Element:")).unwrap();
        assert!(element.contains("id=\"top\""));
        assert!(element.contains('…'));
        let inner = element.trim_start().trim_start_matches("- Element: `");
        assert!(
            inner.trim_end_matches('`').chars().count() <= ELEMENT_CAP,
            "{element}"
        );
        let near = out.lines().find(|l| l.contains("Text around")).unwrap();
        assert!(near.chars().count() < NEARBY_CAP + 30, "{near}");
    }

    #[test]
    fn long_selector_becomes_short_breadcrumb() {
        let sel = "html > body > div#app > main.a.b.c > section.d > div.e.f.g > ul.h > li.i:nth-of-type(2) > a.j.k.l:nth-of-type(1)";
        let out = render_one(&pin(Some(sel), None, None));
        assert!(
            out.contains("Where: `… > section.d > div.e.f > ul.h > li.i:nth-of-type(2) > a.j.k:nth-of-type(1)`"),
            "{out}"
        );
    }

    #[test]
    fn img_and_input_keep_the_attrs_an_agent_would_grep_for() {
        let img = json!({"outer_html": "<img src=\"/assets/logo.svg\" alt=\"Acme logo\" class=\"h-8 w-8\" loading=\"lazy\">"});
        let out = render_one(&pin(None, Some(img), None));
        assert!(
            out.contains(
                "Element: `<img class=\"h-8 w-8\" src=\"/assets/logo.svg\" alt=\"Acme logo\" …>`"
            ) || out.contains("src=\"/assets/logo.svg\" alt=\"Acme logo\""),
            "{out}"
        );
        let input = json!({"outer_html": "<input name=\"email\" placeholder=\"Email\" type=\"email\" title=\"t\" autocomplete=\"off\">"});
        let out = render_one(&pin(None, Some(input), None));
        assert!(
            out.contains("name=\"email\" placeholder=\"Email\" type=\"email\" title=\"t\" …>"),
            "{out}"
        );
        assert!(!out.contains("autocomplete"), "{out}");
    }

    #[test]
    fn nearby_window_centres_on_the_element_text() {
        let before = "alpha ".repeat(60);
        let after = " omega".repeat(60);
        let ctx = json!({
            "outer_html": "<li>Tenth item</li>",
            "nearby_text": format!("{before}Tenth item{after}"),
        });
        let out = render_one(&pin(None, Some(ctx), None));
        let near = out.lines().find(|l| l.contains("Text around")).unwrap();
        assert!(near.contains("Tenth item"), "{near}");
        assert!(near.contains("\"…") && near.contains("…\""), "{near}");
        assert!(near.chars().count() < NEARBY_CAP + 30, "{near}");
    }

    #[test]
    fn where_line_is_one_line_even_with_a_newline_in_the_selector() {
        let out = render_one(&pin(Some("div.a\n> p.b"), None, None));
        assert!(out.contains("Where: `div.a > p.b`"), "{out}");
    }

    #[test]
    fn bracket_contents_are_not_split_or_trimmed() {
        let sel =
            "html > body > div#app > main > section > div[data-x=\"a > b.c.d.e\"].k.l.m > a.j.k.l";
        let out = render_one(&pin(Some(sel), None, None));
        assert!(
            out.contains(
                "… > div#app > main > section > div[data-x=\"a > b.c.d.e\"].k.l.m > a.j.k"
            ),
            "{out}"
        );
    }

    #[test]
    fn nearby_equal_to_own_text_is_omitted() {
        let ctx = json!({
            "outer_html": "<button>Save</button>",
            "nearby_text": "Save",
        });
        let out = render_one(&pin(None, Some(ctx), None));
        assert!(!out.contains("Text around"), "{out}");
        assert!(out.contains("Element: `<button>Save</button>`"));
    }

    #[test]
    fn where_falls_back_to_parent_chain() {
        let ctx = json!({
            "outer_html": "<a>x</a>",
            "node": {"tag": "a", "classes": ["l"]},
            "parent_chain": [{"tag": "p", "classes": []}, {"tag": "main", "id": "root", "classes": []}]
        });
        let out = render_one(&pin(None, Some(ctx), None));
        assert!(out.contains("Where: `main#root > p > a.l`"), "{out}");
    }

    #[test]
    fn selector_and_summary_only_pin_still_renders() {
        let out = render_one(&pin(Some("button.primary"), None, Some("button: Save")));
        assert_eq!(
            out,
            "- **Pin #1** — Should not look like a link\n  - Element: `button: Save`\n  - Where: `button.primary`\n"
        );
    }

    #[test]
    fn no_context_pin_is_approximate() {
        let out = render_one(&pin(None, None, None));
        assert_eq!(
            out,
            "- **Pin #1** — Approximate location — Should not look like a link\n"
        );
    }

    #[test]
    fn non_html_outer_falls_back_to_summary() {
        let ctx = json!({"outer_html": "plain", "summary": "div: Hello"});
        let out = render_one(&pin(None, Some(ctx), None));
        assert!(out.contains("Element: `div: Hello`"), "{out}");
    }
}
