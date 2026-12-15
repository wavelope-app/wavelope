//! A message's text part as rich text (route 2), tidied: each line a line, `format=flowed`
//! joined into paragraphs, `>` lines quotes, links shown as their text, `**bold**` bold, HTML
//! codes decoded, invisible padding gone, and Outlook's unquoted original made a quote.

use std::ops::Range;

use super::{Builder, Kind, Paragraph, Rich, Style};

/// How a text part is written (`Content-Type: text/plain; format=flowed; delsp=yes`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TextFormat {
    /// RFC 3676: a line ending in a space goes on in the next one.
    pub flowed: bool,
    /// The space at the end of such a line isn't part of the text.
    pub delsp: bool,
}

pub fn from_text(text: &str, format: TextFormat) -> Rich {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let text = strip_padding(&decode_entities(&text));
    let mut lines: Vec<(u8, String)> = text
        .split('\n')
        .map(|line| quote_depth(line, format.flowed))
        .collect();
    if format.flowed {
        lines = join_flowed(lines, format.delsp);
    }
    mark_outlook_quote(&mut lines);
    let mut builder = Builder::new();
    for (quote, line) in &lines {
        // The signature's `-- ` keeps its space.
        let line = if line == "-- " { line } else { line.trim_end() };
        if line.trim().is_empty() {
            builder.block(2);
            continue;
        }
        builder.set_next(Paragraph {
            kind: Kind::Text,
            quote: *quote,
        });
        builder.block(1);
        let (text, spans) = tidy_line(line);
        builder.styled(&text, &spans);
    }
    builder.finish()
}

/// How many `>`s a line starts with (`>>` or `> >`), and its text after them and the space
/// after them. In flowed text, a line starting with a space has had one added (RFC 3676's
/// stuffing).
fn quote_depth(line: &str, flowed: bool) -> (u8, String) {
    let mut depth = 0u8;
    let mut rest = line;
    while let Some(after) = rest.strip_prefix('>') {
        depth = depth.saturating_add(1);
        rest = after;
        match rest.strip_prefix(' ') {
            Some(after) if after.starts_with('>') => rest = after,
            Some(after) => {
                rest = after;
                break;
            }
            None => {}
        }
    }
    if depth == 0 && flowed {
        rest = rest.strip_prefix(' ').unwrap_or(rest);
    }
    (depth, rest.to_string())
}

/// Joins the lines of a flowed text part: one ending in a space goes on in the next, at the same
/// depth (but for the signature's `-- `).
fn join_flowed(lines: Vec<(u8, String)>, delsp: bool) -> Vec<(u8, String)> {
    let mut joined: Vec<(u8, String)> = Vec::new();
    let mut open = false;
    for (depth, line) in lines {
        match joined.last_mut() {
            Some((last_depth, last)) if open && *last_depth == depth => last.push_str(&line),
            _ => joined.push((depth, line)),
        }
        let (_, last) = joined.last_mut().unwrap();
        open = last.ends_with(' ') && last != "-- ";
        if open && delsp {
            last.pop();
        }
    }
    joined
}

/// Outlook quotes nothing: the original follows a line of underscores and a block of its
/// headers (`From:`, `Sent:`, `To:`, `Subject:`, or in Slovak `Od:`, `Odoslané:`…). From
/// there on, it's a quote. Not in a forward.
fn mark_outlook_quote(lines: &mut [(u8, String)]) {
    let view: Vec<(u8, &str)> = lines
        .iter()
        .map(|(depth, line)| (*depth, line.as_str()))
        .collect();
    if let Some(start) = outlook_original(&view, false) {
        for (depth, _) in &mut lines[start..] {
            *depth = depth.saturating_add(1);
        }
    }
}

