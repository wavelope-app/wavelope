//! Sample mail, before there's a server to sync with: a new database starts with it
//! (unless `--empty`). Times are relative to now, so the lists show today and yesterday. The
//! archive goes back more than a year, to page through.
//!
//! The people and companies are made up.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use anyhow::{Context as _, Result};
use chrono::{DateTime, Duration, Utc};

use crate::address::Address;
use crate::rich::TextFormat;
use crate::spelling::Language;
use crate::store::{Draft, EmailId, Incoming, Mailbox, Store, ThreadState};

pub mod pictures;
pub mod scenarios;

/// An attachment's content, made when the sample is stored (the mock blob store serves it).
enum Content {
    Pdf(&'static str),
    Text(&'static str),
    /// An image in the HTML part, by its content id (`cid:` in its `src`): drawn in the text,
    /// once its sender's approved. From `assets/sample/`.
    Inline(&'static [u8], &'static str),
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

/// HTML parts, by subject: a newsletter in layout tables (a hidden preview line, headings, a list,
/// links, images and a tracking pixel), an invoice with a table, a list of launches, a reply in
/// Gmail's style with the quote at the end, a new sender's with a logo. The other samples are text
/// only. Their images are inline (`cid:`), but the tracking pixel's: nothing loads from the web.
const HTML_PARTS: &[(&str, &str)] = &[
    (
        "Contract for the redesign",
        r#"<div dir="ltr"><div>Hi,</div><div><br></div><div>Attached is the contract for the
website redesign we talked about on Tuesday. The scope is the same as in the proposal: the
marketing site, the documentation and the new pricing page.</div><div><br></div><div>Could you
sign it by Friday? Then we can start on the 14th.</div><div><br></div><div>Thanks,</div>
<div>Maria</div><div><br></div><div>--</div><div>Maria Chen</div><div>Acme Design Studio</div>
</div><br><div class="gmail_quote"><div dir="ltr" class="gmail_attr">On Mon, Nov 23, 2026 at
9:14 AM Me &lt;<a href="mailto:me@example.com">me@example.com</a>&gt; wrote:<br></div>
<blockquote class="gmail_quote" style="margin:0px 0px 0px 0.8ex;border-left:1px solid
rgb(204,204,204);padding-left:1ex"><div dir="ltr">Hi Maria,<div><br></div><div>Thanks, this
looks great. Let's go with all three phases.</div></div></blockquote></div>"#,
    ),
    (
        "Issue #212: Local-first software, five years on, where sync still hurts, and three \
         libraries worth a look",
        r#"<!DOCTYPE html><html><head><title>The Weekly Byte</title><style>
.preheader { display: none !important; }
@media (max-width: 600px) { .wide { width: 100% !important; } }
</style></head><body>
<div class="preheader">Local-first, five years on &zwnj;&nbsp;&zwnj;&nbsp;&zwnj;&nbsp;&zwnj;</div>
<table width="100%" cellpadding="0" cellspacing="0"><tr><td align="center">
<table class="wide" width="600" cellpadding="0" cellspacing="0">
<tr><td><a href="https://weeklybyte.news/"><img src="cid:logo@weeklybyte.news"
  alt="The Weekly Byte" width="160" height="40"></a></td>
<td align="right"><a href="https://weeklybyte.news/212">View in the browser</a></td></tr>
<tr><td colspan="2"><h1>Local-first software, five years on</h1>
<p>This week: what local-first apps got right, where sync still hurts, and three libraries
worth a look.</p></td></tr>
<tr><td colspan="2"><a href="https://weeklybyte.news/212/crdts"><img
  src="cid:hero@weeklybyte.news" alt="Two laptops syncing over a plane's wifi"
  width="600" height="300"></a></td></tr>
<tr><td colspan="2">
<h2>1. CRDTs in practice</h2>
<p>Teams shipping <a href="https://weeklybyte.news/212/crdts">CRDT-based sync</a> report fewer
conflicts than they feared, and <b>more trouble with schema migrations</b>.</p>
<h2>2. SQLite everywhere</h2>
<p>From phones to edge servers, SQLite keeps turning up as the default store.</p>
<h2>3. Offline by default</h2>
<p><i>If it works on a plane, it works everywhere.</i></p>
<p>Libraries worth a look:</p>
<ul><li><a href="https://automerge.org/">Automerge</a>, CRDTs for JSON</li>
<li><a href="https://vlcn.io/">cr-sqlite</a>, CRDTs inside SQLite</li>
<li>Electric, sync for Postgres</li></ul>
</td></tr>
<tr><td colspan="2" align="center">
<a href="https://weeklybyte.news/mastodon"><img src="cid:mastodon@weeklybyte.news" width="24"
  height="24"></a>
<p><a href="https://weeklybyte.news/unsubscribe">Unsubscribe</a> ·
<a href="https://weeklybyte.news/preferences">Preferences</a></p></td></tr>
</table></td></tr></table>
<img src="cid:open@weeklybyte.news" alt="">
<img src="https://t.weeklybyte.news/open.gif" width="1" height="1" alt="">
</body></html>"#,
    ),
    (
        "5 Rust roles that match your profile",
        r#"<p>Hi there!</p>
<p>We found 5 new Rust roles that match your profile:</p>
<ul><li>Senior Rust Engineer, remote (EU)</li><li>Systems Engineer, Berlin</li>
<li>Staff Engineer, Vienna</li></ul>
<p>Click through to see the salaries. Tracking pixels and logos aren't loaded until you approve
this sender.</p>
<p>Emma</p>
<p><img src="cid:logo@talenthub.io" alt="TalentHub" width="120" height="32"></p>"#,
    ),
    (
        "Faktúra 2026/11",
        r#"<div>Dobrý deň,</div><div><br></div>
<div>v prílohe posielam faktúru za vedenie účtovníctva za november. Splatnosť je
<b>14 dní</b>.</div><div><br></div>
<table cellpadding="4">
<tr><th align="left">Položka</th><th align="right">Počet</th><th align="right">Cena</th></tr>
<tr><td>Vedenie účtovníctva, november</td><td align="right">1</td>
<td align="right">180,00 €</td></tr>
<tr><td>Spracovanie miezd</td><td align="right">3</td><td align="right">45,00 €</td></tr>
<tr><td><b>Spolu</b></td><td></td><td align="right"><b>225,00 €</b></td></tr>
</table><div><br></div>
<div>Zároveň pripomínam, že do konca decembra potrebujem doklady za posledný štvrťrok.</div>
<div><br></div><div>S pozdravom<br>Tomáš Kováč</div>"#,
    ),
    (
        "Today's top launches: a calmer email client, and more",
        r#"<p>Top launches today:</p>
<ol><li><a href="https://launchpad.example/tidewater"><b>Tidewater</b></a>: an email client
that hides the noise</li>
<li><a href="https://launchpad.example/shelf"><b>Shelf</b></a>: a bookmark manager for people
who never read their bookmarks</li>
<li><a href="https://launchpad.example/quiet-hours"><b>Quiet Hours</b></a>: Do Not Disturb that
learns your week</li></ol>
<p style="color:#888">You're getting this because you signed up at
<a href="https://launchpad.example/">launchpad.example</a>.</p>"#,
    ),
];

/// A sample's HTML part, if it has one.
fn html_part(subject: &str) -> &'static str {
    HTML_PARTS
        .iter()
        .find(|(of, _)| *of == subject)
        .map_or("", |(_, html)| html)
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

/// Blocked senders: their mail is in Blocked.
const BLOCKED: &[&str] = &["kevin@growthloop-mail.com"];

/// Spammers: new senders I marked so (`x`), each with mail in Spam. Mail come in as spam alone
/// makes no one a spammer; the sample says who was.
const SPAMMERS: &[&str] = &[
    "security@paypa1-verify.com",
    "claims@lottery-intl.biz",
    "info@vyhra-dnes.sk",
    "maria@acme-design.co",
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
               can start on the 14th.\n\nThanks,\nMaria\n\n--\nMaria Chen\nAcme Design Studio\n\n\
               On Mon, Nov 23, 2026 at 9:14 AM Me <me@example.com> wrote:\n> Hi Maria,\n>\n> \
               Thanks, this looks great. Let's go with all three phases.\n",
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
        attachments: &[(
            "talenthub-logo.png",
            "image/png",
            Content::Inline(
                include_bytes!("../assets/sample/talenthub-logo.png"),
                "logo@talenthub.io",
            ),
        )],
    },
    // MARK: Inbox, read
    Sample {
        mailbox: Mailbox::Inbox,
        seen: true,
        from: ("Peter Horváth", "peter@horvath.sk"),
        to: "Me <me@example.com>, Jana Nováková <jana.novakova@zoznam.sk>, Lucia Urbanová \
             <lucia@urbanova.sk>",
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
        // Tom's notes, forwarded as Gmail does: on a part of the sheet of their own.
        body: "Hi,\n\nTom's notes on the moodboard for the redesign, below. I agree with all \
               three: shall we go with them?\n\nMaria\n\n---------- Forwarded message ---------\nFrom: Tom \
               Baker <tom@acme-design.com>\nDate: Mon, Dec 7, 2026 at 4:12 PM\nSubject: \
               Moodboard for the new site\nTo: Maria Chen <maria@acme-design.com>\n\n\n\
               Maria,\n\nI had a look at the moodboard. Three things:\n\n1. The blues are \
               great, but the darkest one fights with the logo.\n2. More white space around \
               the headings.\n3. The wave works best small, as a divider.\n\nTom",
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
    // MARK: Get back to
    Sample {
        mailbox: Mailbox::Later,
        seen: true,
        from: ("Tomáš Kováč", "tomas@kovac-uctovnictvo.sk"),
        to: ME,
        subject: "Daňové priznanie: doklady",
        body: "Dobrý deň,\n\ndo konca januára potrebujem potvrdenie o príjmoch a výpisy z \
               účtu za celý rok, aby sme stihli podať daňové priznanie včas.\n\nS \
               pozdravom\nTomáš Kováč",
        hours_ago: 24. * 3.,
        remote_images: 0,
        attachments: &[],
    },
    // MARK: News
    Sample {
        mailbox: Mailbox::News,
        seen: false,
        from: ("The Weekly Byte", "hello@weeklybyte.news"),
        to: ME,
        subject: "Issue #212: Local-first software, five years on, where sync still hurts, \
                  and three libraries worth a look",
        body: "This week: what local-first apps got right, where sync still hurts, and three \
               libraries worth a look.\n\n1. CRDTs in practice\nTeams shipping CRDT-based sync \
               report fewer conflicts than they feared, and more trouble with schema \
               migrations.\n\n2. SQLite everywhere\nFrom phones to edge servers, SQLite keeps \
               turning up as the default store.\n\n3. Offline by default\nIf it works on a \
               plane, it works everywhere.",
        hours_ago: 4.,
        remote_images: 9,
        attachments: &[
            (
                "logo.png",
                "image/png",
                Content::Inline(
                    include_bytes!("../assets/sample/weekly-byte-logo.png"),
                    "logo@weeklybyte.news",
                ),
            ),
            (
                "hero.png",
                "image/png",
                Content::Inline(
                    include_bytes!("../assets/sample/weekly-byte-hero.png"),
                    "hero@weeklybyte.news",
                ),
            ),
            (
                "mastodon.png",
                "image/png",
                Content::Inline(
                    include_bytes!("../assets/sample/weekly-byte-mastodon.png"),
                    "mastodon@weeklybyte.news",
                ),
            ),
            // A tracking pixel that doesn't say its size: 1 × 1, once it's loaded.
            (
                "open.gif",
                "image/gif",
                Content::Inline(
                    include_bytes!("../assets/sample/weekly-byte-open.gif"),
                    "open@weeklybyte.news",
                ),
            ),
        ],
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
        from: ("Maria Chen", "maria@acme-design.co"),
        to: ME,
        subject: "Invoice overdue - action required",
        body: "Hi,\n\nFollowing up on the contract: the first invoice is overdue. Open the \
               attached document to see the details and pay today to avoid a late fee.\n\nMaria",
        hours_ago: 70.,
        remote_images: 1,
        attachments: &[(
            "invoice-8812.pdf",
            "application/pdf",
            Content::Pdf("Not a real invoice."),
        )],
    },
    // MARK: Blocked
    Sample {
        mailbox: Mailbox::Blocked,
        seen: false,
        from: ("Kevin from GrowthLoop", "kevin@growthloop-mail.com"),
        to: ME,
        subject: "Quick question about your signups",
        body: "Hi,\n\nI came across your project and had to ask: who handles your growth? We \
               help indie apps triple their signups in 90 days, or you don't pay.\n\nWorth a \
               15-minute call this week?\n\nKevin",
        hours_ago: 20.,
        remote_images: 3,
        attachments: &[],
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
        to: "team@millerlabs.io",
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
    // A thread of long messages, longer than the page: Sarah's roadmap, a question about it
    // (sent) and her answer, the newest in the archive.
    Sample {
        mailbox: Mailbox::Archive,
        seen: true,
        from: ("Sarah Miller", "sarah@millerlabs.io"),
        to: ME,
        subject: "Roadmap for 2027",
        body: "Hi,\n\nHere's the first full draft of the roadmap for next year, as promised \
               after Thursday's call. It's long, sorry: I'd rather we argue about it now than in \
               March. Read it when you have a quiet hour, not between meetings.\n\nWhere we \
               are\n\nWe end the year with revenue up about 30% on last year, almost all of it \
               from the annual plans. Churn is flat at a little under 2% a month, which is fine \
               but not great: most of the people who leave do it in their first six weeks, and \
               most of them never set up sync on a second device. Support grew faster than \
               revenue, mainly questions about sync conflicts and about importing from other \
               apps. We answered almost all of them within a day, but only because you and I \
               kept answering them at night.\n\nThe big themes\n\n1. Sync that nobody has to \
               think about. Right now sync is good when it works and confusing when it doesn't. \
               The conflict dialog is the most complained-about screen in the app, by far. I \
               want the first half of the year to go into a rewrite of the sync engine on top of \
               the new storage layer, with conflicts resolved on their own wherever we can and \
               explained plainly where we can't.\n\n2. The first week. If people who set up a \
               second device stay, then the first week should get them there. That means an \
               onboarding that's about their data, not a tour of the toolbar: import first, then \
               sync, then the rest, with a person to write to when it goes wrong.\n\n3. Pricing. \
               The monthly plan is cheap next to the annual one, and the team plan is a \
               spreadsheet and three emails. I'd like a proper team plan, with invoices, by the \
               summer.\n\n4. Platform. Windows keeps coming up in sales calls. I don't think we \
               should build it next year, but I think we should decide, with numbers, whether we \
               build it in 2028.\n\nThe quarters\n\nQ1: the sync rewrite starts; the storage \
               migration ships first, on its own. The new onboarding designed and tried with ten \
               customers. The second support person hired.\n\nQ2: the new sync engine in beta \
               with the people who complain about it most (they've earned it). Onboarding ships. \
               Pricing research: interviews and a survey.\n\nQ3: the new sync for everyone, the \
               old one switched off by the end of the quarter. The team plan with invoices.\n\n\
               Q4: the Windows decision, the year in review, and whatever we got wrong above.\n\n\
               What I'm not sure about\n\nThe sync rewrite is the riskiest part by far. If it \
               slips, everything after it slips. One way to make it safer is to do it in two \
               steps: the storage layer and conflicts resolved on their own first, the new \
               protocol later. It's slower overall, but each step can ship by itself and we \
               learn from the first before we start the second. I lean that way, but you know \
               the code better than I do.\n\nI'm also not sure we can do onboarding and pricing \
               at the same time with the people we have. If something has to wait, I'd let \
               pricing wait: it's money, but the first week is where we lose people, and every \
               month we wait there costs us more than the cheap monthly plan does.\n\nNext \
               steps\n\nCould you go through it and mark what you disagree with? A rough \
               estimate for the sync work would help too, even a range. I'd like a version we \
               both believe in before the planning day on the 15th, so the team gets one plan \
               and not two opinions.\n\nThanks,\nSarah",
        hours_ago: 30.,
        remote_images: 0,
        attachments: &[],
    },
    // Unread, archived as it came: it's marked read only once it's been read to its end.
    Sample {
        mailbox: Mailbox::Archive,
        seen: false,
        from: ("Sarah Miller", "sarah@millerlabs.io"),
        to: ME,
        subject: "Re: Roadmap for 2027",
        body: "Hi,\n\nGood questions, and the answers got long, so here they are with everything \
               else I've been thinking about since Thursday.\n\nThe storage migration\n\nThe end \
               of January is fine. Better than fine: I'd rather it went out after the holidays, \
               when people are back and we're all here to answer them. Shipping a migration just \
               before Christmas and then leaving for two weeks is how we spent last Christmas, \
               and I'm not doing that again. So: code complete before the break, a beta with the \
               volunteers in the second week of January, and everyone by the end of the month if \
               the beta is quiet. If it isn't quiet, it waits, and nothing else in Q1 depends on \
               it but the sync work.\n\nPricing\n\nI own the pricing page until the research is \
               done, and then whoever does the team plan owns it with me. I don't want to change \
               prices in the middle of the interviews: the people we talk to would see the page \
               change under them and we'd learn nothing. So the page stays as it is until the \
               summer, apart from the comparison table, which is wrong about the storage limits \
               and has been since August.\n\nThe sync estimate\n\nI asked around about how other \
               teams did their sync rewrites. Everyone I talked to said the same two things: it \
               took about twice as long as they planned, and what took longest wasn't the \
               protocol but moving the old data and the old clients over. That matches what you \
               said on Thursday. So my plan is to assume the two steps, and plan for the first \
               one to take the whole of Q1 and half of Q2, with the second in Q3. If the first \
               goes faster, we bring the second forward. If it goes slower, we move the Windows \
               decision to 2028 and tell the sales team now, not in October.\n\nHiring\n\nWe \
               need the second support person in January at the latest, before the migration \
               goes out. I'd like someone who can read a crash log and write a good bug report, \
               not only answer emails. The job post is in the shared folder: could you add a \
               paragraph about the kind of questions they'd see about sync? You know them better \
               than anyone.\n\nI'd also like to start looking for a designer for the onboarding, \
               even part time. The last onboarding was designed by the two of us in a weekend, \
               and it shows.\n\nWhat success looks like\n\nBy the end of the year: churn in the \
               first six weeks halved, sync conflicts a support topic we see once a week instead \
               of every day, a team plan that a team can buy without writing to us, and a clear \
               yes or no on Windows. If we get three of those four, I'll be happy. If we get all \
               four, the planning day next year is on me, somewhere with a view.\n\nNext\n\nI'll \
               fold your answers and these into the document over the weekend and send round the \
               version for the planning day on Monday. If anything here is wrong, tell me before \
               then: it's much easier to change a draft than a plan the whole team has read.\n\n\
               Sarah",
        hours_ago: 2.,
        remote_images: 0,
        attachments: &[],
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
    SentSample {
        to: "Sarah Miller <sarah@millerlabs.io>",
        subject: "Re: Roadmap for 2027",
        body: "Hi Sarah,\n\nThanks, that's a lot to take in, in a good way. Two quick questions \
               before I read it properly tonight: does the storage migration have to ship before \
               the holidays, or is the end of January fine? And who owns the pricing page while \
               you're doing the interviews?",
        language: Language::EnglishUs,
        hours_ago: 29.,
        answers: Some("Roadmap for 2027"),
    },
];

/// Messages that came in the thread of another (subject, the subject of the thread's message
/// it follows): Maria's contract answers the reply to her proposal, and Sarah's answer the
/// question about her roadmap. The first is one that came in; the second is the one sent, when
/// both have it ("Re: Roadmap for 2027"). A lookalike of Maria's address wrote in her thread too,
/// an invoice that came in as spam: it's held out of the thread, in Spam (`Store::hold_out`).
/// News's archive and Read later: an older issue of two of the newsletters in each, put there
/// after everything else, so the rest keep their ids.
const NEWS_KEPT: &[Sample] = &[
    Sample {
        mailbox: Mailbox::NewsArchive,
        seen: true,
        from: ("Launchpad Daily", "daily@launchpad.example"),
        to: ME,
        subject: "Today's top launches: a habit tracker that forgives, and more",
        body: "Top launches today:\n\n1. Streakless: habits without the guilt\n2. Pantry: \
               what's in the fridge, before it's too late\n3. Slowcast: podcasts at the pace \
               of a walk",
        hours_ago: 24. * 4.,
        remote_images: 12,
        attachments: &[],
    },
    Sample {
        mailbox: Mailbox::ReadLater,
        seen: false,
        from: ("Denník Ráno", "newsletter@dennikrano.sk"),
        to: ME,
        subject: "Víkendové čítanie: dlhé texty na pokojné ráno",
        body: "Dobré ráno,\n\nna víkend sme vybrali tri dlhšie texty: o horských chatách, \
               ktoré sa vracajú k životu, o vlakoch naprieč Európou a o tom, prečo nám chýba \
               ticho.\n\nPríjemné čítanie želá redakcia.",
        hours_ago: 24. * 2.,
        remote_images: 5,
        attachments: &[],
    },
];

const THREADED: &[(&str, &str)] = &[
    (
        "Contract for the redesign",
        "Re: Proposal: website redesign",
    ),
    ("Re: Roadmap for 2027", "Re: Roadmap for 2027"),
    (
        "Invoice overdue - action required",
        "Proposal: website redesign",
    ),
];

/// Who else had a message, and where its replies go, by subject (`memo.rs` shows them at the top
/// of its sheet): Cc, then Reply-To. Maria's moodboard asks for replies at her studio's address
/// (the same domain: gray); the lookalike's invoice, at an address of another domain (red).
const HEADERS: &[(&str, &str, &str)] = &[
    (
        "Moodboard for the new site",
        "Sarah Miller <sarah@millerlabs.io>",
        "Acme Design Studio <hello@acme-design.com>",
    ),
    (
        "Invoice overdue - action required",
        "",
        "Maria Chen <maria.chen.payments@gmail.com>",
    ),
];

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
        // The messages by subject, to put replies in their threads: all of them (one sent
        // after one that came in with the same subject takes its place), and those that came in.
        let mut by_subject: HashMap<&str, EmailId> = HashMap::new();
        for (index, sample) in SAMPLES.iter().enumerate() {
            let (cc, reply_to) = HEADERS
                .iter()
                .find(|(subject, _, _)| *subject == sample.subject)
                .map_or(("", ""), |&(_, cc, reply_to)| (cc, reply_to));
            let id = store.insert_incoming(&Incoming {
                mailbox: sample.mailbox,
                thread: None,
                seen: sample.seen,
                from: Address::new(sample.from.0, sample.from.1),
                reply_to,
                to: sample.to,
                cc,
                subject: sample.subject,
                text: sample.body,
                html: html_part(sample.subject),
                format: TextFormat::default(),
                remote_images: sample.remote_images,
                received_at: ago(sample.hours_ago),
                jmap_id: None,
                bcc: "",
                message_id: None,
                references: "",
            })?;
            by_subject.insert(sample.subject, id);
            for (number, (name, mime_type, content)) in sample.attachments.iter().enumerate() {
                let data = match content {
                    Content::Pdf(text) => pdf(text),
                    Content::Text(text) => text.as_bytes().to_vec(),
                    Content::Inline(data, _) => data.to_vec(),
                };
                let blob_id = format!("sample-{index}-{number}");
                store.add_mock_blob(&blob_id, &data)?;
                let attachment =
                    store.add_attachment(id, name, mime_type, data.len() as u64, Some(&blob_id))?;
                if let Content::Inline(_, content_id) = content {
                    store.set_content_id(attachment, content_id)?;
                }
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
                thread: None,
                seen: true,
                from: Address::new("Forge", "notifications@forge.dev"),
                reply_to: "",
                to: ME,
                cc: "",
                subject,
                text: &body,
                html: "",
                format: TextFormat::default(),
                remote_images: 1,
                received_at: ago(24. * (0.3 + index as f64 * NOTIFICATION_DAYS_APART)),
                jmap_id: None,
                bcc: "",
                message_id: None,
                references: "",
            })?;
        }
        // The trash: a message deleted, and one of mine (a draft discarded is deleted for good).
        let deleted = store.insert_incoming(&Incoming {
            mailbox: Mailbox::Inbox,
            thread: None,
            seen: true,
            from: Address::new("Sarah Miller", "sarah@millerlabs.io"),
            reply_to: "",
            to: ME,
            cc: "",
            subject: "Lunch moved to Thursday",
            text: "Hey,\n\nSomething came up on Wednesday, can we do Thursday instead? Same \
                   place, 12:30.\n\nSarah",
            html: "",
            format: TextFormat::default(),
            remote_images: 0,
            received_at: ago(24. * 6.),
            jmap_id: None,
            bcc: "",
            message_id: None,
            references: "",
        })?;
        let trash = |id| -> Result<()> {
            let thread = store.thread_of(id)?.context("the message is gone")?;
            store.set_thread_state(thread, ThreadState::at(Mailbox::Trash))?;
            Ok(())
        };
        trash(deleted)?;
        // As the server has mine sent from elsewhere: nothing waiting to be sent.
        let mine = store.insert_incoming(&Incoming {
            mailbox: Mailbox::Sent,
            thread: None,
            seen: true,
            from: Address::new("Me", "me@example.com"),
            reply_to: "",
            to: "Sarah Miller <sarah@millerlabs.io>",
            cc: "",
            subject: "Parking on Thursday",
            text: "Hi Sarah,\n\nThe garage is closed on Thursday: park on the street, the blue \
                   zone is free after noon.",
            html: "",
            format: TextFormat::default(),
            remote_images: 0,
            received_at: ago(24. * 5.),
            jmap_id: None,
            bcc: "",
            message_id: None,
            references: "",
        })?;
        trash(mine)?;
        let flag = |address: &str, approved, news, blocked| -> Result<()> {
            if let Some(contact) = store.contact_of(address)? {
                store.set_sender_flags(contact, approved, news, blocked)?;
            }
            Ok(())
        };
        for &(address, news) in SENDERS {
            flag(address, true, news, false)?;
        }
        for &address in BLOCKED {
            flag(address, false, false, true)?;
        }
        for &address in SPAMMERS {
            let contact = store.contact_of(address)?.context("a spammer who wrote")?;
            store.set_sender_spam(contact, true)?;
        }
        let came_in = by_subject.clone();

        for sent in SENT {
            let draft = Draft {
                to: sent.to.into(),
                cc: String::new(),
                bcc: String::new(),
                subject: sent.subject.into(),
                body: sent.body.into(),
                rich: None,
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
            if let (Some(&id), Some(&follows)) = (came_in.get(subject), by_subject.get(follows))
                && let Some(thread) = store.thread_of(follows)?
            {
                store.join_thread(id, thread)?;
            }
        }
        store.save_draft(
            None,
            &Draft {
                to: "Peter Horváth <peter@horvath.sk>".into(),
                cc: String::new(),
                bcc: String::new(),
                subject: "Re: Chata cez Silvestra".into(),
                body: "Super, beriem aj sánky. Koľko nás bude?".into(),
                rich: None,
                language: Language::Slovak,
                in_reply_to: by_subject.get("Chata cez Silvestra").copied(),
            },
            ago(5.),
        )?;
        for sample in NEWS_KEPT {
            store.insert_incoming(&Incoming {
                mailbox: sample.mailbox,
                thread: None,
                seen: sample.seen,
                from: Address::new(sample.from.0, sample.from.1),
                reply_to: "",
                to: sample.to,
                cc: "",
                subject: sample.subject,
                text: sample.body,
                html: "",
                format: TextFormat::default(),
                remote_images: sample.remote_images,
                received_at: ago(sample.hours_ago),
                jmap_id: None,
                bcc: "",
                message_id: None,
                references: "",
            })?;
        }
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

/// Gives me the signatures in the JSON file at `path` (the preview's,
/// `references/mail/signatures.json`, outside Git), in place of the sample's: an object of
/// language codes to signatures, `{"en_US": "--\nMe", "sk_SK": "--\nJa"}`. A language it
/// doesn't name keeps its own. Nothing's given if any code isn't a language's. Returns how many.
pub fn give_signatures(store: &Store, path: &Path) -> Result<usize> {
    let file = std::fs::read_to_string(path).with_context(|| format!("read {}", path.display()))?;
    let signatures: BTreeMap<String, String> =
        serde_json::from_str(&file).with_context(|| format!("read {}", path.display()))?;
    let signatures = (signatures.iter())
        .map(|(code, signature)| match Language::from_code(code) {
            Some(language) => Ok((language, signature)),
            None => Err(anyhow::anyhow!("{code} isn't a language: en_US or sk_SK")),
        })
        .collect::<Result<Vec<_>>>()?;
    for (language, signature) in &signatures {
        store.set_signature(*language, signature)?;
    }
    Ok(signatures.len())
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
    use crate::rich;

    #[test]
    fn my_signatures_from_a_file_take_the_samples_place() {
        let store = Store::open_in_memory().unwrap();
        seed_signatures(&store).unwrap();
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("signatures.json");
        std::fs::write(&path, r#"{"sk_SK": "--\nJa, Me"}"#).unwrap();
        assert_eq!(give_signatures(&store, &path).unwrap(), 1);
        assert_eq!(store.signature(Language::Slovak).unwrap(), "--\nJa, Me");
        assert_eq!(
            store.signature(Language::EnglishUs).unwrap(),
            "Best regards,\nMe",
            "not named: kept"
        );
        // A code that isn't a language's: nothing given.
        std::fs::write(&path, r#"{"en_US": "Me", "de_DE": "Ich"}"#).unwrap();
        assert!(give_signatures(&store, &path).is_err());
        assert_eq!(
            store.signature(Language::EnglishUs).unwrap(),
            "Best regards,\nMe"
        );
        assert!(give_signatures(&store, &folder.path().join("none.json")).is_err());
    }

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
        // The lookalike's invoice, written in it, is held out of it, in Spam: "Wrote in" the
        // proposal's thread.
        let spam = store.emails(Mailbox::Junk, 10).unwrap();
        let lookalike = spam
            .iter()
            .find(|email| email.subject == "Invoice overdue - action required")
            .unwrap();
        assert_eq!(lookalike.thread_size, 1);
        let held = store.email(lookalike.id).unwrap().unwrap();
        assert_eq!(held.held_out_of, Some(contract.thread_id));
        // It opens there after my reply, which it came after.
        let (at, subject) = store.written_in(held.thread_id).unwrap().unwrap();
        assert_eq!(subject, "Proposal: website redesign");
        assert_eq!(
            store.email(at).unwrap().unwrap().subject,
            "Re: Proposal: website redesign"
        );
        // Sarah's roadmap, the question about it and her answer, the newest in the archive: the
        // roadmap and the answer each longer than a page, the answer unread.
        let answer = &store.emails(Mailbox::Archive, 1).unwrap()[0];
        assert_eq!(answer.subject, "Re: Roadmap for 2027");
        assert!(!answer.seen);
        let roadmap: Vec<(Mailbox, usize)> = store
            .thread(answer.id)
            .unwrap()
            .into_iter()
            .map(|email| {
                let body = store.email(email.id).unwrap().unwrap().body;
                (email.mailbox, body.len())
            })
            .collect();
        assert_eq!(
            roadmap
                .iter()
                .map(|(mailbox, _)| *mailbox)
                .collect::<Vec<_>>(),
            [Mailbox::Archive, Mailbox::Sent, Mailbox::Archive]
        );
        assert!(roadmap[0].1 > 2500 && roadmap[2].1 > 2500 && roadmap[1].1 < 500);
    }

    #[test]
    fn html_parts_show_through_our_subset() {
        let store = Store::open_in_memory().unwrap();
        seed_at(&store, Utc::now()).unwrap();
        let email = |subject: &str| {
            let id = store.search(subject, 1).unwrap()[0].id;
            store.email(id).unwrap().unwrap()
        };
        let issue = email("Local-first software, five years on");
        assert!(issue.has_html);
        let shown = rich::shown(&issue);
        // The preview line and the tracking pixel that says it's one don't show; the logo, the
        // hero image, the Mastodon icon and the pixel that doesn't say do, the icon and that
        // pixel as decoration (no alt text), each from its attachment.
        assert!(!shown.text.contains("Local-first, five years on"));
        assert_eq!(shown.text.matches(rich::IMAGE).count(), 4);
        assert_eq!(
            shown.without_decoration().text.matches(rich::IMAGE).count(),
            2
        );
        let attachments = store.attachments(issue.id).unwrap();
        for span in &shown.spans {
            if let rich::Style::Image(picture) = &span.style {
                let content_id = picture.source.strip_prefix("cid:").unwrap();
                assert!(
                    (attachments.iter()).any(|a| a.content_id.as_deref() == Some(content_id)),
                    "{content_id}"
                );
            }
        }
        assert!(
            shown
                .paragraphs
                .iter()
                .any(|p| p.kind == rich::Kind::Heading(1))
        );
        let invoice = rich::shown(&email("Faktúra 2026/11"));
        let rows = invoice
            .paragraphs
            .iter()
            .filter(|p| matches!(p.kind, rich::Kind::Row { .. }))
            .count();
        assert_eq!(rows, 4);
        // Maria's reply hides the quote at the end, and who wrote it; her signature stays.
        let contract = rich::shown(&email("Contract for the redesign"));
        let shown = contract.without_end_quote().unwrap();
        assert!(
            shown.text.ends_with("Maria Chen\nAcme Design Studio"),
            "{}",
            shown.text
        );
        // The list's preview is the text, without the image's alt text.
        let summary = store.summary(issue.id).unwrap().unwrap();
        assert!(
            summary
                .preview
                .starts_with("View in the browser Local-first software")
        );
        // Maria forwards Tom's notes: they're apart from what she wrote, and its preview is hers.
        let moodboard = email("Moodboard for the new site");
        let (own, forwards) = rich::shown(&moodboard).split_forwards(&moodboard.subject);
        assert!(
            own.text.ends_with("shall we go with them?\n\nMaria"),
            "{}",
            own.text
        );
        assert_eq!(forwards.len(), 1);
        assert_eq!(forwards[0].from, "Tom Baker <tom@acme-design.com>");
        assert_eq!(forwards[0].to, "Maria Chen <maria@acme-design.com>");
        assert!(forwards[0].body.text.starts_with("Maria,\n\nI had a look"));
        let summary = store.summary(moodboard.id).unwrap().unwrap();
        assert_eq!(
            summary.preview,
            "Hi, Tom's notes on the moodboard for the redesign, below. I agree with all three: \
             shall we go with them? Maria"
        );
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
