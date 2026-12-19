//! When, as a list row and a writer's line say it, in the phone's time zone.

use chrono::{DateTime, Datelike, Local, Timelike, Utc};

/// Days between `at`'s local day and `now`'s: 0 today, 1 yesterday.
fn days_ago(at: DateTime<Local>, now: DateTime<Local>) -> i64 {
    (now.date_naive() - at.date_naive()).num_days()
}

const WEEKDAYS: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];
const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

fn weekday(at: DateTime<Local>) -> &'static str {
    WEEKDAYS[at.weekday().num_days_from_monday() as usize]
}

fn month(at: DateTime<Local>) -> &'static str {
    MONTHS[at.month0() as usize]
}

/// A list row's: 9:41 today, Yesterday, Thu this week, Dec 7 before.
pub fn short(at: DateTime<Utc>, now: DateTime<Utc>) -> String {
    let (at, now) = (at.with_timezone(&Local), now.with_timezone(&Local));
    match days_ago(at, now) {
        ..=0 => format!("{}:{:02}", at.hour(), at.minute()),
        1 => "Yesterday".into(),
        2..=6 => weekday(at)[..3].into(),
        _ => format!("{} {}", &month(at)[..3], at.day()),
    }
}

/// A writer's: 12 minutes ago, 3 hours ago, Yesterday, Thursday, December 7.
pub fn long(at: DateTime<Utc>, now: DateTime<Utc>) -> String {
    let minutes = (now - at).num_minutes();
    let (at, now) = (at.with_timezone(&Local), now.with_timezone(&Local));
    let days = days_ago(at, now);
    if minutes < 60 && days <= 0 {
        return match minutes.max(1) {
            1 => "1 minute ago".into(),
            n => format!("{n} minutes ago"),
        };
    }
    match days {
        ..=0 => match (minutes as f64 / 60.0).round() as i64 {
            1 => "1 hour ago".into(),
            n => format!("{n} hours ago"),
        },
        1 => "Yesterday".into(),
        2..=6 => weekday(at).into(),
        _ => format!("{} {}", month(at), at.day()),
    }
}

/// An attachment's size: 118 bytes, 47 KB, 1.2 MB.
pub fn size(bytes: i64) -> String {
    if bytes < 1024 {
        format!("{bytes} bytes")
    } else if bytes < 1024 * 1024 {
        format!("{} KB", (bytes as f64 / 1024.0).round())
    } else {
        format!("{:.1} MB", bytes as f64 / 1_048_576.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Duration, TimeZone};

    #[test]
    fn says_when() {
        let now = Local
            .with_ymd_and_hms(2026, 12, 19, 9, 41, 0)
            .unwrap()
            .to_utc();
        assert_eq!(short(now - Duration::minutes(90), now), "8:11");
        assert_eq!(short(now - Duration::hours(20), now), "Yesterday");
        assert_eq!(short(now - Duration::hours(98), now), "Tue");
        assert_eq!(short(now - Duration::hours(288), now), "Dec 7");
        assert_eq!(long(now - Duration::minutes(90), now), "2 hours ago");
        assert_eq!(long(now - Duration::hours(3), now), "3 hours ago");
        assert_eq!(long(now - Duration::minutes(12), now), "12 minutes ago");
        assert_eq!(long(now - Duration::hours(50), now), "Thursday");
        assert_eq!(long(now - Duration::hours(288), now), "December 7");
        assert_eq!(size(118), "118 bytes");
        assert_eq!(size(48_200), "47 KB");
        assert_eq!(size(1_258_291), "1.2 MB");
    }
}