/// Where an original that isn't quoted starts, under its headers (`mark_outlook_quote`), in
/// `lines` (each with its quote depth): the line of underscores (or `-----Original
/// Message-----`) over them, or the `From:` they start with. Headers written as quoted text, `>
/// Od:` (centrum.sk's webmail), count too. `with_address`: only where the `From:` has an address
/// (in HTML, where a ticket's "From: Bratislava, To: Vienna, Date: …" would look like one).
pub(crate) fn outlook_original(lines: &[(u8, &str)], with_address: bool) -> Option<usize> {
    let starts = |line: &str, names: &[&str]| {
        let line = line
            .trim_start_matches(|c: char| c == '>' || c.is_whitespace())
            .to_lowercase();
        names.iter().any(|name| line.starts_with(name))
    };
    const FROM: &[&str] = &["from:", "od:", "von:", "de:"];
    const SENT: &[&str] = &[
        "sent:",
        "date:",
        "odoslané:",
        "odoslane:",
        "dátum:",
        "datum:",
        "gesendet:",
        "envoyé:",
    ];
    const TO: &[&str] = &["to:", "komu:", "an:", "à:", "cc:"];
    const SUBJECT: &[&str] = &["subject:", "predmet:", "betreff:", "objet:"];
    let next_line =
        |from: usize| (from..lines.len()).find(|&index| !lines[index].1.trim().is_empty());
    for index in 0..lines.len() {
        if lines[index].0 != 0 {
            continue;
        }
        let line = lines[index].1.trim();
        let rule = (line.chars().count() >= 8 && line.chars().all(|c| c == '_'))
            || is_original_marker(line);
        let from = if rule {
            match next_line(index + 1) {
                Some(from) => from,
                None => continue,
            }
        } else {
            index
        };
        if !starts(lines[from].1, FROM) || (with_address && !lines[from].1.contains('@')) {
            continue;
        }
        let block = &lines[from + 1..(from + 6).min(lines.len())];
        let has = |names: &[&str]| block.iter().any(|(_, line)| starts(line, names));
        if !has(SENT) || !(has(TO) || has(SUBJECT)) {
            continue;
        }
        // Not a forward: a marker just before it, or the subject of one.
        let forwarded_subject = block.iter().any(|(_, line)| {
            starts(line, SUBJECT) && {
                let subject = line.split_once(':').map_or("", |(_, value)| value);
                let subject = subject.trim_start().to_lowercase();
                ["fw:", "fwd:", "tr:", "wg:"]
                    .iter()
                    .any(|prefix| subject.starts_with(prefix))
            }
        });
        let marker_before = lines[..index]
            .iter()
            .rev()
            .filter(|(_, line)| !line.trim().is_empty())
            .take(2)
            .any(|(_, line)| is_forward_marker(line));
        if forwarded_subject || marker_before || is_forward_marker(line) {
            return None;
        }
        return Some(index);
    }
    None
}

/// `-----Original Message-----`, and so on.
fn is_original_marker(line: &str) -> bool {
    let line = line.to_lowercase();
    line.starts_with("-----")
        && ["original message", "pôvodná správa", "povodna sprava"]
            .iter()
            .any(|marker| line.contains(marker))
}

/// The line a forwarded message starts with: Gmail's, Apple Mail's, Outlook's, in English and
/// Slovak. A forward is never a quote to hide.
pub(crate) fn is_forward_marker(line: &str) -> bool {
    let line = line.to_lowercase();
    [
        "forwarded message",
        "begin forwarded message",
        "preposlaná správa",
        "preposlana sprava",
        "začiatok preposlanej správy",
        "weitergeleitete nachricht",
    ]
    .iter()
    .any(|marker| line.contains(marker))
}

