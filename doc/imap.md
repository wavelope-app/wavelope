# IMAP, SMTP and several accounts

A plan for [TASK.md](../TASK.md)'s "IMAP and STMP integration and multi account support", written 2026-12-26. Nothing of it is built yet. The use case is a Gmail account beside the Fastmail one, its spam folder included, signed in to with an app password.

## The questions

### Would the app's design have to compromise?

**The screens and the store, no. A few behaviors on IMAP accounts, yes.** Fastmail over JMAP loses nothing, as long as IMAP is a second engine beside it and not a common layer both are squeezed into.

It fits because the app only talks to SQLite. The sync already hands the store neutral values (`ServerEmail`, `Outgoing`, `Pending`), and a message already has a set of mailboxes and keywords, which is what Gmail's labels are. What JMAP's server does for us and IMAP's doesn't is work, not compromise: decoding MIME, building it, threading, and keeping track of where a message is.

These would be worse on an IMAP account:

| | JMAP | IMAP and SMTP |
|---|---|---|
| **Sending** | One request makes the message, sends it and files it in Sent | SMTP sends, and the copy in Sent is separate. If the connection drops after the text is sent but before the answer, only a server that files Sent itself (Gmail does) can tell us whether it went. Elsewhere we must ask, not send again |
| **Drafts** | A new revision refers to files already uploaded | Every revision uploads its files again. Drafts must go to the server less often |
| **Forwarding files** | The server attaches its own copy | They're downloaded, then uploaded |
| **News, blocked and new senders while the Mac is off** | A Sieve rule and the address book on Fastmail | Mail is filed when Wavelope next runs. The address book isn't reachable with an app password on Gmail |
| **Whether mail is from who it says** | Fastmail's word is taken | Gmail's can be, after its headers are checked. Any other server's isn't, so mail from my own address loads nothing remote there |
| **Records** (contacts, signatures, words) | On the server | Stay on the first JMAP account. With only IMAP accounts they stay on the Mac at first |

The larger change isn't IMAP but **several accounts**. One account per database is assumed throughout: `sync_state` has one server, each of our mailboxes has one server id, connecting another account replaces the mail, and mail is always from my first address. That work is the same if the second account is JMAP.

### Can attachments be downloaded only on demand?

