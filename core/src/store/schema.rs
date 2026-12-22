//! The database's tables: `SCHEMA`, version 1, which a new database gets, and every change since,
//! a step each in `MIGRATIONS`.

use anyhow::{Result, bail};
use rusqlite::Connection;

/// The first version of the schema. A new database gets it, and then every migration.
pub(super) const SCHEMA: &str = r#"
-- A message's mailbox is its role. Phase 3 maps each role to the server's mailbox id.
CREATE TABLE mailboxes (
    role    TEXT PRIMARY KEY,
    name    TEXT NOT NULL,
    jmap_id TEXT UNIQUE
);
INSERT INTO mailboxes (role, name) VALUES
    ('inbox', 'Inbox'), ('news', 'News'), ('archive', 'Archive'),
    ('sent', 'Sent'), ('drafts', 'Drafts'), ('junk', 'Spam');

-- Everyone who has written. Mail from a sender who isn't approved yet is marked as new in the
-- inbox, and its images and other remote content never load. A sender in the news has their
-- mail filed in News instead of the inbox.
CREATE TABLE senders (
    address       TEXT PRIMARY KEY COLLATE NOCASE,
    name          TEXT NOT NULL DEFAULT '',
    approved      INTEGER NOT NULL DEFAULT 0,
    news          INTEGER NOT NULL DEFAULT 0,
    first_seen_at TEXT
);

CREATE TABLE emails (
    id            INTEGER PRIMARY KEY,
    jmap_id       TEXT UNIQUE,              -- NULL until the server has it
    thread_id     TEXT,
    mailbox       TEXT NOT NULL,            -- a role in mailboxes
    seen          INTEGER NOT NULL DEFAULT 0,
    from_name     TEXT NOT NULL DEFAULT '',
    from_address  TEXT NOT NULL DEFAULT '',
    reply_to      TEXT NOT NULL DEFAULT '', -- an address list, as written
    to_addresses  TEXT NOT NULL DEFAULT '',
    cc_addresses  TEXT NOT NULL DEFAULT '',
    subject       TEXT NOT NULL DEFAULT '',
    body          TEXT NOT NULL DEFAULT '', -- text/plain
    remote_images INTEGER NOT NULL DEFAULT 0, -- remote images and assets its HTML refers to
    language      TEXT,                     -- what a draft or sent message is written in
    received_at   TEXT NOT NULL,            -- sent: when it went; drafts: last saved
    in_reply_to   INTEGER                   -- the message a draft answers
);
CREATE INDEX emails_by_mailbox ON emails (mailbox, received_at DESC, id DESC);
CREATE INDEX emails_by_sender ON emails (from_address COLLATE NOCASE);

-- Full-text search, ranked with BM25. Prefix matches, ignoring case and diacritics.
CREATE VIRTUAL TABLE emails_search USING fts5(
    subject, from_name, from_address, to_addresses, body,
    content = 'emails', content_rowid = 'id',
    tokenize = 'unicode61 remove_diacritics 2'
);
CREATE TRIGGER emails_after_insert AFTER INSERT ON emails BEGIN
    INSERT INTO emails_search (rowid, subject, from_name, from_address, to_addresses, body)
    VALUES (new.id, new.subject, new.from_name, new.from_address, new.to_addresses, new.body);
END;
CREATE TRIGGER emails_after_delete AFTER DELETE ON emails BEGIN
    INSERT INTO emails_search
        (emails_search, rowid, subject, from_name, from_address, to_addresses, body)
    VALUES ('delete', old.id, old.subject, old.from_name, old.from_address, old.to_addresses,
            old.body);
END;
CREATE TRIGGER emails_after_update
AFTER UPDATE OF subject, from_name, from_address, to_addresses, body ON emails BEGIN
    INSERT INTO emails_search
        (emails_search, rowid, subject, from_name, from_address, to_addresses, body)
    VALUES ('delete', old.id, old.subject, old.from_name, old.from_address, old.to_addresses,
            old.body);
    INSERT INTO emails_search (rowid, subject, from_name, from_address, to_addresses, body)
    VALUES (new.id, new.subject, new.from_name, new.from_address, new.to_addresses, new.body);
END;

-- Attachments are only described here. Their content is downloaded when one is opened, to
-- `path` (in the Attachments folder next to the database).
CREATE TABLE attachments (
    id        INTEGER PRIMARY KEY,
    email_id  INTEGER NOT NULL REFERENCES emails (id) ON DELETE CASCADE,
    name      TEXT NOT NULL,
    mime_type TEXT NOT NULL,
    size      INTEGER NOT NULL,
    blob_id   TEXT,
    path      TEXT
);
CREATE INDEX attachments_by_email ON attachments (email_id);

-- Stands in for the server's blob store until Phase 3: the sample attachments' content.
CREATE TABLE mock_blobs (
    blob_id TEXT PRIMARY KEY,
    data    BLOB NOT NULL
);

-- The language a message starts in, for its first recipient (languages.rs).
CREATE TABLE language_rules (
    pattern  TEXT PRIMARY KEY COLLATE NOCASE,
    language TEXT NOT NULL
);
INSERT INTO language_rules (pattern, language) VALUES ('.sk', 'sk_SK');

CREATE TABLE signatures (
    language TEXT PRIMARY KEY,
    body     TEXT NOT NULL
);

-- Changes made here that the server doesn't have yet, oldest first. Phase 3 sends them.
CREATE TABLE pending_changes (
    id         INTEGER PRIMARY KEY,
    email_id   INTEGER NOT NULL,
    change     TEXT NOT NULL,               -- mailbox=archive, seen=1, send
    created_at TEXT NOT NULL
);

CREATE TABLE settings (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);

CREATE TABLE learned_words (
    language TEXT NOT NULL,
    word     TEXT NOT NULL,
    PRIMARY KEY (language, word)
);
CREATE TABLE ignored_words (word TEXT PRIMARY KEY);
"#;

