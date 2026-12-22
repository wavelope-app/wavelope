//! What a link's URL may be, as in the Mac app (`src/text_field/links.rs`).

/// A web or mail address written whole, as a URL.
pub fn link_url(text: &str) -> Option<String> {
    let text = text.trim();
    if text.is_empty() || text.contains(char::is_whitespace) {
        return None;
    }
    let lower = text.to_lowercase();
    let after = |scheme: &str| {
        lower
            .strip_prefix(scheme)
            .is_some_and(|rest| !rest.is_empty())
    };
    if after("https://") || after("http://") || after("mailto:") {
        return Some(text.to_string());
    }
    if after("www.") {
        return Some(format!("https://{text}"));
    }
    let mail = !text.contains(['/', ':']) && crate::address::is_valid(text);
    mail.then(|| format!("mailto:{text}"))
}

/// A link's URL, from what's typed in ⌘K's popup: what `link_url` takes, and a web address
/// without `https://` or `www.` (`example.com/plans`). Not words, nor `localhost`.
pub fn typed_url(text: &str) -> Option<String> {
    let text = text.trim();
    if let Some(url) = link_url(text) {
        return Some(url);
    }
    if text.contains(char::is_whitespace) {
        return None;
    }
    let host = text.split(['/', '?', '#']).next().unwrap_or_default();
    let labels: Vec<&str> = host.split('.').collect();
    let tld = labels.last().copied().unwrap_or_default();
    let label = |label: &&str| {
        !label.is_empty()
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label.chars().all(|c| c.is_alphanumeric() || c == '-')
    };
    let domain = labels.len() > 1
        && labels.iter().all(label)
        && tld.chars().count() >= 2
        && tld.chars().all(char::is_alphabetic);
    domain.then(|| format!("https://{text}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls_from_whats_typed() {
        let url = |text| typed_url(text);
        assert_eq!(
            url("example.com/plans").as_deref(),
            Some("https://example.com/plans")
        );
        assert_eq!(
            url(" www.example.com ").as_deref(),
            Some("https://www.example.com")
        );
        assert_eq!(
            url("me@example.com").as_deref(),
            Some("mailto:me@example.com")
        );
        assert_eq!(
            url("http://example.com").as_deref(),
            Some("http://example.com")
        );
        for not in [
            "",
            "some words",
            "localhost",
            "javascript:alert(1)",
            "file:///etc",
            "a.1",
        ] {
            assert_eq!(url(not), None, "{not}");
        }
    }
}
