//! Whether a message that came in is from the domain its From says, as the account's server
//! found when it came in (DMARC: the domain's own DKIM signature or SPF, aligned with its From).
//! The server writes what it found at the top of the message, in an `Authentication-Results`
//! header (RFC 8601) under its own name (its authserv-id: Fastmail's `mx2.messagingengine.com`):
//! `dmarc=pass header.from=example.com`. Only the topmost one counts, and only when the server
//! wrote it: a sender can write any they like under it.
//!
//! Mail that came in from an address of mine loads remote content only with this
//! (`Store::remote_content`): anyone can write my address on theirs, but only my domain's servers
//! can make it pass DMARC. Only Fastmail's word is taken for now (`authserv_of`).

use crate::headers;

/// What the topmost Authentication-Results says of a message's From (`check`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Dmarc {
    /// It passed DMARC for its From's domain, by the server's word.
    Pass,
    /// Anything else, and why: for the log.
    Not(String),
}

/// The domain the server at `server` (an account's, `https://api.fastmail.com`) writes its
/// Authentication-Results under (its authserv-id, or a host in it), if its word is taken:
/// Fastmail's. Any other server's isn't (yet): its mail from an address of mine loads nothing.
pub fn authserv_of(server: &str) -> Option<&'static str> {
    let uri: ureq::http::Uri = server.trim().parse().ok()?;
    if uri.scheme_str() != Some("https") {
        return None;
    }
    let host = uri.host()?.trim_end_matches('.').to_ascii_lowercase();
    (host == "fastmail.com" || host.ends_with(".fastmail.com")).then_some("messagingengine.com")
}

/// Whether a message from `from` with this header section (`headers.rs`) passed DMARC for its
/// domain, by the word of the account's server at `server` (`authserv_of`), if it's taken.
pub fn verdict(section: &str, server: &str, from: &str) -> Dmarc {
    match authserv_of(server) {
        Some(authserv) => check(
            &headers::values(section, "Authentication-Results"),
            authserv,
            from,
        ),
        None => Dmarc::Not(format!("{server}'s word isn't taken")),
    }
}

/// Whether a message from `from` passed DMARC for its domain: its `headers`, its
/// Authentication-Results as they are in it (raw, topmost first), the topmost written by
/// `authserv` (the domain, or a host in it) and saying `dmarc=pass` for `from`'s domain, and no
/// other DMARC result in it.
pub fn check(headers: &[&str], authserv: &str, from: &str) -> Dmarc {
    let Some(top) = headers.first() else {
        return Dmarc::Not("no Authentication-Results".into());
    };
    let Some(domain) = from.rsplit_once('@').map(|(_, domain)| normal(domain)) else {
        return Dmarc::Not("no address".into());
    };
    let top = uncommented(top);
    let mut parts = split_outside_quotes(&top, ';').into_iter();
    let id = parts.next().unwrap_or_default();
    let id = normal(unquoted(id.split_whitespace().next().unwrap_or_default()));
    let authserv = normal(authserv);
    if id != authserv && !id.ends_with(&format!(".{authserv}")) {
        return Dmarc::Not(format!(
            "the topmost Authentication-Results is {id:?}'s, not {authserv}'s"
        ));
    }
    let results: Vec<(String, String)> = parts
        .filter_map(|part| result(&part))
        .filter(|(method, ..)| method == "dmarc")
        .map(|(_, result, from)| (result, from.unwrap_or_default()))
        .collect();
    if results.is_empty() {
        return Dmarc::Not(format!("no DMARC result by {id}"));
    }
    if let Some((result, _)) = results.iter().find(|(result, _)| result != "pass") {
        return Dmarc::Not(format!("dmarc={result} by {id}"));
    }
    match results
        .iter()
        .find(|(_, header_from)| *header_from == domain)
    {
        Some(_) => Dmarc::Pass,
        None => Dmarc::Not(format!(
            "dmarc=pass by {id} for {}, not {domain}",
            results[0].1
        )),
    }
}

/// A domain as it's compared: lowercase, without a dot at the end.
fn normal(domain: &str) -> String {
    domain.trim().trim_end_matches('.').to_ascii_lowercase()
}

/// A quoted string's text (RFC 5322), or `value` as it is.
fn unquoted(value: &str) -> &str {
    value
        .strip_prefix('"')
        .and_then(|value| value.strip_suffix('"'))
        .unwrap_or(value)
}

