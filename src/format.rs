//! Dates, sizes, and the text of replies and forwards.

use chrono::{DateTime, Datelike, Days, Local, Utc};

use crate::rich::{self, Rich};
use crate::store::Email;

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

/// How long ago, in words, to stand on its own: `Just now`, `5 minutes ago`, `3 hours ago`,
/// `Yesterday`, `4 days ago`, `2 weeks ago`, `3 months ago`, `2 years ago`. Under a day it counts
/// hours; past that, days on the calendar.
pub fn time_ago(time: DateTime<Utc>, now: DateTime<Local>) -> String {
    let plural = |count: i64, unit: &str| {
        if count == 1 {
            format!("1 {unit} ago")
        } else {
            format!("{count} {unit}s ago")
        }
    };
    let elapsed = now.with_timezone(&Utc) - time;
    if elapsed.num_seconds() < 45 {
        return "Just now".into();
    }
    if elapsed.num_minutes() < 60 {
        return plural(elapsed.num_minutes().max(1), "minute");
    }
    if elapsed.num_hours() < 24 {
        return plural(elapsed.num_hours(), "hour");
    }
    let days = (now.date_naive() - time.with_timezone(&Local).date_naive()).num_days();
    match days {
        ..=1 => "Yesterday".into(),
        2..7 => plural(days, "day"),
        7..30 => plural(days / 7, "week"),
        30..365 => plural((days / 30).max(1), "month"),
        _ => plural(days / 365, "year"),
    }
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

/// A count with its thousands apart, as a drawer shows it: `1,284`.
pub fn count(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// `Re: Subject`, without piling up `Re: Re:`.
pub fn reply_subject(subject: &str) -> String {
    prefixed("Re:", subject)
}

pub fn forward_subject(subject: &str) -> String {
    prefixed("Fwd:", subject)
}

/// A subject without the `Re:` and `Fwd:` before it (as many as there are, in the languages mail
/// comes in here: `Fw:`, `AW:`, `WG:`, `PD:`, `TR:`, `SV:`), trimmed.
pub fn bare_subject(subject: &str) -> &str {
    let mut subject = subject.trim();
    'strip: loop {
        let lowercase = subject.to_lowercase();
        for prefix in ["re", "fwd", "fw", "aw", "wg", "pd", "tr", "sv"] {
            if let Some(rest) = lowercase.strip_prefix(prefix)
                && rest.trim_start().starts_with(':')
            {
                let colon = subject.len() - rest.trim_start().len();
                subject = subject[colon + 1..].trim_start();
                continue 'strip;
            }
        }
        return subject;
    }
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
/// A reply's text when it's started: room to write in, then who wrote the message and when, and
/// what it shows (`rich::shown`), a quote deeper (`> ` in its text, `<blockquote>` in its HTML).
/// Not its decoration (images with no alt text), which shows only as the images themselves.
pub fn reply_body(email: &Email) -> Rich {
    let mut body = Rich::plain(&format!(
        "\n\nOn {}, {} wrote:",
        full_date(email.received_at),
        email.from.header()
    ));
    // A reply carries no attachments: its inline images (`cid:`) are their names, as HEY writes
    // a quoted message's photos (`<IMG_1234.jpg>`), by their file's name or their alt text.
    let mut quoted = (rich::shown(email).without_decoration()).with_inline_images(|cid, alt| {
        let attachment = (email.attachments.iter())
            .find(|attachment| attachment.content_id.as_deref() == Some(cid));
        let name = attachment.map_or(alt, |attachment| attachment.name.trim());
        Some(match name.is_empty() {
            true => String::new(),
            false => format!("<{name}>"),
        })
    });
    for paragraph in &mut quoted.paragraphs {
        paragraph.quote = paragraph.quote.saturating_add(1);
    }
    body.append(&quoted.with_signature(""));
    body
}

/// A forward's text when it's started: room to write in, the message's header, and what it
/// shows, as it shows it (not quoted), but its decoration.
pub fn forward_body(email: &Email) -> Rich {
    let mut body = Rich::plain(&format!(
        "\n\n{}\nFrom: {}\nDate: {}\nSubject: {}\nTo: {}\n",
        rich::FORWARD_MARKER,
        email.from.header(),
        full_date(email.received_at),
        email.subject,
        email.to,
    ));
    body.append(&rich::shown(email).without_decoration().with_signature(""));
    body
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn a_count_has_its_thousands_apart() {
        assert_eq!(count(0), "0");
        assert_eq!(count(7), "7");
        assert_eq!(count(999), "999");
        assert_eq!(count(1284), "1,284");
        assert_eq!(count(12_345_678), "12,345,678");
    }

    #[test]
    fn a_reply_quotes_what_the_message_shows_and_a_forward_doesnt() {
        let store = crate::store::Store::open_in_memory().unwrap();
        let id = store
            .insert_incoming(&crate::store::Incoming {
                mailbox: crate::store::Mailbox::Inbox,
                thread: None,
                seen: true,
                from: crate::address::Address {
                    name: "Jana".into(),
                    email: "jana@example.sk".into(),
                },
                reply_to: "",
                to: "",
                cc: "",
                subject: "Ahoj",
                text: "Ahoj,\n\nako sa máš?",
                html: "",
                format: rich::TextFormat::default(),
                remote_images: 0,
                received_at: Utc::now(),
                jmap_id: None,
                bcc: "",
                message_id: None,
                references: "",
            })
            .unwrap();
        let email = store.email(id).unwrap().unwrap();
        let reply = reply_body(&email);
        let text = reply.to_text();
        assert!(text.starts_with("\n\nOn "), "{text}");
        assert!(
            text.ends_with("Jana <jana@example.sk> wrote:\n> Ahoj,\n>\n> ako sa máš?"),
            "{text}"
        );
        assert_eq!(reply.paragraphs[0].quote, 0);
        assert_eq!(reply.paragraphs.last().unwrap().quote, 1);
        let mut deep = email.clone();
        deep.rich = None;
        deep.body = format!("{} text", ">".repeat(300));
        assert_eq!(reply_body(&deep).paragraphs.last().unwrap().quote, u8::MAX);
        let forward = forward_body(&email);
        assert!(forward.to_text().ends_with("\n\nAhoj,\n\nako sa máš?"));
        // What's written, then the message it forwards, under the signature as it's sent.
        let (written, forwarded) = forward.split_forward().unwrap();
        assert_eq!(written.text, "\n");
        assert_eq!(written.with_quote(&forwarded), forward);
        let mut written = written;
        written.replace(0..0, "Pozri.", &[]);
        let sent = written
            .with_quote(&forwarded)
            .with_signature_above("Ja", false);
        assert!(
            sent.to_text().starts_with(
                "Pozri.\n\n-- \nJa\n\n---------- Forwarded message ----------\nFrom: "
            ),
            "{}",
            sent.to_text()
        );
        assert!(sent.to_text().ends_with("\n\nAhoj,\n\nako sa máš?"));
        // A reply's quote isn't a forward, nor the other way round.
        assert_eq!(reply.split_forward(), None);
        assert_eq!(forward.split_reply_quote(), None);
        assert!(
            forward
                .paragraphs
                .iter()
                .all(|paragraph| paragraph.quote == 0)
        );
    }

    #[test]
    fn a_replys_quote_names_the_photos_it_doesnt_carry() {
        let store = crate::store::Store::open_in_memory().unwrap();
        let id = store
            .insert_incoming(&crate::store::Incoming {
                mailbox: crate::store::Mailbox::Inbox,
                thread: None,
                seen: true,
                from: crate::address::Address {
                    name: "Jana".into(),
                    email: "jana@example.sk".into(),
                },
                reply_to: "",
                to: "",
                cc: "",
                subject: "Fotky",
                text: "",
                html: r#"<p>Pozri:</p><p><img src="cid:one@hey" alt="Photo"></p>
                    <p><img src="cid:two@hey" alt="IMG_2.jpg"></p>
                    <p><img src="https://example.com/web.png" alt="Web"></p>
                    <p><img src="data:image/png;base64,AAAA" alt="Data"></p>"#,
                format: rich::TextFormat::default(),
                remote_images: 0,
                received_at: Utc::now(),
                jmap_id: None,
                bcc: "",
                message_id: None,
                references: "",
            })
            .unwrap();
        let first = store
            .add_attachment(id, "IMG_1.jpg", "image/jpeg", 10, Some("b1"))
            .unwrap();
        store.set_content_id(first, "one@hey").unwrap();
        let email = store.email(id).unwrap().unwrap();
        let quote = reply_body(&email);
        let text = quote.to_text();
        // By its file's name; with no attachment for it, by its alt text.
        assert!(text.contains("> <IMG_1.jpg>\n>\n> <IMG_2.jpg>"), "{text}");
        assert!(quote.inline_images().is_empty());
        // From the web or in the HTML itself, it stays an image.
        let html = quote.to_html_document();
        assert!(html.contains("https://example.com/web.png"), "{html}");
        assert!(html.contains("data:image/png;base64,AAAA"), "{html}");
        // The names are part of the quote, as HEY's are (`is_file_name`).
        let (_, hidden) = quote.split_reply_quote().unwrap();
        assert!(hidden.to_text().contains("<IMG_2.jpg>"));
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
    fn time_ago_in_words() {
        let now = Local.with_ymd_and_hms(2026, 12, 5, 15, 0, 0).unwrap();
        let ago = |minutes: i64| {
            time_ago(
                (now - chrono::Duration::minutes(minutes)).with_timezone(&Utc),
                now,
            )
        };
        let at = |y, m, d, h| {
            time_ago(
                Local
                    .with_ymd_and_hms(y, m, d, h, 0, 0)
                    .unwrap()
                    .with_timezone(&Utc),
                now,
            )
        };
        assert_eq!(time_ago(now.with_timezone(&Utc), now), "Just now");
        assert_eq!(ago(1), "1 minute ago");
        assert_eq!(ago(59), "59 minutes ago");
        assert_eq!(ago(60), "1 hour ago");
        assert_eq!(ago(3 * 60 + 20), "3 hours ago");
        assert_eq!(ago(23 * 60 + 59), "23 hours ago");
        // A day or more: by the calendar.
        assert_eq!(at(2026, 12, 4, 9), "Yesterday");
        assert_eq!(at(2026, 12, 3, 20), "2 days ago");
        assert_eq!(at(2026, 11, 29, 12), "6 days ago");
        assert_eq!(at(2026, 11, 28, 12), "1 week ago");
        assert_eq!(at(2026, 11, 10, 12), "3 weeks ago");
        assert_eq!(at(2026, 11, 5, 12), "1 month ago");
        assert_eq!(at(2026, 6, 1, 12), "6 months ago");
        assert_eq!(at(2025, 12, 1, 12), "1 year ago");
        assert_eq!(at(2023, 12, 1, 12), "3 years ago");
        // In the future (a clock off): just now.
        assert_eq!(ago(-5), "Just now");
    }

    #[test]
    fn sizes() {
        assert_eq!(size(999), "999 bytes");
        assert_eq!(size(12_400), "12 KB");
        assert_eq!(size(1_450_000), "1.4 MB");
    }

    #[test]
    fn a_bare_subject_has_no_re_or_fwd() {
        assert_eq!(
            bare_subject("Fwd: Quote: brochures A5"),
            "Quote: brochures A5"
        );
        assert_eq!(bare_subject(" RE : Fw: AW:Ahoj "), "Ahoj");
        assert_eq!(bare_subject("Refund"), "Refund");
        assert_eq!(bare_subject("Trip: Wien"), "Trip: Wien");
    }

    #[test]
    fn subjects_get_one_prefix() {
        assert_eq!(reply_subject("Hello"), "Re: Hello");
        assert_eq!(reply_subject("RE: Hello"), "RE: Hello");
        assert_eq!(forward_subject(" Hello "), "Fwd: Hello");
    }
}
