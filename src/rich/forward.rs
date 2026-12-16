//! A message forwarded in another, to show on a sheet of its own under it. Where it starts: a
//! line that says so, with the forwarded message's headers under it, as the mail programs in
//! the operator's mail write them (and ours, `format::forward_body`):
//!
//! - Gmail, HEY and ours: `---------- Forwarded message ---------`, then `From:` (`Od:` in
//!   Gmail in Slovak), `Date:`, `Subject:`, `To:`, one a line. HEY quotes what's forwarded (a
//!   `blockquote`, `> ` in its text part) and its text part wraps a long header over two lines.
//! - Thunderbird: `-------- Preposlaná správa --- Forwarded Message --------` (in Slovak and
//!   English; `-------- Forwarded Message --------` in English alone), then a table of
//!   `Predmet:`, `Dátum:`, `Od:`, `Pre:` (in its text part, `Predmet: \t…`).
//! - Apple Mail: `Begin forwarded message:` (`Začiatok preposlanej správy:` in Slovak), quoted
//!   with what it forwards.
//! - Outlook on the web writes no such line: under a rule, `Od:`, `Odoslané:`, `Komu:`,
//!   `Predmet:` (`From:`, `Sent:`, `To:`, `Subject:`), which `from_html` and `from_text` take for
//!   a quote (Outlook's reply looks the same). It's a forward when the message's subject says so
//!   (`Fw:`).
//!
//! A forward in a quote (a reply to a forward) is the quote's: only one in the message's own
//! text, or one its whole quote is (Apple Mail's), is taken out.

use std::ops::Range;

use chrono::{DateTime, Local, NaiveDateTime, TimeZone, Utc};

use super::Rich;

/// A message forwarded in another (`Rich::split_forwards`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Forward {
    /// Who wrote it, as its header has it: `Name <email>`, or either alone.
    pub from: String,
    /// When, as its header has it: no two mail programs write it alike.
    pub date: String,
    pub subject: String,
    /// Who it went to, and who had a copy, as its header has them (an address list, maybe
    /// empty).
    pub to: String,
    pub cc: String,
    /// Its text, without its header and unquoted (HEY and Apple Mail quote it).
    pub body: Rich,
}

impl Rich {
    /// The message's own text, and the messages forwarded in it: the one it forwards, then one
    /// that forwards in turn, and so on. `subject`, the message's: a forward with no line that
    /// says so (Outlook's) is taken out only when it says it's one (`Fw:`). With nothing
    /// forwarded, the text as it is, and none.
    pub fn split_forwards(&self, subject: &str) -> (Rich, Vec<Forward>) {
        let (own, mut next) = split(self, says_forward(subject));
        let mut forwards = Vec::new();
        while let Some(mut forward) = next {
            let (body, deeper) = split(&forward.body, says_forward(&forward.subject));
            forward.body = body;
            forwards.push(forward);
            next = deeper;
        }
        (own, forwards)
    }

    /// The line a list shows for a message that came in (`preview`): what it says, never a
    /// forward's header. With nothing written above what it forwards, what that says.
    pub fn message_preview(&self, subject: &str, limit: usize) -> String {
        let (own, forwards) = self.split_forwards(subject);
        let preview = own.preview(limit);
        match forwards.first() {
            Some(forward) if preview.is_empty() => forward.body.preview(limit),
            _ => preview,
        }
    }
}

impl Forward {
    /// When it was sent, if its header's date is in a form we read: the header's own (Thunderbird's
    /// text, Outlook's in English), Gmail's and HEY's in English, ours (`format::full_date`), Apple
    /// Mail's in English. Without a time zone, it's taken as here. Another language's, `None`: it
    /// shows as written.
    pub fn sent(&self) -> Option<DateTime<Utc>> {
        let date = self.date.trim();
        if let Ok(date) = DateTime::parse_from_rfc2822(date) {
            return Some(date.with_timezone(&Utc));
        }
        const FORMS: &[&str] = &[
            // Gmail and HEY: "Mon, Dec 7, 2026 at 4:12 PM".
            "%a, %b %d, %Y at %I:%M %p",
            // Ours: "Monday, 7 December 2026 at 16:12".
            "%A, %d %B %Y at %H:%M",
            // Apple Mail: "14 October 2026 at 9:30".
            "%d %B %Y at %H:%M",
            "%d %B %Y at %H:%M:%S",
            // Outlook: "Saturday, June 20, 2026 1:20 PM".
            "%A, %B %d, %Y %I:%M %p",
        ];
        let naive = FORMS
            .iter()
            .find_map(|form| NaiveDateTime::parse_from_str(date, form).ok())?;
        let local = Local.from_local_datetime(&naive).earliest()?;
        Some(local.with_timezone(&Utc))
    }
}

