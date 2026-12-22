//! Whether a message that came in is from the domain its From says, as the account's server
//! found when it came in (DMARC: the domain's own DKIM signature or SPF, aligned with its From).
//! The server writes what it found at the top of the message's header section, in
//! `Authentication-Results` (RFC 8601) under its own name (its authserv-id). Fastmail writes four
//! in a row, one host's (`phl-mx-02.messagingengine.com`), DMARC in the last:
//! `dmarc=pass … header.from=example.com`, then fields of its own (`X-ME-VSCause`). Only that
//! run counts: the consecutive Authentication-Results from the first in the section, while they
//! have the server's name, the first's. A sender's own come under the server's other fields, so
//! they're never in it, whatever name they give.
//!
//! Mail that came in loads remote content only by this (`Store::remote_content`), as anyone can
//! write an approved sender's address, or mine, on theirs. From an address of mine, only with a
//! DMARC pass (`verdict`). From an approved sender, unless the server's word is that it may not be
//! theirs (`theirs`): their domain may have no DMARC, and mail brought in from elsewhere has no
//! word at all. Only Fastmail's word is taken for now (`authserv_of`).

use crate::headers;

/// What the server's Authentication-Results say of a message's From (`check`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Dmarc {
    /// It passed DMARC for its From's domain, by the server's word.
    Pass,
    /// Anything else, and why: for the log.
    Not(String),
}

/// The domain the server at `server` (an account's, `https://api.fastmail.com`) writes its
/// Authentication-Results under (its authserv-id is a host in it), if its word is taken:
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
        Some(authserv) => check(section, authserv, from),
        None => Dmarc::Not(format!("{server}'s word isn't taken")),
    }
}

/// Whether a message is from who its From says, by the word of the account's server (`theirs`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Word {
    /// It's from their domain.
    Theirs,
    /// The server had it come in, and can't say it's from their domain: why, for the log.
    Doubtful(String),
    /// Nothing's said: the server's word isn't taken, or the message didn't come in to it, but
    /// was brought in from elsewhere (an import).
    Unsaid,
}

/// Whether a message from `from` with this header section is from their domain, by the word of
/// the account's server at `server` (`authserv_of`): it passed DMARC; or, the domain having none,
/// it's signed by the domain (DKIM) or sent from its servers (SPF). A failed DMARC is final.
pub fn theirs(section: &str, server: &str, from: &str) -> Word {
    let Some(authserv) = authserv_of(server) else {
        return Word::Unsaid;
    };
    let (id, found) = match found(section, authserv) {
        Ok(found) => found,
        // No word of the server's at the top, where it always writes it as mail comes in.
        Err(why) if came_in(section, authserv) => return Word::Doubtful(why),
        Err(_) => return Word::Unsaid,
    };
    let why = match dmarc(&id, &found, from) {
        Dmarc::Pass => return Word::Theirs,
        Dmarc::Not(why) => why,
    };
    let domain = domain_of(from).unwrap_or_default();
    let decided = (found.iter())
        .any(|found| found.method == "dmarc" && matches!(&*found.result, "pass" | "fail"));
    let aligned = found.iter().any(|found| {
        let of = match (&*found.method, &*found.result) {
            ("dkim", "pass") => found.property("header.d"),
            ("spf", "pass") => found.property("smtp.mailfrom"),
            _ => None,
        };
        of.is_some_and(|of| within(of, &domain))
    });
    match !decided && aligned {
        true => Word::Theirs,
        false => Word::Doubtful(why),
    }
}

/// Whether `domain` is the one `of` (a domain, or an address at one) is at, or under it: mail from
/// `news.example.com` signed by `example.com`. Not the other way around: whoever has a name under
/// a domain doesn't speak for it.
fn within(of: &str, domain: &str) -> bool {
    let of = normal(of.rsplit_once('@').map_or(of, |(_, domain)| domain));
    let under =
        || (domain.strip_suffix(&of)).is_some_and(|rest| of.contains('.') && rest.ends_with('.'));
    !of.is_empty() && (of == domain || under())
}

/// Whether a message with this header section came in to the server `authserv` is of, by the
/// fields it writes as mail does. (Anyone can write them on theirs: that makes it doubtful, never
/// more trusted.)
fn came_in(section: &str, authserv: &str) -> bool {
    headers::fields(section).any(|(name, value)| {
        let name = name.trim().to_ascii_lowercase();
        let by = || {
            let value = uncommented(value).to_ascii_lowercase();
            let mut words = value.split_whitespace();
            words.any(|word| word == "by")
                && (words.next()).is_some_and(|host| within(authserv, &normal(host)))
        };
        matches!(&*name, "x-delivered-to" | "x-me-authentication-results")
            || (name == "received" && by())
    })
}