**Yes.** It's in the base protocol, so every server has it. `BODYSTRUCTURE` gives each part's name, type, encoding and size without its content, and `BODY.PEEK[2]` then fetches that one part, without marking the message read. `BODY.PEEK[2]<0.262144>` fetches a piece ([RFC 9051](https://www.rfc-editor.org/rfc/rfc9051.html)), which gives us progress, cancelling and resuming.

Two details: the size stated is the encoded one, so a base64 file's is estimated (about 73% of it) until it's downloaded, and decoding is ours to do.

### Is IMAP efficient in terms of sync?

**Good enough, if the server has the right extensions, and less tidy than JMAP.** JMAP answers "what changed since this state?" in one request. In IMAP it depends:

| Server has | New mail | Read state, labels | Deletions |
|---|---|---|---|
| QRESYNC (Fastmail, Dovecot, Stalwart) | UIDs above the last | Only what changed | Listed on reconnecting, in one round trip |
| CONDSTORE only (Gmail) | The same | Only what changed | The message count shows there were some; then all UIDs are listed and compared |
| Neither | The same | Every message's flags read again | The same as Gmail |

- Listing 100,000 UIDs is under 1 MB, and is needed only when the count doesn't add up. Reading 100,000 messages' flags is about 5 MB, so without CONDSTORE the newest are read often and the rest once a day.
- State is kept per folder, not per account. **On Gmail three folders cover everything**: All Mail, Spam and Trash, with labels read as an attribute. A generic server needs one pass per folder.
- Push is `IDLE`, one folder per connection: All Mail or the inbox is told at once, Spam is asked every few minutes.
- An IMAP connection does one thing at a time, so there are up to three: sync, `IDLE`, and downloads while there are any. Gmail allows [15 at once](https://support.google.com/mail/answer/7126229) across all clients.

### Can it take the first sync of a big mailbox?

**Yes, and one part is simpler than today.** UIDs only go up and never shift, so going from the newest down by UID range can stop and go on anywhere, and doesn't need the check pass `Email/query`'s positions do. As now, only the text and headers are fetched, never the attachments.

**Gmail's daily limit is the constraint, not IMAP.** Google allows [2,500 MB a day down and 500 MB up](https://support.google.com/a/answer/1071518) over IMAP. Past it the account is suspended, typically for an hour and up to 24. (That page is Workspace's; we should assume the same for personal accounts.) At an assumed 50 KB of text and headers for each message, that's 50,000 messages a day at the very most.

So the backfill counts its bytes and stops for the day at 1,500 MB, saying so in Settings. That leaves room for new mail, attachments and other clients. A mailbox of 100,000 messages would take three to four days to be complete by that assumption, with the newest mail there in the first minutes.

## What was checked

On 2026-12-26, asking each server for its capabilities **before signing in**:

| Server | Password sign-in | Said before signing in |
|---|---|---|
| `imap.gmail.com` | Yes (`AUTH=PLAIN`) | `IDLE`, `X-GM-EXT-1` |
| `imap.fastmail.com` | Yes | `CONDSTORE`, `QRESYNC`, `MOVE`, `UIDPLUS`, `SPECIAL-USE`, `IDLE` |
| `imap.mail.yahoo.com` | Yes | `MOVE`, `UIDPLUS`, `OBJECTID`, `PARTIAL`, `IDLE`; no `CONDSTORE` |
| `imap.mail.me.com` | Yes | Little; the rest comes after signing in |
| `outlook.office365.com` | **No** (`LOGINDISABLED`, `XOAUTH2` only) | `MOVE`, `UIDPLUS`, `IDLE` |

- **Microsoft's accounts are out** until there's OAuth.
- **App passwords** need 2-Step Verification, and aren't there for accounts with Advanced Protection, with security keys only, or for some work and school accounts. Changing the Google password revokes them. Google [advises against them](https://support.google.com/accounts/answer/185833), so OAuth is likely to be needed one day.
- **Gmail has no QRESYNC** by [a Thunderbird developer's account](https://bugzilla.mozilla.org/show_bug.cgi?id=1124569), and has CONDSTORE. Google doesn't document either.
- **Gmail's own attributes** ([documented](https://developers.google.com/workspace/gmail/imap/imap-extensions)): `X-GM-MSGID`, one id for a message in every folder; `X-GM-THRID`, its thread; `X-GM-LABELS`, its labels, which can be stored too.
- **Gmail files what's sent over SMTP in Sent itself**, and [says not to save a copy](https://support.google.com/mail/answer/78892). Its SMTP server takes messages up to 35,882,577 bytes encoded, about 26 MB of files.

### To check on a real Gmail account first

These decide details below and can't be known without signing in. The first phase answers them, with a test account or the operator's leave:

1. The capabilities after signing in: `CONDSTORE`, `MOVE`, `UIDPLUS`, `ESEARCH`, `COMPRESS=DEFLATE`.
2. Whether a label changed on the web shows up in `CHANGEDSINCE`.
3. Whether custom keywords are kept (`PERMANENTFLAGS` with `\*`), and survive a move to Spam or Trash. If not, `wavelope_trashed_from_…` and its like stay on the Mac.
4. Whether `X-GM-MSGID` stays the same through Spam and Trash and back.
5. Whether SMTP keeps our Message-ID, and how soon the message is in Sent.
6. The order of Gmail's `Authentication-Results`, and what it does with a forged one under its own name.

## The design

### Two engines, one loop

`sync.rs` mixes the loop (waking, backing off, status, retries) with JMAP's requests. Split them: the loop stays, and what it asks for becomes a trait with two implementations, `sync/jmap/` and `sync/imap/`:

- connect, and what the account can do
- mailboxes, and making one
- changes since the state kept, applied a batch at a time
- a step of the backfill
- a batch of moves, read state and deletions
- a draft saved, a message sent
- listening for changes
- an attachment downloaded, with progress

The state is the engine's own: JMAP's string, or IMAP's `UIDVALIDITY`, `UIDNEXT` and `HIGHESTMODSEQ` for each folder. Records and cards stay in the JMAP engine.

Not done: IMAP dressed up as JMAP requests. It would have to imitate queries, blobs and `onSuccessUpdateEmail`, and hide the failures above.

### Accounts in the store

**One database, several accounts.** One inbox, one set of contacts, search and undo across all of it are what's asked for. A database for each account would make all of them hard.

- **`accounts`**: its id (never used again), kind, servers, username, name, order. The account there is becomes the first.
- **`emails.account_id`**, and `sync_state` by account. A move or a send goes to its own message's account.
- **`server_mailboxes`** (account, our mailbox, the server's id) takes over from `mailboxes.jmap_id`.
- **`imap_places`** (message, folder, `UIDVALIDITY`, UID): where a message is, as a UID changes when it's moved. If `UIDVALIDITY` changes, the folder is matched again by Gmail's id, or by Message-ID, date and size, without fetching the text.
- **The server's id** stays one unique column. Ids from accounts after the first are prefixed with the account (`2:…`), as are thread ids. JMAP ids can't have a colon ([RFC 8620 §1.2](https://www.rfc-editor.org/rfc/rfc8620.html#section-1.2)), so they never collide and `emails` needn't be rebuilt. `JmapEmailId` becomes `ServerId`, its check taking the prefix.
- **An attachment's `blob_id`** is the part's number and encoding on IMAP, looked up in the message's place as it is then.
- **Restoring** an earlier state (`recovery/restore.rs`) must keep accounts, places and folder state as the live database has them.

**Threads.** Gmail's by `X-GM-THRID`. On other servers by `References` and `In-Reply-To`, within the account. A thread doesn't span accounts at first.

**The same mail twice.** Gmail forwarding to Fastmail would show each message twice once both are connected. At first: turn the forwarding off, and the guide says so. Later, a copy with the same Message-ID, sender, date and text could be hidden behind the first, with actions done to both. Message-ID alone isn't enough, as anyone can write one and so hide another message.

### Gmail's mail, by its labels

| Wavelope | Gmail |
|---|---|
| Sort through | `\Inbox` |
| Archive | In All Mail with none of our labels |
| Sent, Drafts | `\Sent`, `\Draft` |
| Get back to, News, News archive, Read later, Blocked | Labels of those names, made when first needed |
| Spam, Trash | Their folders, moved to with `MOVE` |

- Other labels are left alone, as other mailboxes are now.
- Deleting for good is done in Trash only: expunging in All Mail merely archives.
- All Mail, Spam and Trash can be hidden from IMAP in Gmail's settings, and folders limited in size. If one is missing, Settings says which setting to change instead of syncing part of the mail in silence.
- On any other server a message is in one folder, found by `SPECIAL-USE` or its name.

**Spam**, the reason for this, needs nothing new: it's in Spam's drawer, and a new sender's makes them a spammer, as Fastmail's does. An approved sender's mail that Gmail put in Spam stays there to be found.

### Sending

- **From.** While writing, From is a menu of the accounts' addresses when there's more than one. A reply starts from the address its message was sent to; a new message, from the account chosen as default in Settings. A mockup comes first. `write_draft` takes the address instead of always my first.
- **The account follows From.** A draft whose From changes is removed from the old account's server and saved on the new one's.
- **My addresses** stay on my one contact. An account lists those it may send as: its username, and any added by hand, since Gmail changes a From it doesn't know.
- **Drafts on IMAP** go to the server when the editor closes or after a minute without typing, not 600 ms after a key, and files over 1 MB only when it closes. Gmail's 500 MB a day up would otherwise go on one draft with a large file. They're saved here as fast as ever.
- **A send whose answer was lost** is looked for in Gmail's Sent by its Message-ID. On another server the message says it may have been sent, and offers to send it again.
- **Bcc** goes in SMTP's envelope and is left out of the message.

### Trust

- `dmarc::authserv_of` goes by the message's account and gains Gmail (`mx.google.com`), once the sixth check above passes. Other servers stay as they are: their word isn't taken.
- TLS only, implicit (993, 465) or `STARTTLS` that must succeed. Plain connections only on loopback, for tests.
- The password is in the Keychain under the account's server, as the token is. It's never logged, nor are IMAP's sign-in lines.
- A server's answers are limited in size and nesting, as JMAP's are. Folder names and addresses are quoted or sent as literals, so nothing in them becomes a command.

### Libraries

Threads and blocking I/O over `native-tls`, as `jmap.rs`. No async runtime.

| For | Use | Why |
|---|---|---|
| IMAP | [`imap-proto`](https://crates.io/crates/imap-proto) 0.17 for parsing, and a small client of ours | It reads Gmail's three attributes, `MODSEQ`, `VANISHED` and `COPYUID`. It has no `ESEARCH`, which we'd read ourselves or do without. The [`imap`](https://crates.io/crates/imap) crate's stable version is old, its next has been in alpha long, and it gives only Gmail's labels |
| Decoding MIME | [`mail-parser`](https://crates.io/crates/mail-parser) | Headers, charsets and encodings, from Stalwart's makers |
| Building MIME | [`mail-builder`](https://crates.io/crates/mail-builder), without `gethostname` | The same |
| SMTP | [`lettre`](https://crates.io/crates/lettre), its SMTP transport only, without `hostname` | Maintained and widely used |

Both `hostname` features would put the Mac's name in outgoing mail.

### Settings

The account becomes a list with Add account. Adding never replaces mail; removing an account deletes its mail here, after asking. Choosing Gmail fills in the servers and links to the app passwords page. Each account has a status of its own. `config.toml` gets `[[accounts]]`, and `[account]` is still read.

## Order of work

Each phase works on its own and leaves the app no worse for JMAP. `phase-<number>` branches, numbers the operator's to give.

1. **Ask Gmail.** A small command, not shipped, that answers the six checks. This plan is corrected by them.
2. **Split the sync.** The trait, with JMAP behind it. Nothing changes: all tests pass as they are, the live ones too.
3. **Several accounts.** The migration, one engine for each account, Settings' list, From. Tested with two JMAP accounts on Stalwart, so none of it waits for IMAP.
4. **IMAP, reading.** Connecting, the backfill with its daily limit, changes, `IDLE`, attachments on demand. Gmail and generic. Read-only to the server, so it can be tried on a real account without risk.
5. **IMAP, writing.** Moves, read state, deletions, drafts, SMTP. Gmail can be used in full from here.
6. **Later, if wanted:** hiding copies, records on an IMAP account, OAuth for Google and Microsoft, a filter for one account's mail.

**If only the use case matters**, phases 1 to 4 already show Gmail's spam and inbox in Wavelope. What's done to that mail would stay on the Mac until phase 5, so 4 shouldn't be the last.

### Tests

- **A fake IMAP server** on loopback, as `sync/fake.rs` is for JMAP: Gmail's attributes, dropped connections, a changed `UIDVALIDITY`, malformed answers. No server we can run has Gmail's attributes.
- **Stalwart** speaks [IMAP with QRESYNC](https://stalw.art/docs/email/imap/overview). `script/stalwart` publishes its IMAP and SMTP ports on loopback too, through the same door, with its seal checked for them.
- The same scenarios run on both engines: a change here, a change there, both at once, a quit halfway.
- A mailbox of 100,000 messages, for time, memory and bytes.
- Migration and restore from a database with one account, with changes waiting.

## Decisions for the operator

1. **Gmail first, then generic IMAP?** Advised: build both paths in phase 4 but say only Gmail is supported until others are tried. Gmail's is the simpler one.
2. **Records only on the JMAP account at first?** Advised: yes. IMAP-only users keep them on one Mac, with the 30-day recovery.
3. **Forwarding turned off rather than copies hidden?** Advised: yes, at first.
4. **Is an app password enough for others?** It's enough for the operator and for trying it. For wide use, Google's OAuth would need its review of the app, which is worth looking into before promising Gmail support in the README.
