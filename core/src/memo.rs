//! Who a message went to, and a forward's header, as a memo at the top of its sheet says them: To,
//! Cc and, on mine, Bcc, me first, the others by their contact's name.
//!
//! A Reply-To that isn't the sender is said over them: where the message came from, and whether
//! it's at another domain than the sender's (the lookalike's invoice that wants its money
//! elsewhere), to check it's theirs.
//!
//! Every message has one, a message to me alone too, and mine to one person: in a thread of
//! several, that it went to them alone is worth seeing, and where it went (a Reply-To answered) as
//! much. One of theirs naming nobody, To and Cc empty, I had in Bcc: it says so. Only mine naming
//! nobody, unsent, has none.

use crate::address::{self, Address};
use crate::rich::Forward;
use crate::store::{ContactId, Email, Store};

/// Someone a message went to.
#[derive(Clone, Debug, PartialEq)]
pub struct Person {
    /// Their contact's name, or the one the header gave; empty, they go by their address.
    pub name: String,
    pub address: String,
    pub contact: Option<ContactId>,
    /// It's me.
    pub me: bool,
    /// Their contact is blocked.
    pub blocked: bool,
}

/// What the store knows of an address: its contact, their name, whether they're blocked, and
/// whether it's one of mine (`Contact::me`).
#[derive(Clone, Debug, PartialEq)]
pub struct Known {
    pub contact: ContactId,
    pub name: String,
    pub blocked: bool,
    pub me: bool,
}

/// Where replies go, when it isn't the sender.
#[derive(Clone, Debug, PartialEq)]
pub struct ReplyTo {
    /// The Reply-To's addresses that aren't the sender's.
    pub addresses: Vec<Address>,
    /// The address the message came from.
    pub sender: String,
    /// One of them is at another domain than the sender's: its tooltip says to check it.
    pub elsewhere: bool,
}

/// The people of an address list (`To:`'s, say): me first, once, then as they were written.
/// `me` is my address; `contact` gives what's known of an address.
fn people(list: &str, me: Option<&str>, contact: &impl Fn(&str) -> Option<Known>) -> Vec<Person> {
    let (mut mine, mut others): (Vec<Person>, Vec<Person>) = address::parse_list(list)
        .into_iter()
        .map(|address| person(address, me, contact))
        .partition(|person| person.me);
    mine.truncate(1);
    mine.append(&mut others);
    mine
}

/// Someone, by their address: their contact's name, or the one written with it.
fn person(address: Address, me: Option<&str>, contact: &impl Fn(&str) -> Option<Known>) -> Person {
    let found = contact(&address.email);
    let name = found
        .as_ref()
        .map(|known| known.name.trim())
        .filter(|name| !name.is_empty())
        .unwrap_or(address.name.trim())
        .to_string();
    let is_me = me.is_some_and(|me| me.eq_ignore_ascii_case(&address.email));
    let me = is_me || found.as_ref().is_some_and(|known| known.me);
    Person {
        name,
        me,
        blocked: !me && found.as_ref().is_some_and(|known| known.blocked),
        contact: found.map(|known| known.contact),
        address: address.email,
    }
}

/// What a message says about who it went to.
#[derive(Clone, Debug, PartialEq)]
pub struct Memo {
    pub reply_to: Option<ReplyTo>,
    pub to: Vec<Person>,
    pub cc: Vec<Person>,
    /// Mine: who else had it, unseen by the others. Theirs naming nobody: me, who had it so.
    pub bcc: Vec<Person>,
}

/// The domain of `address`, as it's compared: what's after its last `@`, in lower case.
pub fn domain(address: &str) -> String {
    address
        .rsplit_once('@')
        .map_or(address, |(_, domain)| domain)
        .to_lowercase()
}