/// The changes since `SCHEMA`, in order: the first takes version 1 to 2, and so on. Add a new
/// one at the end; never change one that has shipped.
pub(super) const MIGRATIONS: &[&str] = &[
    // 2: Trash, for deleted messages and drafts, and where each was, to put it back.
    "INSERT INTO mailboxes (role, name) VALUES ('trash', 'Trash');
     ALTER TABLE emails ADD COLUMN trashed_from TEXT;",
    // 3: Threads. A reply joins the thread of the message it answers (`join_thread`); the
    // messages answered so far get one, the first of each its own (`local:<id>`), in order, so
    // a reply to a reply finds its thread already set.
    "CREATE INDEX emails_by_thread ON emails (thread_id);
     UPDATE emails SET thread_id = 'local:' || id
     WHERE thread_id IS NULL AND in_reply_to IS NULL
       AND id IN (SELECT in_reply_to FROM emails);
     UPDATE emails SET thread_id = (SELECT o.thread_id FROM emails o WHERE o.id = emails.in_reply_to)
     WHERE thread_id IS NULL AND in_reply_to IS NOT NULL;
     UPDATE emails SET thread_id = 'local:' || in_reply_to
     WHERE thread_id IS NULL AND in_reply_to IN (SELECT id FROM emails);",
    // 4: Blocked senders: their mail goes to Blocked (in the ⋮ menu), not the inbox or News.
    "INSERT INTO mailboxes (role, name) VALUES ('blocked', 'Blocked');
     ALTER TABLE senders ADD COLUMN blocked INTEGER NOT NULL DEFAULT 0;",
    // 5: A message's parts. `html`: its HTML part as it came, for the original's window. `rich`:
    // what its sheet shows, as `Rich::to_json` writes it (NULL: its body, as text). `preview`: the
    // line a list shows (NULL: cut from the body when it's listed). `body` is the plain text of
    // what's shown: search and quoting read it. An attachment's `content_id`: an inline image's,
    // which the HTML refers to as `cid:`.
    "ALTER TABLE emails ADD COLUMN html TEXT;
     ALTER TABLE emails ADD COLUMN rich TEXT;
     ALTER TABLE emails ADD COLUMN preview TEXT;
     ALTER TABLE attachments ADD COLUMN content_id TEXT;",
    // 6: Get back to: mail to deal with later, out of the inbox (`E`; `I` puts it back).
    "INSERT INTO mailboxes (role, name) VALUES ('later', 'Get back to');",
    // 7: When a message went to the Trash, which deletes it for good `TRASH_DAYS` after. What's
    // there already has them from now.
    "ALTER TABLE emails ADD COLUMN trashed_at TEXT;
     UPDATE emails SET trashed_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') WHERE mailbox = 'trash';",
    // 8: For the sync, `emails` again. A message's id is never given to another once it's gone
    // (AUTOINCREMENT): a change for the server, an undo and a thread name it. Its mailbox, and
    // where it was before the Trash, are ones `mailboxes` has; what it answers is a message here
    // (gone, it answers none). `message_id` and `references_header`: its Message-ID and
    // References headers (JMAP's `messageId`, `references`), which a reply to it goes on from.
    // The changes for the server, by message.
    "CREATE TABLE emails_new (
         id                INTEGER PRIMARY KEY AUTOINCREMENT,
         jmap_id           TEXT UNIQUE,
         thread_id         TEXT,
         mailbox           TEXT NOT NULL REFERENCES mailboxes (role),
         seen              INTEGER NOT NULL DEFAULT 0,
         from_name         TEXT NOT NULL DEFAULT '',
         from_address      TEXT NOT NULL DEFAULT '',
         reply_to          TEXT NOT NULL DEFAULT '',
         to_addresses      TEXT NOT NULL DEFAULT '',
         cc_addresses      TEXT NOT NULL DEFAULT '',
         subject           TEXT NOT NULL DEFAULT '',
         body              TEXT NOT NULL DEFAULT '',
         remote_images     INTEGER NOT NULL DEFAULT 0,
         language          TEXT,
         received_at       TEXT NOT NULL,
         in_reply_to       INTEGER REFERENCES emails (id) ON DELETE SET NULL,
         trashed_from      TEXT REFERENCES mailboxes (role),
         html              TEXT,
         rich              TEXT,
         preview           TEXT,
         trashed_at        TEXT,
         message_id        TEXT,
         references_header TEXT NOT NULL DEFAULT ''
     );
     INSERT INTO emails_new
         (id, jmap_id, thread_id, mailbox, seen, from_name, from_address, reply_to, to_addresses,
          cc_addresses, subject, body, remote_images, language, received_at, in_reply_to,
          trashed_from, html, rich, preview, trashed_at)
     SELECT id, jmap_id, thread_id, mailbox, seen, from_name, from_address, reply_to,
            to_addresses, cc_addresses, subject, body, remote_images, language, received_at,
            CASE WHEN in_reply_to IN (SELECT id FROM emails) THEN in_reply_to END,
            trashed_from, html, rich, preview, trashed_at
     FROM emails;
     DROP TABLE emails;
     ALTER TABLE emails_new RENAME TO emails;
     DELETE FROM sqlite_sequence WHERE name = 'emails';
     INSERT INTO sqlite_sequence (name, seq) VALUES ('emails', max(
         (SELECT coalesce(max(id), 0) FROM emails),
         (SELECT coalesce(max(email_id), 0) FROM pending_changes)));
     CREATE INDEX emails_by_mailbox ON emails (mailbox, received_at DESC, id DESC);
     CREATE INDEX emails_by_sender ON emails (from_address COLLATE NOCASE);
     CREATE INDEX emails_by_thread ON emails (thread_id);
     CREATE TRIGGER emails_after_insert AFTER INSERT ON emails BEGIN
         INSERT INTO emails_search (rowid, subject, from_name, from_address, to_addresses, body)
         VALUES (new.id, new.subject, new.from_name, new.from_address, new.to_addresses,
                 new.body);
     END;
     CREATE TRIGGER emails_after_delete AFTER DELETE ON emails BEGIN
         INSERT INTO emails_search
             (emails_search, rowid, subject, from_name, from_address, to_addresses, body)
         VALUES ('delete', old.id, old.subject, old.from_name, old.from_address,
                 old.to_addresses, old.body);
     END;
     CREATE TRIGGER emails_after_update
     AFTER UPDATE OF subject, from_name, from_address, to_addresses, body ON emails BEGIN
         INSERT INTO emails_search
             (emails_search, rowid, subject, from_name, from_address, to_addresses, body)
         VALUES ('delete', old.id, old.subject, old.from_name, old.from_address,
                 old.to_addresses, old.body);
         INSERT INTO emails_search (rowid, subject, from_name, from_address, to_addresses, body)
         VALUES (new.id, new.subject, new.from_name, new.from_address, new.to_addresses,
                 new.body);
     END;
     CREATE INDEX pending_changes_by_email ON pending_changes (email_id, id);",
    // 9: A message in Get back to can be in News too: news put there stays in News (JMAP has a
    // message in a set of mailboxes). `also_in` is that other mailbox, only while `mailbox` is
    // Get back to.
    "ALTER TABLE emails ADD COLUMN also_in TEXT REFERENCES mailboxes (role);",
    // 10: Threads, each in one place (Phase 4.9): where a message is comes from its thread, so a
    // thread is never archived and in the inbox at once. Every message is in one (on its own,
    // a thread of one); `role` says what it is (`received`, `sent`, `draft`), and its mailbox is
    // its thread's (mine in Sent or Drafts, or in the Trash with it: `Role::mailbox_in`).
    //
    // A thread's place: `mailbox` (NULL with no mail that came in: in no drawer), `also_in` (news
    // in Get back to), where it was before the Trash and when it went (`trashed_from`,
    // `trashed_at`); `latest_at`, its newest message's time, for the lists, kept by triggers; an
    // emptied thread goes. `jmap_id` is the server's thread id (Phase 5). `held_out_of`: the
    // thread its messages were written in, while they're held out of it (Spam and Blocked are
    // about who sent a message: a sender's there, out of someone else's thread, is on a thread of
    // its own; `s` puts it back).
    //
    // From what was there: a thread for each `thread_id`, and one for each message without.
    // A draft is a thread of its own until it's sent. A message trashed alone out of a thread is
    // held out of it in the Trash, and one in Spam or Blocked in a thread where someone else's
    // mail is elsewhere, held out there (a sender's out of one thread together). A thread is where
    // its newest message that came in was, or in the Trash if all of it was; the server is told
    // of the messages that moved with it.
    "CREATE TABLE threads (
         id           INTEGER PRIMARY KEY AUTOINCREMENT,
         jmap_id      TEXT UNIQUE,
         mailbox      TEXT REFERENCES mailboxes (role)
                      CHECK (mailbox IS NULL OR mailbox NOT IN ('sent', 'drafts')),
         also_in      TEXT REFERENCES mailboxes (role)
                      CHECK (also_in IS NULL OR (mailbox = 'later' AND also_in = 'news')),
         trashed_from TEXT REFERENCES mailboxes (role),
         trashed_at   TEXT,
         latest_at    TEXT NOT NULL DEFAULT '',
         held_out_of  INTEGER REFERENCES threads (id) ON DELETE SET NULL
     );
     CREATE TEMP TABLE old_emails AS
     SELECT id, mailbox, also_in, trashed_from, trashed_at, received_at,
            lower(from_address) AS sender,
            CASE coalesce(nullif(mailbox, 'trash'), trashed_from)
                WHEN 'sent' THEN 'sent' WHEN 'drafts' THEN 'draft' ELSE 'received' END AS role,
            thread_id AS thread, thread_id AS written_in
     FROM emails;
     CREATE INDEX old_emails_by_thread ON old_emails (thread);
     UPDATE old_emails SET thread = 'own:' || id, written_in = NULL
     WHERE thread IS NULL OR role = 'draft';
     CREATE TEMP TABLE held_out AS
     SELECT o.id, 'own:' || o.id AS thread FROM old_emails o
     WHERE o.mailbox = 'trash' AND o.thread NOT LIKE 'own:%'
       AND EXISTS (SELECT 1 FROM old_emails p WHERE p.thread = o.thread AND p.mailbox <> 'trash')
     UNION ALL
     SELECT o.id, 'held:' || o.mailbox || ':' || o.sender || ':' || o.thread FROM old_emails o
     WHERE o.role = 'received' AND o.mailbox IN ('junk', 'blocked') AND o.thread NOT LIKE 'own:%'
       AND EXISTS (SELECT 1 FROM old_emails p
                   WHERE p.thread = o.thread AND p.role = 'received' AND p.sender <> o.sender
                     AND p.mailbox NOT IN (o.mailbox, 'trash'));
     UPDATE old_emails SET thread = (SELECT h.thread FROM held_out h WHERE h.id = old_emails.id)
     WHERE id IN (SELECT id FROM held_out);
     CREATE TEMP TABLE thread_ids (thread TEXT PRIMARY KEY, id INTEGER NOT NULL);
     INSERT INTO thread_ids SELECT thread, min(id) FROM old_emails GROUP BY thread;
     CREATE TEMP TABLE newest_received AS
     SELECT thread, mailbox, also_in, trashed_from FROM (
         SELECT thread, mailbox, also_in, trashed_from,
                row_number() OVER (PARTITION BY thread ORDER BY received_at DESC, id DESC) AS n
         FROM old_emails WHERE role = 'received')
     WHERE n = 1;
     INSERT INTO threads (id, jmap_id, mailbox, also_in, trashed_from, trashed_at, latest_at)
     SELECT min(o.id),
            CASE WHEN o.thread NOT LIKE 'local:%' AND o.thread NOT LIKE 'own:%'
                      AND o.thread NOT LIKE 'held:%' THEN o.thread END,
            CASE WHEN min(o.mailbox = 'trash') THEN 'trash' ELSE n.mailbox END,
            CASE WHEN NOT min(o.mailbox = 'trash') THEN n.also_in END,
            CASE WHEN min(o.mailbox = 'trash') THEN n.trashed_from END,
            CASE WHEN min(o.mailbox = 'trash') THEN max(o.trashed_at) END,
            max(o.received_at)
     FROM old_emails o LEFT JOIN newest_received n ON n.thread = o.thread
     GROUP BY o.thread;
     CREATE TEMP TABLE held_threads AS
     SELECT h.id, min(w.id) AS held_out_of
     FROM old_emails o JOIN thread_ids h ON h.thread = o.thread
          JOIN thread_ids w ON w.thread = o.written_in
     WHERE o.thread <> o.written_in
     GROUP BY h.id;
     UPDATE threads SET held_out_of = (SELECT h.held_out_of FROM held_threads h
                                       WHERE h.id = threads.id)
     WHERE id IN (SELECT id FROM held_threads);
     CREATE TEMP TABLE old_sequence AS
     SELECT seq FROM sqlite_sequence WHERE name = 'emails';
     CREATE TABLE emails_new (
         id                INTEGER PRIMARY KEY AUTOINCREMENT,
         jmap_id           TEXT UNIQUE,
         thread_id         INTEGER NOT NULL REFERENCES threads (id),
         role              TEXT NOT NULL CHECK (role IN ('received', 'sent', 'draft')),
         seen              INTEGER NOT NULL DEFAULT 0,
         from_name         TEXT NOT NULL DEFAULT '',
         from_address      TEXT NOT NULL DEFAULT '',
         reply_to          TEXT NOT NULL DEFAULT '',
         to_addresses      TEXT NOT NULL DEFAULT '',
         cc_addresses      TEXT NOT NULL DEFAULT '',
         subject           TEXT NOT NULL DEFAULT '',
         body              TEXT NOT NULL DEFAULT '',
         remote_images     INTEGER NOT NULL DEFAULT 0,
         language          TEXT,
         received_at       TEXT NOT NULL,
         in_reply_to       INTEGER REFERENCES emails (id) ON DELETE SET NULL,
         html              TEXT,
         rich              TEXT,
         preview           TEXT,
         message_id        TEXT,
         references_header TEXT NOT NULL DEFAULT ''
     );
     INSERT INTO emails_new
         (id, jmap_id, thread_id, role, seen, from_name, from_address, reply_to, to_addresses,
          cc_addresses, subject, body, remote_images, language, received_at, in_reply_to, html,
          rich, preview, message_id, references_header)
     SELECT e.id, e.jmap_id, (SELECT t.id FROM thread_ids t WHERE t.thread = o.thread),
            o.role, e.seen, e.from_name, e.from_address, e.reply_to, e.to_addresses,
            e.cc_addresses, e.subject, e.body, e.remote_images, e.language, e.received_at,
            e.in_reply_to, e.html, e.rich, e.preview, e.message_id, e.references_header
     FROM emails e JOIN old_emails o ON o.id = e.id;
     INSERT INTO pending_changes (email_id, change, created_at)
     SELECT e.id, 'mailbox=' || t.mailbox, strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
     FROM emails_new e JOIN threads t ON t.id = e.thread_id JOIN old_emails o ON o.id = e.id
     WHERE e.role = 'received' AND t.mailbox IS NOT o.mailbox
     ORDER BY e.id;
     INSERT INTO pending_changes (email_id, change, created_at)
     SELECT e.id, 'also=' || coalesce(t.also_in, 'none'), strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
     FROM emails_new e JOIN threads t ON t.id = e.thread_id JOIN old_emails o ON o.id = e.id
     WHERE e.role = 'received' AND t.also_in IS NOT o.also_in
     ORDER BY e.id;
     DROP TABLE emails;
     ALTER TABLE emails_new RENAME TO emails;
     DELETE FROM sqlite_sequence WHERE name = 'emails';
     INSERT INTO sqlite_sequence (name, seq) VALUES ('emails', max(
         (SELECT coalesce(max(id), 0) FROM emails),
         (SELECT coalesce(max(email_id), 0) FROM pending_changes),
         (SELECT coalesce(max(seq), 0) FROM old_sequence)));
     DROP TABLE old_emails;
     DROP TABLE newest_received;
     DROP TABLE held_out;
     DROP TABLE thread_ids;
     DROP TABLE held_threads;
     DROP TABLE old_sequence;
     CREATE INDEX emails_by_thread ON emails (thread_id, received_at DESC, id DESC);
     CREATE INDEX emails_by_role ON emails (role, received_at DESC, id DESC);
     CREATE INDEX emails_by_sender ON emails (from_address COLLATE NOCASE);
     CREATE INDEX threads_by_mailbox ON threads (mailbox, latest_at DESC, id DESC);
     CREATE TRIGGER emails_after_insert AFTER INSERT ON emails BEGIN
         INSERT INTO emails_search (rowid, subject, from_name, from_address, to_addresses, body)
         VALUES (new.id, new.subject, new.from_name, new.from_address, new.to_addresses,
                 new.body);
         UPDATE threads SET latest_at = max(latest_at, new.received_at) WHERE id = new.thread_id;
     END;
     CREATE TRIGGER emails_after_delete AFTER DELETE ON emails BEGIN
         INSERT INTO emails_search
             (emails_search, rowid, subject, from_name, from_address, to_addresses, body)
         VALUES ('delete', old.id, old.subject, old.from_name, old.from_address,
                 old.to_addresses, old.body);
         DELETE FROM threads WHERE id = old.thread_id
             AND NOT EXISTS (SELECT 1 FROM emails WHERE thread_id = old.thread_id);
         UPDATE threads
         SET latest_at = (SELECT max(received_at) FROM emails WHERE thread_id = old.thread_id)
         WHERE id = old.thread_id;
     END;
     CREATE TRIGGER emails_after_update
     AFTER UPDATE OF subject, from_name, from_address, to_addresses, body ON emails BEGIN
         INSERT INTO emails_search
             (emails_search, rowid, subject, from_name, from_address, to_addresses, body)
         VALUES ('delete', old.id, old.subject, old.from_name, old.from_address,
                 old.to_addresses, old.body);
         INSERT INTO emails_search (rowid, subject, from_name, from_address, to_addresses, body)
         VALUES (new.id, new.subject, new.from_name, new.from_address, new.to_addresses,
                 new.body);
     END;
     CREATE TRIGGER emails_after_move AFTER UPDATE OF thread_id, received_at ON emails BEGIN
         DELETE FROM threads WHERE id = old.thread_id AND old.thread_id <> new.thread_id
             AND NOT EXISTS (SELECT 1 FROM emails WHERE thread_id = old.thread_id);
         UPDATE threads
         SET latest_at = (SELECT max(received_at) FROM emails WHERE thread_id = threads.id)
         WHERE id IN (old.thread_id, new.thread_id);
     END;",
    // 11: Contacts (Phase 5). Everyone who has written is one, and anyone added by hand: a name,
    // a picture, and what was a sender's (approved, in the news, blocked, first seen), with one
    // address or more, the first (`position` 0) its primary. Each sender is a contact of its own
    // (its id the sender's row's). `senders` is a view of them now: an address and its
    // contact's flags, for what reads a sender by address.
    "CREATE TABLE contacts (
         id            INTEGER PRIMARY KEY AUTOINCREMENT,
         name          TEXT NOT NULL DEFAULT '',
         approved      INTEGER NOT NULL DEFAULT 0,
         news          INTEGER NOT NULL DEFAULT 0,
         blocked       INTEGER NOT NULL DEFAULT 0,
         first_seen_at TEXT,
         picture       BLOB
     );
     CREATE TABLE contact_addresses (
         address    TEXT PRIMARY KEY COLLATE NOCASE,
         contact_id INTEGER NOT NULL REFERENCES contacts (id) ON DELETE CASCADE,
         position   INTEGER NOT NULL DEFAULT 0
     );
     CREATE INDEX contact_addresses_by_contact ON contact_addresses (contact_id, position);
     INSERT INTO contacts (id, name, approved, news, blocked, first_seen_at)
     SELECT rowid, name, approved, news, blocked, first_seen_at FROM senders ORDER BY rowid;
     INSERT INTO contact_addresses (address, contact_id, position)
     SELECT address, rowid, 0 FROM senders;
     DROP TABLE senders;
     CREATE VIEW senders AS
     SELECT a.address AS address, c.name AS name, c.approved AS approved, c.news AS news,
            c.blocked AS blocked, c.first_seen_at AS first_seen_at, c.id AS contact_id
     FROM contact_addresses a JOIN contacts c ON c.id = a.contact_id;",
    // 12: Bcc, of a message written (a draft's, and kept as it's sent).
    "ALTER TABLE emails ADD COLUMN bcc_addresses TEXT NOT NULL DEFAULT '';",
    // 13: The company a contact is with, as it's written on them (none: empty).
    "ALTER TABLE contacts ADD COLUMN company TEXT NOT NULL DEFAULT '';",
    // 14: Where a thread in Blocked goes back to as its sender is let in (Get back to, the
    // archive, Spam: where it was as they were blocked); none, Sort through.
    "ALTER TABLE threads ADD COLUMN blocked_from TEXT REFERENCES mailboxes (role);",
    // 15: A contact's colors, for the picture drawn for them until they have one of their own
    // (`faces.rs`): two hues, each contact's alone. `Store::give_faces` fills them in as it opens.
    "ALTER TABLE contacts ADD COLUMN face_background INTEGER;
     ALTER TABLE contacts ADD COLUMN face_shirt INTEGER;
     CREATE UNIQUE INDEX contacts_by_face ON contacts (face_background, face_shirt);",
    // 16: Contacts and their mail by keys. An address is a row with an id of its own, one
    // contact's (the address unique, ignoring case); a message that came in names the address it
    // came from (`emails.from_address_id`), so its sender is that address's contact, and an
    // address that goes to another contact (merged, split off) takes its mail with it. One that
    // mail came from can't be deleted. The `senders` view goes: a sender is read through them.
    "DROP VIEW senders;
     CREATE TABLE addresses_new (
         id         INTEGER PRIMARY KEY AUTOINCREMENT,
         address    TEXT NOT NULL UNIQUE COLLATE NOCASE,
         contact_id INTEGER NOT NULL REFERENCES contacts (id) ON DELETE CASCADE,
         position   INTEGER NOT NULL DEFAULT 0
     );
     INSERT INTO addresses_new (address, contact_id, position)
     SELECT address, contact_id, position FROM contact_addresses
     ORDER BY contact_id, position, address;
     DROP TABLE contact_addresses;
     ALTER TABLE addresses_new RENAME TO contact_addresses;
     CREATE INDEX contact_addresses_by_contact ON contact_addresses (contact_id, position);
     ALTER TABLE emails ADD COLUMN from_address_id INTEGER REFERENCES contact_addresses (id);
     UPDATE emails SET from_address_id =
         (SELECT a.id FROM contact_addresses a WHERE a.address = trim(emails.from_address))
     WHERE role = 'received';
     DROP INDEX emails_by_sender;
     CREATE INDEX emails_by_sender ON emails (from_address_id);",
    // 17: A stale download or sync acknowledgement must never name a different row.
    "ALTER TABLE attachments RENAME TO old_attachments;
     CREATE TABLE attachments (
         id INTEGER PRIMARY KEY AUTOINCREMENT,
         email_id INTEGER NOT NULL REFERENCES emails (id) ON DELETE CASCADE,
         name TEXT NOT NULL,
         mime_type TEXT NOT NULL,
         size INTEGER NOT NULL CHECK (size >= 0),
         blob_id TEXT,
         path TEXT,
         content_id TEXT
     );
     INSERT INTO attachments (id, email_id, name, mime_type, size, blob_id, path, content_id)
     SELECT id, email_id, name, mime_type, size, blob_id, path, content_id FROM old_attachments;
     DROP TABLE old_attachments;
     CREATE INDEX attachments_by_email ON attachments (email_id);
     ALTER TABLE pending_changes RENAME TO old_changes;
     CREATE TABLE pending_changes (
         id INTEGER PRIMARY KEY AUTOINCREMENT,
         email_id INTEGER NOT NULL,
         change TEXT NOT NULL,
         created_at TEXT NOT NULL
     );
     INSERT INTO pending_changes (id, email_id, change, created_at)
     SELECT id, email_id, change, created_at FROM old_changes;
     DROP TABLE old_changes;
     CREATE INDEX pending_changes_by_email ON pending_changes (email_id, id);",
    // 18: News in drawers (Phase 5.5), as the inbox is: the news archive, the latest news (News
    // itself) and Read later, each a mailbox of its own. News kept in Get back to (`also_in`) is
    // in Read later now, there alone; `also_in` stays NULL from now on, and the server is told
    // of the messages that moved. The `also=` changes noted for it go: a `mailbox=` one after
    // them says where each message is.
    "INSERT INTO mailboxes (role, name) VALUES
         ('news_archive', 'News archive'), ('read_later', 'Read later');
     DELETE FROM pending_changes WHERE change LIKE 'also=%';
     INSERT INTO pending_changes (email_id, change, created_at)
     SELECT e.id, 'mailbox=read_later', strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
     FROM emails e JOIN threads t ON t.id = e.thread_id
     WHERE e.role = 'received' AND t.also_in IS NOT NULL
     ORDER BY e.id;
     UPDATE threads SET mailbox = 'read_later', also_in = NULL WHERE also_in IS NOT NULL;",
    // 19: Where a thread in Spam goes back to as it's marked not spam (Phase 5.8): the drawer it
    // was moved there from (`x`); none, mail that came in as spam, where new mail goes.
    "ALTER TABLE threads ADD COLUMN spam_from TEXT REFERENCES mailboxes (role);",
    // 20: Spammers (Phase 5.8): a new sender whose mail was marked spam (`x`, or as it came) is
    // one, in Contacts' Spammers rather than New senders, until it's not spam (`q` in Spam) or
    // they're approved, blocked or made a new sender again. A new sender with mail in Spam now
    // is one already.
    "ALTER TABLE contacts ADD COLUMN spam INTEGER NOT NULL DEFAULT 0;
     UPDATE contacts SET spam = 1
     WHERE NOT approved AND NOT blocked
       AND EXISTS (SELECT 1 FROM emails e
                   JOIN contact_addresses a ON a.id = e.from_address_id
                   JOIN threads t ON t.id = e.thread_id
                   WHERE a.contact_id = contacts.id AND e.role = 'received'
                     AND t.mailbox = 'junk');",
    // 21: Me (Phase 5.9): who mail is sent as is a contact, flagged `me` (one at most), first in
    // Approved: its name and primary address are the identity the settings had (Me
    // <me@example.com> without one), its other addresses mine too. A contact with that address
    // already (mail from myself) is me, known, its address made the primary; or a new one. The
    // identity's settings go: the contact has them now. The signatures stay as they are, mine.
    "ALTER TABLE contacts ADD COLUMN me INTEGER NOT NULL DEFAULT 0;
     CREATE UNIQUE INDEX contacts_me ON contacts (me) WHERE me;
     CREATE TEMP TABLE identity AS
     SELECT coalesce(nullif(trim((SELECT value FROM settings WHERE key = 'identity_name')), ''),
                     'Me') AS name,
            coalesce(nullif(lower(trim((SELECT value FROM settings
                                        WHERE key = 'identity_email'))), ''),
                     'me@example.com') AS address,
            (SELECT value FROM settings WHERE key = 'identity_name') IS NOT NULL AS named;
     UPDATE contacts SET me = 1, approved = 1, news = 0, blocked = 0, spam = 0,
         name = CASE WHEN (SELECT named FROM identity) OR trim(name) = ''
                THEN (SELECT name FROM identity) ELSE name END
     WHERE id = (SELECT contact_id FROM contact_addresses
                 WHERE address = (SELECT address FROM identity));
     UPDATE contact_addresses SET position = position + 1
     WHERE contact_id = (SELECT id FROM contacts WHERE me);
     UPDATE contact_addresses SET position = 0 WHERE address = (SELECT address FROM identity);
     INSERT INTO contacts (name, approved, me)
     SELECT name, 1, 1 FROM identity WHERE NOT EXISTS (SELECT 1 FROM contacts WHERE me);
     INSERT INTO contact_addresses (address, contact_id, position)
     SELECT address, (SELECT id FROM contacts WHERE me), 0 FROM identity
     WHERE NOT EXISTS (SELECT 1 FROM contact_addresses WHERE address = identity.address);
     DROP TABLE identity;
     DELETE FROM settings WHERE key IN ('identity_name', 'identity_email');",
    // 22. Check a server ID against pending deletions without scanning the offline queue.
    "CREATE INDEX pending_changes_by_change ON pending_changes (change);",
    // 23: JMAP (Phase 6). `sync_state`: the account it syncs with and how far it has got (the
    // server, the user, the session's account and identity, each type's state string, the push
    // stream's last event), each committed with what it covers. A message on the server keeps
    // its thread there (`jmap_thread_id`), its mailboxes and keywords as the server last said
    // them (space-separated ids, `server_mailboxes`; none: not on the server), its raw message's
    // blob and when it was sent. A change for the server counts its tries, its last error and
    // when to try again, so one that fails doesn't hold up the rest.
    "CREATE TABLE sync_state (
         key   TEXT PRIMARY KEY,
         value TEXT NOT NULL
     );
     ALTER TABLE emails ADD COLUMN jmap_thread_id TEXT;
     ALTER TABLE emails ADD COLUMN server_mailboxes TEXT;
     ALTER TABLE emails ADD COLUMN keywords TEXT;
     ALTER TABLE emails ADD COLUMN blob_id TEXT;
     ALTER TABLE emails ADD COLUMN sent_at TEXT;
     CREATE INDEX emails_by_jmap_thread ON emails (jmap_thread_id);
     CREATE INDEX emails_by_message_id ON emails (message_id);
     ALTER TABLE pending_changes ADD COLUMN attempts INTEGER NOT NULL DEFAULT 0;
     ALTER TABLE pending_changes ADD COLUMN last_error TEXT;
     ALTER TABLE pending_changes ADD COLUMN retry_at TEXT;",
    // 24: Whether the server said a message that came in passed DMARC for its From's domain
    // (`dmarc.rs`): 1, 0, or none, not asked (brought in before, or not from a server). Mail from
    // an address of mine loads remote content only with 1; the sync asks again for what it has
    // of mine with none.
    "ALTER TABLE emails ADD COLUMN dmarc_pass INTEGER;",
    // 25: A message's header section, as the server gave it (`headers.rs`): every field, in
    // order, raw. None: not asked for yet (brought in before, or not from a server), which the
    // sync asks for; empty: the server had none. What 24 kept is read from it now, as a message
    // shows (`dmarc.rs`), so a rule that changes needs nothing asked again.
    "ALTER TABLE emails DROP COLUMN dmarc_pass;
     ALTER TABLE emails ADD COLUMN headers TEXT;",
    // 26: Records (Phase 7.5, doc/remote-sync.md): what only this database had, kept on the
    // server too, a message each in its mailbox "Waterway" (`records.rs`). A contact with
    // anything mail can't give again has one (approved, in the news, blocked, a spammer, me, a
    // picture; edited or merged, `Store::keep_contact`), by a `uid` of its own, a tombstone once
    // it's gone; and one each for my signatures, the language rules, the words, the settings that
    // aren't the Mac's and the Trash's dates. Each has the revision and the server's message last
    // written or read, and the fields it had then (`fields`, JSON; a picture's digest and its blob
    // on the server, `picture`). Triggers count a change to what a record is made of in
    // `changed`, in the transaction that made it, whatever made it; the sync writes those whose
    // fields came out otherwise. `stale_records`: the server's messages of records superseded,
    // to destroy; `trash_dates`: when the threads the Trash's record names went there.
    "CREATE TABLE records (
         uid         TEXT PRIMARY KEY,
         kind        TEXT NOT NULL,
         contact_id  INTEGER UNIQUE,
         revision    INTEGER NOT NULL DEFAULT 0,
         jmap_id     TEXT,
         updated_at  TEXT,
         fields      TEXT,
         picture     TEXT,
         changed     INTEGER NOT NULL DEFAULT 1,
         merged_into TEXT,
         gone_at     TEXT
     );
     CREATE TABLE stale_records (jmap_id TEXT PRIMARY KEY);
     CREATE TABLE trash_dates (
         jmap_thread_id TEXT PRIMARY KEY,
         trashed_at     TEXT NOT NULL
     );
     INSERT INTO records (uid, kind) VALUES
         ('signatures', 'signatures'), ('language_rules', 'language_rules'),
         ('words', 'words'), ('settings', 'settings'), ('trash', 'trash');
     INSERT INTO records (uid, kind, contact_id)
     SELECT 'urn:uuid:' || lower(hex(randomblob(4)) || '-' || hex(randomblob(2)) || '-4' ||
                substr(hex(randomblob(2)), 2) || '-' || substr('89ab', 1 + (random() & 3), 1) ||
                substr(hex(randomblob(2)), 2) || '-' || hex(randomblob(6))),
            'contact', id
     FROM contacts
     WHERE approved OR news OR blocked OR spam OR me OR picture IS NOT NULL
     ORDER BY id;
     CREATE TRIGGER records_contact_added AFTER INSERT ON contacts
     WHEN NEW.approved OR NEW.news OR NEW.blocked OR NEW.spam OR NEW.me
          OR NEW.picture IS NOT NULL
     BEGIN
         INSERT INTO records (uid, kind, contact_id)
         VALUES ('urn:uuid:' || lower(hex(randomblob(4)) || '-' || hex(randomblob(2)) || '-4' ||
                     substr(hex(randomblob(2)), 2) || '-' ||
                     substr('89ab', 1 + (random() & 3), 1) ||
                     substr(hex(randomblob(2)), 2) || '-' || hex(randomblob(6))),
                 'contact', NEW.id);
     END;
     CREATE TRIGGER records_contact_changed AFTER UPDATE ON contacts
     WHEN NEW.name IS NOT OLD.name OR NEW.company IS NOT OLD.company
          OR NEW.approved IS NOT OLD.approved OR NEW.news IS NOT OLD.news
          OR NEW.blocked IS NOT OLD.blocked OR NEW.spam IS NOT OLD.spam OR NEW.me IS NOT OLD.me
          OR NEW.picture IS NOT OLD.picture OR NEW.face_background IS NOT OLD.face_background
          OR NEW.face_shirt IS NOT OLD.face_shirt
     BEGIN
         INSERT INTO records (uid, kind, contact_id)
         SELECT 'urn:uuid:' || lower(hex(randomblob(4)) || '-' || hex(randomblob(2)) || '-4' ||
                    substr(hex(randomblob(2)), 2) || '-' ||
                    substr('89ab', 1 + (random() & 3), 1) ||
                    substr(hex(randomblob(2)), 2) || '-' || hex(randomblob(6))),
                'contact', NEW.id
         WHERE (NEW.approved OR NEW.news OR NEW.blocked OR NEW.spam OR NEW.me
                OR NEW.picture IS NOT NULL)
           AND NOT EXISTS (SELECT 1 FROM records WHERE contact_id = NEW.id);
         UPDATE records SET changed = changed + 1 WHERE contact_id = NEW.id;
     END;
     CREATE TRIGGER records_contact_gone AFTER DELETE ON contacts
     BEGIN
         UPDATE records SET kind = 'tombstone', contact_id = NULL, changed = changed + 1,
             gone_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
         WHERE contact_id = OLD.id;
     END;
     CREATE TRIGGER records_address_added AFTER INSERT ON contact_addresses
     BEGIN
         UPDATE records SET changed = changed + 1 WHERE contact_id = NEW.contact_id;
     END;
     CREATE TRIGGER records_address_changed AFTER UPDATE ON contact_addresses
     BEGIN
         UPDATE records SET changed = changed + 1
         WHERE contact_id IN (OLD.contact_id, NEW.contact_id);
     END;
     CREATE TRIGGER records_address_gone AFTER DELETE ON contact_addresses
     BEGIN
         UPDATE records SET changed = changed + 1 WHERE contact_id = OLD.contact_id;
     END;
     CREATE TRIGGER records_rule_added AFTER INSERT ON language_rules
     BEGIN
         UPDATE records SET changed = changed + 1 WHERE uid = 'language_rules';
     END;
     CREATE TRIGGER records_rule_changed AFTER UPDATE ON language_rules
     BEGIN
         UPDATE records SET changed = changed + 1 WHERE uid = 'language_rules';
     END;
     CREATE TRIGGER records_rule_gone AFTER DELETE ON language_rules
     BEGIN
         UPDATE records SET changed = changed + 1 WHERE uid = 'language_rules';
     END;
     CREATE TRIGGER records_signature_added AFTER INSERT ON signatures
     BEGIN
         UPDATE records SET changed = changed + 1 WHERE uid = 'signatures';
     END;
     CREATE TRIGGER records_signature_changed AFTER UPDATE ON signatures
     BEGIN
         UPDATE records SET changed = changed + 1 WHERE uid = 'signatures';
     END;
     CREATE TRIGGER records_signature_gone AFTER DELETE ON signatures
     BEGIN
         UPDATE records SET changed = changed + 1 WHERE uid = 'signatures';
     END;
     CREATE TRIGGER records_learned_added AFTER INSERT ON learned_words
     BEGIN
         UPDATE records SET changed = changed + 1 WHERE uid = 'words';
     END;
     CREATE TRIGGER records_learned_gone AFTER DELETE ON learned_words
     BEGIN
         UPDATE records SET changed = changed + 1 WHERE uid = 'words';
     END;
     CREATE TRIGGER records_ignored_added AFTER INSERT ON ignored_words
     BEGIN
         UPDATE records SET changed = changed + 1 WHERE uid = 'words';
     END;
     CREATE TRIGGER records_ignored_gone AFTER DELETE ON ignored_words
     BEGIN
         UPDATE records SET changed = changed + 1 WHERE uid = 'words';
     END;
     CREATE TRIGGER records_setting_added AFTER INSERT ON settings
     WHEN NEW.key IN ('add_diacritics', 'full_dates')
     BEGIN
         UPDATE records SET changed = changed + 1 WHERE uid = 'settings';
     END;
     CREATE TRIGGER records_setting_changed AFTER UPDATE ON settings
     WHEN NEW.key IN ('add_diacritics', 'full_dates') AND NEW.value IS NOT OLD.value
     BEGIN
         UPDATE records SET changed = changed + 1 WHERE uid = 'settings';
     END;
     CREATE TRIGGER records_setting_gone AFTER DELETE ON settings
     WHEN OLD.key IN ('add_diacritics', 'full_dates')
     BEGIN
         UPDATE records SET changed = changed + 1 WHERE uid = 'settings';
     END;
     CREATE TRIGGER records_trash_added AFTER INSERT ON threads
     WHEN NEW.mailbox IS 'trash'
     BEGIN
         UPDATE records SET changed = changed + 1 WHERE uid = 'trash';
     END;
     CREATE TRIGGER records_trash_changed AFTER UPDATE ON threads
     WHEN (NEW.mailbox IS 'trash' OR OLD.mailbox IS 'trash')
          AND (NEW.mailbox IS NOT OLD.mailbox OR NEW.trashed_at IS NOT OLD.trashed_at)
     BEGIN
         UPDATE records SET changed = changed + 1 WHERE uid = 'trash';
     END;
     CREATE TRIGGER records_trash_gone AFTER DELETE ON threads
     WHEN OLD.mailbox IS 'trash'
     BEGIN
         UPDATE records SET changed = changed + 1 WHERE uid = 'trash';
     END;",
    // 27: the cards in the account's address book (`store/cards.rs`, doc/remote-sync.md):
    // each as the sync last saw it, by its id on the server: its uid, a person's or a group's,
    // whether Waterway made it (a record's contact's, or the News group), whose it is, its
    // addresses then, and what Waterway last wrote of what it owns on it.
    "CREATE TABLE cards (
         id TEXT PRIMARY KEY,
         uid TEXT NOT NULL,
         kind TEXT NOT NULL DEFAULT 'individual',
         ours INTEGER NOT NULL DEFAULT 0,
         contact_id INTEGER REFERENCES contacts(id) ON DELETE SET NULL,
         emails TEXT NOT NULL DEFAULT '[]',
         written TEXT
     );
     CREATE INDEX cards_contact ON cards(contact_id);",
    // 28: the address book written whenever the token reaches it, no longer asked about first
    // (`cards`), and read whole again, so each card made elsewhere that's one contact's is
    // kept in step with them (`Store::card_seen`).
    "DELETE FROM sync_state WHERE key IN ('cards', 'card_state');",
    // 29: up to how big square images are left out of a message's text (`images::small_squares`)
    // is a setting the settings' record keeps too, its triggers naming it with the others.
    "DROP TRIGGER records_setting_added;
     DROP TRIGGER records_setting_changed;
     DROP TRIGGER records_setting_gone;
     CREATE TRIGGER records_setting_added AFTER INSERT ON settings
     WHEN NEW.key IN ('add_diacritics', 'full_dates', 'small_squares')
     BEGIN
         UPDATE records SET changed = changed + 1 WHERE uid = 'settings';
     END;
     CREATE TRIGGER records_setting_changed AFTER UPDATE ON settings
     WHEN NEW.key IN ('add_diacritics', 'full_dates', 'small_squares')
          AND NEW.value IS NOT OLD.value
     BEGIN
         UPDATE records SET changed = changed + 1 WHERE uid = 'settings';
     END;
     CREATE TRIGGER records_setting_gone AFTER DELETE ON settings
     WHEN OLD.key IN ('add_diacritics', 'full_dates', 'small_squares')
     BEGIN
         UPDATE records SET changed = changed + 1 WHERE uid = 'settings';
     END;",
    // 30: when a thread last came where it is, or a message came into it (Phase 7.10): made,
    // moved to another mailbox, a message added or joining it, on this Mac's clock. Spam's
    // "Permanently delete all spam" leaves what came there in the last 30 seconds
    // (`store::SPAM_GRACE_SECONDS`), which nobody may have seen yet. None: before this was kept.
    "ALTER TABLE threads ADD COLUMN arrived_at TEXT;
     CREATE TRIGGER threads_arrived AFTER INSERT ON threads
     BEGIN
         UPDATE threads SET arrived_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
         WHERE id = NEW.id;
     END;
     CREATE TRIGGER threads_arrived_moved AFTER UPDATE OF mailbox ON threads
     WHEN NEW.mailbox IS NOT OLD.mailbox
     BEGIN
         UPDATE threads SET arrived_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
         WHERE id = NEW.id;
     END;
     CREATE TRIGGER threads_arrived_email AFTER INSERT ON emails
     BEGIN
         UPDATE threads SET arrived_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
         WHERE id = NEW.thread_id;
     END;
     CREATE TRIGGER threads_arrived_joined AFTER UPDATE OF thread_id ON emails
     WHEN NEW.thread_id IS NOT OLD.thread_id
     BEGIN
         UPDATE threads SET arrived_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
         WHERE id = NEW.thread_id;
     END;",
    // 31: a new sender's mail come in as spam (the server's filter), or moved to Junk by
    // another app, makes them a spammer again, as `x` does: a new sender with mail in Spam now is
    // one. Their mail in Sort through goes to Spam as the database opens
    // (`Store::file_spammers`).
    "UPDATE contacts SET spam = 1
     WHERE NOT approved AND NOT blocked AND NOT me AND NOT spam
       AND EXISTS (SELECT 1 FROM emails e
                   JOIN contact_addresses a ON a.id = e.from_address_id
                   JOIN threads t ON t.id = e.thread_id
                   WHERE a.contact_id = contacts.id AND e.role = 'received'
                     AND t.mailbox = 'junk');",
    // 32: indexes for a mailbox of 100,000 messages: a thread's messages by role (without it
    // SQLite goes through all the mail that came in for each thread), what a message deleted was
    // named by (its replies, the threads held out of its own: a foreign key looks for them), and
    // the mail whose headers are still to be asked for. The Trash's dates read from its record
    // (`trash_dates`) go for mail here that isn't in it: put there again, it would be deleted for
    // good by the old date. And the spammers' mail in Sort through, which 31 left to be filed as
    // the database opened, is filed again (`store::FILE_SPAMMERS`), in case it quit before that.
    "CREATE INDEX emails_by_thread_role ON emails (thread_id, role, received_at DESC, id DESC);
     CREATE INDEX emails_by_in_reply_to ON emails (in_reply_to) WHERE in_reply_to IS NOT NULL;
     CREATE INDEX threads_by_held_out_of ON threads (held_out_of) WHERE held_out_of IS NOT NULL;
     CREATE INDEX emails_without_headers ON emails (received_at)
         WHERE headers IS NULL AND jmap_id IS NOT NULL;
     DELETE FROM trash_dates
     WHERE jmap_thread_id IN (SELECT jmap_thread_id FROM emails)
       AND jmap_thread_id NOT IN (SELECT e.jmap_thread_id FROM threads t
                                  JOIN emails e ON e.thread_id = t.id
                                  WHERE t.mailbox = 'trash' AND e.jmap_thread_id IS NOT NULL);
     INSERT INTO settings (key, value) VALUES ('file_spammers', '1')
     ON CONFLICT (key) DO NOTHING;",
    // 33: Spam deletes for good what came there 30 days ago (`store::TRASH_DAYS`). What's there
    // since before that was kept (30) has its days from now.
    "UPDATE threads SET arrived_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
     WHERE mailbox = 'junk' AND arrived_at IS NULL;",
    // 34: whether I had a message's remote content load though it may not be from who it says
    // (`Store::load_remote`).
    "ALTER TABLE emails ADD COLUMN load_remote INTEGER NOT NULL DEFAULT 0;",
];

/// Takes the database to version `to` with `sql`, in one transaction, which it commits only if
/// every foreign key still finds its row.
pub(super) fn migrate(connection: &Connection, sql: &str, to: i64) -> Result<()> {
    let tx =
        rusqlite::Transaction::new_unchecked(connection, rusqlite::TransactionBehavior::Immediate)?;
    // A second connection may have completed the step while we waited for the write lock.
    let version: i64 = tx.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if version < to {
        tx.execute_batch(sql)?;
        tx.pragma_update(None, "user_version", to)?;
        let broken: i64 =
            tx.query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |row| {
                row.get(0)
            })?;
        if broken > 0 {
            bail!("{broken} rows refer to rows that aren't there");
        }
    }
    Ok(tx.commit()?)
}