/// Decodes the HTML codes left in a text part: `&nbsp;`, `&amp;`, `&#8217;`, `&#x2019;`. Only
/// with their `;`, so `AT&T` stays.
pub(crate) fn decode_entities(text: &str) -> String {
    if !text.contains('&') {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let end = rest[1..]
            .find(|c: char| !c.is_ascii_alphanumeric() && c != '#')
            .map(|index| index + 1);
        let decoded = match end {
            Some(end) if rest[end..].starts_with(';') && end > 1 => {
                decode_entity(&rest[1..end]).map(|decoded| (decoded, end + 1))
            }
            _ => None,
        };
        match decoded {
            Some((decoded, len)) => {
                out.push_str(&decoded);
                rest = &rest[len..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn decode_entity(name: &str) -> Option<String> {
    if let Some(number) = name.strip_prefix('#') {
        let code = match number.strip_prefix(['x', 'X']) {
            Some(hex) => u32::from_str_radix(hex, 16).ok()?,
            None => number.parse().ok()?,
        };
        return char::from_u32(code)
            .filter(|&c| c != '\0')
            .map(String::from);
    }
    let &(first, second) = html5ever::data::NAMED_ENTITIES.get(&format!("{name};"))?;
    let first = char::from_u32(first).filter(|&c| c != '\0')?;
    let mut decoded = first.to_string();
    if let Some(second) = char::from_u32(second).filter(|&c| c != '\0') {
        decoded.push(second);
    }
    Some(decoded)
}

/// Takes out the characters that pad a newsletter's preview line and show as nothing: zero-width
/// spaces and joiners, word joiners, byte order marks, soft hyphens, the grapheme joiner. A
/// zero-width joiner between emoji stays: it joins them.
pub(crate) fn strip_padding(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut previous = ' ';
    for c in text.chars() {
        let padding = match c {
            '\u{034f}' | '\u{200b}' | '\u{200c}' | '\u{2060}' | '\u{feff}' | '\u{ad}' => true,
            '\u{200d}' => !is_pictographic(previous),
            _ => false,
        };
        if !padding {
            out.push(c);
            previous = c;
        }
    }
    out
}

fn is_pictographic(c: char) -> bool {
    matches!(c, '\u{1f000}'..='\u{1faff}' | '\u{2600}'..='\u{27bf}' | '\u{fe0f}')
}

/// A long URL shown as a link's text: its start, without the scheme, cut short.
pub(crate) fn short_url(url: &str) -> String {
    let bare = url.strip_prefix("mailto:").unwrap_or(url).to_string();
    if url.chars().count() <= 60 {
        return bare;
    }
    let bare = bare
        .strip_prefix("https://")
        .or_else(|| bare.strip_prefix("http://"))
        .unwrap_or(&bare);
    let bare = bare.strip_prefix("www.").unwrap_or(bare);
    let cut: String = bare.chars().take(40).collect();
    format!("{cut}…")
}

/// A line's text, its links (`text ( URL )`, `text <URL>`, `text [URL]` shown as the text; a
/// bare URL as itself, cut short when it's long) and `**bold**`.
fn tidy_line(line: &str) -> (String, Vec<(Range<usize>, Style)>) {
    let (text, links) = links(line);
    // Each character of the text, and the link it's in.
    let mut next = 0;
    let chars = text
        .char_indices()
        .map(|(at, c)| {
            while next < links.len() && links[next].0.end <= at {
                next += 1;
            }
            let link = links
                .get(next)
                .filter(|(range, _)| range.contains(&at))
                .map(|_| next);
            (c, link)
        })
        .collect();
    let (chars, bold) = bold(chars);
    let mut out = String::with_capacity(text.len());
    let mut spans: Vec<(Range<usize>, Style)> = Vec::new();
    // Track the two styles independently so bold inside a link never splits the link.
    let mut active_link: Option<(usize, usize)> = None;
    let mut active_bold: Option<usize> = None;
    for ((c, link), is_bold) in chars.into_iter().zip(bold) {
        let start = out.len();
        out.push(c);
        if let Some(id) = link {
            match active_link {
                Some((previous, span)) if previous == id => spans[span].0.end = out.len(),
                _ => {
                    active_link = Some((id, spans.len()));
                    spans.push((start..out.len(), Style::Link(links[id].1.clone())));
                }
            }
        } else {
            active_link = None;
        }
        if is_bold {
            if let Some(span) = active_bold {
                spans[span].0.end = out.len();
            } else {
                active_bold = Some(spans.len());
                spans.push((start..out.len(), Style::Bold));
            }
        } else {
            active_bold = None;
        }
    }
    (out, spans)
}

/// Where `**` marks bold: a pair around text that doesn't start or end with a space, not inside
/// a word, each closing `**` taking the nearest opening one before it. Returns the characters
/// without the markers, and whether each is bold.
fn bold(chars: Vec<(char, Option<usize>)>) -> (Vec<(char, Option<usize>)>, Vec<bool>) {
    let char_at = |index: Option<usize>| index.and_then(|index| chars.get(index)).map(|&(c, _)| c);
    let star = |index: Option<usize>| char_at(index) == Some('*');
    let mut markers = vec![0i8; chars.len()];
    let mut openers: Vec<usize> = Vec::new();
    for index in 0..chars.len().saturating_sub(1) {
        let pair = star(Some(index)) && star(Some(index + 1));
        // Only a pair: `***` isn't one.
        if !pair || star(index.checked_sub(1)) || star(Some(index + 2)) {
            continue;
        }
        let before = char_at(index.checked_sub(1));
        let after = char_at(Some(index + 2));
        let can_close = before.is_some_and(|c| !c.is_whitespace())
            && after.is_none_or(|c| !c.is_alphanumeric());
        let can_open = after.is_some_and(|c| !c.is_whitespace())
            && before.is_none_or(|c| !c.is_alphanumeric());
        if can_close && let Some(start) = openers.pop() {
            markers[start] = 1;
            markers[index] = -1;
        } else if can_open {
            openers.push(index);
        }
    }
    // Visit each character once, even when many bold pairs nest.
    let mut depth = 0isize;
    let mut kept = Vec::with_capacity(chars.len());
    let mut bold = Vec::new();
    for (index, ch) in chars.into_iter().enumerate() {
        if markers[index] != 0 {
            depth += isize::from(markers[index]);
        } else if index == 0 || markers[index - 1] == 0 {
            kept.push(ch);
            bold.push(depth > 0);
        }
    }
    (kept, bold)
}

/// Finds the URLs in a line: the text with the ones in brackets after their text taken out,
/// and where each link is in it, with its URL.
fn links(line: &str) -> (String, Vec<(Range<usize>, String)>) {
    let mut out = String::new();
    let mut links: Vec<(Range<usize>, String)> = Vec::new();
    // Where a link's text can start from: after the last link.
    let mut floor = 0;
    let mut rest = line;
    while let Some(start) = find_url(rest) {
        let url_text = &rest[start..];
        let opener = rest[..start].trim_end_matches(' ').chars().last();
        let opener = opener.filter(|c| matches!(c, '(' | '<' | '['));
        let closer = opener.map(|c| match c {
            '(' => ')',
            '<' => '>',
            _ => ']',
        });
        let mut end = url_text
            .find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"') || Some(c) == closer)
            .unwrap_or(url_text.len());
        let has_open_paren = url_text[..end].contains('(');
        while end > 0 {
            let last = url_text[..end].chars().last().unwrap();
            let unbalanced = last == ')' && !has_open_paren;
            if matches!(last, '.' | ',' | ';' | ':' | '!' | '?' | '\'') || unbalanced {
                end -= last.len_utf8();
            } else {
                break;
            }
        }
        let url = url_text[..end].to_string();
        let after = &url_text[end..];
        let closed = closer.and_then(|closer| {
            let trimmed = after.trim_start_matches(' ');
            trimmed
                .strip_prefix(closer)
                .map(|rest| after.len() - rest.len())
        });
        match (opener, closed) {
            (Some(opener), Some(closed)) => {
                let opener_at = rest[..start].rfind(opener).unwrap();
                out.push_str(&rest[..opener_at]);
                let trimmed = out.trim_end().len();
                let anchor = anchor_start(&out[..trimmed], floor);
                if anchor < trimmed {
                    out.truncate(trimmed);
                    links.push((anchor..trimmed, url));
                } else {
                    let shown = short_url(&url);
                    let at = out.len();
                    out.push_str(&shown);
                    links.push((at..out.len(), url));
                }
                rest = &after[closed..];
            }
            _ => {
                out.push_str(&rest[..start]);
                let shown = short_url(&url);
                let at = out.len();
                out.push_str(&shown);
                links.push((at..out.len(), url));
                rest = after;
            }
        }
        floor = out.len();
    }
    out.push_str(rest);
    (out, links)
}

/// Where a URL starts in `text`, at the start of a word: `http://`, `https://` or `mailto:`.
fn find_url(text: &str) -> Option<usize> {
    text.char_indices().find_map(|(at, c)| {
        if !matches!(c, 'h' | 'H' | 'm' | 'M') {
            return None;
        }
        let rest = &text.as_bytes()[at..];
        let scheme = ["https://", "http://", "mailto:"].iter().find(|scheme| {
            rest.get(..scheme.len())
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case(scheme.as_bytes()))
        })?;
        let before = text[..at].chars().next_back();
        (rest.len() > scheme.len()
            && before
                .is_none_or(|c| c.is_whitespace() || matches!(c, '(' | '<' | '[' | '"' | '\'')))
        .then_some(at)
    })
}

/// Where the text of a link written before its URL starts: after the last link, or after the
/// last sentence or separator before it, at the start of a word.
fn anchor_start(text: &str, floor: usize) -> usize {
    let region = &text[floor.min(text.len())..];
    const SEPARATORS: &[&str] = &[
        ". ", "! ", "? ", ": ", ", ", " | ", " · ", " • ", " – ", " — ", " - ", "\t", "(", ")",
    ];
    let cut = SEPARATORS
        .iter()
        .filter_map(|separator| region.rfind(separator).map(|at| at + separator.len()))
        .max()
        .unwrap_or(0);
    let start = floor + cut;
    start + (text[start..].len() - text[start..].trim_start().len())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn links_of(rich: &Rich) -> Vec<(&str, &str)> {
        rich.spans
            .iter()
            .filter_map(|span| match &span.style {
                Style::Link(url) => Some((&rich.text[span.range.clone()], url.as_str())),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn lines_stay_lines_and_quotes_get_their_depth() {
        let rich = from_text(
            "Hi,\r\n\r\n\r\nYes.\nOn Friday, Jana wrote:\n> Can you?\n>\n> > Sure\n\n-- \nMe\n\n",
            TextFormat::default(),
        );
        assert_eq!(
            rich.text,
            "Hi,\n\nYes.\nOn Friday, Jana wrote:\nCan you?\n\nSure\n\n-- \nMe"
        );
        let quotes: Vec<u8> = rich.paragraphs.iter().map(|p| p.quote).collect();
        assert_eq!(quotes, [0, 0, 0, 0, 1, 1, 2, 0, 0, 0]);
    }

    #[test]
    fn flowed_lines_join_into_paragraphs() {
        let text = "This is a long \r\nparagraph that \r\nflows.\r\n> Quoted and \r\n> flowed\r\n-- \r\nMe";
        let rich = from_text(
            text,
            TextFormat {
                flowed: true,
                delsp: false,
            },
        );
        assert_eq!(
            rich.text,
            "This is a long paragraph that flows.\nQuoted and flowed\n-- \nMe"
        );
        let rich = from_text(
            "Hyphen-\u{20}\nated",
            TextFormat {
                flowed: true,
                delsp: true,
            },
        );
        assert_eq!(rich.text, "Hyphen-ated");
    }

    #[test]
    fn links_after_their_text_show_only_the_text() {
        let rich = from_text(
            "Read more ( https://click.example.com/a?b=1 ) and then\n\
             Unsubscribe ( https://x.com/u ) | Preferences ( https://x.com/p )\n\
             See the post <https://hey.example/p/1>.\n\
             Docs [https://docs.example/] today. Mail <mailto:help@x.com>\n\
             (https://alone.example)",
            TextFormat::default(),
        );
        assert_eq!(
            rich.text,
            "Read more and then\nUnsubscribe | Preferences\nSee the post.\n\
             Docs today. Mail\nalone.example"
                .replace("alone.example", "https://alone.example")
        );
        assert_eq!(
            links_of(&rich),
            [
                ("Read more", "https://click.example.com/a?b=1"),
                ("Unsubscribe", "https://x.com/u"),
                ("Preferences", "https://x.com/p"),
                ("See the post", "https://hey.example/p/1"),
                ("Docs", "https://docs.example/"),
                ("Mail", "mailto:help@x.com"),
                ("https://alone.example", "https://alone.example"),
            ]
        );
    }

    #[test]
    fn a_bare_url_is_a_link_cut_short_when_long() {
        let long = format!("https://click.example.com/track?id={}", "x".repeat(80));
        let rich = from_text(
            &format!("Go to https://x.sk/a, then {long}."),
            TextFormat::default(),
        );
        assert_eq!(
            rich.text,
            format!(
                "Go to https://x.sk/a, then click.example.com/track?id={}….",
                "x".repeat(13)
            )
        );
        let links = links_of(&rich);
        assert_eq!(links[0], ("https://x.sk/a", "https://x.sk/a"));
        assert_eq!(links[1].1, long);
        assert_eq!(
            rich.to_text(),
            format!("Go to https://x.sk/a, then {long}.")
        );
    }

    #[test]
    fn long_lines_keep_each_link_and_nested_bold_range() {
        let line = "Čítaj **toto** (HTTPS://example.org) | ".repeat(5000);
        let (_, spans) = tidy_line(&line);
        assert_eq!(spans.len(), 10_000);
        let (text, spans) = tidy_line("**one **two** three**");
        assert_eq!(text, "one two three");
        assert_eq!(spans, [(0..text.len(), Style::Bold)]);
    }

    #[test]
    fn stars_around_words_are_bold() {
        let rich = from_text(
            "**New:** releases, 2**3 = 8, ** not **, **Read** ( https://x.com )",
            TextFormat::default(),
        );
        assert_eq!(rich.text, "New: releases, 2**3 = 8, ** not **, Read");
        let bold: Vec<&str> = rich
            .spans
            .iter()
            .filter(|span| span.style == Style::Bold)
            .map(|span| &rich.text[span.range.clone()])
            .collect();
        assert_eq!(bold, ["New:", "Read"]);
        assert_eq!(links_of(&rich), [("Read", "https://x.com")]);
    }

    #[test]
    fn codes_are_decoded_and_padding_goes() {
        let rich = from_text(
            "Tom&#8217;s caf&eacute; &amp; bar&nbsp;&#x2014; AT&T &bogus; \u{200c}\u{a0}\u{34f}\u{ad}\n\
             \u{200b}\u{200c}\n\
             Family: 👨\u{200d}👩\u{200d}👧",
            TextFormat::default(),
        );
        assert_eq!(
            rich.text,
            "Tom\u{2019}s café & bar\u{a0}\u{2014} AT&T &bogus;\n\nFamily: 👨\u{200d}👩\u{200d}👧"
        );
    }

    #[test]
    fn outlooks_original_is_a_quote_but_not_a_forward() {
        let reply = "Ďakujem, platí.\n\nMarek\n\n________________________________\n\
                     Od: Jana Nováková <jana@x.sk>\nOdoslané: piatok 4. decembra 2026 10:00\n\
                     Komu: Marek <marek@y.sk>\nPredmet: Stretnutie\n\nAhoj,\nplatí štvrtok?";
        let rich = from_text(reply, TextFormat::default());
        let quoted: Vec<&str> = rich
            .lines()
            .zip(&rich.paragraphs)
            .filter(|(_, paragraph)| paragraph.quote > 0)
            .map(|(line, _)| &rich.text[line])
            .collect();
        assert_eq!(quoted[0], "________________________________");
        assert_eq!(quoted.last(), Some(&"platí štvrtok?"));
        assert_eq!(rich.paragraphs[0].quote, 0);
        let forward = "FYI\n\n---------- Forwarded message ---------\nFrom: Jana <jana@x.sk>\n\
                       Date: Fri, 4 Dec 2026\nSubject: Stretnutie\nTo: Marek <marek@y.sk>\n\nAhoj";
        let rich = from_text(forward, TextFormat::default());
        assert!(rich.paragraphs.iter().all(|paragraph| paragraph.quote == 0));
        let outlook_forward = "See below\n________________________________\nFrom: A <a@x.sk>\n\
                               Sent: Friday\nTo: B\nSubject: FW: Plans\n\nHi";
        let rich = from_text(outlook_forward, TextFormat::default());
        assert!(rich.paragraphs.iter().all(|paragraph| paragraph.quote == 0));
    }
}
