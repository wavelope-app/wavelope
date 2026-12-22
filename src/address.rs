//! E-mail addresses as people type and read them: `Jana Nováková <jana@example.sk>, bob@x.com`,
//! the usual way, as the app shows a name with its address, a message's header has them and the
//! database keeps them (`header`).

use std::ops::Range;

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

    /// As the app shows it, a message's header has it and the database keeps it: `Name <email>`,
    /// or just the address without a name. A name with a comma (or anything else that would split
    /// it up) is quoted: `"Acme, Inc." <billing@acme.com>`.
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
        } else if name.contains(['@', ',', ';', '<', '>', '"', '\\']) {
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
/// Each part is `Name <email>`, `"Name, Quoted" <email>` or a bare address. In quotes, `\"` is a
/// quote and `\\` a backslash.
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

fn parse_one(part: &str) -> Option<Address> {
    let part = part.trim();
    if part.is_empty() {
        return None;
    }
    // Keep malformed input intact so editing or saving a pill cannot silently
    // discard a recipient or turn an incomplete address into a valid one.
    let mut brackets = unquoted(part).filter(|(_, c)| matches!(c, '<' | '>'));
    if let (Some((open, '<')), Some((close, '>')), None) =
        (brackets.next(), brackets.next(), brackets.next())
        && close + 1 == part.len()
        && !part[open + 1..close].trim().is_empty()
        && !part[open + 1..close].contains([',', ';'])
        && !unquoted(&part[..open]).any(|(_, c)| c == '@')
    {
        return Some(Address::new(
            name_of(&part[..open]),
            part[open + 1..close].trim(),
        ));
    }
    Some(Address::new("", part))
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

/// A list as the app shows it, a message's header has it and the database keeps it: `Jana
/// <jana@example.sk>, bob@x.com`.
pub fn header_list(addresses: &[Address]) -> String {
    addresses
        .iter()
        .map(Address::header)
        .collect::<Vec<_>>()
        .join(", ")
}

/// The part after the `@`, lowercased: `example.sk`.
pub fn domain(email: &str) -> String {
    email
        .rsplit_once('@')
        .map(|(_, domain)| domain.trim().to_lowercase())
        .unwrap_or_default()
}

/// Characters that show as nothing, or turn the text around them the other way (`gro.knab` read
/// as `bank.org`): in a name or an address they only hide what it is. Not the joiners.
pub fn is_invisible(c: char) -> bool {
    matches!(c, '\u{61c}' | '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}'
        | '\u{2060}' | '\u{2066}'..='\u{2069}' | '\u{feff}')
}

/// The zero-width joiner and non-joiner: nothing in an address, but part of a name in Persian or
/// Hindi, and of an emoji (`👩‍💻`).
fn is_joiner(c: char) -> bool {
    matches!(c, '\u{200c}' | '\u{200d}')
}

/// A name that came with mail, without what's invisible in it.
pub fn visible(name: &str) -> String {
    name.chars().filter(|&c| !is_invisible(c)).collect()
}

/// Whether an address has something in it that can't be seen: it isn't the one it looks like.
pub fn hides_something(email: &str) -> bool {
    email
        .chars()
        .any(|c| is_invisible(c) || is_joiner(c) || c.is_control())
}

/// The unquoted addresses the composer supports, including international names.
pub fn is_valid(email: &str) -> bool {
    let Some((local, domain)) = email.split_once('@') else {
        return false;
    };
    !hides_something(email)
        && !email.contains(char::is_whitespace)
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
            r#"The "desk" <other@example.org>, team"#,
        ] {
            let address = Address::new(name, "actual@example.com");
            assert_eq!(
                parse_list(&address.header()),
                std::slice::from_ref(&address)
            );
        }
    }

    #[test]
    fn ambiguous_recipients_stay_invalid_even_after_editing_a_pill() {
        for input in [
            "<a@example.com,b@example.com>",
            "<a@example.com;b@example.com>",
            "<>",
            "A <a@example.com> b@example.com",
            "A <a@example.com> B <b@example.com>",
            "a@example.com <b@example.com>",
            r#""a@example.com"#,
            r#"a@example.com""#,
        ] {
            let saved = header_list(&parse_list(input));
            assert_eq!(saved, input);
            assert!(validate_recipients(&saved, "", "").is_err());
        }
        let address = Address::new("support@example.org", "desk@example.com");
        assert_eq!(parse_list(&address.header()), [address]);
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
        assert_eq!(list[1].short(), "b@y.org");
        // A dot is part of the name: it doesn't come between a name and its address.
        let dotted = [Address::new("Café · Bar", "hi@cafe.sk")];
        assert_eq!(header_list(&dotted), "Café · Bar <hi@cafe.sk>");
        assert_eq!(parse_list(&header_list(&dotted)), dotted);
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
    fn what_cant_be_seen_is_in_no_address_and_no_name() {
        for hidden in [
            '\u{61c}', '\u{200b}', '\u{200c}', '\u{200d}', '\u{200e}', '\u{200f}', '\u{202a}',
            '\u{202e}', '\u{2060}', '\u{2066}', '\u{2069}', '\u{feff}',
        ] {
            let address = format!("ja{hidden}na@example.sk");
            assert!(!is_valid(&address), "{hidden:?}");
            assert!(hides_something(&address), "{hidden:?}");
        }
        assert!(!hides_something("root@localhost"));
        assert_eq!(
            visible("\u{202e}Jana\u{200b} Nováková\u{feff}"),
            "Jana Nováková"
        );
        // A joiner is part of how a name is written.
        for name in ["👩\u{200d}💻 Jana", "علی\u{200c}رضا"] {
            assert_eq!(visible(name), name);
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
            finished("Jana <jana@x.sk>, bob@y.com; pe"),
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