/// Whether a message from `from` with this header section passed DMARC for its domain, by the
/// word of the server whose Authentication-Results are under `authserv` (the domain, or a host
/// in it): its run of them at the top (see above) says `dmarc=pass` for `from`'s domain, and no
/// other DMARC result in it.
pub fn check(section: &str, authserv: &str, from: &str) -> Dmarc {
    match found(section, authserv) {
        Ok((id, found)) => dmarc(&id, &found, from),
        Err(why) => Dmarc::Not(why),
    }
}

/// `address`'s domain, as it's compared.
fn domain_of(address: &str) -> Option<String> {
    (address.rsplit_once('@')).map(|(_, domain)| normal(domain))
}

/// What the server whose Authentication-Results are under `authserv` found, in its run of them at
/// the top (see above), and the name it goes by there; or why there's nothing of it.
fn found(section: &str, authserv: &str) -> Result<(String, Vec<Found>), String> {
    let fields: Vec<(&str, &str)> = headers::fields(section).collect();
    let is_results = |(name, _): &&(&str, &str)| name.trim().eq_ignore_ascii_case(RESULTS);
    let Some(first) = fields.iter().position(|field| is_results(&field)) else {
        return Err("no Authentication-Results".into());
    };
    // The run, each split into its name and its results.
    let run: Vec<(String, Vec<String>)> = (fields[first..].iter())
        .take_while(is_results)
        .map(|(_, value)| {
            let mut parts = split_outside_quotes(&uncommented(value), ';').into_iter();
            let id = parts.next().unwrap_or_default();
            let id = normal(unquoted(id.split_whitespace().next().unwrap_or_default()));
            (id, parts.collect())
        })
        .collect();
    let id = run[0].0.clone();
    let authserv = normal(authserv);
    if id != authserv && !id.ends_with(&format!(".{authserv}")) {
        return Err(format!(
            "the topmost Authentication-Results is {id:?}'s, not {authserv}'s"
        ));
    }
    let found = (run.iter())
        .take_while(|(name, _)| *name == id)
        .flat_map(|(_, parts)| parts.iter().filter_map(|part| result(part)))
        .collect();
    Ok((id, found))
}

/// Whether what the server `id` found says a message from `from` passed DMARC.
fn dmarc(id: &str, found: &[Found], from: &str) -> Dmarc {
    let Some(domain) = domain_of(from) else {
        return Dmarc::Not("no address".into());
    };
    let results: Vec<&Found> = (found.iter())
        .filter(|found| found.method == "dmarc")
        .collect();
    if results.is_empty() {
        return Dmarc::Not(format!("no DMARC result by {id}"));
    }
    if let Some(Found { result, .. }) = results.iter().find(|found| found.result != "pass") {
        return Dmarc::Not(format!("dmarc={result} by {id}"));
    }
    let header_from = |found: &Found| normal(found.property("header.from").unwrap_or_default());
    match results.iter().any(|found| header_from(found) == domain) {
        true => Dmarc::Pass,
        false => Dmarc::Not(format!(
            "dmarc=pass by {id} for {}, not {domain}",
            header_from(results[0])
        )),
    }
}

/// The field a server writes what it found in.
const RESULTS: &str = "Authentication-Results";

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

/// A result (RFC 8601's `resinfo`, its comments out).
struct Found {
    /// `dmarc`, `dkim`, `spf`, in lowercase.
    method: String,
    /// `pass`, `fail`, `none`, in lowercase.
    result: String,
    /// What it's of, `ptype.property` (`header.from`, in lowercase) and its value.
    properties: Vec<(String, String)>,
}

impl Found {
    /// The first `name` it says.
    fn property(&self, name: &str) -> Option<&str> {
        let mut properties = self.properties.iter();
        (properties.find(|(key, _)| key == name)).map(|(_, value)| value.as_str())
    }
}

