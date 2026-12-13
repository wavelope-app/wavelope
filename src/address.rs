//! E-mail addresses as people type and read them: `Jana Nováková <jana@example.sk>, bob@x.com`.
//! The app shows a name and its address with a dot between them, `Jana Nováková ·
//! jana@example.sk` (`display`); a message's header, and the database, has them the usual way
//! (`header`). Both parse.

use std::ops::Range;

/// Between a name and its address, where they're shown together on one line.
pub const DOT: char = '·';

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Address {
    pub name: String,
    pub email: String,
}

impl Address {
    pub fn new(name: impl Into<String>, email: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            email: email.into(),
        }
    }

    /// As the app shows it: `Name · email`, or just the address without a name. A name with a
    /// comma (or anything else that would split it up) is quoted: `"Acme, Inc." ·
    /// billing@acme.com`.
    pub fn display(&self) -> String {
        match self.quoted_name() {
            Some(name) => format!("{name} {DOT} {}", self.email),
            None => self.email.clone(),
        }
    }

    /// As a message's header has it, and the database keeps it: `Name <email>` (quoted as
    /// `display` quotes it).
    pub fn header(&self) -> String {
        match self.quoted_name() {
            Some(name) => format!("{name} <{}>", self.email),
            None => self.email.clone(),
        }
    }

    /// The name, quoted if it has anything that would split it up; `None` without one.
    fn quoted_name(&self) -> Option<String> {
        let name = self.name.trim();
        if name.is_empty() {
            None
        } else if name.contains([',', ';', '<', '>', '"', '\\', DOT]) {
            let escaped = name.replace('\\', "\\\\").replace('"', "\\\"");
            Some(format!("\"{escaped}\""))
        } else {
            Some(name.to_string())
        }
    }

    /// The name if there is one, otherwise the address.
    pub fn short(&self) -> &str {
        let name = self.name.trim();
        if name.is_empty() { &self.email } else { name }
    }
}

/// Splits a list of addresses at commas and semicolons (not inside quotes or angle brackets).
/// Each part is `Name <email>`, `Name · email` (as `display` has it), `"Name, Quoted" <email>`
/// or a bare address. In quotes, `\"` is a quote and `\\` a backslash.
pub fn parse_list(text: &str) -> Vec<Address> {
    parts(text)
        .into_iter()
        .filter_map(|part| parse_one(&text[part]))
        .collect()
}

/// What's typed in a field of addresses, split where a comma or a semicolon ends a recipient (not
/// one in quotes or angle brackets): the recipients before the last of them, whole, and what's
/// after it, still being typed (its spaces before it aside).
pub fn finished(text: &str) -> (Vec<Address>, &str) {
    let parts = parts(text);
    let Some((last, done)) = parts.split_last().filter(|(_, done)| !done.is_empty()) else {
        return (Vec::new(), text);
    };
    let done = done
        .iter()
        .filter_map(|part| parse_one(&text[part.clone()]))
        .collect();
    (done, text[last.clone()].trim_start())
}

/// Where each part of a list is (`parse_list`).
fn parts(text: &str) -> Vec<Range<usize>> {
    let mut parts = Vec::new();
    let mut start = 0;
    let mut bracketed = false;
    for (index, ch) in unquoted(text) {
        match ch {
            '<' => bracketed = true,
            '>' => bracketed = false,
            ',' | ';' if !bracketed => {
                parts.push(start..index);
                start = index + ch.len_utf8();
            }
            _ => {}
        }
    }
    parts.push(start..text.len());
    parts
}

/// Delimiters in a quoted display name belong to the name, even in the editable form.
fn unquoted(text: &str) -> impl Iterator<Item = (usize, char)> + '_ {
    let (mut quoted, mut escaped) = (false, false);
    text.char_indices().filter(move |&(_, ch)| {
        if escaped {
            escaped = false;
        } else if quoted && ch == '\\' {
            escaped = true;
        } else if ch == '"' {
            quoted = !quoted;
        } else {
            return !quoted;
        }
        false
    })
}

fn delimiter(text: &str, wanted: char) -> Option<usize> {
    unquoted(text)
        .filter_map(|(i, ch)| (ch == wanted).then_some(i))
        .last()
}

