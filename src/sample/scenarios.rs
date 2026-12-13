//! Threads for the preview to show who a message went to (`script/preview` gives the app
//! `--preview`): at the top of Sort through, newest first, each one's subject saying what it
//! shows (the memo of a group, Cc, a mailing list, Reply-To, a long list, a new sender…), with
//! the sample mail or the mail from a file (`mail_file.rs`) alike. It's written to whoever the
//! database's identity is (`Store::identity`).
//!
//! The people and their domains are made up (`.example`).

use anyhow::{Context as _, Result};
use chrono::{DateTime, Duration, Utc};

use crate::address::{self, Address};
use crate::rich::TextFormat;
use crate::spelling::Language;
use crate::store::{ContactEdit, ContactId, Draft, Incoming, Mailbox, Store, ThreadId};

const ONDREJ: &str = "Ondrej Baláž <ondrej@balaz.example>";
const KATARINA: &str = "Katarína Slováková <katarina@slovakova.example>";
const MARTIN: &str = "Martin Novotný <martin.novotny@studio.example>";
const ZUZANA: &str = "Zuzana Kráľová <zuzana@kralova.example>";
const DANIEL: &str = "Daniel Varga <daniel.varga@studio.example>";
const EVA: &str = "Eva Horáková <eva@horakova.example>";
const TOM: &str = "Tom Becker <tom@becker.example>";
const ANNA: &str = "Anna Weber <anna.weber@weber.example>";
const LUKAS: &str = "Lukas Brandt <lukas@brandt.example>";
/// Contacts who write none of it, added by hand: in To and Cc only.
const ADDED: &[&str] = &[
    ZUZANA,
    "Jakub Šimko <jakub@simko.example>",
    "Lenka Bieliková <lenka@bielikova.example>",
];
/// Those who write it (all but Lukas, a new sender), approved.
const WRITERS: &[&str] = &[ONDREJ, KATARINA, MARTIN, DANIEL, EVA, TOM, ANNA];

/// A message of a scenario, as it came.
struct Message {
    from: &'static str,
    /// Who it went to, `ME` for the database's identity.
    to: &'static [&'static str],
    cc: &'static [&'static str],
    reply_to: &'static str,
    text: &'static str,
    seen: bool,
}

/// The database's identity, in `Message::to` and `cc`.
const ME: &str = "me";

/// The address `person` is (`Name <email>`, or the address alone).
fn address(person: &str) -> Result<Address> {
    address::parse_list(person)
        .into_iter()
        .next()
        .with_context(|| format!("not an address: {person}"))
}

