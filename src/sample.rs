//! Sample mail for Phase 2, before there's a server to sync with: a new database starts with it
//! (unless `--empty`). Times are relative to now, so the lists show today and yesterday. The
//! archive goes back more than a year, to page through.
//!
//! The people and companies are made up.

use std::collections::HashMap;

use anyhow::Result;
use chrono::{DateTime, Duration, Utc};

use crate::address::Address;
use crate::spelling::Language;
use crate::store::{Draft, EmailState, Incoming, Mailbox, Store};

/// An attachment's content, made when the sample is stored (the mock blob store serves it).
enum Content {
    Pdf(&'static str),
    Text(&'static str),
}

struct Sample {
    mailbox: Mailbox,
    seen: bool,
    from: (&'static str, &'static str),
    to: &'static str,
    subject: &'static str,
    body: &'static str,
    /// How long ago it came, in hours.
    hours_ago: f64,
    remote_images: usize,
    attachments: &'static [(&'static str, &'static str, Content)],
}

/// A message sent from here, with its language's signature.
struct SentSample {
    to: &'static str,
    subject: &'static str,
    body: &'static str,
    language: Language,
    /// How long ago it went, in hours.
    hours_ago: f64,
    /// The subject of the message it answers: it joins that one's thread.
    answers: Option<&'static str>,
}

/// Approved senders, and whether their mail goes to the news. Everyone else who wrote is a new
/// sender, not approved yet.
const SENDERS: &[(&str, bool)] = &[
    ("jana.novakova@zoznam.sk", false),
    ("peter@horvath.sk", false),
    ("maria@acme-design.com", false),
    ("sarah@millerlabs.io", false),
    ("tomas@kovac-uctovnictvo.sk", false),
    ("notifications@forge.dev", false),
    ("hello@weeklybyte.news", true),
    ("digest@rustdigest.org", true),
    ("newsletter@dennikrano.sk", true),
    ("daily@launchpad.example", true),
];

const ME: &str = "Me <me@example.com>";

const SAMPLES: &[Sample] = &[
    // MARK: Inbox, unread
    Sample {
        mailbox: Mailbox::Inbox,
        seen: false,
        from: ("Maria Chen", "maria@acme-design.com"),
        to: ME,
        subject: "Contract for the redesign",
        body: "Hi,\n\nAttached is the contract for the website redesign we talked about on \
               Tuesday. The scope is the same as in the proposal: the marketing site, the \
               documentation and the new pricing page.\n\nCould you sign it by Friday? Then we \
               can start on the 14th.\n\nThanks,\nMaria\n\n--\nMaria Chen\nAcme Design Studio",
        hours_ago: 30.,
        remote_images: 2,
        attachments: &[(
            "Contract-Redesign-2026.pdf",
            "application/pdf",
            Content::Pdf("Contract for the website redesign. Sign by Friday."),
        )],
    },
    Sample {
        mailbox: Mailbox::Inbox,
        seen: false,
        from: ("Tomáš Kováč", "tomas@kovac-uctovnictvo.sk"),
        to: ME,
        subject: "Faktúra 2026/11",
        body: "Dobrý deň,\n\nv prílohe posielam faktúru za vedenie účtovníctva za november. \
               Splatnosť je 14 dní.\n\nZároveň pripomínam, že do konca decembra potrebujem \
               doklady za posledný štvrťrok.\n\nS pozdravom\nTomáš Kováč",
        hours_ago: 20.,
        remote_images: 0,
        attachments: &[(
            "faktura-2026-11.pdf",
            "application/pdf",
            Content::Pdf("Faktura 2026/11. Splatnost 14 dni."),
        )],
    },
    Sample {
        mailbox: Mailbox::Inbox,
        seen: false,
        from: ("Jana Nováková", "jana.novakova@zoznam.sk"),
        to: ME,
        subject: "Večera v sobotu?",
        body: "Ahoj,\n\nmáte v sobotu večer čas? Chceli by sme vás pozvať na večeru, \
               konečne sme dokončili tú terasu.\n\nPrineste len dobrú náladu, o víno sa \
               postaráme.\n\nJana",
        hours_ago: 6.,
        remote_images: 0,
        attachments: &[],
    },
    Sample {
        mailbox: Mailbox::Inbox,
        seen: false,
        from: ("Sarah Miller", "sarah@millerlabs.io"),
        to: ME,
        subject: "Q4 numbers",
        body: "Hey,\n\nHere are the Q4 numbers so far. Revenue is up 12% on Q3, mostly from the \
               annual plans. Churn is flat.\n\nI put the breakdown per month in the attached \
               CSV. Let me know if you want it per plan too.\n\nSarah",
        hours_ago: 3.,
        remote_images: 0,
        attachments: &[(
            "q4-numbers.csv",
            "text/csv",
            Content::Text(
                "month,revenue,new_customers,churned\n\
                 October,48210,131,22\nNovember,51980,148,19\nDecember,23400,61,8\n",
            ),
        )],
    },
    Sample {
        mailbox: Mailbox::Inbox,
        seen: false,
        from: ("Forge", "notifications@forge.dev"),
        to: ME,
        subject: "[waterway] Build failed on main",
        body: "The build for commit 232e3e1 on main failed.\n\n  cargo test: 1 failed, 41 \
               passed\n  store::tests::search_ranks_subject_matches_first\n\nView the log: \
               https://forge.dev/me/waterway/builds/1182",
        hours_ago: 1.5,
        remote_images: 1,
        attachments: &[],
    },
    // MARK: Inbox, from new senders
    Sample {
        mailbox: Mailbox::Inbox,
        seen: false,
        from: ("Lukas Berger", "lukas@bergerconsulting.de"),
        to: ME,
        subject: "Partnership opportunity",
        body: "Hello,\n\nI came across your work and I think there's a good fit with a client of \
               ours who needs a native macOS app. Would you be open to a short call next \
               week?\n\nBest regards,\nLukas Berger\nBerger Consulting GmbH",
        hours_ago: 26.,
        remote_images: 3,
        attachments: &[],
    },
    Sample {
        mailbox: Mailbox::Inbox,
        seen: false,
        from: ("Emma from TalentHub", "emma@talenthub.io"),
        to: ME,
        subject: "5 Rust roles that match your profile",
        body: "Hi there!\n\nWe found 5 new Rust roles that match your profile:\n\n- Senior Rust \
               Engineer, remote (EU)\n- Systems Engineer, Berlin\n- Staff Engineer, \
               Vienna\n\nClick through to see the salaries. Tracking pixels and logos aren't \
               loaded until you approve this sender.\n\nEmma",
        hours_ago: 9.,
        remote_images: 7,
        attachments: &[],
    },
    // MARK: Inbox, read
    Sample {
        mailbox: Mailbox::Inbox,
        seen: true,
        from: ("Peter Horváth", "peter@horvath.sk"),
        to: ME,
        subject: "Chata cez Silvestra",
        body: "Čau,\n\nchata je na Silvestra voľná, takže to platí. Kľúče si vyzdvihnem v \
               piatok. Mapu s cestou posielam v prílohe, posledný úsek je bez signálu.\n\n\
               Zober si snežnice!\n\nPeter",
        hours_ago: 50.,
        remote_images: 0,
        attachments: &[(
            "cesta-na-chatu.txt",
            "text/plain",
            Content::Text(
                "Z Popradu smer Ždiar, za obcou doľava pri drevenom kríži.\n\
                 Po 2 km parkovisko, odtiaľ pešo 20 minút po modrej.\n",
            ),
        )],
    },
    Sample {
        mailbox: Mailbox::Inbox,
        seen: true,
        from: ("Maria Chen", "maria@acme-design.com"),
        to: ME,
        subject: "Moodboard for the new site",
        body: "Hi,\n\nI put together a first moodboard for the redesign: calm blues, lots of \
               white space, and the wave from your new logo as the main motif.\n\nHave a look \
               when you have a minute.\n\nMaria",
        hours_ago: 76.,
        remote_images: 12,
        attachments: &[],
    },
    Sample {
        mailbox: Mailbox::Inbox,
        seen: true,
        from: ("Forge", "notifications@forge.dev"),
        to: ME,
        subject: "[self] Pull request merged: Spelling page",
        body: "Your pull request #48 \"Spelling page\" was merged into main.",
        hours_ago: 98.,
        remote_images: 1,
        attachments: &[],
    },
    // MARK: News
    Sample {
        mailbox: Mailbox::News,
        seen: false,
        from: ("The Weekly Byte", "hello@weeklybyte.news"),
        to: ME,
        subject: "Issue #212: Local-first software, five years on",
        body: "This week: what local-first apps got right, where sync still hurts, and three \
               libraries worth a look.\n\n1. CRDTs in practice\nTeams shipping CRDT-based sync \
               report fewer conflicts than they feared, and more trouble with schema \
               migrations.\n\n2. SQLite everywhere\nFrom phones to edge servers, SQLite keeps \
               turning up as the default store.\n\n3. Offline by default\nIf it works on a \
               plane, it works everywhere.",
        hours_ago: 4.,
        remote_images: 9,
        attachments: &[],
    },
    Sample {
        mailbox: Mailbox::News,
        seen: true,
        from: ("Rust Digest", "digest@rustdigest.org"),
        to: ME,
        subject: "This week in Rust: GPU-rendered UIs and faster builds",
        body: "Highlights:\n\n- A look at immediate-mode versus retained UI frameworks in \
               Rust.\n- Incremental compilation got 15% faster in the latest nightly.\n- RFC: \
               keyword generics, round three.\n\nJobs, events and the crate of the week \
               inside.",
        hours_ago: 28.,
        remote_images: 4,
        attachments: &[],
    },
    Sample {
        mailbox: Mailbox::News,
        seen: true,
        from: ("Denník Ráno", "newsletter@dennikrano.sk"),
        to: ME,
        subject: "Ranný prehľad: čo sa deje doma a vo svete",
        body: "Dobré ráno,\n\nprinášame prehľad najdôležitejších správ dňa. V Bratislave dnes \
               začína vianočný trh, meteorológovia sľubujú prvý sneh na horách a v parlamente \
               pokračuje rozprava o rozpočte.\n\nPríjemný deň želá redakcia.",
        hours_ago: 10.,
        remote_images: 6,
        attachments: &[],
    },
    Sample {
        mailbox: Mailbox::News,
        seen: true,
        from: ("Launchpad Daily", "daily@launchpad.example"),
        to: ME,
        subject: "Today's top launches: a calmer email client, and more",
        body: "Top launches today:\n\n1. Tidewater: an email client that hides the noise\n2. \
               Shelf: a bookmark manager for people who never read their bookmarks\n3. \
               Quiet Hours: Do Not Disturb that learns your week",
        hours_ago: 34.,
        remote_images: 15,
        attachments: &[],
    },
    // MARK: Spam
    Sample {
        mailbox: Mailbox::Junk,
        seen: false,
        from: ("Account Security", "security@paypa1-verify.com"),
        to: ME,
        subject: "Your account has been suspended",
        body: "Dear customer,\n\nWe noticed unusual activity on your account and suspended it \
               for your protection. Verify your identity within 24 hours to avoid permanent \
               closure:\n\nhttp://paypa1-verify.com/secure/login\n\nSecurity Team",
        hours_ago: 2.,
        remote_images: 6,
        attachments: &[],
    },
    Sample {
        mailbox: Mailbox::Junk,
        seen: false,
        from: ("Dr. Williams", "claims@lottery-intl.biz"),
        to: ME,
        subject: "You have won €1,000,000",
        body: "Congratulations! Your email address was selected in our international draw. To \
               claim your prize, reply with your full name, address and bank details.",
        hours_ago: 14.,
        remote_images: 2,
        attachments: &[],
    },
    Sample {
        mailbox: Mailbox::Junk,
        seen: false,
        from: ("Výhra Dnes", "info@vyhra-dnes.sk"),
        to: ME,
        subject: "Vyhrali ste nový iPhone!",
        body: "Gratulujeme! Ste náš 1000. návštevník. Kliknite sem a vyzdvihnite si výhru, \
               stačí zaplatiť poštovné 1 €.",
        hours_ago: 40.,
        remote_images: 5,
        attachments: &[],
    },
    Sample {
        mailbox: Mailbox::Junk,
        seen: true,
        from: ("Newsletter", "newsletter@acme-design.co"),
        to: ME,
        subject: "Invoice overdue - action required",
        body: "Your invoice is overdue. Open the attached document to see the details.",
        hours_ago: 70.,
        remote_images: 1,
        attachments: &[(
            "invoice-8812.pdf",
            "application/pdf",
            Content::Pdf("Not a real invoice."),
        )],
    },
    // MARK: Archive
    Sample {
        mailbox: Mailbox::Archive,
        seen: true,
        from: ("Jana Nováková", "jana.novakova@zoznam.sk"),
        to: ME,
        subject: "Fotky z výletu",
        body: "Ahoj, posielam odkaz na fotky z Rysov. Tá s kamzíkom je moja obľúbená!\n\nJana",
        hours_ago: 24. * 9.,
        remote_images: 0,
        attachments: &[],
    },
    Sample {
        mailbox: Mailbox::Archive,
        seen: true,
        from: ("Sarah Miller", "sarah@millerlabs.io"),
        to: ME,
        subject: "Q3 numbers",
        body: "Hey,\n\nQ3 is in: revenue up 8%, churn down a little. Details on the call.\n\n\
               Sarah",
        hours_ago: 24. * 64.,
        remote_images: 0,
        attachments: &[],
    },
    Sample {
        mailbox: Mailbox::Archive,
        seen: true,
        from: ("Maria Chen", "maria@acme-design.com"),
        to: ME,
        subject: "Proposal: website redesign",
        body: "Hi,\n\nAs promised, here's our proposal for the redesign. It covers the \
               marketing site, the docs and the pricing page, in three phases.\n\nMaria",
        hours_ago: 24. * 12.,
        remote_images: 2,
        attachments: &[(
            "Proposal-Redesign.pdf",
            "application/pdf",
            Content::Pdf("Proposal: website redesign in three phases."),
        )],
    },
];

/// Sent mail. A reply is in the thread of what it answers.
const SENT: &[SentSample] = &[
    SentSample {
        to: "Jana Nováková <jana.novakova@zoznam.sk>",
        subject: "Re: Fotky z výletu",
        body: "Ďakujeme, sú krásne! Ten kamzík je super.",
        language: Language::Slovak,
        hours_ago: 24. * 8.,
        answers: Some("Fotky z výletu"),
    },
    SentSample {
        to: "Maria Chen <maria@acme-design.com>",
        subject: "Re: Proposal: website redesign",
        body: "Hi Maria,\n\nThanks, this looks great. Let's go with all three phases.",
        language: Language::EnglishUs,
        hours_ago: 24. * 11.,
        answers: Some("Proposal: website redesign"),
    },
    SentSample {
        to: "Sarah Miller <sarah@millerlabs.io>",
        subject: "Annual plans",
        body: "Hi Sarah,\n\nCould you check how many of the annual plans renew in January?",
        language: Language::EnglishUs,
        hours_ago: 24. * 4.,
        answers: None,
    },
];

/// Messages that came in the thread of another (subject, the subject of the thread's message
/// it follows): Maria's contract answers the reply to her proposal.
const THREADED: &[(&str, &str)] = &[(
    "Contract for the redesign",
    "Re: Proposal: website redesign",
)];

/// Archived notifications, for a long archive to page through and search.
const NOTIFICATION_SUBJECTS: &[&str] = &[
    "[waterway] Issue opened: Attachments should never download by default",
    "[waterway] Issue opened: Spellcheck per language",
    "[self] Build passed on main",
    "[self] Issue closed: Window opens off screen",
    "[waterway] Build passed on main",
    "[self] Pull request opened: Sensitive entries",
    "[self] Release v0.4 published",
    "[waterway] Issue closed: Search ignores diacritics",
    "[self] Build failed on main",
    "[waterway] Pull request merged: Power through",
];
/// How many there are, and how far apart (in days): back more than a year.
const NOTIFICATIONS: usize = 220;
const NOTIFICATION_DAYS_APART: f64 = 1.8;

pub fn seed(store: &Store) -> Result<()> {
    seed_at(store, Utc::now())
}

pub fn seed_at(store: &Store, now: DateTime<Utc>) -> Result<()> {
    store.in_transaction(|store| {
        let ago = |hours: f64| now - Duration::minutes((hours * 60.) as i64);
        // The messages by subject, to put replies in their threads.
        let mut by_subject: HashMap<&str, i64> = HashMap::new();
        for (index, sample) in SAMPLES.iter().enumerate() {
            let id = store.insert_incoming(&Incoming {
                mailbox: sample.mailbox,
                seen: sample.seen,
                from: Address::new(sample.from.0, sample.from.1),
                reply_to: "",
                to: sample.to,
                cc: "",
                subject: sample.subject,
                body: sample.body,
                remote_images: sample.remote_images,
                received_at: ago(sample.hours_ago),
            })?;
            by_subject.insert(sample.subject, id);
            for (number, (name, mime_type, content)) in sample.attachments.iter().enumerate() {
                let data = match content {
                    Content::Pdf(text) => pdf(text),
                    Content::Text(text) => text.as_bytes().to_vec(),
                };
                let blob_id = format!("sample-{index}-{number}");
                store.add_mock_blob(&blob_id, &data)?;
                store.add_attachment(id, name, mime_type, data.len() as u64, Some(&blob_id))?;
            }
        }
        for (index, subject) in NOTIFICATION_SUBJECTS
            .iter()
            .cycle()
            .take(NOTIFICATIONS)
            .enumerate()
        {
            let body = format!(
                "{subject}\n\nYou're receiving this because you're watching the repository. \
                 Notification {} of the sample archive.",
                index + 1
            );
            store.insert_incoming(&Incoming {
                mailbox: Mailbox::Archive,
                seen: true,
                from: Address::new("Forge", "notifications@forge.dev"),
                reply_to: "",
                to: ME,
                cc: "",
                subject,
                body: &body,
                remote_images: 1,
                received_at: ago(24. * (0.3 + index as f64 * NOTIFICATION_DAYS_APART)),
            })?;
        }
        // The trash: a message deleted, and a draft discarded.
        let deleted = store.insert_incoming(&Incoming {
            mailbox: Mailbox::Inbox,
            seen: true,
            from: Address::new("Sarah Miller", "sarah@millerlabs.io"),
            reply_to: "",
            to: ME,
            cc: "",
            subject: "Lunch moved to Thursday",
            body: "Hey,\n\nSomething came up on Wednesday, can we do Thursday instead? Same \
                   place, 12:30.\n\nSarah",
            remote_images: 0,
            received_at: ago(24. * 6.),
        })?;
        let trashed = |seen| EmailState {
            mailbox: Mailbox::Trash,
            seen,
        };
        store.set_email_state(deleted, trashed(true))?;
        let discarded = store.save_draft(
            None,
            &Draft {
                to: "Sarah Miller <sarah@millerlabs.io>".into(),
                cc: String::new(),
                subject: "Re: Q4 numbers".into(),
                body: "Thanks Sarah, could you also".into(),
                language: Language::EnglishUs,
                in_reply_to: by_subject.get("Q4 numbers").copied(),
            },
            ago(2.),
        )?;
        store.set_email_state(discarded, trashed(true))?;
        for &(address, news) in SENDERS {
            store.set_sender_flags(address, true, news)?;
        }

        for sent in SENT {
            let draft = Draft {
                to: sent.to.into(),
                cc: String::new(),
                subject: sent.subject.into(),
                body: sent.body.into(),
                language: sent.language,
                in_reply_to: sent
                    .answers
                    .and_then(|answers| by_subject.get(answers).copied()),
            };
            let id = store.save_draft(None, &draft, ago(sent.hours_ago))?;
            store.send_draft(id, &store.signature(sent.language)?, ago(sent.hours_ago))?;
            by_subject.insert(sent.subject, id);
        }
        for &(subject, follows) in THREADED {
            if let (Some(&id), Some(&follows)) = (by_subject.get(subject), by_subject.get(follows))
            {
                store.join_thread(id, follows)?;
            }
        }
        store.save_draft(
            None,
            &Draft {
                to: "Peter Horváth <peter@horvath.sk>".into(),
                cc: String::new(),
                subject: "Re: Chata cez Silvestra".into(),
                body: "Super, beriem aj sánky. Koľko nás bude?".into(),
                language: Language::Slovak,
                in_reply_to: by_subject.get("Chata cez Silvestra").copied(),
            },
            ago(5.),
        )?;
        Ok(())
    })
}

/// Signatures to start with, one per language.
pub fn seed_signatures(store: &Store) -> Result<()> {
    if store.signature(Language::EnglishUs)?.is_empty() {
        store.set_signature(Language::EnglishUs, "Best regards,\nMe")?;
    }
    if store.signature(Language::Slovak)?.is_empty() {
        store.set_signature(Language::Slovak, "S pozdravom\nJa")?;
    }
    Ok(())
}

/// A one-page PDF with a line of text (ASCII), so a sample attachment opens in Preview.
fn pdf(text: &str) -> Vec<u8> {
    let text: String = text
        .chars()
        .filter(|c| c.is_ascii() && !matches!(c, '(' | ')' | '\\'))
        .collect();
    let stream = format!("BT /F1 18 Tf 72 720 Td ({text}) Tj ET");
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R \
         /Resources << /Font << /F1 5 0 R >> >> >>"
            .to_string(),
        format!(
            "<< /Length {} >>\nstream\n{stream}\nendstream",
            stream.len()
        ),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_string(),
    ];
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    for (index, object) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend(format!("{} 0 obj\n{object}\nendobj\n", index + 1).bytes());
    }
    let xref = out.len();
    out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).bytes());
    for offset in offsets {
        out.extend(format!("{offset:010} 00000 n \n").bytes());
    }
    out.extend(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            objects.len() + 1
        )
        .bytes(),
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seeds_every_mailbox() {
        let store = Store::open_in_memory().unwrap();
        seed_signatures(&store).unwrap();
        seed_at(&store, Utc::now()).unwrap();
        for mailbox in Mailbox::ALL {
            assert!(store.count(mailbox).unwrap() > 0, "{mailbox:?}");
        }
        let inbox = store.emails(Mailbox::Inbox, 100).unwrap();
        assert!(inbox.iter().any(|email| !email.sender_approved));
        assert!(inbox.iter().any(|email| email.attachments > 0));
        // Sent mail has the signature in its language.
        let sent = store.emails(Mailbox::Sent, 10).unwrap();
        let to_jana = sent.iter().find(|email| email.to.contains("jana")).unwrap();
        let body = store.email(to_jana.id).unwrap().unwrap().body;
        assert!(body.ends_with("-- \nS pozdravom\nJa"), "{body}");
        // Threads: the proposal, the reply to it, and the contract in the inbox.
        let contract = inbox
            .iter()
            .find(|email| email.subject == "Contract for the redesign")
            .unwrap();
        let thread: Vec<String> = store
            .thread(contract.id)
            .unwrap()
            .into_iter()
            .map(|email| email.subject)
            .collect();
        assert_eq!(
            thread,
            [
                "Proposal: website redesign",
                "Re: Proposal: website redesign",
                "Contract for the redesign"
            ]
        );
        assert_eq!(contract.thread_size, 3);
        assert_eq!(store.thread(to_jana.id).unwrap().len(), 2);
    }

    #[test]
    fn makes_a_pdf_with_a_valid_cross_reference_table() {
        let data = pdf("Hello (world)");
        let text = String::from_utf8(data.clone()).unwrap();
        assert!(text.starts_with("%PDF-1.4"));
        let xref: usize = text
            .rsplit("startxref\n")
            .next()
            .unwrap()
            .lines()
            .next()
            .unwrap()
            .parse()
            .unwrap();
        assert!(text[xref..].starts_with("xref"));
        let object_4 = text.find("4 0 obj").unwrap();
        assert!(text.contains(&format!("{object_4:010} 00000 n")));
    }
}
