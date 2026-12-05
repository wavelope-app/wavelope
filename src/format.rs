//! Dates, sizes, and the text of replies and forwards.

use chrono::{DateTime, Datelike, Days, Local, Utc};

use crate::store::Email;

/// A list row's time: `14:05` today, `Yesterday`, `3 Dec` this year, `3 Dec 2025` before.
pub fn list_time(time: DateTime<Utc>, now: DateTime<Local>) -> String {
    let local = time.with_timezone(&Local);
    let (day, today) = (local.date_naive(), now.date_naive());
    if day == today {
        local.format("%H:%M").to_string()
    } else if Some(day) == today.pred_opt() {
        "Yesterday".into()
    } else if day.year() == today.year() {
        local.format("%-d %b").to_string()
    } else {
        local.format("%-d %b %Y").to_string()
    }
}

/// The heading a message falls under in the archive, by its date: `Today`, `Yesterday`,
/// `This week`, `Last week` (weeks start on Monday), `Earlier this month`, then a month: `November`
/// this year, `October 2025` before.
pub fn date_heading(time: DateTime<Utc>, now: DateTime<Local>) -> String {
    let day = time.with_timezone(&Local).date_naive();
    let today = now.date_naive();
    let this_week = today - Days::new(today.weekday().num_days_from_monday().into());
    let last_week = this_week - Days::new(7);
    if day >= today {
        "Today".into()
    } else if Some(day) == today.pred_opt() {
        "Yesterday".into()
    } else if day >= this_week {
        "This week".into()
    } else if day >= last_week {
        "Last week".into()
    } else if (day.year(), day.month()) == (today.year(), today.month()) {
        "Earlier this month".into()
    } else if day.year() == today.year() {
        day.format("%B").to_string()
    } else {
        day.format("%B %Y").to_string()
    }
}

/// `Friday, 4 December 2026 at 14:05`
pub fn full_date(time: DateTime<Utc>) -> String {
    time.with_timezone(&Local)
        .format("%A, %-d %B %Y at %H:%M")
        .to_string()
}

/// `4 Dec 2026`
pub fn short_date(time: DateTime<Utc>) -> String {
    time.with_timezone(&Local).format("%-d %b %Y").to_string()
}

/// An attachment's size as Finder shows it (1 KB is 1000 bytes).
pub fn size(bytes: u64) -> String {
    match bytes {
        0..1_000 => format!("{bytes} bytes"),
        1_000..1_000_000 => format!("{} KB", (bytes as f64 / 1e3).round()),
        1_000_000..1_000_000_000 => format!("{:.1} MB", bytes as f64 / 1e6),
        _ => format!("{:.1} GB", bytes as f64 / 1e9),
    }
}

/// `Re: Subject`, without piling up `Re: Re:`.
pub fn reply_subject(subject: &str) -> String {
    prefixed("Re:", subject)
}

pub fn forward_subject(subject: &str) -> String {
    prefixed("Fwd:", subject)
}

fn prefixed(prefix: &str, subject: &str) -> String {
    let subject = subject.trim();
    let lowercase = subject.to_lowercase();
    if lowercase.starts_with(&prefix.to_lowercase()) {
        subject.to_string()
    } else {
        format!("{prefix} {subject}")
    }
}

/// The body of a reply: room to write, then the message quoted.
pub fn reply_body(email: &Email) -> String {
    let quoted: Vec<String> = email
        .body
        .trim_end()
        .lines()
        .map(|line| {
            if line.is_empty() {
                ">".to_string()
            } else {
                format!("> {line}")
            }
        })
        .collect();
    format!(
        "\n\nOn {}, {} wrote:\n{}",
        full_date(email.received_at),
        email.from.display(),
        quoted.join("\n")
    )
}

pub fn forward_body(email: &Email) -> String {
    format!(
        "\n\n---------- Forwarded message ----------\nFrom: {}\nDate: {}\nSubject: {}\nTo: {}\n\n{}",
        email.from.display(),
        full_date(email.received_at),
        email.subject,
        email.to,
        email.body.trim_end()
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn list_times_relative_to_now() {
        let now = Local.with_ymd_and_hms(2026, 12, 5, 15, 0, 0).unwrap();
        let at = |y, m, d, h| {
            Local
                .with_ymd_and_hms(y, m, d, h, 4, 0)
                .unwrap()
                .with_timezone(&Utc)
        };
        assert_eq!(list_time(at(2026, 12, 5, 9), now), "09:04");
        assert_eq!(list_time(at(2026, 12, 4, 23), now), "Yesterday");
        assert_eq!(list_time(at(2026, 3, 1, 9), now), "1 Mar");
        assert_eq!(list_time(at(2025, 12, 24, 9), now), "24 Dec 2025");
    }

    #[test]
    fn date_headings_relative_to_now() {
        let at = |y, m, d| {
            Local
                .with_ymd_and_hms(y, m, d, 12, 0, 0)
                .unwrap()
                .with_timezone(&Utc)
        };
        // Saturday, 5 December 2026: this week started on Monday the 30th.
        let now = Local.with_ymd_and_hms(2026, 12, 5, 15, 0, 0).unwrap();
        let heading = |y, m, d| date_heading(at(y, m, d), now);
        assert_eq!(heading(2026, 12, 5), "Today");
        assert_eq!(heading(2026, 12, 4), "Yesterday");
        assert_eq!(heading(2026, 12, 2), "This week");
        assert_eq!(heading(2026, 11, 30), "This week");
        assert_eq!(heading(2026, 11, 29), "Last week");
        assert_eq!(heading(2026, 11, 23), "Last week");
        assert_eq!(heading(2026, 11, 22), "November");
        assert_eq!(heading(2026, 1, 10), "January");
        assert_eq!(heading(2025, 10, 15), "October 2025");
        // Sunday the 20th: the 3rd is earlier this month.
        let now = Local.with_ymd_and_hms(2026, 12, 20, 9, 0, 0).unwrap();
        assert_eq!(date_heading(at(2026, 12, 19), now), "Yesterday");
        assert_eq!(date_heading(at(2026, 12, 14), now), "This week");
        assert_eq!(date_heading(at(2026, 12, 7), now), "Last week");
        assert_eq!(date_heading(at(2026, 12, 3), now), "Earlier this month");
        // On a Monday, yesterday is last week, and says so.
        let now = Local.with_ymd_and_hms(2026, 12, 7, 9, 0, 0).unwrap();
        assert_eq!(date_heading(at(2026, 12, 6), now), "Yesterday");
        assert_eq!(date_heading(at(2026, 12, 5), now), "Last week");
    }

    #[test]
    fn sizes() {
        assert_eq!(size(999), "999 bytes");
        assert_eq!(size(12_400), "12 KB");
        assert_eq!(size(1_450_000), "1.4 MB");
    }

    #[test]
    fn subjects_get_one_prefix() {
        assert_eq!(reply_subject("Hello"), "Re: Hello");
        assert_eq!(reply_subject("RE: Hello"), "RE: Hello");
        assert_eq!(forward_subject(" Hello "), "Fwd: Hello");
    }
}
