//! Small pure formatters shared by the views.

use chrono::{DateTime, Utc};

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
}