/// Where a forward was found: its first line (the line that says so, or Outlook's rule or
/// `From:`), its header's lines, and how many quotes it's in.
struct Found {
    start: usize,
    header: Range<usize>,
    depth: u8,
}

/// The text before the first forward in `rich` (and after it, if it ends before the text does),
/// and the forward, with what's forwarded in it still in its body.
fn split(rich: &Rich, says_forward: bool) -> (Rich, Option<Forward>) {
    let lines: Vec<(u8, String)> = rich
        .lines()
        .zip(&rich.paragraphs)
        .map(|(line, paragraph)| (paragraph.quote, clean(&rich.text[line])))
        .collect();
    let Some(Found {
        start,
        header,
        depth,
    }) = find_marked(&lines).or_else(|| find_outlook(&lines).filter(|_| says_forward))
    else {
        return (rich.clone(), None);
    };
    let blank = |index: usize| lines[index].1.is_empty();
    // It goes on to the end, or to where the quote it's in ends (Apple Mail's).
    let end = (header.end..lines.len())
        .find(|&index| !blank(index) && lines[index].0 < depth)
        .unwrap_or(lines.len());
    let mut forward = Forward::default();
    for index in header.clone() {
        if let Some((field, value)) = field(&lines[index].1) {
            let value = value.to_string();
            match field {
                Field::From => forward.from = value,
                Field::Date => forward.date = value,
                Field::Subject => forward.subject = value,
                Field::To => forward.to = value,
                Field::Cc => forward.cc = value,
                Field::Other => {}
            }
        } else if let Some(field) = (header.start..index)
            .rev()
            .find_map(|index| field(&lines[index].1).map(|(field, _)| field))
        {
            // The rest of a header wrapped over two lines (HEY's text part).
            let more = &lines[index].1;
            let value = match field {
                Field::From => &mut forward.from,
                Field::Date => &mut forward.date,
                Field::Subject => &mut forward.subject,
                Field::To => &mut forward.to,
                Field::Cc => &mut forward.cc,
                Field::Other => continue,
            };
            if !value.is_empty() {
                value.push(' ');
            }
            value.push_str(more);
        }
    }
    let first = (header.end..end).find(|&index| !blank(index));
    let mut body = match first {
        Some(first) => {
            let last = (first..end).rev().find(|&index| !blank(index)).unwrap();
            rich.slice(first..last + 1)
        }
        None => Rich::default(),
    };
    // Its text in a quote of its own, as HEY sends it: out of it.
    let unquote = depth
        + u8::from(
            body.paragraphs
                .iter()
                .zip(body.lines())
                .all(|(paragraph, line)| {
                    paragraph.quote > depth || body.text[line].trim().is_empty()
                })
                && first.is_some(),
        );
    for paragraph in &mut body.paragraphs {
        paragraph.quote = paragraph.quote.saturating_sub(unquote);
    }
    forward.body = body;
    // What's before it, without the blank lines between; and anything after it.
    let mut own_end = start;
    while own_end > 0 && blank(own_end - 1) {
        own_end -= 1;
    }
    let mut own = rich.slice(0..own_end);
    if (end..lines.len()).any(|index| !blank(index)) {
        let after = rich.slice(end..lines.len());
        if own.paragraphs.is_empty() {
            own = after;
        } else {
            own.append(&Rich::plain(""));
            own.append(&after);
        }
    }
    (own, Some(forward))
}