/// `email`'s Reply-To, if it isn't (all) its sender.
pub fn reply_to_of(email: &Email) -> Option<ReplyTo> {
    let sender = &email.from.email;
    let addresses: Vec<Address> = address::parse_list(&email.reply_to)
        .into_iter()
        .filter(|address| !address.email.eq_ignore_ascii_case(sender))
        .collect();
    if addresses.is_empty() {
        return None;
    }
    let elsewhere = addresses
        .iter()
        .any(|address| domain(&address.email) != domain(sender));
    Some(ReplyTo {
        addresses,
        sender: sender.clone(),
        elsewhere,
    })
}

impl Memo {
    /// What `email` says about who it went to, or `None` for mine naming nobody (unsent). `me` is
    /// my address; `contact` gives what's known of an address: its contact, and their name.
    pub fn of(
        email: &Email,
        me: Option<&str>,
        contact: impl Fn(&str) -> Option<Known>,
    ) -> Option<Memo> {
        let people = |list: &str| people(list, me, &contact);
        let mine = email.is_outgoing();
        let to = people(&email.to);
        let cc = people(&email.cc);
        let bcc = match (mine, me) {
            (true, _) => people(&email.bcc),
            // Theirs naming nobody: I had it in Bcc.
            (false, Some(me)) if to.is_empty() && cc.is_empty() => vec![Person {
                name: String::new(),
                address: me.to_string(),
                contact: contact(me).map(|known| known.contact),
                me: true,
                blocked: false,
            }],
            (false, _) => Vec::new(),
        };
        let reply_to = reply_to_of(email);
        if reply_to.is_none() && to.is_empty() && cc.is_empty() && bcc.is_empty() {
            return None;
        }
        Some(Memo {
            reply_to,
            to,
            cc,
            bcc,
        })
    }

    /// Reads it for `email` from `store`: my address, and the contacts of the addresses in it.
    pub fn read(email: &Email, store: &Store) -> Option<Memo> {
        let me = store.identity().ok().map(|me| me.email);
        Memo::of(email, me.as_deref(), |address| known(address, store))
    }

    /// What it says, for the log: `reply to A (elsewhere); to you, Jana Nováková; cc
    /// peter@horvath.sk, Kevin (blocked)`.
    pub fn describe(&self) -> String {
        let names = describe_people;
        let mut parts = Vec::new();
        if let Some(reply_to) = &self.reply_to {
            let addresses: Vec<&str> = reply_to
                .addresses
                .iter()
                .map(|a| a.email.as_str())
                .collect();
            let place = if reply_to.elsewhere {
                "elsewhere"
            } else {
                "same domain"
            };
            parts.push(format!("reply to {} ({place})", addresses.join(", ")));
        }
        for (label, people) in [("to", &self.to), ("cc", &self.cc), ("bcc", &self.bcc)] {
            if !people.is_empty() {
                parts.push(format!("{label} {}", names(people)));
            }
        }
        parts.join("; ")
    }
}

/// The header of a message forwarded in another, as a memo at the top of its part of the sheet
/// (`email_view.rs`): who wrote it and when, who it went to, and its subject if it isn't the
/// thread's.
#[derive(Clone, Debug, PartialEq)]
pub struct ForwardMemo {
    /// Who wrote it; none, its header gave no address.
    pub from: Option<Person>,
    /// When, in full (`format::full_date`), or as its header has it, in a form we don't read.
    pub sent: String,
    pub to: Vec<Person>,
    pub cc: Vec<Person>,
    /// Its subject, where it isn't the thread's (without its `Re:` and `Fwd:`).
    pub subject: Option<String>,
}

impl ForwardMemo {
    /// The memo of `forward`, in a thread about `subject`. `me` is my address; `contact` gives
    /// what's known of an address.
    pub fn of(
        forward: &Forward,
        subject: &str,
        me: Option<&str>,
        contact: impl Fn(&str) -> Option<Known>,
    ) -> ForwardMemo {
        let from = address::parse_list(&forward.from)
            .into_iter()
            .next()
            .map(|address| person(address, me, &contact));
        let sent = match forward.sent() {
            Some(sent) => crate::format::full_date(sent),
            None => forward.date.clone(),
        };
        let bare = |subject: &str| crate::format::bare_subject(subject).to_lowercase();
        let own = forward.subject.trim();
        ForwardMemo {
            from,
            sent,
            to: people(&forward.to, me, &contact),
            cc: people(&forward.cc, me, &contact),
            subject: (!own.is_empty() && bare(own) != bare(subject)).then(|| own.to_string()),
        }
    }

