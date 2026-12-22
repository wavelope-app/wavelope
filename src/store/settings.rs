//! Settings: who mail is sent as (me, a contact: `Contact::me`), my signatures, the language
//! rules, the words the spellchecker learned or ignores, and the rest (`settings`).

use std::collections::HashSet;

use anyhow::{Context as _, Result};
use rusqlite::{OptionalExtension, params};

use super::{Contact, ContactEdit, Store};
use crate::address::{self, Address};
use crate::languages::{self, Rule};
use crate::spelling::{Language, WordList};

impl Store {
    // MARK: Languages and signatures

    pub fn language_rules(&self) -> Result<Vec<Rule>> {
        let mut statement = self
            .connection
            .prepare_cached("SELECT pattern, language FROM language_rules ORDER BY pattern")?;
        let rows = statement.query_map([], |row| {
            Ok(Rule {
                pattern: row.get("pattern")?,
                language: row.get("language")?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn set_language_rule(&self, pattern: &str, language: Language) -> Result<()> {
        self.connection.execute(
            "INSERT INTO language_rules (pattern, language) VALUES (?1, ?2)
             ON CONFLICT (pattern) DO UPDATE SET language = excluded.language",
            params![pattern, language],
        )?;
        Ok(())
    }

    pub fn remove_language_rule(&self, pattern: &str) -> Result<()> {
        self.connection
            .execute("DELETE FROM language_rules WHERE pattern = ?1", [pattern])?;
        Ok(())
    }

    /// The language of the rule for `email`, if one matches it.
    pub fn language_rule_for(&self, email: &str) -> Result<Option<Language>> {
        Ok(languages::language_for(email, &self.language_rules()?))
    }

    /// After writing to `email` in `language`: a rule for the address, unless the rules already
    /// give that language.
    pub(super) fn remember_language(&self, email: &str, language: Language) -> Result<()> {
        let email = email.trim().to_lowercase();
        // A rule only for what isn't English: with no rule, it's that.
        let was = self
            .language_rule_for(&email)?
            .unwrap_or(Language::EnglishUs);
        if address::is_valid(&email) && was != language {
            self.set_language_rule(&email, language)?;
        }
        Ok(())
    }

    /// The language rule that gives mail to `contact` its language (`languages::rule_for`): the
    /// one for their first address. None: none does, the default.
    pub fn contact_language(&self, contact: &Contact) -> Result<Option<Rule>> {
        Ok(languages::rule_for(contact.first_address(), &self.language_rules()?).cloned())
    }

    /// Mail to any of `addresses` (a contact's) starts in `language`: each address's own rule
    /// goes, and where the others (a domain's, a top-level domain's) don't give it, an address
    /// rule does.
    pub(super) fn set_contact_language(
        &self,
        addresses: &[String],
        language: Language,
    ) -> Result<()> {
        for address in addresses {
            self.remove_language_rule(address)?;
            if self.language_rule_for(address)? != Some(language) {
                self.set_language_rule(address, language)?;
            }
        }
        Ok(())
    }

    /// My signatures (`Contact::me`), one for each language, in `Language::ALL`'s order: empty
    /// where there's none.
    pub fn signatures(&self) -> Result<Vec<(Language, String)>> {
        Language::ALL
            .into_iter()
            .map(|language| Ok((language, self.signature(language)?)))
            .collect()
    }

    /// The signature for messages in `language`; empty when there's none.
    pub fn signature(&self, language: Language) -> Result<String> {
        Ok(self
            .connection
            .query_row(
                "SELECT body FROM signatures WHERE language = ?1",
                [language],
                |row| row.get(0),
            )
            .optional()?
            .unwrap_or_default())
    }

    pub fn set_signature(&self, language: Language, body: &str) -> Result<()> {
        self.connection.execute(
            "INSERT INTO signatures (language, body) VALUES (?1, ?2)
             ON CONFLICT (language) DO UPDATE SET body = excluded.body",
            params![language, body],
        )?;
        Ok(())
    }

    /// Who mail is sent as: me (`Contact::me`), by my name and my first address. (Phase 6
    /// takes it from the server's identities.)
    pub fn identity(&self) -> Result<Address> {
        let me = self.me()?.context("there's no contact for me")?;
        Ok(Address::new(me.name.trim(), me.first_address()))
    }

    /// Sends mail as `identity` (a mail file's: `mail_file.rs`): my name, and my first address,
    /// in place of the one I had (one mail came from stays a contact of its own), or before it,
    /// if it's one of mine already. Not someone else's address.
    pub fn set_identity(&self, identity: &Address) -> Result<()> {
        let me = self.me()?.context("there's no contact for me")?;
        let email = identity.email.trim().to_lowercase();
        let mut addresses = me.addresses;
        match (addresses.iter()).position(|address| address.eq_ignore_ascii_case(&email)) {
            Some(at) => addresses[..=at].rotate_right(1),
            None if addresses.is_empty() => addresses.push(email),
            None => addresses[0] = email,
        }
        self.save_contact(&ContactEdit {
            id: Some(me.id),
            name: identity.name.trim().to_string(),
            company: me.company,
            addresses,
            ..ContactEdit::default()
        })?;
        Ok(())
    }

    // MARK: Settings

    /// A setting, `None` when it's never been set. A preference with a default anyway can read
    /// an error as `None` (`.ok().flatten()`); what matters more shouldn't.
    pub fn setting(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .connection
            .query_row("SELECT value FROM settings WHERE key = ?1", [key], |row| {
                row.get(0)
            })
            .optional()?)
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        self.connection
            .execute(
                "INSERT INTO settings (key, value) VALUES (?1, ?2)
                 ON CONFLICT (key) DO UPDATE SET value = excluded.value",
                [key, value],
            )
            .with_context(|| format!("saving setting {key}"))?;
        Ok(())
    }

    // MARK: Learned and ignored words

    pub fn words(&self, list: WordList) -> Result<HashSet<String>> {
        let words = match list {
            WordList::Learned(language) => self
                .connection
                .prepare_cached("SELECT word FROM learned_words WHERE language = ?1")?
                .query_map([language], |row| row.get(0))?
                .collect::<rusqlite::Result<_>>()?,
            WordList::Ignored => self
                .connection
                .prepare_cached("SELECT word FROM ignored_words")?
                .query_map([], |row| row.get(0))?
                .collect::<rusqlite::Result<_>>()?,
        };
        Ok(words)
    }

    pub fn add_word(&self, list: WordList, word: &str) -> Result<()> {
        match list {
            WordList::Learned(language) => self.connection.execute(
                "INSERT OR IGNORE INTO learned_words (language, word) VALUES (?1, ?2)",
                params![language, word],
            )?,
            WordList::Ignored => self.connection.execute(
                "INSERT OR IGNORE INTO ignored_words (word) VALUES (?1)",
                [word],
            )?,
        };
        Ok(())
    }

    #[expect(
        dead_code,
        reason = "for a spelling page, as Self has (`Spelling::remove`)"
    )]
    pub fn remove_word(&self, list: WordList, word: &str) -> Result<()> {
        match list {
            WordList::Learned(language) => self.connection.execute(
                "DELETE FROM learned_words WHERE language = ?1 AND word = ?2",
                params![language, word],
            )?,
            WordList::Ignored => self
                .connection
                .execute("DELETE FROM ignored_words WHERE word = ?1", [word])?,
        };
        Ok(())
    }
}

/// A signature as it goes under a message, after the `-- ` separator: without blank lines around
/// it, and without a `--` line it starts with (the separator, written into it: not twice).
fn signature_text(signature: &str) -> &str {
    let signature = signature.trim();
    match signature.split_once('\n') {
        Some((first, rest)) if first.trim_end() == "--" => rest.trim(),
        None if signature == "--" => "",
        _ => signature,
    }
}

/// A signature as it goes under a message, its lines as they're sent and shown while writing:
/// after the `-- ` separator (`signature_text`), but for a sign-off, which a dash it starts with
/// sets apart (`—Me`, `- Me`: `rich::SIGN_OFF_DASHES`; a `--` line is the separator). Empty for
/// none.
pub fn signature_block(signature: &str) -> String {
    let first = signature
        .trim()
        .lines()
        .next()
        .unwrap_or_default()
        .trim_end();
    let signs_off = first != "--" && first.starts_with(crate::rich::SIGN_OFF_DASHES);
    match signature_text(signature) {
        "" => String::new(),
        text if signs_off => text.to_string(),
        text => format!("-- \n{text}"),
    }
}

/// The body with the signature under it (`signature_block`), a blank line apart.
pub(super) fn with_signature(body: &str, signature: &str) -> String {
    let body = body.trim_end();
    let signature = signature_block(signature);
    if signature.is_empty() {
        body.to_string()
    } else {
        format!("{body}\n\n{signature}")
    }
}
