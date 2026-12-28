use std::time::{SystemTime, UNIX_EPOCH};

pub fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
        .unwrap_or(0)
}

pub fn now_epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn now_rfc3339() -> String {
    format_rfc3339_utc(now_epoch_secs())
}

pub fn format_rfc3339_utc(epoch_secs: u64) -> String {
    let days = i64::try_from(epoch_secs / 86_400).unwrap_or(i64::MAX);
    let seconds = epoch_secs % 86_400;
    let (year, month, day) = civil_from_days(days);
    let hour = seconds / 3_600;
    let minute = (seconds % 3_600) / 60;
    let second = seconds % 60;
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

pub fn parse_rfc3339_secs(value: &str) -> Option<i64> {
    let bytes = value.trim().as_bytes();
    if bytes.len() < 20 || !matches!(bytes[10], b'T' | b't') {
        return None;
    }
    let digits = |range: std::ops::Range<usize>| -> Option<i64> {
        let part = bytes.get(range)?;
        if !part.iter().all(u8::is_ascii_digit) {
            return None;
        }
        std::str::from_utf8(part).ok()?.parse().ok()
    };
    if bytes[4] != b'-' || bytes[7] != b'-' || bytes[13] != b':' || bytes[16] != b':' {
        return None;
    }
    let (year, month, day) = (digits(0..4)?, digits(5..7)?, digits(8..10)?);
    let (hour, minute, second) = (digits(11..13)?, digits(14..16)?, digits(17..19)?);
    if day > days_in_month(year, month) {
        return None;
    }
    if !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || hour > 23
        || minute > 59
        || second > 60
    {
        return None;
    }
    let mut rest = &bytes[19..];
    if rest.first() == Some(&b'.') {
        let fraction = rest[1..]
            .iter()
            .take_while(|byte| byte.is_ascii_digit())
            .count();
        if fraction == 0 {
            return None;
        }
        rest = &rest[1 + fraction..];
    }
    let offset = match rest {
        [b'Z' | b'z'] => 0,
        [sign @ (b'+' | b'-'), h1, h2, b':', m1, m2] => {
            let field = |a: u8, b: u8| -> Option<i64> {
                (a.is_ascii_digit() && b.is_ascii_digit())
                    .then(|| i64::from(a - b'0') * 10 + i64::from(b - b'0'))
            };
            let (hours, minutes) = (field(*h1, *h2)?, field(*m1, *m2)?);
            if hours > 23 || minutes > 59 {
                return None;
            }
            let total = hours * 3_600 + minutes * 60;
            if *sign == b'+' {
                total
            } else {
                -total
            }
        }
        _ => return None,
    };
    let days = days_from_civil(year, month, day);
    Some(days * 86_400 + hour * 3_600 + minute * 60 + second - offset)
}

const fn days_in_month(year: i64, month: i64) -> i64 {
    match month {
        2 if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let year_of_era = year - era * 400;
    let day_of_year = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let shifted = days + 719_468;
    let era = if shifted >= 0 {
        shifted
    } else {
        shifted - 146_096
    } / 146_097;
    let day_of_era = shifted - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = if month_prime < 10 {
        month_prime + 3
    } else {
        month_prime - 9
    };
    (
        if month <= 2 { year + 1 } else { year },
        u32::try_from(month).unwrap_or_default(),
        u32::try_from(day).unwrap_or_default(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rfc3339_parses_utc_offsets_and_fractions() {
        assert_eq!(parse_rfc3339_secs("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(
            parse_rfc3339_secs("2026-12-01T00:00:00Z"),
            Some(i64::try_from(1_796_083_200u64).unwrap())
        );
        assert_eq!(
            parse_rfc3339_secs("2026-12-01T02:00:00.250+02:00"),
            parse_rfc3339_secs("2026-12-01T00:00:00Z")
        );
        assert_eq!(
            parse_rfc3339_secs("2026-11-30T19:00:00-05:00"),
            parse_rfc3339_secs("2026-12-01T00:00:00Z")
        );
        assert!(parse_rfc3339_secs("2024-02-29T00:00:00Z").is_some());
        assert!(parse_rfc3339_secs("2000-02-29T00:00:00Z").is_some());
        for impossible in [
            "2026-02-29T00:00:00Z",
            "1900-02-29T00:00:00Z",
            "2026-04-31T00:00:00Z",
            "2026-02-30T00:00:00Z",
        ] {
            assert_eq!(parse_rfc3339_secs(impossible), None, "{impossible}");
        }
        for bad in [
            "",
            "2026-12-01",
            "2026-13-01T00:00:00Z",
            "2026-12-01T00:00:00",
            "2026-12-01T00:00:00.Z",
            "soon",
        ] {
            assert_eq!(parse_rfc3339_secs(bad), None, "{bad}");
        }
    }

    #[test]
    fn rfc3339_round_trips_the_formatter() {
        for secs in [0u64, 86_399, 1_796_083_200, 4_102_444_800] {
            assert_eq!(
                parse_rfc3339_secs(&format_rfc3339_utc(secs)),
                Some(i64::try_from(secs).unwrap())
            );
        }
    }

    #[test]
    fn the_two_clocks_agree_on_the_same_instant() {
        let before = now_epoch_secs();
        let ms = now_epoch_ms();
        let after = now_epoch_secs();
        assert!(ms / 1000 >= before && ms / 1000 <= after);
    }

    #[test]
    fn rfc3339_formatter_handles_epoch_and_leap_days() {
        assert_eq!(format_rfc3339_utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(format_rfc3339_utc(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(format_rfc3339_utc(4_107_542_400), "2100-03-01T00:00:00Z");
    }

    #[test]
    fn rfc3339_formatter_handles_the_end_of_the_first_day() {
        assert_eq!(format_rfc3339_utc(86_399), "1970-01-01T23:59:59Z");
    }

    #[test]
    fn rfc3339_formatter_rolls_into_the_second_day() {
        assert_eq!(format_rfc3339_utc(86_400), "1970-01-02T00:00:00Z");
    }

    #[test]
    fn rfc3339_formatter_handles_a_non_leap_year_boundary() {
        assert_eq!(format_rfc3339_utc(31_536_000), "1971-01-01T00:00:00Z");
    }

    #[test]
    fn rfc3339_formatter_handles_the_1972_leap_day() {
        assert_eq!(format_rfc3339_utc(68_169_600), "1972-02-29T00:00:00Z");
        assert_eq!(format_rfc3339_utc(68_256_000), "1972-03-01T00:00:00Z");
    }

    #[test]
    fn rfc3339_formatter_handles_a_modern_timestamp() {
        assert_eq!(format_rfc3339_utc(1_700_000_000), "2023-11-14T22:13:20Z");
    }

    #[test]
    fn rfc3339_formatter_handles_the_2024_leap_day() {
        assert_eq!(format_rfc3339_utc(1_709_251_199), "2024-02-29T23:59:59Z");
        assert_eq!(format_rfc3339_utc(1_709_251_200), "2024-03-01T00:00:00Z");
    }

    #[test]
    fn now_rfc3339_is_well_formed() {
        let now = now_rfc3339();
        assert_eq!(now.len(), 20, "got {now}");
        assert!(now.ends_with('Z'));
        let bytes = now.as_bytes();
        assert_eq!(bytes[4], b'-');
        assert_eq!(bytes[7], b'-');
        assert_eq!(bytes[10], b'T');
        assert_eq!(bytes[13], b':');
        assert_eq!(bytes[16], b':');
        let year: i64 = now.get(..4).unwrap().parse().unwrap();
        assert!(year >= 2024, "got year {year}");
    }
}
