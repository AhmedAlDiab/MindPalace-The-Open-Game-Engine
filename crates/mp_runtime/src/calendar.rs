//! UTC calendar dates and deterministic daily seeds.
//!
//! Games that do "puzzle of the day" need a date they can trust. On a phone
//! that is the wall clock; under `mp sim` it must be a fixed value or the run
//! stops being reproducible. [`GameApp::utc_date`](crate::GameApp::utc_date)
//! therefore reads a live clock by default and an explicit override in
//! simulation, and [`daily_seed`] turns a date into a stable `u64`.
//!
//! Only the Gregorian civil calendar is modelled. The conversion is Howard
//! Hinnant's `days_from_civil`/`civil_from_days` pair, which is exact for every
//! date in `i32` range and needs no lookup tables.

/// `(year, month, day)` in UTC, month and day one-based.
pub type UtcDate = (i32, u32, u32);

/// Seconds in one day.
const SECONDS_PER_DAY: i64 = 86_400;

/// Today's date in UTC.
///
/// Uses the live wall clock, independently of any game simulation override.
pub fn live_utc_date() -> UtcDate {
    let seconds = live_utc_timestamp_secs();
    civil_from_days(seconds.div_euclid(SECONDS_PER_DAY))
}

/// Whole seconds since the Unix epoch, truncated toward zero.
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
pub fn live_utc_timestamp_secs() -> i64 {
    (js_sys::Date::now() / 1_000.0) as i64
}

/// Whole seconds since the Unix epoch, truncated toward zero.
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
pub fn live_utc_timestamp_secs() -> i64 {
    match std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
        Ok(elapsed) => elapsed.as_secs().min(i64::MAX as u64) as i64,
        Err(error) => -(error.duration().as_secs().min(i64::MAX as u64) as i64),
    }
}

/// Days since 1970-01-01 for a civil date.
///
/// Months outside `1..=12` and days outside `1..=31` are clamped into range so
/// a hand-edited scene can never produce an out-of-range index.
pub fn days_from_civil(date: UtcDate) -> i64 {
    let (year, month, day) = normalise(date);
    let year = i64::from(year);
    let month = i64::from(month);
    let day = i64::from(day);
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let year_of_era = year - era * 400;
    let month_index = (month + 9) % 12;
    let day_of_year = (153 * month_index + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// Civil date for a count of days since 1970-01-01.
pub fn civil_from_days(days: i64) -> UtcDate {
    let days = days + 719_468;
    let era = if days >= 0 { days } else { days - 146_096 } / 146_097;
    let day_of_era = days - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    };
    (
        (year + i64::from(month <= 2)) as i32,
        month as u32,
        day as u32,
    )
}

/// Parse `YYYY-MM-DD`, rejecting impossible months and days.
pub fn parse_utc_date(text: &str) -> Option<UtcDate> {
    let text = text.trim();
    let mut parts = text.split('-');
    let year: i32 = parts.next()?.parse().ok()?;
    let month: u32 = parts.next()?.parse().ok()?;
    let day: u32 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    // Reject 2026-02-31 by round-tripping through the day count.
    let date = (year, month, day);
    (civil_from_days(days_from_civil(date)) == date).then_some(date)
}

/// Format as `YYYY-MM-DD` (zero padded, four-digit year assumed).
pub fn format_utc_date(date: UtcDate) -> String {
    let (year, month, day) = normalise(date);
    format!("{year:04}-{month:02}-{day:02}")
}

/// Stable seed for one calendar day and salt.
///
/// The same date and salt produce the same seed on every host, so a "daily
/// challenge" is identical for every player and for `mp sim --date`.
pub fn daily_seed(date: UtcDate, salt: u64) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64 ^ salt;
    for byte in days_from_civil(date).to_le_bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// Clamp month and day into a representable civil date.
fn normalise(date: UtcDate) -> UtcDate {
    let (year, month, day) = date;
    (year, month.clamp(1, 12), day.clamp(1, 31))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn epoch_and_known_dates_round_trip() {
        assert_eq!(days_from_civil((1970, 1, 1)), 0);
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        for date in [
            (1969, 12, 31),
            (2000, 2, 29),
            (2024, 2, 29),
            (2026, 1, 1),
            (2026, 12, 10),
            (2100, 3, 1),
        ] {
            let days = days_from_civil(date);
            assert_eq!(civil_from_days(days), date, "{date:?} at {days}");
        }
    }

    #[test]
    fn leap_day_shifts_the_following_day() {
        let feb28 = days_from_civil((2024, 2, 28));
        assert_eq!(civil_from_days(feb28 + 1), (2024, 2, 29));
        assert_eq!(civil_from_days(feb28 + 2), (2024, 3, 1));
        // 2023 is not a leap year.
        let feb28 = days_from_civil((2023, 2, 28));
        assert_eq!(civil_from_days(feb28 + 1), (2023, 3, 1));
    }

    #[test]
    fn parsing_rejects_impossible_dates() {
        assert_eq!(parse_utc_date("2026-01-01"), Some((2026, 1, 1)));
        assert_eq!(parse_utc_date("2024-02-29"), Some((2024, 2, 29)));
        for bad in [
            "2026-13-01",
            "2026-00-10",
            "2023-02-29",
            "2026-04-31",
            "2026-01",
            "2026-01-01-01",
            "yesterday",
            "",
        ] {
            assert_eq!(parse_utc_date(bad), None, "{bad}");
        }
    }

    #[test]
    fn formatting_is_zero_padded() {
        assert_eq!(format_utc_date((2026, 1, 1)), "2026-01-01");
        assert_eq!(format_utc_date((999, 12, 31)), "0999-12-31");
    }

    #[test]
    fn daily_seed_depends_on_date_and_salt_only() {
        let day = (2026, 1, 1);
        assert_eq!(daily_seed(day, 0), daily_seed(day, 0));
        assert_ne!(daily_seed(day, 0), daily_seed((2026, 1, 2), 0));
        assert_ne!(daily_seed(day, 0), daily_seed(day, 1));
        // Stable across hosts, so a challenge is never silently different.
        assert_eq!(daily_seed(day, 42), daily_seed((2026, 1, 1), 42));
    }

    #[test]
    fn out_of_range_fields_are_clamped_not_panicking() {
        assert_eq!(days_from_civil((2026, 0, 0)), days_from_civil((2026, 1, 1)));
        assert_eq!(format_utc_date((2026, 99, 99)), "2026-12-31");
    }
}