fn result(part: &str) -> Option<Found> {
    let (method, rest) = part.split_once('=')?;
    // A method may have a version: `dmarc/1`.
    let method = method.split('/').next()?.trim().to_ascii_lowercase();
    let rest = rest.trim_start();
    let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
    let result = rest[..end].to_ascii_lowercase();
    if method.is_empty() || method.contains(char::is_whitespace) || result.is_empty() {
        return None;
    }
    // A value's end is the first space outside its quotes: `"a b"@example.com` is one, the
    // address it's of at its end. (A sender picks what's in the quotes.)
    let mut properties = Vec::new();
    let mut rest = &rest[end..];
    while let Some((key, after)) = rest.split_once('=') {
        let key: String = key
            .split_whitespace()
            .collect::<String>()
            .to_ascii_lowercase();
        let after = after.trim_start();
        let (mut quoted, mut escaped) = (false, false);
        let end = after.find(|c: char| {
            let ends = c.is_whitespace() && !quoted;
            if escaped {
                escaped = false;
            } else if c == '\\' && quoted {
                escaped = true;
            } else if c == '"' {
                quoted = !quoted;
            }
            ends
        });
        let (value, next) = after.split_at(end.unwrap_or(after.len()));
        properties.push((key, unquoted(value).to_string()));
        rest = next;
    }
    Some(Found {
        method,
        result,
        properties,
    })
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

    /// A section whose Authentication-Results are `headers`, in a row.
    fn checked(headers: &[&str], from: &str) -> Dmarc {
        let section = headers::section(headers.iter().map(|value| (RESULTS, *value)));
        check(&section, "messagingengine.com", from)
    }

    /// A message from me@example.sk as it comes in to Fastmail (its fields, shortened): what it
    /// found, four Authentication-Results in a row by one host, DMARC in the last.
    const SECTION: &str = "Return-Path: <me@example.sk>\r\n\
        Received: from compute by sloti (Cyrus) with LMTPA\r\n\
        X-Spam-score: 0.0\r\n\
        ARC-Authentication-Results: i=1; phl-mx-02.messagingengine.com;\r\n    dkim=pass \
        header.d=example.sk;\r\n    dmarc=pass header.from=example.sk\r\n\
        X-ME-Authentication-Results: phl-mx-02.messagingengine.com; x-vs=clean score=0\r\n\
        Authentication-Results: phl-mx-02.messagingengine.com;\r\n    x-csa=none;\r\n    \
        x-me-sender=none;\r\n    x-ptr=pass smtp.helo=mail.example.sk\r\n\
        Authentication-Results: phl-mx-02.messagingengine.com;\r\n    bimi=skipped (DMARC \
        Policy is not at enforcement)\r\n\
        Authentication-Results: phl-mx-02.messagingengine.com;\r\n    arc=none (no \
        signatures found)\r\n\
        Authentication-Results: phl-mx-02.messagingengine.com;\r\n    dkim2=none (no \
        signatures found);\r\n    dkim=pass (2048-bit rsa key sha256) header.d=example.sk \
        header.i=@example.sk\r\n      header.b=AbCd header.a=rsa-sha256 header.s=s1;\r\n    \
        dmarc=pass policy.published-domain-policy=none\r\n      \
        policy.applied-disposition=none policy.evaluated-disposition=none\r\n      \
        (p=none,d=none,d.eval=none) policy.policy-from=p header.from=example.sk;\r\n    \
        iprev=pass smtp.remote-ip=192.0.2.1 (mail.example.sk);\r\n    spf=pass \
        smtp.mailfrom=me@example.sk smtp.helo=mail.example.sk\r\n\
        X-ME-VSCause: abc\r\n\
        Received-SPF: pass (example.sk: Sender is authorized to use 'me@example.sk')\r\n\
        Received: from mail.example.sk by phl-mx-02\r\n\
        DKIM-Signature: v=1; d=example.sk; s=s1\r\n\
        From: Me <me@example.sk>\r\n\
        Subject: Fwd: Hello\r\n";

    #[test]
    fn fastmails_run_of_results_at_the_top_says_it_passed() {
        let check = |section: &str| check(section, "messagingengine.com", "me@example.sk");
        assert_eq!(check(SECTION), Dmarc::Pass);
        // Its run saying it failed: a pass a sender wrote under its other fields, in its name,
        // is a lie.
        let failed = SECTION.replace("dmarc=pass policy", "dmarc=fail policy");
        let forged = "Authentication-Results: phl-mx-02.messagingengine.com; dmarc=pass \
                      header.from=example.sk\r\n";
        let lie = failed.replace("From: Me", &format!("{forged}From: Me"));
        assert_eq!(
            check(&lie),
            Dmarc::Not("dmarc=fail by phl-mx-02.messagingengine.com".into())
        );
        // Its run saying nothing of DMARC: the same.
        let start = SECTION
            .find("Authentication-Results: phl-mx-02.messagingengine.com;\r\n    dkim2")
            .unwrap();
        let end = SECTION.find("X-ME-VSCause").unwrap();
        let short = format!("{}{}", &SECTION[..start], &SECTION[end..]);
        let lie = short.replace("From: Me", &format!("{forged}From: Me"));
        assert_eq!(
            check(&lie),
            Dmarc::Not("no DMARC result by phl-mx-02.messagingengine.com".into())
        );
        // The run ends where another's name is, or another host's: what's after isn't the run.
        let other = SECTION.replace(
            "Authentication-Results: phl-mx-02.messagingengine.com;\r\n    arc=none",
            "Authentication-Results: mx.example.org;\r\n    arc=none",
        );
        assert!(matches!(check(&other), Dmarc::Not(_)));
        let host = SECTION.replace(
            "Authentication-Results: phl-mx-02.messagingengine.com;\r\n    dkim2",
            "Authentication-Results: phl-mx-03.messagingengine.com;\r\n    dkim2",
        );
        assert!(matches!(check(&host), Dmarc::Not(_)));
        // The ARC set's and Fastmail's own field say it too, but they aren't the run.
        let without = SECTION.replace("dmarc=pass policy", "dmarc=none policy");
        assert!(matches!(check(&without), Dmarc::Not(_)));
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

    /// A section as Fastmail writes it, with `results` its word.
    fn delivered(results: &str) -> String {
        format!(
            "X-Delivered-To: me@example.com\r\n\
             Authentication-Results: phl-mx-02.messagingengine.com; {results}\r\n\
             Received: from mail.example.org by phl-mx-02.phl.messagingengine.com\r\n\
             From: <maria@example.sk>\r\n"
        )
    }

    #[test]
    fn an_approved_senders_mail_is_theirs_by_dmarc_or_their_domains_own_dkim_or_spf() {
        let word = |results: &str, from: &str| {
            theirs(&delivered(results), "https://api.fastmail.com", from)
        };
        let maria = "maria@example.sk";
        assert_eq!(
            word("dmarc=pass header.from=example.sk", maria),
            Word::Theirs
        );
        // No DMARC of the domain's, or its record not read: its own signature, or its servers.
        for results in [
            "dkim=pass header.d=example.sk; dmarc=none header.from=example.sk",
            "dkim=fail header.d=example.sk; dkim=pass header.d=Example.SK.",
            "spf=pass smtp.mailfrom=bounces@example.sk; dmarc=none",
            "spf=pass smtp.mailfrom=example.sk; dmarc=temperror",
        ] {
            assert_eq!(word(results, maria), Word::Theirs, "{results}");
        }
        // Signed by the domain over theirs, but not by a name under it.
        let news = "maria@news.example.sk";
        assert_eq!(word("dkim=pass header.d=example.sk", news), Word::Theirs);
        for results in [
            "dkim=pass header.d=evil.example.sk",
            "dkim=pass header.d=sk",
            "dkim=pass header.d=notexample.sk",
            "dkim=pass header.d=example.org; spf=pass smtp.mailfrom=x@example.org; dmarc=none",
            "dkim=none; spf=softfail smtp.mailfrom=maria@example.sk; dmarc=none",
            "dkim=pass; spf=pass",
            // Failed, or passed for another: final, whatever else passed.
            "dkim=pass header.d=example.sk; dmarc=fail header.from=example.sk",
            "dkim=pass header.d=example.sk; dmarc=pass header.from=example.org",
            // What a sender writes in quotes isn't the domain it's from.
            r#"spf=pass smtp.mailfrom="x@example.sk"@example.org; dmarc=none"#,
            r#"spf=pass smtp.mailfrom="x smtp.mailfrom=y@example.sk"@example.org"#,
            r#"spf=pass smtp.mailfrom="\"; dkim=pass header.d=example.sk"@example.org"#,
        ] {
            assert!(
                matches!(word(results, maria), Word::Doubtful(_)),
                "{results}"
            );
        }
    }

    #[test]
    fn mail_that_didnt_come_in_to_the_server_has_no_word_of_its() {
        let fastmail = "https://api.fastmail.com";
        let word = |section: &str| theirs(section, fastmail, "maria@example.sk");
        // Brought in from elsewhere, with another server's word, or none.
        let elsewhere = "Received: from a by mx.example.org\r\n\
                         Authentication-Results: mx.example.org; dmarc=fail\r\n";
        assert_eq!(word(elsewhere), Word::Unsaid);
        assert_eq!(word(""), Word::Unsaid);
        // It came in, but its word isn't at the top: doubtful, whatever another says.
        for trace in [
            "X-Delivered-To: me@example.com\r\n",
            "Received: from a (b [192.0.2.1]) by phl-mx-02.phl.messagingengine.com (Postfix)\r\n",
        ] {
            let word = word(&format!("{trace}{elsewhere}"));
            assert!(matches!(word, Word::Doubtful(_)), "{trace}");
        }
        // Another server's account: its word isn't taken.
        let section = delivered("dmarc=fail header.from=example.sk");
        assert!(matches!(word(&section), Word::Doubtful(_)));
        let other = theirs(&section, "https://mail.example.com", "maria@example.sk");
        assert_eq!(other, Word::Unsaid);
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
    fn only_the_run_at_the_top_counts_and_only_the_servers_own() {
        // The server's run fails it, whatever else it says.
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