fn parse_one(part: &str) -> Option<Address> {
    let part = part.trim();
    if part.is_empty() {
        return None;
    }
    if let (Some(open), Some(close)) = (delimiter(part, '<'), delimiter(part, '>'))
        && open < close
    {
        return Some(Address {
            name: name_of(&part[..open]),
            email: part[open + 1..close].trim().to_string(),
        });
    }
    // `Name · email`: what's after the last dot is an address (a name may have one, quoted).
    if let Some(dot) = delimiter(part, DOT) {
        let email = part[dot + DOT.len_utf8()..].trim();
        if email.contains('@') && !email.contains(|c: char| c.is_whitespace() || c == '"') {
            return Some(Address {
                name: name_of(&part[..dot]),
                email: email.to_string(),
            });
        }
    }
    Some(Address::new("", part.trim_matches('"')))
}

/// The name before an address: unquoted, if it's in quotes.
fn name_of(name: &str) -> String {
    let name = name.trim();
    let name = match name
        .strip_prefix('"')
        .and_then(|name| name.strip_suffix('"'))
    {
        Some(quoted) => unescape(quoted),
        None => name.trim_matches('"').to_string(),
    };
    name.trim().to_string()
}

/// A quoted name's text: `\"` is `"`, `\\` is `\`.
fn unescape(quoted: &str) -> String {
    let mut text = String::with_capacity(quoted.len());
    let mut chars = quoted.chars();
    while let Some(ch) = chars.next() {
        match ch {
            '\\' => text.extend(chars.next()),
            ch => text.push(ch),
        }
    }
    text
}

/// A list as the app shows it: `Jana · jana@example.sk, bob@x.com` (what `parse_list` reads too).
#[cfg(test)]
pub fn display_list(addresses: &[Address]) -> String {
    addresses
        .iter()
        .map(Address::display)
        .collect::<Vec<_>>()
        .join(", ")
}

/// A list as a message's header has it, and the database keeps it: `Jana <jana@example.sk>,
/// bob@x.com`.
pub fn header_list(addresses: &[Address]) -> String {
    addresses
        .iter()
        .map(Address::header)
        .collect::<Vec<_>>()
        .join(", ")
}

/// Where the addresses in `text` are: `jana@example.sk` in "Write to jana@example.sk." (not
/// the full stop after it): something before an `@`, and a dotted domain after it.
pub fn find(text: &str) -> Vec<Range<usize>> {
    let is_local = |c: char| c.is_alphanumeric() || matches!(c, '.' | '_' | '%' | '+' | '-');
    let is_domain = |c: char| c.is_alphanumeric() || matches!(c, '.' | '-');
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(at) = text[from..].find('@').map(|index| from + index) {
        let before = &text[..at];
        let local = before.len() - before.trim_end_matches(is_local).len();
        let start = at - local
            + (text[at - local..at].len() - text[at - local..at].trim_start_matches('.').len());
        let after = &text[at + 1..];
        let domain = &after[..after.len() - after.trim_start_matches(is_domain).len()];
        let domain = domain.trim_end_matches(['.', '-']);
        let labels: Vec<&str> = domain.split('.').collect();
        if start < at && labels.len() > 1 && labels.iter().all(|label| !label.is_empty()) {
            let end = at + 1 + domain.len();
            found.push(start..end);
            from = end;
        } else {
            from = at + 1;
        }
    }
    found
}

/// Where the addresses are in a list as a field has it, being written (`parse_list` reads it),
/// and the dots between names and their addresses: each part's address, after its `<` or its
/// dot; or all of a part without a name, a quote or a space (what's typed there is an address,
/// before it's whole).
pub fn list_spans(text: &str) -> (Vec<Range<usize>>, Vec<Range<usize>>) {
    let trimmed = |range: Range<usize>| {
        let part = &text[range.clone()];
        let start = range.start + (part.len() - part.trim_start().len());
        start..start + part.trim().len()
    };
    let mut addresses = Vec::new();
    let mut dots = Vec::new();
    for part in parts(text) {
        let part = trimmed(part);
        let words = &text[part.clone()];
        if words.is_empty() {
            continue;
        }
        let address = if let Some(open) = delimiter(words, '<') {
            let after = part.start + open + 1;
            let close = text[after..part.end]
                .find('>')
                .map_or(part.end, |close| after + close);
            trimmed(after..close)
        } else if let Some(dot) = delimiter(words, DOT) {
            let dot = part.start + dot;
            let address = trimmed(dot + DOT.len_utf8()..part.end);
            let typed = &text[address.clone()];
            if typed.is_empty() || typed.contains(|c: char| c.is_whitespace() || c == '"') {
                continue;
            }
            dots.push(dot..dot + DOT.len_utf8());
            address
        } else if words.contains(|c: char| c.is_whitespace() || c == '"') {
            continue;
        } else {
            part
        };
        if !address.is_empty() {
            addresses.push(address);
        }
    }
    (addresses, dots)
}