/// The first line that says a forward starts (`is_marker`), in the text or starting a quote (not
/// one under a line that says who wrote it: a reply's), with its header under it.
fn find_marked(lines: &[(u8, String)]) -> Option<Found> {
    (0..lines.len()).find_map(|index| {
        let (depth, line) = &lines[index];
        if !is_marker(line) {
            return None;
        }
        if *depth > 0 {
            // Before it in its quote: nothing. Above the quote: not who wrote it.
            let above = (0..index).rev().find(|&above| !lines[above].1.is_empty());
            if let Some(above) = above
                && (lines[above].0 >= *depth || lines[above].1.ends_with(':'))
            {
                return None;
            }
        }
        let first = (index + 1..lines.len()).find(|&next| !lines[next].1.is_empty())?;
        let header = header(lines, first, *depth)?;
        Some(Found {
            start: index,
            header,
            depth: *depth,
        })
    })
}

/// Outlook's forward: its header with no line over it to say what it is, starting with its
/// `From:`, under a rule (a line of underscores, or `-----Original Message-----`) or starting a
/// quote (`from_html` and `from_text` make it one).
fn find_outlook(lines: &[(u8, String)]) -> Option<Found> {
    (0..lines.len()).find_map(|index| {
        let (depth, line) = &lines[index];
        if !matches!(field(line), Some((Field::From, _))) {
            return None;
        }
        let above = (0..index).rev().find(|&above| !lines[above].1.is_empty());
        let start = match above {
            Some(above) if is_rule(&lines[above].1) => above,
            _ if *depth > 0 => {
                // The first line of its quote.
                if (0..index).any(|above| lines[above].0 >= *depth && !lines[above].1.is_empty()) {
                    return None;
                }
                index
            }
            _ => return None,
        };
        let header = header(lines, index, *depth)?;
        Some(Found {
            start,
            header,
            depth: *depth,
        })
    })
}

/// A forward's header from line `first`: its fields, one a line (a long one maybe wrapped over
/// two), as deep in quotes as the line over it, up to a blank line or a line that isn't one.
/// `None` unless it says who wrote it and when or what about.
fn header(lines: &[(u8, String)], first: usize, depth: u8) -> Option<Range<usize>> {
    let mut end = first;
    let mut fields = Vec::new();
    while end < lines.len() && lines[end].0 == depth && !lines[end].1.is_empty() {
        let line = &lines[end].1;
        if let Some((field, _)) = field(line) {
            fields.push(field);
        } else if !continues(lines, end) {
            break;
        }
        end += 1;
    }
    let has = |wanted: Field| fields.contains(&wanted);
    (has(Field::From) && (has(Field::Date) || has(Field::Subject))).then_some(first..end)
}

