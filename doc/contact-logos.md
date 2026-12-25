# Phase 8.3: company logos for approved contacts (BIMI)

A plan, written 2026-12-25. Nothing of it is built yet.

## Context

[TASK.md](../TASK.md) asks to review automatic fetching of pictures for approved contacts, from Gravatar and the DNS standard, with a periodic check for updates. Nothing fetches any today: a contact has a picture chosen by hand (or from a Fastmail card), or a drawn face.

The operator decided:

- **BIMI only.** No Gravatar.
- **Who gets a logo:** any approved contact without a picture of their own, except addresses at public mail providers.
- **Logos stay on this Mac.** They aren't written to records or Fastmail's cards.

BIMI is a TXT record at `default._bimi.<domain>` naming an SVG logo. I checked live records: LinkedIn, eBay, PayPal, CNN, Apple and Amazon publish one with a logo URL. Google's has an empty `l=` and only a certificate, so it gives no logo here. GitHub has none.

## Behavior

- **Order:** their own picture, then the logo, then the drawn face. Spammers keep the pile. Me, new senders and blocked contacts never get a logo, even at a domain whose logo is already here.
- **Doubtful mail:** a message that may not be from who it says (`Store::doubt`) shows the face beside it, not the logo.
- **Checks:** as someone is approved or gets a new address, then every 7 days if a logo was found and every 30 if not, spread out so they don't all fall due together. A failed check (offline, timeout, server error) keeps the logo and retries after 1 hour, doubling up to a day. A definite "no" removes it.
- **Settings → Contact pictures:** a switch, "Show company logos", on by default. Off, it stops all lookups and deletes the logos. It's this Mac's own setting, shown with or without an account.
- **Contact editor:** Remove works on a logo too, and is remembered for that contact. "Use Logo" then brings it back. Choosing a picture always wins.
- **Merging:** a logo isn't a value to pick, like a drawn face. It follows the addresses.

## Core (`core/src/`)

1. **Migration 35** in `store/schema.rs`, appended:
   - `logos (url PRIMARY KEY, picture BLOB, checked_at)`, so a domain's contacts share one image.
   - `logo_lookups (address_id PRIMARY KEY REFERENCES contact_addresses(id) ON DELETE CASCADE, url, checked_at, due_at, failures)`. By address, because a record can pick a logo by the part before the `@`, and because merges and splits then carry it along.
   - `contacts.logo_off INTEGER NOT NULL DEFAULT 0`. No record trigger looks at it.
2. **`store/logos.rs`** (new):
   - `due_logos(now)`: addresses to check, only of approved, unblocked contacts who aren't me, have no picture and haven't had the logo removed.
   - `logo_checked(...)`: saves a result only if that id still has that address and still qualifies, and writes image bytes only if they changed. Logos nothing names are deleted.
   - `logos_shown()`: contact → logo URL, with the rules above applied, the first address in order that has one. `logo(url)` gives the PNG.
   - `next_logo_due()`, and the setting's getter and setter.
   - `contact_picture` and `has_picture` stay as they are, meaning their own only, so records, cards and merging need no change.
3. **`PictureEdit`** in `store/model.rs` gets `NoLogo` and `UseLogo`, handled in `save_contact`.
4. **`logos.rs`** (new): the thread, shaped like `sync::start`, with `Running { poke, stop }` and a channel saying `Changed`. It opens its own `Store`, checks one address at a time, remembers domains and URLs within a pass, and pauses briefly between requests. It never starts off screen. DNS and HTTP are passed in, so tests use fakes.
5. **`logos/bimi.rs`** (new), pure logic:
   - Parses the record: `v=BIMI1` first, `l=`, `a=`, `lps=`, unknown tags ignored. Other TXT records there (a wildcard's SPF, as fastmail.com has) are skipped. Two BIMI records count as none.
   - The domain first, then its organizational domain, found by walking up the DMARC records, so no public suffix list is needed.
   - `lps=` selectors, as the draft normalizes them.
   - DMARC must be enforced: `quarantine` or `reject`, no `sp=none`, and no `pct` under 100 with quarantine.
   - The list of mail providers, exact domains, with Slovak and Czech ones.
6. **`logos/dns.rs`** (new): TXT lookups through Apple's `dns_sd` (`DNSServiceQueryRecord`), with a deadline, telling "no such record" from "couldn't ask". No new dependency, and it works on an iPhone too. Behind `cfg(target_vendor = "apple")`, an error elsewhere.
7. **Fetching and drawing:** in `images.rs`, an HTTPS-only fetch, redirects included, up to 1 MB, using the agent's existing setup. SVG only, or SVGZ unpacked with a limit. `render_svg` gets a way to scale up, as many logos state no size. Drawn at `contact_picture::SIDE` (256), fitted whole, on white if it's see-through, and kept as PNG.

**Not checked:** the certificate (`a=`). It's optional in the draft, and these are senders already approved, at domains that enforce DMARC.

## App (`src/`)

- **`logos.rs`** (new): the global, started in `main.rs::started` and poked on `MailEvent::Changed`. On `Changed` it clears the logo cache and redraws.
- **`avatars.rs`**: `of` tries own, then logo, then `stand_in`. Who has a logo is read again after mail changes, as `forget_spammers` does. Images are kept by URL. A variant without the logo is for doubtful mail, used at `email_view.rs:877`.
- **`contact_editor.rs`**: `shown` also takes a logo. Remove and "Use Logo" as above.
- **`settings_page.rs`**: the section and switch, made like `render_diacritics`.

## Order of work

On `phase-8.3` from `main`, after `script/vm/start`. Each commit has its tests and `doc/guide.md` changes.

1. Store and migration.
2. BIMI, DNS, fetching and the thread.
3. Pictures on screen, Settings and the editor.
4. Docs: this file turned from a plan into how it works, the file tables in `doc/development.md`, the store skill, then WORK.md on its own.

## Verification

- **Core tests:** upgrading from 34; who's due and who's shown (approved, new, blocked, me, own picture, removed, switch off); merge, split and undo; logos adding nothing to `records_to_write` or `cards_to_write`; record parsing, `lps=`, the organizational domain and DMARC rules on made-up domains; found, none, failed and changed results with fakes; oversized, non-SVG, SVGZ and see-through images.
- **Off screen:** a new `logos` scenario on logos put in the database: the index, a thread, a doubtful message, Remove and Use Logo, a chosen picture winning, blocking, and the switch. Look at the screenshots, light and dark.
- **Live, by hand:** an ignored test that looks up a few well-known brands' public records, run once and not in CI.
- **Before each commit:** `cargo fmt`, `cargo fmt --check`, both Clippy runs, `cargo test`, `script/check-core`. Then `script/ui-test` and `script/vm/e2e core`, and `script/vm/e2e full` before merging. `script/stalwart test` once, to see that records and cards are unaffected.
- **At the end:** `script/preview` once. The sample senders have no logos, so to try it, add a contact with a made-up address at `linkedin.com` or `cnn.com`: the logo should replace the face within seconds.