/// The dots between names and their addresses in `text` (`Jana · jana@example.sk`), given where
/// its addresses are (`find`): a dot an address follows.
pub fn name_dots(text: &str, addresses: &[Range<usize>]) -> Vec<Range<usize>> {
    text.match_indices(DOT)
        .filter_map(|(index, dot)| {
            let end = index + dot.len();
            let next = end + (text[end..].len() - text[end..].trim_start().len());
            addresses
                .iter()
                .any(|address| address.start == next)
                .then_some(index..end)
        })
        .collect()
}

/// The part after the `@`, lowercased: `example.sk`.
pub fn domain(email: &str) -> String {
    email
        .rsplit_once('@')
        .map(|(_, domain)| domain.trim().to_lowercase())
        .unwrap_or_default()
}

/// The unquoted addresses the composer supports, including international names.
pub fn is_valid(email: &str) -> bool {
    let Some((local, domain)) = email.split_once('@') else {
        return false;
    };
    !email.chars().any(|c| c.is_whitespace() || c.is_control())
        && !local.contains(['(', ')', '<', '>', '[', ']', ':', ';', ',', '"', '\\'])
        && local.split('.').all(|part| !part.is_empty())
        && domain.contains('.')
        && domain.split('.').all(|label| {
            !label.is_empty()
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label.chars().all(|c| c == '-' || c.is_alphanumeric())
        })
}