/// Whether line `index`, not a field, is the rest of the one before it, wrapped (HEY's text
/// part wraps at 76 or so): that one was long, or this is its address alone; and a field or the
/// header's end follows.
fn continues(lines: &[(u8, String)], index: usize) -> bool {
    let Some((depth, before)) = index.checked_sub(1).map(|before| &lines[before]) else {
        return false;
    };
    let line = &lines[index].1;
    let long = before.chars().count() >= 60 || line.starts_with('<') && line.contains('@');
    let next_ends = lines.get(index + 1).is_none_or(|(next_depth, next)| {
        next.is_empty() || next_depth != depth || field(next).is_some()
    });
    !before.is_empty() && long && next_ends
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Field {
    From,
    Date,
    Subject,
    To,
    Cc,
    /// Reply-To: in the header, not shown.
    Other,
}

/// A header's field, `Name: value`, by its name in the languages mail comes in here (and a few
/// more), and its value.
fn field(line: &str) -> Option<(Field, &str)> {
    let (name, value) = line.split_once(':')?;
    let name = name.trim().trim_matches('*').trim().to_lowercase();
    let value = value.trim().trim_start_matches('*').trim();
    let field = match name.as_str() {
        "from" | "od" | "von" | "de" | "van" | "från" | "fra" => Field::From,
        "date" | "sent" | "dátum" | "datum" | "odoslané" | "odoslane" | "odesláno" | "gesendet"
        | "envoyé" | "enviado" | "verzonden" | "skickat" => Field::Date,
        "subject" | "predmet" | "předmět" | "betreff" | "objet" | "asunto" | "oggetto"
        | "onderwerp" | "ämne" | "emne" => Field::Subject,
        "to" | "komu" | "pre" | "an" | "à" | "para" | "aan" | "till" | "til" => Field::To,
        "cc" | "kópia" | "kopie" | "kopia" | "copie" => Field::Cc,
        "reply-to" => Field::Other,
        _ => return None,
    };
    Some((field, value))
}

/// The line a forward starts with, and nothing else: the words, and the dashes or colon around
/// them. ("Forwarded this email? Subscribe" isn't one, nor slovensko.sk's "Preposlaná správa z
/// elektronickej schránky", the heading of a notice.)
fn is_marker(line: &str) -> bool {
    let mut line = line.to_lowercase();
    let mut found = false;
    for words in MARKERS {
        if let Some(at) = line.find(words) {
            line.replace_range(at..at + words.len(), "");
            found = true;
        }
    }
    found
        && line
            .chars()
            .all(|c| c.is_whitespace() || matches!(c, '-' | '_' | '=' | ':' | '*'))
}

/// What a forward's first line says, by mail program and language, longest first (each is
/// taken out of the line as it's found).
const MARKERS: &[&str] = &[
    "začiatok preposlanej správy",
    "začátek přeposílané zprávy",
    "begin forwarded message",
    "weitergeleitete nachricht",
    "forwarded message",
    "preposlaná správa",
    "preposlana sprava",
    "přeposlaná zpráva",
    "preposlaný e-mail",
];

/// A rule over Outlook's header: a line of underscores, or `-----Original Message-----`.
fn is_rule(line: &str) -> bool {
    let lower = line.to_lowercase();
    (line.chars().count() >= 8 && line.chars().all(|c| c == '_'))
        || lower.starts_with("-----")
            && [
                "original message",
                "pôvodná správa",
                "povodna sprava",
                "původní zpráva",
            ]
            .iter()
            .any(|words| lower.contains(words))
}

/// Whether a subject says its message is a forward: `Fwd:`, `Fw:`, Outlook's in other languages
/// (`PD:` in Slovak, `TR:` in French, `WG:` in German).
fn says_forward(subject: &str) -> bool {
    let subject = subject.trim_start().to_lowercase();
    ["fwd", "fw", "pd", "tr", "wg"].iter().any(|prefix| {
        subject
            .strip_prefix(prefix)
            .is_some_and(|rest| rest.trim_start().starts_with(':'))
    })
}

/// A line as a header has it: a table's cells (Thunderbird's) apart by a space, no-break spaces
/// as spaces, trimmed.
fn clean(line: &str) -> String {
    line.replace(['\t', '\u{a0}'], " ").trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rich::{TextFormat, from_html, from_text};

    fn text(text: &str) -> Rich {
        from_text(text, TextFormat::default())
    }

    fn quotes(rich: &Rich) -> Vec<u8> {
        rich.paragraphs
            .iter()
            .map(|paragraph| paragraph.quote)
            .collect()
    }

    #[test]
    fn gmails_forward_under_what_was_written() {
        let rich = text(
            "Look at this.\n\nJana\n\n---------- Forwarded message ---------\n\
             From: Eva Malá <eva@example.sk>\nDate: Tue, Jul 14, 2026 at 4:44 PM\n\
             Subject: Stretnutie\nTo: Jana <jana@example.sk>\n\n\nAhoj,\n\nplatí štvrtok?\n",
        );
        let (own, forwards) = rich.split_forwards("Fwd: Stretnutie");
        assert_eq!(own.text, "Look at this.\n\nJana");
        assert_eq!(
            forwards,
            [Forward {
                from: "Eva Malá <eva@example.sk>".into(),
                date: "Tue, Jul 14, 2026 at 4:44 PM".into(),
                subject: "Stretnutie".into(),
                to: "Jana <jana@example.sk>".into(),
                cc: String::new(),
                body: text("Ahoj,\n\nplatí štvrtok?"),
            }]
        );
        // Gmail in Slovak: Od.
        let html = "<div dir=\"ltr\"><br><br><div class=\"gmail_quote\"><div dir=\"ltr\" \
                    class=\"gmail_attr\">---------- Forwarded message ---------<br>Od: \
                    <strong class=\"gmail_sendername\">Eva</strong> <span>&lt;<a \
                    href=\"mailto:eva@example.sk\">eva@example.sk</a>&gt;</span><br>Date: po 29. \
                    9. 2025 o&nbsp;10:30<br>Subject: test<br>To: &lt;jana@example.sk&gt;<br>\
                    </div><br><br><div dir=\"ltr\">Pozri.</div></div></div>";
        let (own, forwards) = from_html(html).split_forwards("Fwd: test");
        assert!(own.is_blank());
        assert_eq!(forwards[0].from, "Eva <eva@example.sk>");
        assert_eq!(forwards[0].date, "po 29. 9. 2025 o 10:30");
        assert_eq!(forwards[0].body.text, "Pozri.");
        // A list's line for it: what it forwards says, not its header.
        assert_eq!(from_html(html).message_preview("Fwd: test", 100), "Pozri.");
        assert_eq!(
            rich.message_preview("Fwd: Stretnutie", 100),
            "Look at this. Jana"
        );
    }

    #[test]
    fn heys_forward_is_quoted_and_its_text_wraps() {
        let html = "<div>—Jana</div><div><br><br></div><div>---------- Forwarded message \
                    ---------</div><div>From: Knižnica &lt;info@example.sk&gt;</div><div>Date: \
                    Sat, Oct 3, 2026 at 9:10 AM</div><div>Subject: Nová zmluva</div><div>To: \
                    \"Jana\" &lt;jana@example.sk&gt;</div><div><br></div><blockquote>Vážený \
                    klient,<br><br>ďakujeme.<blockquote>Deeper</blockquote></blockquote>";
        let (own, forwards) = from_html(html).split_forwards("Fwd: Nová zmluva");
        assert_eq!(own.text, "—Jana");
        assert_eq!(forwards[0].subject, "Nová zmluva");
        assert_eq!(
            forwards[0].body.text,
            "Vážený klient,\n\nďakujeme.\n\nDeeper"
        );
        assert_eq!(quotes(&forwards[0].body), [0, 0, 0, 0, 1]);
        // Its text part: quoted, and a long From and Subject wrapped.
        let rich = text(
            "—Jana\n\n---------- Forwarded message ---------\nFrom: \"Knižnica, pobočka \
             knižnice z iného krajského mesta\"\n<info@example.sk>\nDate: Sat, Oct 3, 2026 at \
             9:10 AM\nSubject: Členstvo v knižnici: Nová členská zmluva č. 1234567890 ;\n\
             ID:123456789_0A0000\nTo: \"Jana\" <jana@example.sk>\n\n>  \n> Vážený klient,\n",
        );
        let (own, forwards) = rich.split_forwards("Fwd: Členstvo v knižnici");
        assert_eq!(own.text, "—Jana");
        let forward = &forwards[0];
        assert_eq!(
            forward.from,
            "\"Knižnica, pobočka knižnice z iného krajského mesta\" <info@example.sk>"
        );
        assert_eq!(
            forward.subject,
            "Členstvo v knižnici: Nová členská zmluva č. 1234567890 ; ID:123456789_0A0000"
        );
        assert_eq!(forward.body.text, "Vážený klient,");
        assert_eq!(quotes(&forward.body), [0]);
    }

    #[test]
    fn thunderbirds_forward_in_slovak_and_english() {
        let html = "<p>Ahoj,</p><p>JM</p><div class=\"moz-forward-container\"><br><br>\
                    -------- Preposlaná správa --- Forwarded Message --------\
                    <table class=\"moz-email-headers-table\"><tbody>\
                    <tr><th align=\"RIGHT\">Predmet: </th><td>testovacia stránka</td></tr>\
                    <tr><th align=\"RIGHT\">Dátum: </th>\
                    <td>Thu, 17 Sep 2026 12:00:00 +0200</td></tr>\
                    <tr><th align=\"RIGHT\">Od: </th><td>Dušan <a href=\"mailto:d@example.sk\">\
                    &lt;d@example.sk&gt;</a></td></tr>\
                    <tr><th align=\"RIGHT\">Pre: </th><td>Juraj &lt;b@example.sk&gt;</td></tr>\
                    </tbody></table><br><br><p>Ahoj Jurko,</p><p>pozri si to.</p></div>";
        let (own, forwards) = from_html(html).split_forwards("Fwd: testovacia stránka");
        assert_eq!(own.text, "Ahoj,\n\nJM");
        assert_eq!(forwards[0].subject, "testovacia stránka");
        assert_eq!(forwards[0].from, "Dušan <d@example.sk>");
        assert_eq!(forwards[0].date, "Thu, 17 Sep 2026 12:00:00 +0200");
        assert_eq!(forwards[0].body.text, "Ahoj Jurko,\n\npozri si to.");
        // Its text part: a tab after each name.
        let rich = text(
            "Eva\n\n-------- Forwarded Message --------\nSubject: \tKniha\nDate: \tWed, 14 \
             Oct 2026 10:20:30 +0200\nFrom: \tJuraj <b@example.sk>\nTo: \tZoja <e@example.sk>\n\
             \n\n\ntúto knihu chcem\n",
        );
        let (own, forwards) = rich.split_forwards("Fwd: Kniha");
        assert_eq!(own.text, "Eva");
        assert_eq!(forwards[0].from, "Juraj <b@example.sk>");
        assert_eq!(forwards[0].subject, "Kniha");
        assert_eq!(forwards[0].body.text, "túto knihu chcem");
    }

    #[test]
    fn apple_mails_forward_in_a_quote() {
        let html = "<div>FYI</div><div><br><blockquote type=\"cite\"><div>Begin forwarded \
                    message:</div><br><div><b>From: </b>Eva &lt;eva@example.sk&gt;</div>\
                    <div><b>Subject: </b>Lunch</div><div><b>Date: </b>14 October 2026 at 9:30\
                    </div><div><b>To: </b>Jana &lt;jana@example.sk&gt;</div><br><div>Thursday?\
                    </div></blockquote></div>";
        let (own, forwards) = from_html(html).split_forwards("Fwd: Lunch");
        assert_eq!(own.text, "FYI");
        assert_eq!(forwards[0].from, "Eva <eva@example.sk>");
        assert_eq!(forwards[0].subject, "Lunch");
        assert_eq!(forwards[0].body.text, "Thursday?");
        assert_eq!(quotes(&forwards[0].body), [0]);
        // In Slovak.
        let rich = text(
            "> Začiatok preposlanej správy:\n>\n> Od: Eva <eva@example.sk>\n> Predmet: Obed\n\
             > Dátum: 14. októbra 2026 9:30:00 SELČ\n> Komu: Jana <jana@example.sk>\n>\n> Vo \
             štvrtok?\n",
        );
        let (own, forwards) = rich.split_forwards("Fwd: Obed");
        assert!(own.is_blank());
        assert_eq!(forwards[0].body.text, "Vo štvrtok?");
    }

    #[test]
    fn outlooks_forward_only_when_its_subject_says_so() {
        // Outlook on the web: the original under a rule, a quote (as a reply's would be).
        let html = "<div><br></div><div id=\"appendonsend\"></div><hr><div id=\"divRplyFwdMsg\">\
                    <b>Od:</b> oznamenia@example.sk &lt;oznamenia@example.sk&gt;<br>\
                    <b>Odoslané:</b> piatok 12. decembra 2025 9:30<br><b>Komu:</b> \
                    jana@example.sk<br><b>Predmet:</b> Oznámenie</div><div>12-34567<br><br>\
                    Vážený odberateľ</div>";
        let rich = from_html(html);
        let (own, forwards) = rich.split_forwards("Fw: Oznámenie");
        assert!(own.is_blank());
        assert_eq!(
            forwards[0].from,
            "oznamenia@example.sk <oznamenia@example.sk>"
        );
        assert_eq!(forwards[0].date, "piatok 12. decembra 2025 9:30");
        assert_eq!(forwards[0].subject, "Oznámenie");
        assert_eq!(forwards[0].body.text, "12-34567\n\nVážený odberateľ");
        assert_eq!(quotes(&forwards[0].body), [0, 0, 0]);
        // A reply in Outlook looks the same: its quote stays.
        let (own, forwards) = rich.split_forwards("RE: Oznámenie");
        assert_eq!(own, rich);
        assert!(forwards.is_empty());
        // Its text part: under a line of underscores.
        let rich = text(
            "Pozri.\n\n________________________________\nFrom: Obchod <obchod@example.sk>\n\
             Sent: Saturday, June 20, 2026 1:20 PM\nTo: jana@example.sk\nSubject: Objednávka\n\n\
             Vážený zákazník\n",
        );
        let (own, forwards) = rich.split_forwards("FW: Objednávka");
        assert_eq!(own.text, "Pozri.");
        assert_eq!(forwards[0].subject, "Objednávka");
        assert_eq!(forwards[0].body.text, "Vážený zákazník");
    }

    #[test]
    fn a_forward_in_a_forward() {
        let rich = text(
            "Pozri.\n\n---------- Forwarded message ---------\nFrom: Eva <eva@example.sk>\n\
             Date: Mon, Dec 7, 2026\nSubject: Fwd: Obed\n\nA toto.\n\n\
             ---------- Forwarded message ---------\nFrom: Ján <jan@example.sk>\n\
             Date: Sun, Dec 6, 2026\nSubject: Obed\n\nVo štvrtok?\n",
        );
        let (own, forwards) = rich.split_forwards("Fwd: Fwd: Obed");
        assert_eq!(own.text, "Pozri.");
        let bodies: Vec<&str> = forwards
            .iter()
            .map(|forward| forward.body.text.as_str())
            .collect();
        assert_eq!(bodies, ["A toto.", "Vo štvrtok?"]);
        assert_eq!(forwards[1].from, "Ján <jan@example.sk>");
    }

    #[test]
    fn a_forward_in_a_reply_is_the_quotes() {
        // A reply quoting a forward: the forward stays in the quote.
        let rich = text(
            "Ďakujem.\n\nDňa 14. 10. 2026 o 16:07 Juraj napísal(a):\n> Ahoj,\n>\n\
             > -------- Preposlaná správa --- Forwarded Message --------\n\
             > Predmet: \tKniha\n> Od: \tJuraj <b@example.sk>\n> Dátum: \tWed\n>\n> chcem\n",
        );
        let (own, forwards) = rich.split_forwards("Re: Fwd: Kniha");
        assert_eq!(own, rich);
        assert!(forwards.is_empty());
        // Even when the forward is all of the quote: who wrote it is over it.
        let rich = text(
            "Ďakujem.\n\nOn Tue, Jul 14, 2026 at 4:44 PM Jana wrote:\n\
             > ---------- Forwarded message ---------\n> From: Eva <eva@example.sk>\n\
             > Date: Tue\n> Subject: Obed\n>\n> Vo štvrtok?\n",
        );
        assert!(rich.split_forwards("Re: Fwd: Obed").1.is_empty());
    }

    #[test]
    fn when_a_forward_was_sent() {
        let sent = |date: &str| {
            let forward = Forward {
                date: date.into(),
                ..Forward::default()
            };
            forward
                .sent()
                .map(|sent| sent.with_timezone(&Local).naive_local())
        };
        let at = |text: &str| Some(NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M").unwrap());
        assert_eq!(sent("Mon, Dec 7, 2026 at 4:12 PM"), at("2026-12-07 16:12"));
        assert_eq!(
            sent("Monday, 7 December 2026 at 16:12"),
            at("2026-12-07 16:12")
        );
        assert_eq!(sent("14 October 2026 at 9:30"), at("2026-10-14 09:30"));
        assert_eq!(
            sent("Saturday, June 20, 2026 1:20 PM"),
            at("2026-06-20 13:20")
        );
        // The header's own, its time zone kept.
        let header = Forward {
            date: "Thu, 17 Sep 2026 12:00:00 +0200".into(),
            ..Forward::default()
        };
        let utc = DateTime::parse_from_rfc3339("2026-09-17T10:00:00Z").unwrap();
        assert_eq!(header.sent(), Some(utc.with_timezone(&Utc)));
        // In Slovak, as written.
        assert_eq!(sent("po 29. 9. 2025 o 10:30"), None);
    }

    #[test]
    fn not_a_forward() {
        // A line that says "forwarded", with no header under it.
        for text_part in [
            "Forwarded this email? Subscribe here for more\n\nFrom: the team\n",
            "Preposlaná správa z elektronickej schránky\n\nDobrý deň,\n",
            "---------- Forwarded message ---------\n\nAhoj\n",
            // A ticket's From and To are places.
            "Váš lístok\n\n---------- Forwarded message ---------\nFrom: Bratislava\nTo: Wien\n",
        ] {
            let rich = text(text_part);
            let (own, forwards) = rich.split_forwards("Fwd: x");
            assert!(forwards.is_empty(), "{text_part}");
            assert_eq!(own, rich);
        }
        assert!(says_forward("Fwd: x") && says_forward("FW : x") && says_forward("PD: x"));
        assert!(!says_forward("Re: Fwd: x") && !says_forward("Fwiw") && !says_forward("Tret"));
    }
}
