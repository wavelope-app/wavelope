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

    /// `Name <email>`, or just the address without a name.
    pub fn display(&self) -> String {
        if self.name.trim().is_empty() {
            self.email.clone()
        } else {
            format!("{} <{}>", self.name.trim(), self.email)
        }
    }

    /// The name if there is one, otherwise the address.
    pub fn short(&self) -> &str {
        let name = self.name.trim();
        if name.is_empty() { &self.email } else { name }
    }
}

/// Splits a list of addresses at commas and semicolons (not inside quotes or angle brackets).
/// Each part is `Name <email>`, `"Name, Quoted" <email>` or a bare address.
pub fn parse_list(text: &str) -> Vec<Address> {
    let mut parts = Vec::new();
    let mut current = String::new();
    let (mut quoted, mut bracketed) = (false, false);
    for ch in text.chars() {
        match ch {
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
        let name = part[..open].trim().trim_matches('"').trim().to_string();
        return Some(Address { name, email });
    }
    Some(Address::new("", part.trim_matches('"')))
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
        let list = vec![Address::new("Jana", "jana@example.sk"), Address::new("", "b@y.org")];
        let text = format_list(&list);
        assert_eq!(text, "Jana <jana@example.sk>, b@y.org");
        assert_eq!(parse_list(&text), list);
        assert_eq!(list[1].short(), "b@y.org");
    }

    #[test]
    fn domains_and_validity() {
        assert_eq!(domain("Jana@Mail.Example.SK"), "mail.example.sk");
        assert!(is_valid("jana@example.sk"));
        for bad in ["jana", "@example.sk", "jana@sk", "jana @example.sk", "jana@example."] {
            assert!(!is_valid(bad), "{bad}");
        }
    }
}
