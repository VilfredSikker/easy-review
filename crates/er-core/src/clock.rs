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
