//! Which language a message is written in, by default, for its recipient: rules for an address,
//! a domain or a top-level domain (`.sk` = Slovak). The most specific rule that matches wins: the
//! address itself, then the longest matching domain, then the top-level domain.

use crate::address;
use crate::spelling::Language;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rule {
    /// `jana@example.sk`, `example.com` (and its subdomains) or `.sk`.
    pub pattern: String,
    pub language: Language,
}

/// What a pattern is, for the settings page.
pub fn describe(pattern: &str) -> &'static str {
    if pattern.contains('@') {
        "Address"
    } else if pattern.starts_with('.') {
        "Top-level domain"
    } else {
        "Domain"
    }
}

/// Tidies what was typed into a pattern: lowercase, no spaces; a bare `sk` means `.sk`.
pub fn normalize(pattern: &str) -> Option<String> {
    let pattern = pattern.trim().to_lowercase();
    if pattern.is_empty() || pattern.contains(char::is_whitespace) {
        return None;
    }
    if pattern.contains('@') {
        return address::is_valid(&pattern).then_some(pattern);
    }
    if !pattern.contains('.') {
        return Some(format!(".{pattern}"));
    }
    Some(pattern)
}

/// The language of the most specific rule matching `email`, if any.
pub fn language_for(email: &str, rules: &[Rule]) -> Option<Language> {
    rule_for(email, rules).map(|rule| rule.language)
}

/// The most specific rule matching `email`, if any: the address's own, else the longest
/// matching domain's, else its top-level domain's.
pub fn rule_for<'a>(email: &str, rules: &'a [Rule]) -> Option<&'a Rule> {
    let email = email.trim().to_lowercase();
    let domain = address::domain(&email);
    rules
        .iter()
        .filter_map(|rule| {
            let pattern = rule.pattern.to_lowercase();
            let specificity = if pattern.contains('@') {
                (pattern == email).then_some(usize::MAX)
            } else if pattern.starts_with('.') {
                domain.ends_with(&pattern).then_some(pattern.len())
            } else {
                (domain == pattern || domain.ends_with(&format!(".{pattern}")))
                    .then_some(pattern.len() + 1)
            }?;
            Some((specificity, rule))
        })
        .max_by_key(|(specificity, _)| *specificity)
        .map(|(_, rule)| rule)
}

/// Where a contact's language comes from, on their card: `rule`'s pattern, matching their
/// address (`for their address`, `for example.com`, `for .sk`); none, the default.
pub fn source(rule: Option<&Rule>) -> String {
    match rule {
        Some(rule) if rule.pattern.contains('@') => "for their address".to_string(),
        Some(rule) => format!("for {}", rule.pattern),
        None => "the default".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rules() -> Vec<Rule> {
        [
            (".sk", Language::Slovak),
            ("firma.sk", Language::EnglishUs),
            ("mama@firma.sk", Language::Slovak),
            ("example.com", Language::Slovak),
        ]
        .into_iter()
        .map(|(pattern, language)| Rule {
            pattern: pattern.into(),
            language,
        })
        .collect()
    }

    #[test]
    fn the_most_specific_rule_wins() {
        let rules = rules();
        assert_eq!(
            language_for("jana@zoznam.sk", &rules),
            Some(Language::Slovak)
        );
        assert_eq!(
            language_for("boss@firma.sk", &rules),
            Some(Language::EnglishUs)
        );
        assert_eq!(
            language_for("boss@mail.firma.sk", &rules),
            Some(Language::EnglishUs)
        );
        assert_eq!(
            language_for("Mama@Firma.sk", &rules),
            Some(Language::Slovak)
        );
        assert_eq!(
            language_for("a@example.com", &rules),
            Some(Language::Slovak)
        );
        assert_eq!(language_for("a@notexample.com", &rules), None);
        assert_eq!(language_for("a@example.org", &rules), None);
    }

    #[test]
    fn normalizes_patterns() {
        assert_eq!(normalize(" SK "), Some(".sk".into()));
        assert_eq!(normalize("Example.com"), Some("example.com".into()));
        assert_eq!(normalize("Jana@Example.sk"), Some("jana@example.sk".into()));
        assert_eq!(normalize("jana@"), None);
        assert_eq!(normalize("a b"), None);
        assert_eq!(describe(".sk"), "Top-level domain");
        assert_eq!(describe("example.com"), "Domain");
        assert_eq!(describe("a@b.sk"), "Address");
    }
}