    /// Reads it for `forward` from `store`, as `Memo::read` does.
    pub fn read(forward: &Forward, subject: &str, store: &Store) -> ForwardMemo {
        let me = store.identity().ok().map(|me| me.email);
        ForwardMemo::of(forward, subject, me.as_deref(), |address| {
            known(address, store)
        })
    }

    /// What it says, for the log: `from Tom Baker; sent Monday, 7 December 2026 at 16:12; to
    /// Maria Chen`.
    pub fn describe(&self) -> String {
        let mut parts = Vec::new();
        if let Some(from) = &self.from {
            parts.push(format!(
                "from {}",
                describe_people(std::slice::from_ref(from))
            ));
        }
        if !self.sent.is_empty() {
            parts.push(format!("sent {}", self.sent));
        }
        for (label, people) in [("to", &self.to), ("cc", &self.cc)] {
            if !people.is_empty() {
                parts.push(format!("{label} {}", describe_people(people)));
            }
        }
        if let Some(subject) = &self.subject {
            parts.push(format!("subject {subject}"));
        }
        parts.join("; ")
    }
}

/// What the store knows of `address`, for a memo.
fn known(address: &str, store: &Store) -> Option<Known> {
    let sender = store.sender(address).ok()??;
    Some(Known {
        contact: sender.contact_id,
        name: sender.name,
        blocked: sender.blocked,
        me: sender.me,
    })
}