/// A header's value unfolded, its comments (`(…)`, maybe nested) a space each, its quoted
/// strings as they are.
fn uncommented(value: &str) -> String {
    let mut out = String::new();
    let (mut depth, mut quoted, mut escaped) = (0u32, false, false);
    for c in value.chars() {
        let c = if c.is_whitespace() { ' ' } else { c };
        if escaped {
            escaped = false;
            if depth == 0 {
                out.push(c);
            }
            continue;
        }
        match c {
            '\\' if quoted || depth > 0 => {
                escaped = true;
                if depth == 0 {
                    out.push(c);
                }
            }
            '"' if depth == 0 => {
                quoted = !quoted;
                out.push(c);
            }
            '(' if !quoted => depth += 1,
            ')' if !quoted && depth > 0 => {
                depth -= 1;
                if depth == 0 {
                    out.push(' ');
                }
            }
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out
}

/// `value` split at `separator`, where it's not in a quoted string.
fn split_outside_quotes(value: &str, separator: char) -> Vec<String> {
    let mut parts = vec![String::new()];
    let (mut quoted, mut escaped) = (false, false);
    for c in value.chars() {
        if escaped {
            escaped = false;
        } else if c == '\\' && quoted {
            escaped = true;
        } else if c == '"' {
            quoted = !quoted;
        } else if c == separator && !quoted {
            parts.push(String::new());
            continue;
        }
        parts.last_mut().expect("one at least").push(c);
    }
    parts
}

/// A result (RFC 8601's `resinfo`, its comments out): its method (`dmarc`), its result (`pass`),
/// both lowercase, and its `header.from`, if it says.
fn result(part: &str) -> Option<(String, String, Option<String>)> {
    let (method, rest) = part.split_once('=')?;
    // A method may have a version: `dmarc/1`.
    let method = method.split('/').next()?.trim().to_ascii_lowercase();
    let rest = rest.trim_start();
    let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
    let result = rest[..end].to_ascii_lowercase();
    if method.is_empty() || method.contains(char::is_whitespace) || result.is_empty() {
        return None;
    }
    // Its properties, `ptype.property=value`, a value maybe quoted (a reason's).
    let mut header_from = None;
    let mut rest = &rest[end..];
    while let Some((key, after)) = rest.split_once('=') {
        let key: String = key
            .split_whitespace()
            .collect::<String>()
            .to_ascii_lowercase();
        let after = after.trim_start();
        let (value, next) = match after.strip_prefix('"') {
            Some(quoted) => {
                let mut escaped = false;
                let end = quoted
                    .char_indices()
                    .find(|&(_, c)| {
                        let close = c == '"' && !escaped;
                        escaped = c == '\\' && !escaped;
                        close
                    })
                    .map_or(quoted.len(), |(index, _)| index);
                (&quoted[..end], quoted.get(end + 1..).unwrap_or_default())
            }
            None => {
                let end = after.find(char::is_whitespace).unwrap_or(after.len());
                (&after[..end], &after[end..])
            }
        };
        if key == "header.from" && header_from.is_none() {
            header_from = Some(normal(value));
        }
        rest = next;
    }
    Some((method, result, header_from))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fastmail's, as it writes it at the top of mail that comes in (raw, folded).
    const FASTMAIL: &str = " mx2.messagingengine.com;\r\n    dkim=pass (2048-bit rsa key \
        sha256) header.d=example.sk header.i=@example.sk header.b=AbCd header.a=rsa-sha256 \
        header.s=s1 x-bits=2048;\r\n    dmarc=pass policy.published-domain-policy=none \
        policy.applied-disposition=none policy.evaluated-disposition=none \
        (p=none,d=none,d.eval=none) policy.policy-from=p header.from=example.sk;\r\n    \
        iprev=pass smtp.remote-ip=192.0.2.1 (mail.example.sk);\r\n    spf=pass \
        smtp.mailfrom=me@example.sk smtp.helo=mail.example.sk;\r\n    x-aligned-from=pass \
        (Address match);\r\n    x-me-sender=none;\r\n    x-tls=pass smtp.version=TLSv1.3 \
        smtp.cipher=TLS_AES_256_GCM_SHA384 smtp.bits=256/256;\r\n    x-vs=clean score=-100 \
        state=0";

    fn checked(headers: &[&str], from: &str) -> Dmarc {
        check(headers, "messagingengine.com", from)
    }

    #[test]
    fn fastmails_word_that_it_passed_for_the_from_domain() {
        assert_eq!(checked(&[FASTMAIL], "me@example.sk"), Dmarc::Pass);
        assert_eq!(checked(&[FASTMAIL], "Me@EXAMPLE.SK"), Dmarc::Pass);
        // Another address at the domain is the domain's too: DMARC says no more.
        assert_eq!(checked(&[FASTMAIL], "other@example.sk"), Dmarc::Pass);
        // Its header.from in another case, with a dot at the end; the server's id too.
        let shouting = FASTMAIL
            .replace("header.from=example.sk", "Header.From=Example.SK.")
            .replace("mx2.messagingengine.com", "MX2.MessagingEngine.com");
        assert_eq!(checked(&[&shouting], "me@example.sk"), Dmarc::Pass);
        // One with a version, and spaces around its equals signs.
        assert_eq!(
            checked(
                &["messagingengine.com 1; dmarc/1 = pass header . from = example.sk"],
                "me@example.sk"
            ),
            Dmarc::Pass
        );
    }

    #[test]
    fn anything_else_is_no_word_that_it_passed() {
        let not = |headers: &[&str], from: &str| {
            assert!(
                matches!(checked(headers, from), Dmarc::Not(_)),
                "{headers:?} from {from}"
            );
        };
        // None at all, and no address.
        not(&[], "me@example.sk");
        not(&[FASTMAIL], "");
        // Another domain's: a subdomain too (DMARC's relaxed alignment is the server's call).
        not(&[FASTMAIL], "me@example.com");
        not(&[FASTMAIL], "me@mail.example.sk");
        // Failed, none (no policy published), or not said.
        not(
            &[&FASTMAIL.replace("dmarc=pass", "dmarc=fail")],
            "me@example.sk",
        );
        not(
            &[&FASTMAIL.replace("dmarc=pass", "dmarc=none")],
            "me@example.sk",
        );
        not(
            &[&FASTMAIL.replace("dmarc=pass", "x-dmarc=pass")],
            "me@example.sk",
        );
        not(&["mx2.messagingengine.com; none"], "me@example.sk");
        // Passed, but its header.from not said.
        not(&["mx2.messagingengine.com; dmarc=pass"], "me@example.sk");
        // Two results, one failing.
        not(
            &[
                "messagingengine.com; dmarc=pass header.from=example.sk; dmarc=fail \
               header.from=example.sk",
            ],
            "me@example.sk",
        );
    }

    #[test]
    fn only_the_topmost_counts_and_only_the_servers_own() {
        // The server's at the top fails it: one under it, the sender's, passing, is a lie.
        let failed = FASTMAIL.replace("dmarc=pass", "dmarc=fail");
        assert!(matches!(
            checked(&[&failed, FASTMAIL], "me@example.sk"),
            Dmarc::Not(_)
        ));
        // Another's at the top: whatever it says.
        let other = "mx.example.org; dmarc=pass header.from=example.sk";
        assert!(matches!(
            checked(&[other, FASTMAIL], "me@example.sk"),
            Dmarc::Not(_)
        ));
        // Names that only look like the server's.
        for id in [
            "messagingengine.com.example.org",
            "evilmessagingengine.com",
            "\"mx2.messagingengine.com.example.org\"",
        ] {
            let header = format!("{id}; dmarc=pass header.from=example.sk");
            assert!(
                matches!(checked(&[&header], "me@example.sk"), Dmarc::Not(_)),
                "{id}"
            );
        }
        // Quoted, it's still the server's.
        assert_eq!(
            checked(
                &["\"mx2.messagingengine.com\"; dmarc=pass header.from=example.sk"],
                "me@example.sk"
            ),
            Dmarc::Pass
        );
    }

    #[test]
    fn comments_and_quoted_strings_say_nothing() {
        // A result in a comment, or a reason's quoted text, isn't one.
        for header in [
            "mx2.messagingengine.com; dmarc=fail (dmarc=pass header.from=example.sk) \
             header.from=example.sk",
            "mx2.messagingengine.com (; dmarc=pass header.from=example.sk); dmarc=none",
            "mx2.messagingengine.com; dmarc=fail reason=\"; dmarc=pass header.from=example.sk\" \
             header.from=example.sk",
            "mx2.messagingengine.com; dmarc=pass reason=\"header.from=example.sk\" \
             header.from=example.org",
            "mx2.messagingengine.com; dmarc=pass (nested (header.from=example.sk)) \
             header.from=example.org",
        ] {
            assert!(
                matches!(checked(&[header], "me@example.sk"), Dmarc::Not(_)),
                "{header}"
            );
        }
        // One in a comment with a semicolon in it, the result after it all right.
        assert_eq!(
            checked(
                &[
                    "mx2.messagingengine.com (a; b); dkim=pass (x; y) header.d=example.sk; \
                   dmarc=pass reason=\"a \\\" b\" header.from=example.sk"
                ],
                "me@example.sk"
            ),
            Dmarc::Pass
        );
    }

    #[test]
    fn only_fastmails_word_is_taken() {
        assert_eq!(
            authserv_of("https://api.fastmail.com"),
            Some("messagingengine.com")
        );
        assert_eq!(
            authserv_of("https://API.Fastmail.com/"),
            Some("messagingengine.com")
        );
        assert_eq!(
            authserv_of("https://fastmail.com/jmap"),
            Some("messagingengine.com")
        );
        for server in [
            "http://api.fastmail.com",
            "https://api.fastmail.com.example.org",
            "https://evilfastmail.com",
            "https://jmap.example.com",
            "http://127.0.0.1:18080",
            "",
        ] {
            assert_eq!(authserv_of(server), None, "{server}");
        }
    }
}
