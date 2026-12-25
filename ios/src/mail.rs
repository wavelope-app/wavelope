//! The mail, in SQLite: a subset of the Mac's tables with the same names, seeded with the Mac's
//! sample mail, shortened (`references/ios-poc.html` has the seed). A thread is in one drawer:
//! moving it is one UPDATE of `threads.mailbox`. Everything is read back into memory after each
//! change: a dozen threads.

use std::path::Path;

use chrono::{DateTime, Duration, Utc};
use rusqlite::{Connection, params};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mailbox {
    Inbox,
    Later,
    Archive,
    Blocked,
}

impl Mailbox {
    pub fn sql(self) -> &'static str {
        match self {
            Mailbox::Inbox => "inbox",
            Mailbox::Later => "later",
            Mailbox::Archive => "archive",
            Mailbox::Blocked => "blocked",
        }
    }

    fn parse(s: &str) -> Mailbox {
        match s {
            "later" => Mailbox::Later,
            "archive" => Mailbox::Archive,
            "blocked" => Mailbox::Blocked,
            _ => Mailbox::Inbox,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Contact {
    pub id: i64,
    pub name: String,
    pub address: String,
    pub approved: bool,
    pub blocked: bool,
    pub hue: u16,
    pub shirt: u16,
}

#[derive(Clone, Debug)]
pub struct Attachment {
    pub name: String,
    pub size: i64,
}

#[derive(Clone, Debug)]
pub struct Email {
    pub id: i64,
    pub thread: i64,
    /// Mine: sent from here.
    pub sent: bool,
    pub seen: bool,
    pub from: i64,
    pub to: String,
    pub subject: String,
    pub body: String,
    pub at: DateTime<Utc>,
    pub attachments: Vec<Attachment>,
}

impl Email {
    pub fn unread(&self) -> bool {
        !self.sent && !self.seen
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Thread {
    pub id: i64,
    pub mailbox: Mailbox,
}

/// The database and what's in it.
pub struct Mail {
    conn: Connection,
    pub contacts: Vec<Contact>,
    pub threads: Vec<Thread>,
    /// Oldest first.
    pub emails: Vec<Email>,
}

pub const ME: i64 = 0;

impl Mail {
    /// The database at `path`, made and seeded if it's new.
    pub fn open(path: &Path) -> rusqlite::Result<Mail> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).ok();
        }
        Mail::with(Connection::open(path)?)
    }

    /// A database in memory, seeded: for tests and snapshots.
    pub fn in_memory() -> Mail {
        Mail::with(Connection::open_in_memory().expect("SQLite in memory")).expect("the seed")
    }

    fn with(conn: Connection) -> rusqlite::Result<Mail> {
        conn.execute_batch("PRAGMA foreign_keys = ON;")?;
        let made: i64 = conn.query_row(
            "SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = 'threads'",
            [],
            |r| r.get(0),
        )?;
        let mut mail = Mail {
            conn,
            contacts: vec![],
            threads: vec![],
            emails: vec![],
        };
        if made == 0 {
            mail.conn.execute_batch(SCHEMA)?;
            mail.seed(Utc::now())?;
        }
        mail.load()?;
        Ok(mail)
    }

    /// The sample mail, its times as long before `now` as the mockup's are before 9:41.
    fn seed(&self, now: DateTime<Utc>) -> rusqlite::Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        for c in CONTACTS {
            tx.execute(
                "INSERT INTO contacts (id, name, approved, face_hue, face_shirt) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![c.0, c.1, c.3, c.4, c.5],
            )?;
            tx.execute(
                "INSERT INTO contact_addresses (address, contact_id) VALUES (?1, ?2)",
                params![c.2, c.0],
            )?;
        }
        for (id, mailbox) in THREADS {
            tx.execute(
                "INSERT INTO threads (id, mailbox) VALUES (?1, ?2)",
                params![id, mailbox],
            )?;
        }
        for e in EMAILS {
            let (_, name, address, ..) = CONTACTS.iter().find(|c| c.0 == e.from).expect("a writer");
            let at = now - Duration::seconds((e.hours * 3600.0) as i64);
            tx.execute(
                "INSERT INTO emails (id, thread_id, sent, seen, from_name, from_address, to_addresses, \
                 subject, body, received_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![
                    e.id,
                    e.thread,
                    e.from == ME,
                    e.seen,
                    name,
                    address,
                    e.to,
                    e.subject,
                    e.body,
                    at.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
                ],
            )?;
            for (name, kind, size) in e.attachments {
                tx.execute(
                    "INSERT INTO attachments (email_id, name, type, size) VALUES (?1, ?2, ?3, ?4)",
                    params![e.id, name, kind, size],
                )?;
            }
        }
        tx.commit()
    }

    /// Reads it all back.
    fn load(&mut self) -> rusqlite::Result<()> {
        let mut q = self.conn.prepare(
            "SELECT c.id, c.name, a.address, c.approved, c.blocked, c.face_hue, c.face_shirt \
             FROM contacts c JOIN contact_addresses a ON a.contact_id = c.id ORDER BY c.id",
        )?;
        self.contacts = q
            .query_map([], |r| {
                Ok(Contact {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    address: r.get(2)?,
                    approved: r.get(3)?,
                    blocked: r.get(4)?,
                    hue: r.get(5)?,
                    shirt: r.get(6)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        let mut q = self
            .conn
            .prepare("SELECT id, mailbox FROM threads ORDER BY id")?;
        self.threads = q
            .query_map([], |r| {
                Ok(Thread {
                    id: r.get(0)?,
                    mailbox: Mailbox::parse(&r.get::<_, String>(1)?),
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        let mut q = self.conn.prepare(
            "SELECT e.id, e.thread_id, e.sent, e.seen, coalesce(a.contact_id, -1), e.to_addresses, \
             e.subject, e.body, e.received_at FROM emails e \
             LEFT JOIN contact_addresses a ON a.address = e.from_address \
             ORDER BY e.received_at, e.id",
        )?;
        let mut emails: Vec<Email> = q
            .query_map([], |r| {
                let at: String = r.get(8)?;
                Ok(Email {
                    id: r.get(0)?,
                    thread: r.get(1)?,
                    sent: r.get(2)?,
                    seen: r.get(3)?,
                    from: r.get(4)?,
                    to: r.get(5)?,
                    subject: r.get(6)?,
                    body: r.get(7)?,
                    at: DateTime::parse_from_rfc3339(&at)
                        .map(|t| t.to_utc())
                        .unwrap_or_default(),
                    attachments: vec![],
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        let mut q = self
            .conn
            .prepare("SELECT email_id, name, size FROM attachments ORDER BY id")?;
        let rows = q.query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                Attachment {
                    name: r.get(1)?,
                    size: r.get(2)?,
                },
            ))
        })?;
        for row in rows {
            let (email, attachment) = row?;
            if let Some(e) = emails.iter_mut().find(|e| e.id == email) {
                e.attachments.push(attachment);
            }
        }
        self.emails = emails;
        Ok(())
    }

    fn reload(&mut self) {
        if let Err(e) = self.load() {
            eprintln!("wavelope: reading the mail: {e}");
        }
    }

    // ---- Changes ----

    pub fn move_thread(&mut self, thread: i64, to: Mailbox) {
        self.run(
            "UPDATE threads SET mailbox = ?2 WHERE id = ?1",
            params![thread, to.sql()],
        );
    }

    pub fn mark_seen(&mut self, email: i64) {
        self.run("UPDATE emails SET seen = 1 WHERE id = ?1", params![email]);
    }

    pub fn approve(&mut self, contact: i64, approved: bool) {
        self.run(
            "UPDATE contacts SET approved = ?2 WHERE id = ?1",
            params![contact, approved],
        );
    }

    /// Blocks `contact` and puts their threads in Blocked. Returns where each was, for Undo.
    pub fn block(&mut self, contact: i64) -> Vec<(i64, Mailbox)> {
        let was: Vec<(i64, Mailbox)> = self
            .threads
            .iter()
            .filter(|t| t.mailbox != Mailbox::Blocked)
            .filter(|t| {
                self.emails
                    .iter()
                    .any(|e| e.thread == t.id && e.from == contact && !e.sent)
            })
            .map(|t| (t.id, t.mailbox))
            .collect();
        let tx = match self.conn.unchecked_transaction() {
            Ok(tx) => tx,
            Err(e) => {
                eprintln!("wavelope: blocking: {e}");
                return vec![];
            }
        };
        let done = tx
            .execute(
                "UPDATE contacts SET blocked = 1 WHERE id = ?1",
                params![contact],
            )
            .and_then(|_| {
                for (thread, _) in &was {
                    tx.execute(
                        "UPDATE threads SET mailbox = 'blocked' WHERE id = ?1",
                        params![thread],
                    )?;
                }
                Ok(())
            })
            .and_then(|_| tx.commit());
        if let Err(e) = done {
            eprintln!("wavelope: blocking: {e}");
        }
        self.reload();
        was
    }

    /// Undoes `block`: unblocks `contact` and puts their threads back where they were.
    pub fn unblock(&mut self, contact: i64, was: &[(i64, Mailbox)]) {
        self.run(
            "UPDATE contacts SET blocked = 0 WHERE id = ?1",
            params![contact],
        );
        for (thread, mailbox) in was {
            self.move_thread(*thread, *mailbox);
        }
    }

    /// Puts the mail back as it was seeded, its times about now.
    pub fn reset(&mut self) {
        let done = self
            .conn
            .execute_batch(
                "DELETE FROM attachments; DELETE FROM emails; DELETE FROM threads; \
                 DELETE FROM contact_addresses; DELETE FROM contacts;",
            )
            .and_then(|_| self.seed(Utc::now()));
        if let Err(e) = done {
            eprintln!("wavelope: putting the mail back: {e}");
        }
        self.reload();
    }

    fn run(&mut self, sql: &str, params: impl rusqlite::Params) {
        if let Err(e) = self.conn.execute(sql, params) {
            eprintln!("wavelope: {sql}: {e}");
        }
        self.reload();
    }

    // ---- Queries ----

    pub fn contact(&self, id: i64) -> Option<&Contact> {
        self.contacts.iter().find(|c| c.id == id)
    }

    /// Someone who wrote and isn't approved yet. Me never.
    pub fn is_new(&self, id: i64) -> bool {
        id != ME && self.contact(id).is_some_and(|c| !c.approved)
    }

    pub fn mailbox_of(&self, thread: i64) -> Option<Mailbox> {
        self.threads
            .iter()
            .find(|t| t.id == thread)
            .map(|t| t.mailbox)
    }

    /// A thread's messages, oldest first.
    pub fn messages(&self, thread: i64) -> impl Iterator<Item = &Email> {
        self.emails.iter().filter(move |e| e.thread == thread)
    }

    pub fn latest(&self, thread: i64) -> Option<DateTime<Utc>> {
        self.messages(thread).map(|e| e.at).max()
    }

    pub fn thread_unread(&self, thread: i64) -> bool {
        self.messages(thread).any(Email::unread)
    }

    /// The threads in `mailbox`, newest first.
    pub fn threads_in(&self, mailbox: Mailbox) -> Vec<i64> {
        let mut ids: Vec<i64> = self
            .threads
            .iter()
            .filter(|t| t.mailbox == mailbox)
            .map(|t| t.id)
            .collect();
        ids.sort_by_key(|&id| std::cmp::Reverse(self.latest(id)));
        ids
    }

    pub fn count(&self, mailbox: Mailbox) -> usize {
        self.threads.iter().filter(|t| t.mailbox == mailbox).count()
    }

    /// The message a list shows a thread by: its oldest unread, or its newest read one, theirs
    /// before mine (mail_list.rs).
    pub fn representative(&self, thread: i64) -> Option<&Email> {
        let all: Vec<&Email> = self.messages(thread).collect();
        let theirs: Vec<&Email> = all.iter().copied().filter(|e| !e.sent).collect();
        theirs
            .iter()
            .copied()
            .find(|e| e.unread())
            .or(theirs.last().copied())
            .or(all.last().copied())
    }

    /// The first writer of the thread who's a new sender, for the band.
    pub fn new_sender_in(&self, thread: i64) -> Option<i64> {
        self.messages(thread)
            .map(|e| e.from)
            .find(|&id| self.is_new(id))
    }
}

const SCHEMA: &str = "
CREATE TABLE contacts (
    id         INTEGER PRIMARY KEY,
    name       TEXT NOT NULL DEFAULT '',
    approved   INTEGER NOT NULL DEFAULT 0,
    blocked    INTEGER NOT NULL DEFAULT 0,
    face_hue   INTEGER NOT NULL,
    face_shirt INTEGER NOT NULL
);
CREATE TABLE contact_addresses (
    address    TEXT PRIMARY KEY COLLATE NOCASE,
    contact_id INTEGER NOT NULL REFERENCES contacts (id) ON DELETE CASCADE
);
CREATE TABLE threads (
    id      INTEGER PRIMARY KEY,
    mailbox TEXT NOT NULL CHECK (mailbox IN ('inbox', 'later', 'archive', 'blocked'))
);
CREATE TABLE emails (
    id           INTEGER PRIMARY KEY,
    thread_id    INTEGER NOT NULL REFERENCES threads (id),
    sent         INTEGER NOT NULL DEFAULT 0,
    seen         INTEGER NOT NULL DEFAULT 0,
    from_name    TEXT NOT NULL DEFAULT '',
    from_address TEXT NOT NULL DEFAULT '',
    to_addresses TEXT NOT NULL DEFAULT '',
    subject      TEXT NOT NULL DEFAULT '',
    body         TEXT NOT NULL DEFAULT '',
    received_at  TEXT NOT NULL
);
CREATE INDEX emails_by_thread ON emails (thread_id, received_at);
CREATE TABLE attachments (
    id       INTEGER PRIMARY KEY,
    email_id INTEGER NOT NULL REFERENCES emails (id) ON DELETE CASCADE,
    name     TEXT NOT NULL,
    type     TEXT NOT NULL,
    size     INTEGER NOT NULL
);
";

/// id, name, address, approved, the face's hue and its shirt's.
const CONTACTS: &[(i64, &str, &str, bool, u16, u16)] = &[
    (0, "Me", "me@example.com", true, 232, 30),
    (1, "Forge", "notifications@forge.dev", true, 28, 250),
    (2, "Sarah Miller", "sarah@millerlabs.io", true, 205, 12),
    (
        3,
        "Jana Nováková",
        "jana.novakova@zoznam.sk",
        true,
        345,
        200,
    ),
    (
        4,
        "Tomáš Kováč",
        "tomas@kovac-uctovnictvo.sk",
        true,
        135,
        262,
    ),
    (5, "Maria Chen", "maria@acme-design.com", true, 272, 95),
    (6, "Peter Horváth", "peter@horvath.sk", true, 14, 222),
    (
        7,
        "Emma from TalentHub",
        "emma@talenthub.io",
        false,
        62,
        300,
    ),
    (
        8,
        "Lukas Berger",
        "lukas@bergerconsulting.de",
        false,
        180,
        32,
    ),
];

const THREADS: &[(i64, &str)] = &[
    (1, "inbox"),
    (2, "inbox"),
    (3, "inbox"),
    (4, "inbox"),
    (5, "inbox"),
    (6, "inbox"),
    (7, "inbox"),
    (8, "inbox"),
    (9, "inbox"),
    (10, "later"),
    (11, "archive"),
    (12, "archive"),
];

struct Seed {
    id: i64,
    thread: i64,
    from: i64,
    to: &'static str,
    /// Hours before now.
    hours: f64,
    seen: bool,
    subject: &'static str,
    body: &'static str,
    attachments: &'static [(&'static str, &'static str, i64)],
}

const TO_ME: &str = "Me <me@example.com>";

const EMAILS: &[Seed] = &[
    Seed {
        id: 1,
        thread: 1,
        from: 1,
        to: TO_ME,
        hours: 1.5,
        seen: false,
        subject: "[wavelope] Build failed on main",
        body: "The build for commit 232e3e1 on main failed.\n\n  cargo test: 1 failed, 41 passed\n  store::tests::search_ranks_subject_matches_first\n\nView the log: https://forge.dev/me/wavelope/builds/1182",
        attachments: &[],
    },
    Seed {
        id: 2,
        thread: 2,
        from: 2,
        to: TO_ME,
        hours: 3.0,
        seen: false,
        subject: "Q4 numbers",
        body: "Hey,\n\nHere are the Q4 numbers so far. Revenue is up 12% on Q3, mostly from the annual plans. Churn is flat.\n\nI put the breakdown per month in the attached CSV. Let me know if you want it per plan too.\n\nSarah",
        attachments: &[("q4-numbers.csv", "text/csv", 1180)],
    },
    Seed {
        id: 3,
        thread: 3,
        from: 3,
        to: TO_ME,
        hours: 6.0,
        seen: false,
        subject: "Večera v sobotu?",
        body: "Ahoj,\n\nmáte v sobotu večer čas? Chceli by sme vás pozvať na večeru, konečne sme dokončili tú terasu.\n\nPrineste len dobrú náladu, o víno sa postaráme.\n\nJana",
        attachments: &[],
    },
    Seed {
        id: 4,
        thread: 4,
        from: 7,
        to: TO_ME,
        hours: 9.0,
        seen: false,
        subject: "5 Rust roles that match your profile",
        body: "Hi there!\n\nWe found 5 new Rust roles that match your profile:\n\n- Senior Rust Engineer, remote (EU)\n- Systems Engineer, Berlin\n- Staff Engineer, Vienna\n\nClick through to see the salaries. Tracking pixels and logos aren't loaded until you approve this sender.\n\nEmma",
        attachments: &[("talenthub-logo.png", "image/png", 4210)],
    },
    Seed {
        id: 5,
        thread: 5,
        from: 4,
        to: TO_ME,
        hours: 20.0,
        seen: false,
        subject: "Faktúra 2026/11",
        body: "Dobrý deň,\n\nv prílohe posielam faktúru za vedenie účtovníctva za november. Splatnosť je 14 dní.\n\nZároveň pripomínam, že do konca decembra potrebujem doklady za posledný štvrťrok.\n\nS pozdravom\nTomáš Kováč",
        attachments: &[("faktura-2026-11.pdf", "application/pdf", 48200)],
    },
    Seed {
        id: 6,
        thread: 6,
        from: 8,
        to: TO_ME,
        hours: 26.0,
        seen: false,
        subject: "Partnership opportunity",
        body: "Hello,\n\nI came across your work and I think there's a good fit with a client of ours who needs a native macOS app. Would you be open to a short call next week?\n\nBest regards,\nLukas Berger\nBerger Consulting GmbH",
        attachments: &[],
    },
    // Maria's proposal, my answer, and her contract, which came in the thread.
    Seed {
        id: 7,
        thread: 7,
        from: 5,
        to: TO_ME,
        hours: 288.0,
        seen: true,
        subject: "Proposal: website redesign",
        body: "Hi,\n\nAs promised, here's our proposal for the redesign. It covers the marketing site, the docs and the pricing page, in three phases.\n\nMaria",
        attachments: &[("Proposal-Redesign.pdf", "application/pdf", 182_000)],
    },
    Seed {
        id: 8,
        thread: 7,
        from: ME,
        to: "Maria Chen <maria@acme-design.com>",
        hours: 264.0,
        seen: true,
        subject: "Re: Proposal: website redesign",
        body: "Hi Maria,\n\nThanks, this looks great. Let's go with all three phases.\n\n--\nBest regards,\nMe",
        attachments: &[],
    },
    Seed {
        id: 9,
        thread: 7,
        from: 5,
        to: TO_ME,
        hours: 30.0,
        seen: false,
        subject: "Contract for the redesign",
        body: "Hi,\n\nAttached is the contract for the website redesign we talked about on Tuesday. The scope is the same as in the proposal: the marketing site, the documentation and the new pricing page.\n\nCould you sign it by Friday? Then we can start on the 14th.\n\nThanks,\nMaria\n\n--\nMaria Chen\nAcme Design Studio\n\nOn Mon, Dec 7, 2026 at 9:14 AM Me <me@example.com> wrote:\n> Hi Maria,\n>\n> Thanks, this looks great. Let's go with all three phases.",
        attachments: &[("Contract-Redesign-2026.pdf", "application/pdf", 96_400)],
    },
    Seed {
        id: 10,
        thread: 8,
        from: 6,
        to: "Me <me@example.com>, Jana Nováková <jana.novakova@zoznam.sk>, Lucia Urbanová <lucia@urbanova.sk>",
        hours: 50.0,
        seen: true,
        subject: "Chata cez Silvestra",
        body: "Čau,\n\nchata je na Silvestra voľná, takže to platí. Kľúče si vyzdvihnem v piatok. Mapu s cestou posielam v prílohe, posledný úsek je bez signálu.\n\nZober si snežnice!\n\nPeter",
        attachments: &[("cesta-na-chatu.txt", "text/plain", 118)],
    },
    Seed {
        id: 11,
        thread: 9,
        from: 1,
        to: TO_ME,
        hours: 98.0,
        seen: true,
        subject: "[self] Pull request merged: Spelling page",
        body: "Your pull request #48 \"Spelling page\" was merged into main.",
        attachments: &[],
    },
    Seed {
        id: 12,
        thread: 10,
        from: 4,
        to: TO_ME,
        hours: 72.0,
        seen: true,
        subject: "Daňové priznanie: doklady",
        body: "Dobrý deň,\n\ndo konca januára potrebujem potvrdenie o príjmoch a výpisy z účtu za celý rok, aby sme stihli podať daňové priznanie včas.\n\nS pozdravom\nTomáš Kováč",
        attachments: &[],
    },
    Seed {
        id: 13,
        thread: 11,
        from: 3,
        to: TO_ME,
        hours: 216.0,
        seen: true,
        subject: "Fotky z výletu",
        body: "Ahoj, posielam odkaz na fotky z Rysov. Tá s kamzíkom je moja obľúbená!\n\nJana",
        attachments: &[],
    },
    Seed {
        id: 14,
        thread: 11,
        from: ME,
        to: "Jana Nováková <jana.novakova@zoznam.sk>",
        hours: 192.0,
        seen: true,
        subject: "Re: Fotky z výletu",
        body: "Ďakujeme, sú krásne! Ten kamzík je super.",
        attachments: &[],
    },
    Seed {
        id: 15,
        thread: 12,
        from: 2,
        to: "team@millerlabs.io",
        hours: 1536.0,
        seen: true,
        subject: "Q3 numbers",
        body: "Hey,\n\nQ3 is in: revenue up 8%, churn down a little. Details on the call.\n\nSarah",
        attachments: &[],
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seeds_and_moves() {
        let mut mail = Mail::in_memory();
        assert_eq!(mail.count(Mailbox::Inbox), 9);
        assert_eq!(mail.threads_in(Mailbox::Inbox)[0], 1, "newest first");
        mail.move_thread(1, Mailbox::Archive);
        assert_eq!(mail.count(Mailbox::Archive), 3);
        assert_eq!(mail.mailbox_of(1), Some(Mailbox::Archive));
    }

    #[test]
    fn a_thread_shows_its_oldest_unread() {
        let mail = Mail::in_memory();
        assert_eq!(mail.representative(7).map(|e| e.id), Some(9));
        assert!(mail.thread_unread(7));
        assert_eq!(mail.messages(7).count(), 3);
    }

    #[test]
    fn blocking_moves_their_threads_and_undo_puts_them_back() {
        let mut mail = Mail::in_memory();
        assert_eq!(mail.new_sender_in(4), Some(7));
        let was = mail.block(7);
        assert_eq!(was, vec![(4, Mailbox::Inbox)]);
        assert_eq!(mail.mailbox_of(4), Some(Mailbox::Blocked));
        mail.unblock(7, &was);
        assert_eq!(mail.mailbox_of(4), Some(Mailbox::Inbox));
        assert!(!mail.contact(7).unwrap().blocked);
    }

    #[test]
    fn reading_and_approving_stay() {
        let mut mail = Mail::in_memory();
        mail.mark_seen(2);
        assert!(!mail.thread_unread(2));
        mail.approve(7, true);
        assert!(!mail.is_new(7));
        mail.reset();
        assert!(mail.thread_unread(2));
        assert!(mail.is_new(7));
    }
}
