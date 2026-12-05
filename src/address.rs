//! E-mail addresses as people type and read them: `Jana Nováková <jana@example.sk>, bob@x.com`.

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

    /// `Name <email>`, or just the address without a name. A name with a comma (or anything
    /// else that would split it up) is quoted: `"Acme, Inc." <billing@acme.com>`.
    pub fn display(&self) -> String {
        let name = self.name.trim();
        if name.is_empty() {
            self.email.clone()
        } else if name.contains([',', ';', '<', '>', '"', '\\']) {
            let escaped = name.replace('\\', "\\\\").replace('"', "\\\"");
            format!("\"{escaped}\" <{}>", self.email)
        } else {
            format!("{name} <{}>", self.email)
        }
    }

    /// The name if there is one, otherwise the address.
    pub fn short(&self) -> &str {
        let name = self.name.trim();
        if name.is_empty() { &self.email } else { name }
    }
}

/// Splits a list of addresses at commas and semicolons (not inside quotes or angle brackets).
/// Each part is `Name <email>`, `"Name, Quoted" <email>` or a bare address. In quotes, `\"` is
/// a quote and `\\` a backslash.
pub fn parse_list(text: &str) -> Vec<Address> {
    let mut parts = Vec::new();
    let mut current = String::new();
    let (mut quoted, mut bracketed, mut escaped) = (false, false, false);
    for ch in text.chars() {
        if escaped {
            escaped = false;
            current.push(ch);
            continue;
        }
        match ch {
            '\\' if quoted => escaped = true,
            '"' => quoted = !quoted,
            '<' if !quoted => bracketed = true,
            '>' if !quoted => bracketed = false,
            ',' | ';' if !quoted && !bracketed => {
                parts.push(std::mem::take(&mut current));
                continue;
            }
            _ => {}
        }
        current.push(ch);
    }
    parts.push(current);
    parts.iter().filter_map(|part| parse_one(part)).collect()
}

fn parse_one(part: &str) -> Option<Address> {
    let part = part.trim();
    if part.is_empty() {
        return None;
    }
    if let (Some(open), Some(close)) = (part.rfind('<'), part.rfind('>'))
        && open < close
    {
        let email = part[open + 1..close].trim().to_string();
        let name = part[..open].trim();
        let name = match name
            .strip_prefix('"')
            .and_then(|name| name.strip_suffix('"'))
        {
            Some(quoted) => unescape(quoted),
            None => name.trim_matches('"').to_string(),
        };
        return Some(Address {
            name: name.trim().to_string(),
            email,
        });
    }
    Some(Address::new("", part.trim_matches('"')))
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

pub fn format_list(addresses: &[Address]) -> String {
    addresses
        .iter()
        .map(Address::display)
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

/// Good enough to send to: something before an `@`, and a dotted domain after it.
pub fn is_valid(email: &str) -> bool {
    let Some((local, domain)) = email.rsplit_once('@') else {
        return false;
    };
    !local.is_empty()
        && !email.chars().any(char::is_whitespace)
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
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
    fn displays_and_round_trips() {
        let list = vec![
            Address::new("Jana", "jana@example.sk"),
            Address::new("", "b@y.org"),
        ];
        let text = format_list(&list);
        assert_eq!(text, "Jana <jana@example.sk>, b@y.org");
        assert_eq!(parse_list(&text), list);
        assert_eq!(list[1].short(), "b@y.org");
    }

    #[test]
    fn names_with_commas_and_quotes_round_trip() {
        let list = vec![
            Address::new("Acme, Inc.", "billing@acme.example"),
            Address::new(r#"Peter "Pete" Novák"#, "pete@example.sk"),
            Address::new(r"Back\slash; Co", "co@x.com"),
        ];
        let text = format_list(&list);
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
        for bad in [
            "jana",
            "@example.sk",
            "jana@sk",
            "jana @example.sk",
            "jana@example.",
        ] {
            assert!(!is_valid(bad), "{bad}");
        }
    }
}
