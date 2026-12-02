//! Small pure formatters shared by the views.

use chrono::{DateTime, Local, NaiveDate, Utc};

/// Compact age: under 1 h `Nm`, under 1 day `Nh`, else `Nd`. A `then` in the future is `0m`.
pub fn age(then: DateTime<Utc>, now: DateTime<Utc>) -> String {
    let mins = (now - then).num_minutes().max(0);
    if mins < 60 {
        format!("{mins}m")
    } else if mins < 24 * 60 {
        format!("{}h", mins / 60)
    } else {
        format!("{}d", mins / (24 * 60))
    }
}

/// A project's age from its date-only `created`: `created today`, `created 1d ago`, `created 6d ago`.
/// Whole days, so a project made this morning never reads as `13h`.
pub fn created_age(created: NaiveDate, today: NaiveDate) -> String {
    match (today - created).num_days() {
        ..=0 => "created today".into(),
        n => format!("created {n}d ago"),
    }
}

/// The local date at `now`: `created` is written as a local date.
pub fn local_date(now: DateTime<Utc>) -> NaiveDate {
    now.with_timezone(&Local).date_naive()
}

#[cfg(test)]
mod tests {
    use chrono::Duration;

    use super::*;

    #[test]
    fn age_table() {
        let now = DateTime::parse_from_rfc3339("2026-03-01T12:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let cases = [
            (Duration::seconds(30), "0m"),
            (Duration::minutes(59), "59m"),
            (Duration::minutes(60), "1h"),
            (Duration::minutes(23 * 60 + 59), "23h"),
            (Duration::hours(24), "1d"),
            (Duration::days(6) + Duration::hours(5), "6d"),
            (Duration::minutes(-5), "0m"),
        ];
        for (ago, want) in cases {
            assert_eq!(age(now - ago, now), want, "{ago:?}");
        }
    }

    #[test]
    fn created_age_counts_days() {
        let d = |day| NaiveDate::from_ymd_opt(2026, 3, day).unwrap();
        assert_eq!(created_age(d(1), d(1)), "created today");
        assert_eq!(created_age(d(1), d(2)), "created 1d ago");
        assert_eq!(created_age(d(1), d(7)), "created 6d ago");
        assert_eq!(created_age(d(2), d(1)), "created today");
    }
}