const fn message(from: &'static str, to: &'static [&'static str], text: &'static str) -> Message {
    Message {
        from,
        to,
        cc: &[],
        reply_to: "",
        text,
        seen: false,
    }
}

/// A thread: its subject (what it shows), its messages, oldest first, and my reply at the end,
/// if I answered (to all, and Bcc whom).
struct Scenario {
    subject: &'static str,
    messages: &'static [Message],
    reply: Option<(&'static str, &'static str)>,
}

/// How many threads `add` adds to Sort through.
#[cfg_attr(not(feature = "ui-tests"), allow(dead_code))]
pub const THREADS: usize = SCENARIOS.len();

/// The scenarios, the top of Sort through first.
const SCENARIOS: &[Scenario] = &[
    Scenario {
        subject: "Group thread: three people replying to all, Zuzana in Cc, your reply with a Bcc",
        messages: &[
            Message {
                cc: &[ZUZANA],
                seen: true,
                ..message(
                    ONDREJ,
                    &[ME, KATARINA, MARTIN],
                    "Hi all,\n\nshall we meet on Thursday to go through the plans for the \
                     studio? I can do any time after two.\n\nOndrej",
                )
            },
            Message {
                cc: &[ZUZANA],
                seen: true,
                ..message(
                    KATARINA,
                    &[ONDREJ, ME, MARTIN],
                    "Thursday works for me, three o'clock?\n\nKatarína",
                )
            },
            Message {
                cc: &[ZUZANA],
                ..message(
                    MARTIN,
                    &[KATARINA, ONDREJ, ME],
                    "Three is fine. I'll bring the drawings and the samples of the floor.\n\n\
                     Martin",
                )
            },
        ],
        reply: Some((
            "Three on Thursday, then. I'm asking Eva too, she knows the building.",
            EVA,
        )),
    },
    Scenario {
        subject: "Only in Cc: you in the Cc row, Daniel in To",
        messages: &[Message {
            cc: &[ME],
            ..message(
                EVA,
                &[DANIEL],
                "Daniel,\n\nthe invoice for October is attached to the order now. I've put \
                 you in copy so you know it's sorted.\n\nEva",
            )
        }],
        reply: None,
    },
    Scenario {
        subject: "Mailing list: you not named, the list in To",
        messages: &[message(
            TOM,
            &["Reading Club <reading-club@lists.example>"],
            "Hello everyone,\n\nnext month's book is The Remains of the Day. We meet on the \
             first Tuesday, as always.\n\nTom",
        )],
        reply: None,
    },
    Scenario {
        subject: "Reply-To at another domain: a row over To",
        messages: &[Message {
            reply_to: "Tom Becker <t.becker@mailbox.example>",
            ..message(
                TOM,
                &[ME],
                "Hi,\n\nI'm moving to another provider: answer this one and it goes to my new \
                 address.\n\nTom",
            )
        }],
        reply: None,
    },
    Scenario {
        subject: "Reply-To at the sender's own domain, a Cc too",
        messages: &[Message {
            reply_to: "Weber Office <office@weber.example>",
            cc: &[DANIEL],
            ..message(
                ANNA,
                &[ME],
                "Hello,\n\nthe offer for the shelves is below. Answers go to the office, \
                 whoever of us is in will reply.\n\nAnna",
            )
        }],
        reply: None,
    },
    Scenario {
        subject: "Fourteen people: the names wrap onto more lines",
        messages: &[Message {
            cc: &[
                "Filip Hudec <filip@hudec.example>",
                "Petra Moravcová <petra@moravcova.example>",
                ZUZANA,
            ],
            ..message(
                MARTIN,
                &[
                    ME,
                    ONDREJ,
                    KATARINA,
                    DANIEL,
                    EVA,
                    TOM,
                    ANNA,
                    "Jakub Šimko <jakub@simko.example>",
                    "Lenka Bieliková <lenka@bielikova.example>",
                    "Marek Kollár <marek@kollar.example>",
                    "Jana Pospíšilová <jana@pospisilova.example>",
                ],
                "Hi everyone,\n\nthe opening is on the 20th at six. Bring whoever you like.\n\n\
                 Martin",
            )
        }],
        reply: None,
    },
    Scenario {
        subject: "People with no contact in Cc: their address on a hover",
        messages: &[Message {
            cc: &[
                "Filip Hudec <filip@hudec.example>",
                "Petra Moravcová <petra@moravcova.example>",
            ],
            ..message(
                KATARINA,
                &[ME, ONDREJ],
                "Hi,\n\nFilip and Petra are joining the project next week: I've put them in \
                 copy so you have their addresses.\n\nKatarína",
            )
        }],
        reply: None,
    },
    Scenario {
        subject: "Addresses with no names: a contact's by their name, the others as they came",
        messages: &[message(
            DANIEL,
            &[
                ME,
                "zuzana@kralova.example",
                "reception@hotel-tatry.example",
            ],
            "Hello,\n\nthe rooms are booked for the weekend: Zuzana has the details, the \
             hotel has our names.\n\nDaniel",
        )],
        reply: None,
    },
    Scenario {
        subject: "A new sender writing to a group: the band, and the memo under it",
        messages: &[message(
            LUKAS,
            &[ME, ONDREJ, KATARINA],
            "Hello,\n\nOndrej gave me your addresses: I'd like to show you our furniture \
             for the studio, if you have half an hour.\n\nLukas Brandt",
        )],
        reply: None,
    },
    Scenario {
        subject: "To you alone: the memo says so",
        messages: &[message(
            ONDREJ,
            &[ME],
            "Hi,\n\njust to you: thanks for the help with the move.\n\nOndrej",
        )],
        reply: None,
    },
];

/// Adds the scenarios to `store`, written to its identity, the newest a few minutes before
/// `now`. Returns their people's contacts, in the order they first come.
pub fn add(store: &Store, now: DateTime<Utc>) -> Result<Vec<ContactId>> {
    store.in_transaction(|store| {
        let me = store.identity()?.header();
        let mut people = Vec::new();
        for person in ADDED {
            let address = address(person)?;
            let id = store.save_contact(&ContactEdit {
                id: None,
                name: address.name.clone(),
                company: String::new(),
                addresses: vec![address.email],
                picture: Default::default(),
            })?;
            people.push(id);
        }
        // The top first: each a little older than the one above, its messages `APART`, oldest
        // first; all of them within the hour, newer than the sample's mail.
        const APART: i64 = 3;
        let mut minutes = 4;
        for scenario in SCENARIOS {
            let count = scenario.messages.len() + usize::from(scenario.reply.is_some());
            let mut at = now - Duration::minutes(minutes + APART * count as i64);
            minutes += APART * count as i64 + 2;
            let mut thread: Option<ThreadId> = None;
            let mut last = None;
            for message in scenario.messages {
                let list = |people: &[&str]| {
                    (people.iter())
                        .map(|person| if *person == ME { me.as_str() } else { person })
                        .collect::<Vec<_>>()
                        .join(", ")
                };
                let from = address(message.from)?;
                let id = store.insert_incoming(&Incoming {
                    mailbox: Mailbox::Inbox,
                    thread,
                    seen: message.seen,
                    from,
                    reply_to: message.reply_to,
                    to: &list(message.to),
                    cc: &list(message.cc),
                    subject: scenario.subject,
                    text: message.text,
                    html: "",
                    format: TextFormat::default(),
                    remote_images: 0,
                    received_at: at,
                    jmap_id: None,
                    bcc: "",
                    message_id: None,
                    references: "",
                })?;
                at += Duration::minutes(APART);
                thread = store.thread_of(id)?;
                last = Some(id);
            }
            if let Some((text, bcc)) = scenario.reply {
                let answers = last.context("a message to answer")?;
                // To all: the one answered, those it went to and its Cc, but me.
                let answered = scenario.messages.last().context("a message")?;
                let not_me = |person: &&&str| **person != ME;
                let to: Vec<&str> = [answered.from]
                    .into_iter()
                    .chain(answered.to.iter().filter(not_me).copied())
                    .collect();
                let cc: Vec<&str> = answered.cc.iter().filter(not_me).copied().collect();
                let draft = Draft {
                    to: to.join(", "),
                    cc: cc.join(", "),
                    bcc: bcc.into(),
                    subject: format!("Re: {}", scenario.subject),
                    body: text.into(),
                    rich: None,
                    language: Language::EnglishUs,
                    in_reply_to: Some(answers),
                };
                let id = store.save_draft(None, &draft, at)?;
                store.send_draft(id, &store.signature(Language::EnglishUs)?, at)?;
            }
        }
        for person in WRITERS {
            if let Some(contact) = store.contact_of(&address(person)?.email)? {
                store.set_sender_flags(contact, true, false, false)?;
            }
        }
        // Their people, in the order they come: who wrote, and who it went to.
        for scenario in SCENARIOS {
            for message in scenario.messages {
                let named = [message.from].into_iter().chain(message.to.iter().copied());
                for person in named.chain(message.cc.iter().copied()) {
                    if let Some(id) = store.contact_of(&address(person)?.email)?
                        && !people.contains(&id)
                    {
                        people.push(id);
                    }
                }
            }
        }
        Ok(people)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memo::Memo;

    #[test]
    fn the_scenarios_top_sort_through_each_with_the_memo_it_says() {
        let store = Store::open_in_memory().unwrap();
        let now = Utc::now();
        crate::sample::seed_at(&store, now).unwrap();
        let people = add(&store, now).unwrap();
        assert_eq!(
            people.len(),
            11,
            "the eight who write and the three added are contacts"
        );

        let inbox = store.emails_after(Mailbox::Inbox, None, 100).unwrap();
        let subjects: Vec<_> = (inbox.iter())
            .take(SCENARIOS.len())
            .map(|email| email.subject.trim_start_matches("Re: ").to_string())
            .collect();
        let expected: Vec<_> = SCENARIOS.iter().map(|scenario| scenario.subject).collect();
        assert_eq!(subjects, expected, "at the top of Sort through, in order");

        let memo = |subject: &str| {
            let found = (inbox.iter())
                .find(|email| email.subject == subject)
                .unwrap_or_else(|| panic!("{subject}"));
            let email = store.email(found.id).unwrap().unwrap();
            Memo::read(&email, &store).map(|memo| memo.describe())
        };
        assert_eq!(
            memo("To you alone: the memo says so").as_deref(),
            Some("to you")
        );
        let cc = memo("Only in Cc: you in the Cc row, Daniel in To").unwrap();
        assert_eq!(cc, "to Daniel Varga; cc you");
        let elsewhere = memo("Reply-To at another domain: a row over To").unwrap();
        assert!(elsewhere.starts_with("reply to t.becker@mailbox.example (elsewhere)"));
        let lukas = store.sender("lukas@brandt.example").unwrap().unwrap();
        assert!(!lukas.approved, "a new sender");
        let ondrej = store.sender("ondrej@balaz.example").unwrap().unwrap();
        assert!(ondrej.approved, "the others known");

        let group = (inbox.iter())
            .find(|email| email.subject.starts_with("Group thread"))
            .unwrap();
        let thread = store.thread(group.id).unwrap();
        assert_eq!(thread.len(), 4, "three messages and my reply");
        let mine = store.email(thread.last().unwrap().id).unwrap().unwrap();
        assert_eq!(mine.bcc, EVA, "my reply, its Bcc");
        assert_eq!(
            Memo::read(&mine, &store).unwrap().describe(),
            "to Martin Novotný, Katarína Slováková, Ondrej Baláž; cc Zuzana Kráľová; bcc Eva \
             Horáková"
        );
    }
}
