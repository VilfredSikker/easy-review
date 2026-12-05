const MAX_HEADING_LEVEL: usize = 6;

#[derive(Debug)]
struct Line {
    text: String,
    heading: Option<(usize, String)>,
}

fn strip_comments(line: &str, in_comment: &mut bool) -> String {
    let mut visible = String::new();
    let mut rest = line;
    loop {
        if *in_comment {
            match rest.find("-->") {
                Some(end) => {
                    rest = &rest[end + 3..];
                    *in_comment = false;
                }
                None => return visible,
            }
        } else {
            match rest.find("<!--") {
                Some(start) => {
                    visible.push_str(&rest[..start]);
                    rest = &rest[start + 4..];
                    *in_comment = true;
                }
                None => {
                    visible.push_str(rest);
                    return visible;
                }
            }
        }
    }
}

fn heading_of(line: &str) -> Option<(usize, String)> {
    let trimmed = line.trim();
    let level = trimmed.chars().take_while(|c| *c == '#').count();
    if level == 0 || level > MAX_HEADING_LEVEL {
        return None;
    }
    let rest = trimmed[level..].strip_prefix(' ')?;
    let text = rest.trim().trim_end_matches('#').trim();
    if text.is_empty() {
        return None;
    }
    Some((level, text.to_string()))
}

fn lines(document: &str) -> Vec<Line> {
    let mut parsed = Vec::new();
    let mut fence: Option<String> = None;
    let mut in_comment = false;
    for line in document.lines() {
        if let Some(marker) = fence.clone() {
            parsed.push(Line {
                text: line.to_string(),
                heading: None,
            });
            if line.trim_start().starts_with(&marker) {
                fence = None;
            }
            continue;
        }
        let visible = strip_comments(line, &mut in_comment);
        let trimmed = visible.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            fence = Some(trimmed.chars().take(3).collect());
            parsed.push(Line {
                text: visible,
                heading: None,
            });
            continue;
        }
        let heading = if in_comment {
            None
        } else {
            heading_of(&visible)
        };
        parsed.push(Line {
            text: visible,
            heading,
        });
    }
    parsed
}

fn normalize(heading: &str) -> String {
    heading
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn template_headings(template: &str) -> Vec<String> {
    lines(template)
        .into_iter()
        .filter_map(|line| line.heading.map(|(_, text)| text))
        .collect()
}

fn body_sections(body: &str) -> Vec<(String, bool)> {
    let parsed = lines(body);
    let mut sections = Vec::new();
    for (index, line) in parsed.iter().enumerate() {
        let Some((level, heading)) = &line.heading else {
            continue;
        };
        let next = parsed
            .iter()
            .skip(index + 1)
            .position(|later| later.heading.as_ref().is_some_and(|(l, _)| l <= level));
        let end = next.map_or(parsed.len(), |offset| index + 1 + offset);
        let empty = parsed[index + 1..end]
            .iter()
            .all(|content| content.text.trim().is_empty());
        sections.push((normalize(heading), empty));
    }
    sections
}

pub fn missing_template_headings(body: &str, template: Option<&str>) -> Vec<String> {
    let Some(template) = template else {
        return Vec::new();
    };
    let sections = body_sections(body);
    let mut missing: Vec<String> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    for heading in template_headings(template) {
        let key = normalize(&heading);
        if seen.contains(&key) {
            continue;
        }
        seen.push(key.clone());
        let present = sections.iter().find(|(section, _)| *section == key);
        if present.is_none_or(|(_, empty)| *empty) {
            missing.push(heading);
        }
    }
    missing
}

#[cfg(test)]
mod tests {
    use super::missing_template_headings;

    const TEMPLATE: &str =
        "## The Problem\n\n<!-- what breaks -->\n\n## How we fix\n\n<!-- the change -->\n";

    fn gaps(body: &str, template: &str) -> Vec<String> {
        missing_template_headings(body, Some(template))
    }

    #[test]
    fn a_template_heading_absent_from_the_body_is_a_gap() {
        let body = "## How we fix\n\nAdd the check.\n";
        assert_eq!(gaps(body, TEMPLATE), vec!["The Problem"]);
    }

    #[test]
    fn a_template_heading_with_no_content_under_it_is_a_gap() {
        let body = "## The Problem\n\n## How we fix\n\nAdd the check.\n";
        assert_eq!(gaps(body, TEMPLATE), vec!["The Problem"]);
    }

    #[test]
    fn a_body_with_no_template_has_no_gaps() {
        assert_eq!(
            missing_template_headings("## Anything\n", None),
            Vec::<String>::new()
        );
        assert_eq!(
            missing_template_headings("", Some("")),
            Vec::<String>::new()
        );
        assert_eq!(
            missing_template_headings("", Some("no headings here")),
            Vec::<String>::new()
        );
    }

    #[test]
    fn a_filled_body_has_no_gaps() {
        let body = "## The Problem\n\nUsers cannot see the gaps.\n\n## How we fix\n\n- report them\n- render them\n";
        assert_eq!(gaps(body, TEMPLATE), Vec::<String>::new());
    }

    #[test]
    fn headings_match_regardless_of_level_case_and_spacing() {
        let body = "### the   problem\n\nSomething.\n\n# How We Fix\n\nSomething.\n";
        assert_eq!(gaps(body, TEMPLATE), Vec::<String>::new());
    }

    #[test]
    fn a_section_whose_only_text_is_template_comments_is_empty() {
        let body = "## The Problem\n\n<!-- what breaks -->\n\n## How we fix\n\nChanged.\n";
        assert_eq!(gaps(body, TEMPLATE), vec!["The Problem"]);
    }

    #[test]
    fn a_heading_inside_a_code_fence_is_not_content() {
        let body = "## The Problem\n\n```\n## How we fix\n```\n\n## How we fix\n\nChanged.\n";
        assert_eq!(gaps(body, TEMPLATE), Vec::<String>::new());
    }

    #[test]
    fn a_fenced_heading_does_not_fill_a_missing_section() {
        let body = "```\n## The Problem\nNot prose, just code.\n```\n\n## How we fix\n\nChanged.\n";
        assert_eq!(gaps(body, TEMPLATE), vec!["The Problem"]);
    }

    #[test]
    fn a_section_with_a_filled_subsection_has_content() {
        let template = "## How we fix\n";
        let body = "## How we fix\n\n### Details\n\nChanged the check.\n";
        assert_eq!(gaps(body, template), Vec::<String>::new());
    }

    #[test]
    fn an_empty_template_heading_is_checked_like_any_other() {
        let template = "## Checklist\n\n- [ ] item\n";
        assert_eq!(
            gaps("## Checklist\n\n- [x] item\n", template),
            Vec::<String>::new()
        );
    }
}