/// Validate each header separately so an unclosed quote cannot hide the next field.
pub fn validate_recipients(to: &str, cc: &str, bcc: &str) -> Result<(), String> {
    let to = parse_list(to);
    if to.is_empty() {
        return Err("Who is it to? Add a recipient.".into());
    }
    for recipient in to.into_iter().chain(parse_list(cc)).chain(parse_list(bcc)) {
        if !is_valid(&recipient.email) {
            return Err(format!("“{}” isn't an e-mail address.", recipient.email));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_names_quotes_and_bare_addresses() {
        assert_eq!(
            parse_list(r#"Jana Nováková <jana@example.sk>, "Doe, John" <john@x.com>; bob@y.org"#),
            vec![
                Address::new("Jana Nováková", "jana@example.sk"),
                Address::new("Doe, John", "john@x.com"),
                Address::new("", "bob@y.org"),
            ]
        );
        assert_eq!(parse_list(" , ;"), vec![]);
    }

    #[test]
    fn quoted_brackets_never_change_the_recipient() {
        for name in [
            "Support <desk@example.org>",
            r#"The "desk" <other@example.org> · team"#,
        ] {
            let address = Address::new(name, "actual@example.com");
            for text in [address.header(), address.display()] {
                assert_eq!(parse_list(&text), std::slice::from_ref(&address));
                let (spans, _) = list_spans(&text);
                assert_eq!(spans.len(), 1);
                assert_eq!(&text[spans[0].clone()], address.email);
            }
        }
    }

    #[test]
    fn displays_and_round_trips() {
        let list = vec![
            Address::new("Jana", "jana@example.sk"),
            Address::new("", "b@y.org"),
        ];
        let text = header_list(&list);
        assert_eq!(text, "Jana <jana@example.sk>, b@y.org");
        assert_eq!(parse_list(&text), list);
        let shown = display_list(&list);
        assert_eq!(shown, "Jana · jana@example.sk, b@y.org");
        assert_eq!(parse_list(&shown), list);
        assert_eq!(list[1].short(), "b@y.org");
        // A dot that isn't before an address is part of the name, or of what's typed.
        assert_eq!(
            parse_list("Jana · Nováková · jana@example.sk, Bob ·"),
            [
                Address::new("Jana · Nováková", "jana@example.sk"),
                Address::new("", "Bob ·"),
            ]
        );
    }

    #[test]
    fn names_with_commas_and_quotes_round_trip() {
        let list = vec![
            Address::new("Acme, Inc.", "billing@acme.example"),
            Address::new(r#"Peter "Pete" Novák"#, "pete@example.sk"),
            Address::new(r"Back\slash; Co", "co@x.com"),
        ];
        let text = header_list(&list);
        assert_eq!(
            text,
            r#""Acme, Inc." <billing@acme.example>, "Peter \"Pete\" Novák" <pete@example.sk>, "Back\\slash; Co" <co@x.com>"#
        );
        assert_eq!(parse_list(&text), list);
        assert_eq!(parse_list(&display_list(&list)), list);
        let dotted = [Address::new("Café · Bar", "hi@cafe.sk")];
        assert_eq!(display_list(&dotted), r#""Café · Bar" · hi@cafe.sk"#);
        assert_eq!(parse_list(&display_list(&dotted)), dotted);
    }

    #[test]
    fn finds_addresses_in_a_list_being_written() {
        let text =
            r#"Jana · jana@example.sk, Bob <bob@x.com>; "Doe, J" · j@d.org, kat, Ann Lee, Al <al@"#;
        let (addresses, dots) = list_spans(text);
        let found: Vec<&str> = addresses.iter().map(|range| &text[range.clone()]).collect();
        assert_eq!(
            found,
            ["jana@example.sk", "bob@x.com", "j@d.org", "kat", "al@"]
        );
        assert_eq!(dots.len(), 2);
        assert!(dots.iter().all(|dot| &text[dot.clone()] == "·"));
        // A dot with no address after it yet isn't one.
        assert_eq!(list_spans("Jana ·"), (vec![], vec![]));
    }

    #[test]
    fn finds_addresses_in_text() {
        let text = "Write to jana.n@example.sk. Or <bob+x@mail.y-z.org>, not @sk, a@b or x@.com.";
        let found: Vec<&str> = find(text).into_iter().map(|range| &text[range]).collect();
        assert_eq!(found, ["jana.n@example.sk", "bob+x@mail.y-z.org"]);
        let text = "Ján Novák · ján@pošta.sk";
        let addresses = find(text);
        let found: Vec<&str> = addresses.iter().map(|range| &text[range.clone()]).collect();
        assert_eq!(found, ["ján@pošta.sk"]);
        let dots = name_dots(text, &addresses);
        assert_eq!(dots.len(), 1);
        assert_eq!(&text[dots[0].clone()], "·");
        assert!(name_dots("Tea · coffee", &find("Tea · coffee")).is_empty());
    }

    #[test]
    fn domains_and_validity() {
        assert_eq!(domain("Jana@Mail.Example.SK"), "mail.example.sk");
        assert!(is_valid("jana@example.sk"));
        assert!(is_valid("zoë+work@bücher.example"));
        for bad in [
            "jana",
            "@example.sk",
            "jana@sk",
            "jana @example.sk",
            "jana@example.",
            "jana@@example.sk",
            "jana@example..sk",
            "ja..na@example.sk",
            "jana@-example.sk",
            "jana@example.sk,bob@example.sk",
            "ja\0na@example.sk",
        ] {
            assert!(!is_valid(bad), "{bad}");
        }
    }

    #[test]
    fn a_comma_finishes_a_recipient_being_typed() {
        assert_eq!(finished("jan"), (Vec::new(), "jan"));
        assert_eq!(
            finished("jana@x.sk,"),
            (vec![Address::new("", "jana@x.sk")], "")
        );
        assert_eq!(
            finished("Jana · jana@x.sk, bob@y.com; pe"),
            (
                vec![
                    Address::new("Jana", "jana@x.sk"),
                    Address::new("", "bob@y.com")
                ],
                "pe"
            )
        );
        // Not one in quotes: it's in the name.
        assert_eq!(finished("\"Acme, Inc"), (Vec::new(), "\"Acme, Inc"));
        // Nothing between two commas is no one.
        assert_eq!(finished(", ,x"), (Vec::new(), "x"));
    }
}