/// People, for the log: "you" for me, a name or an address, "(blocked)" after a blocked one.
fn describe_people(people: &[Person]) -> String {
    people
        .iter()
        .map(|person| {
            let name = match person {
                Person { me: true, .. } => "you".to_string(),
                Person { name, address, .. } if name.is_empty() => address.clone(),
                Person { name, .. } => name.clone(),
            };
            match person.blocked {
                true => format!("{name} (blocked)"),
                false => name,
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests {
    use chrono::Utc;

    use super::*;
    use crate::store::{EmailId, Mailbox, Role, ThreadId};

    fn email(role: Role, to: &str, cc: &str, bcc: &str, reply_to: &str) -> Email {
        Email {
            id: EmailId(1),
            thread_id: ThreadId(1),
            role,
            mailbox: Mailbox::Inbox,
            thread_mailbox: Some(Mailbox::Inbox),
            seen: true,
            from: Address::new("Maria Chen", "maria@acme-design.com"),
            reply_to: reply_to.into(),
            to: to.into(),
            cc: cc.into(),
            bcc: bcc.into(),
            subject: "Hi".into(),
            body: String::new(),
            has_html: false,
            rich: None,
            remote_images: 0,
            language: None,
            received_at: Utc::now(),
            in_reply_to: None,
            attachments: Vec::new(),
            trashed_from: None,
            held_out_of: None,
            unsent: None,
        }
    }

    const ME: Option<&str> = Some("me@example.com");

    /// My contact, in the tests' store.
    const MINE: ContactId = ContactId(1);

    fn memo(email: &Email) -> Option<Memo> {
        Memo::of(email, ME, |address| match address {
            me if me.eq_ignore_ascii_case("me@example.com") => Some(Known {
                contact: MINE,
                name: "Me".into(),
                blocked: false,
                me: true,
            }),
            "jana.novakova@zoznam.sk" => Some(Known {
                contact: ContactId(7),
                name: "Jana N.".into(),
                blocked: false,
                me: false,
            }),
            "kevin@growthloop-mail.com" => Some(Known {
                contact: ContactId(17),
                name: "Kevin".into(),
                blocked: true,
                me: false,
            }),
            _ => None,
        })
    }

    #[test]
    fn a_blocked_contact_among_them_is_said_to_be() {
        let group = email(
            Role::Received,
            "Me <me@example.com>, Jana <jana.novakova@zoznam.sk>",
            "kevin@growthloop-mail.com",
            "",
            "",
        );
        let memo = memo(&group).unwrap();
        assert_eq!(memo.describe(), "to you, Jana N.; cc Kevin (blocked)");
        assert!(memo.cc[0].blocked && !memo.to[1].blocked);
        assert_eq!(memo.cc[0].contact, Some(ContactId(17)));
    }

    #[test]
    fn a_message_to_me_alone_or_mine_to_one_person_says_so_too() {
        let theirs = email(Role::Received, "Me <me@example.com>", "", "", "");
        assert_eq!(memo(&theirs).unwrap().describe(), "to you");
        let mine = email(Role::Sent, "Jana <jana.novakova@zoznam.sk>", "", "", "");
        assert_eq!(memo(&mine).unwrap().describe(), "to Jana N.");
        // Mine to nobody yet (a draft): nothing to say.
        assert_eq!(memo(&email(Role::Draft, "", "", "", "")), None);
    }

    #[test]
    fn a_group_message_names_everyone_me_first() {
        let group = email(
            Role::Received,
            "Peter <peter@horvath.sk>, Me <ME@example.com>",
            "Jana <jana.novakova@zoznam.sk>, team@millerlabs.io",
            "",
            "",
        );
        let memo = memo(&group).unwrap();
        assert_eq!(
            memo.describe(),
            "to you, Peter; cc Jana N., team@millerlabs.io"
        );
        // Jana by her contact's name, the others by the header's (or none).
        assert_eq!(memo.cc[0].contact, Some(ContactId(7)));
        assert_eq!(memo.to[1].contact, None);
        // "you", my contact: my card on a hover.
        assert_eq!(memo.to[0].contact, Some(MINE));
    }

    #[test]
    fn a_list_shows_who_it_went_to_and_bcc_is_mine_or_me_in_theirs_naming_nobody() {
        let list = email(Role::Received, "team@millerlabs.io", "", "x@y.sk", "");
        let memo = memo(&list).unwrap();
        assert_eq!(memo.describe(), "to team@millerlabs.io");
        assert!(memo.bcc.is_empty());
        // Theirs, naming nobody: I had it in Bcc.
        let bcc = email(Role::Received, "", "", "", "");
        let bcc = self::memo(&bcc).unwrap();
        assert_eq!(bcc.describe(), "bcc you");
        assert_eq!(bcc.bcc[0].contact, Some(MINE));
        let mine = email(
            Role::Sent,
            "Peter <peter@horvath.sk>",
            "",
            "lucia@urbanova.sk",
            "",
        );
        assert_eq!(
            super::Memo::of(&mine, ME, |_| None).unwrap().describe(),
            "to Peter; bcc lucia@urbanova.sk"
        );
    }

    #[test]
    fn a_reply_to_says_whether_its_at_another_domain() {
        let elsewhere = email(
            Role::Received,
            "Me <me@example.com>",
            "",
            "",
            "Maria Chen <maria.chen.payments@gmail.com>",
        );
        let memo = memo(&elsewhere).unwrap();
        assert_eq!(
            memo.describe(),
            "reply to maria.chen.payments@gmail.com (elsewhere); to you"
        );
        let same = email(
            Role::Received,
            "Me <me@example.com>",
            "",
            "",
            "hello@ACME-design.com",
        );
        assert!(!reply_to_of(&same).unwrap().elsewhere);
        // The sender's own address as its Reply-To is no Reply-To.
        let own = email(
            Role::Received,
            "me@example.com",
            "",
            "",
            "maria@acme-design.com",
        );
        assert_eq!(reply_to_of(&own), None);
        assert_eq!(
            super::Memo::of(&own, ME, |_| None).unwrap().describe(),
            "to you"
        );
    }
}
