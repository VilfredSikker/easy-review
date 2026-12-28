#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Open,
    ChangedSince,
    Resolved,
    Dismissed,
    Detached,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StatusFacts {
    pub resolved: bool,
    pub dismissed: bool,
    pub detached: bool,
    pub changed_since: bool,
}

pub const fn status(facts: StatusFacts) -> Status {
    if facts.dismissed {
        Status::Dismissed
    } else if facts.resolved {
        Status::Resolved
    } else if facts.detached {
        Status::Detached
    } else if facts.changed_since {
        Status::ChangedSince
    } else {
        Status::Open
    }
}

#[derive(Debug, Clone, Copy)]
pub struct StoredCode<'a> {
    pub line_text: &'a [String],
    pub context_before: &'a [String],
    pub line_content: &'a str,
    pub context_after: &'a [String],
}

pub fn code_at_the_time<'a>(code: &StoredCode<'a>) -> Vec<(&'a str, bool)> {
    if !code.line_text.is_empty() {
        return code
            .line_text
            .iter()
            .map(|line| (line.as_str(), true))
            .collect();
    }
    if code.line_content.is_empty()
        && code.context_before.is_empty()
        && code.context_after.is_empty()
    {
        return Vec::new();
    }
    let context = |lines: &'a [String]| lines.iter().map(|line| (line.as_str(), false));
    context(code.context_before)
        .chain((!code.line_content.is_empty()).then_some((code.line_content, true)))
        .chain(context(code.context_after))
        .collect()
}

pub fn instant(at: &str) -> Option<i64> {
    let at = at.trim();
    let (date, time) = at.split_once(['T', 't', ' '])?;
    let mut date = date.split('-');
    let year = number(date.next()?, 4)?;
    let month = number(date.next()?, 2)?;
    let day = number(date.next()?, 2)?;
    if date.next().is_some() || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let zone_at = time.find(['Z', 'z', '+', '-']).unwrap_or(time.len());
    let (clock, zone) = time.split_at(zone_at);
    let (clock, fraction) = clock.split_once('.').unwrap_or((clock, "0"));
    if fraction.is_empty() || !fraction.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let mut clock = clock.split(':');
    let hour = number(clock.next()?, 2)?;
    let minute = number(clock.next()?, 2)?;
    let second = clock.next().map_or(Some(0), |s| number(s, 2))?;
    if clock.next().is_some() || hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    let offset = zone_offset(zone)?;
    let days = days_from_civil(year, month, day);
    Some(days * 86_400 + hour * 3_600 + minute * 60 + second - offset)
}

fn number(text: &str, width: usize) -> Option<i64> {
    if text.len() != width || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

fn zone_offset(zone: &str) -> Option<i64> {
    if zone.is_empty() || zone.eq_ignore_ascii_case("z") {
        return Some(0);
    }
    let sign = match zone.as_bytes().first()? {
        b'+' => 1,
        b'-' => -1,
        _ => return None,
    };
    let rest = zone.get(1..)?;
    let (hours, minutes) = rest
        .split_once(':')
        .or_else(|| (rest.len() == 4 && rest.is_ascii()).then(|| rest.split_at(2)))?;
    let hours = number(hours, 2)?;
    let minutes = number(minutes, 2)?;
    if hours > 23 || minutes > 59 {
        return None;
    }
    Some(sign * (hours * 3_600 + minutes * 60))
}

const fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let year_of_era = year - era * 400;
    let day_of_year = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

pub fn in_time_order<T>(rows: &mut [T], at: impl Fn(&T) -> &str) {
    rows.sort_by_cached_key(|row| instant(at(row)).map_or((1, 0), |at| (0, at)));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(text: &[&str]) -> Vec<String> {
        text.iter().map(|line| (*line).to_string()).collect()
    }

    #[test]
    fn an_offset_is_read_as_the_same_instant() {
        assert_eq!(
            instant("2026-12-20T10:00:00Z"),
            instant("2026-12-20T11:00:00+01:00")
        );
        assert_eq!(
            instant("2026-12-20T10:00:00.123Z"),
            instant("2026-12-20T05:00:00-05:00")
        );
        assert_eq!(instant("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(instant(""), None);
        assert_eq!(instant("yesterday"), None);
        assert_eq!(
            instant("2026-12-20T10:00:00+0100"),
            instant("2026-12-20T09:00:00Z")
        );
        for hostile in [
            "99999999999999999-01-01T00:00:00Z",
            "-9999-01-01T00:00:00Z",
            "2026-12-20T10:00:00.x1Z",
            "2026-12-20T10:00:00.Z",
            "2026-12-20T10:00:00+1:00",
            "2026-12-20T10:00:00+01:0",
            "2026-12-20T10:00:00+99:00",
            "2026-12-20T10:00:00+01:00:00",
            "2026-12-20T+1:00:00Z",
            "2026-12-20T10:00:00Q",
            "2026-12-20T10:00:00+aé1",
        ] {
            assert_eq!(instant(hostile), None, "{hostile}");
        }
    }

    #[test]
    fn rows_run_oldest_first_and_undated_last_keeping_ties_in_order() {
        let mut rows = vec![
            ("undated", ""),
            ("late", "2026-12-20T12:00:00Z"),
            ("tie-a", "2026-12-20T10:00:00Z"),
            ("tie-b", "2026-12-20T11:00:00+01:00"),
            ("early", "2026-12-19T23:00:00Z"),
        ];
        in_time_order(&mut rows, |row| row.1);
        let names: Vec<_> = rows.iter().map(|row| row.0).collect();
        assert_eq!(names, ["early", "tie-a", "tie-b", "late", "undated"]);
    }

    #[test]
    fn a_closed_item_stays_closed_whatever_its_lines_did() {
        let detached = StatusFacts {
            detached: true,
            changed_since: true,
            ..StatusFacts::default()
        };
        assert_eq!(status(detached), Status::Detached);
        assert_eq!(
            status(StatusFacts {
                resolved: true,
                ..detached
            }),
            Status::Resolved
        );
        assert_eq!(
            status(StatusFacts {
                dismissed: true,
                resolved: true,
                ..detached
            }),
            Status::Dismissed
        );
        assert_eq!(
            status(StatusFacts {
                changed_since: true,
                ..StatusFacts::default()
            }),
            Status::ChangedSince
        );
        assert_eq!(status(StatusFacts::default()), Status::Open);
    }

    #[test]
    fn code_at_the_time_is_line_text_else_the_line_with_its_context() {
        let text = lines(&["a", "b"]);
        let before = lines(&["x"]);
        let after = lines(&["z"]);
        let stored = StoredCode {
            line_text: &text,
            context_before: &before,
            line_content: "a",
            context_after: &after,
        };
        assert_eq!(code_at_the_time(&stored), [("a", true), ("b", true)]);
        let older = StoredCode {
            line_text: &[],
            ..stored
        };
        assert_eq!(
            code_at_the_time(&older),
            [("x", false), ("a", true), ("z", false)]
        );
        let none = StoredCode {
            line_text: &[],
            context_before: &[],
            line_content: "",
            context_after: &[],
        };
        assert!(code_at_the_time(&none).is_empty());
    }
}
