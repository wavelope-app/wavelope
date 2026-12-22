//! Contacts: the toolbar's last tab (⇧4, ⌥Tab past News, the View menu), its drawers, its groups
//! (Approved, where it opens, New senders, Blocked: Tab and ⇧Tab, a click), each an index in
//! alphabetical order under their letters, and the keys through it (⌃D and ⌃U gliding half a
//! page); a contact's page (their card, the switch between the Inbox and News, `q`, `s` and `e`
//! moving them to another drawer, their picture flying there as their card folds, a new sender's
//! Approve, their mail under it, their group's drawer pulled out, `h` and `l` to the one before
//! and after), opened from the index and from a message (its name, picture and band's address),
//! and back from it; the search there, which finds anyone (`OR`, in capitals, either), no card
//! selected until Return or ↓.

use std::time::Duration;

use super::{Checked, Ui};
use crate::keys::ShowContacts;

pub fn run(ui: &mut Ui) -> Checked {
    let id_of = |ui: &Ui, address: &str| -> String {
        ui.sql(&format!(
            "select contact_id from contact_addresses where address = '{address}'"
        ))
    };
    // Approved, where Contacts opens: me first, under Me, then in alphabetical order, ignoring
    // case: Denník Ráno, Forge, Jana Nováková, … The Weekly Byte, Tomáš Kováč the last.
    let first = id_of(ui, "me@example.com");
    let dennik = id_of(ui, "newsletter@dennikrano.sk");
    let forge = id_of(ui, "notifications@forge.dev");
    let weekly = id_of(ui, "hello@weeklybyte.news");
    let last = id_of(ui, "tomas@kovac-uctovnictvo.sk");
    let emma = id_of(ui, "emma@talenthub.io");
    let kevin = id_of(ui, "kevin@growthloop-mail.com");
    let jana = id_of(ui, "jana.novakova@zoznam.sk");
    let launchpad = id_of(ui, "daily@launchpad.example");
    let maria = id_of(ui, "maria@acme-design.com");
    let lukas = id_of(ui, "lukas@bergerconsulting.de");
    // Approved lists me, but doesn't count me.
    let group_count = |ui: &Ui, group: &str| -> String {
        let flags = match group {
            "approved" => "approved and not blocked",
            "approved but me" => "approved and not blocked and not me",
            "new senders" => "not approved and not blocked and not spam",
            "spammers" => "not approved and not blocked and spam",
            _ => "blocked",
        };
        ui.sql(&format!("select count(*) from contacts where {flags}"))
    };
    let in_group = |ui: &Ui, group: &str| -> String {
        format!("loaded {} contacts in {group}", group_count(ui, group))
    };
    // What its drawer says it holds.
    let holds = |ui: &Ui, group: &str| -> String {
        let counted = match group {
            "approved" => "approved but me",
            group => group,
        };
        format!("drawer {group} holds {}", group_count(ui, counted))
    };
    let dinner = ui.id_of("Večera v sobotu?");
    let photos = ui.id_of("Fotky z výletu");
    let recruiter = ui.id_of("5 Rust roles that match your profile");

    ui.step(
        "⇧4 shows Contacts, the last tab, on its first drawer, Approved: everyone approved, in \
         alphabetical order",
    );
    ui.key_logs("$", "⇧4 shows the contacts", "showed tab contacts")?;
    let count = ui.sql("select count(*) from contacts where not me");
    ui.equals("every sender is a contact", count.as_str(), "17")?;
    let me = ui.sql("select count(*) from contacts where me and approved");
    ui.equals("and I am one, approved", me.as_str(), "1")?;
    let loaded = ui.log_since(&in_group(ui, "approved"));
    ui.check("the approved listed", loaded)?;
    let title = ui.log_since("title approved at ");
    ui.check("its name over them", title)?;
    let pulled_out = ui.pulled_out();
    ui.equals(
        "its drawer pulled out, along the bottom",
        pulled_out.as_str(),
        "approved",
    )?;
    let drawers = ["new senders", "blocked senders", "spammers"]
        .iter()
        .all(|code| ui.at(&format!("drawer {code}")).is_some());
    ui.check("New senders', Blocked's and Spammers' beside it", drawers)?;
    for group in ["approved", "new senders", "blocked senders"] {
        let line = holds(ui, group);
        let counted = ui.log_has(&line);
        ui.check(&format!("each counting its contacts: {line}"), counted)?;
    }
    let counted = ui.log_has("drawer spammers holds");
    ui.check(
        "but Spammers, as Spam's drawer: a shield, no count",
        !counted,
    )?;
    // As Spam's: its shield and keycaps, no wider than they need.
    let side = |code: &str, end: &str| ui.at(&format!("drawer {code}'s {end}")).unwrap().0;
    let spammers = side("spammers", "right") - side("spammers", "left");
    let blocked = side("blocked senders", "right") - side("blocked senders", "left");
    ui.check(
        &format!("Spammers' drawer narrower than Blocked's ({spammers} < {blocked})"),
        spammers < blocked,
    )?;
    let selected = ui.log_since(&format!("selected contact {first}"));
    ui.check("me first, selected", selected)?;
    let heading = ui.log_since("letter Me at ");
    ui.check("under Me, over the letters", heading)?;
    ui.wait(Duration::from_millis(600));
    ui.shot("contacts");

    ui.step("Tab and ⇧Tab go from drawer to drawer, around; a click opens one");
    ui.key_logs("tab", "Tab: New senders", "showed drawer new senders")?;
    let loaded = ui.log_since(&in_group(ui, "new senders"));
    ui.check("who's written but isn't approved, but the spammers", loaded)?;
    let spammers = ui.sql("select count(*) from contacts where spam");
    ui.equals("the sample's spammers", spammers.as_str(), "4")?;
    let title = ui.log_since("title new senders at ");
    ui.check("its name over them", title)?;
    let pulled_out = ui.pulled_out();
    ui.equals("its drawer pulled out", pulled_out.as_str(), "new senders")?;
    let selected = ui.log_since(&format!("selected contact {first}"));
    ui.check("not Denník Ráno: someone of theirs", !selected)?;
    ui.wait(Duration::from_millis(600));
    ui.shot("contacts-new-senders");
    ui.key_logs("tab", "Tab: Blocked", "showed drawer blocked senders")?;
    let loaded = ui.log_since(&in_group(ui, "blocked senders"));
    ui.check("who's blocked", loaded)?;
    let selected = ui.log_since(&format!("selected contact {kevin}"));
    ui.check("Kevin, the only one", selected)?;
    ui.key_logs("tab", "Tab: Spammers", "showed drawer spammers")?;
    let loaded = ui.log_since(&in_group(ui, "spammers"));
    ui.check("new senders whose mail came in as spam", loaded)?;
    let title = ui.log_since("title spammers at ");
    ui.check("its name over them", title)?;
    let pulled_out = ui.pulled_out();
    ui.equals("its drawer pulled out", pulled_out.as_str(), "spammers")?;
    ui.wait(Duration::from_millis(600));
    ui.shot("contacts-spammers");
    let spammer = id_of(ui, "security@paypa1-verify.com");
    let selected = ui.log_since(&format!("selected contact {spammer}"));
    ui.check("Account Security first", selected)?;
    ui.key_logs(
        "enter",
        "Return opens their page: a spammer, Approve and Block",
        &format!("showed contact {spammer}"),
    )?;
    let buttons =
        ui.at("approve contact button").is_some() && ui.at("block contact button").is_some();
    ui.check("Approve and Block on their card", buttons)?;
    let pulled_out = ui.pulled_out();
    ui.equals(
        "Spammers' drawer pulled out",
        pulled_out.as_str(),
        "spammers",
    )?;
    ui.wait(Duration::from_millis(600));
    ui.shot("spammer-contact");
    ui.key_logs(
        "escape",
        "Escape: back to Spammers",
        &in_group(ui, "spammers"),
    )?;
    ui.key_logs("tab", "Tab: around, to Approved", "showed drawer approved")?;
    ui.key_logs(
        "shift-tab",
        "⇧Tab: back to Spammers",
        "showed drawer spammers",
    )?;
    ui.key_logs(
        "shift-tab",
        "⇧Tab: Blocked",
        "showed drawer blocked senders",
    )?;
    let approved = ui.at("drawer approved").expect("Approved's drawer");
    ui.log_mark();
    ui.click(approved);
    let clicked = ui.log_since("showed drawer approved");
    ui.check("a click on Approved's drawer opens it", clicked)?;
    let selected = ui.log_since(&format!("selected contact {first}"));
    ui.check("its first selected", selected)?;

    ui.step("⇧A, ⇧S, ⇧D and ⇧X open its drawers on its pages, as their keycaps say; not elsewhere");
    ui.key_logs("shift-s", "⇧S: New senders", "showed drawer new senders")?;
    ui.key_logs("shift-d", "⇧D: Blocked", "showed drawer blocked senders")?;
    ui.key_logs("shift-x", "⇧X: Spammers", "showed drawer spammers")?;
    ui.key_logs("!", "⇧1: the Inbox", "showed tab inbox")?;
    ui.log_mark();
    ui.key("shift-s");
    let contacts = ui.log_since("showed drawer new senders");
    ui.check("⇧S on the Inbox's pages: not New senders", !contacts)?;
    let pulled_out = ui.pulled_out();
    ui.equals(
        "Sort through pulled out, the Inbox's",
        pulled_out.as_str(),
        "inbox",
    )?;
    ui.key_logs(
        "shift-x",
        "⇧X there: the Inbox's Spam, not Spammers",
        "showed tab junk",
    )?;
    ui.key_logs("$", "⇧4: Contacts", "showed tab contacts")?;
    ui.key_logs("shift-a", "⇧A: Approved", "showed drawer approved")?;
    ui.wait(Duration::from_millis(600));
    ui.shot("contacts-keycaps");

    ui.step("The keys go through it as through a list, h and l from letter to letter");
    ui.key_logs(
        "j",
        "j: the next, the first in alphabetical order, Denník Ráno",
        &format!("selected contact {dennik}"),
    )?;
    ui.key_logs("h", "h: back to Me", &format!("selected contact {first}"))?;
    ui.key_logs(
        "l",
        "l: D, Denník Ráno",
        &format!("selected contact {dennik}"),
    )?;
    ui.key_logs(
        "j",
        "j: the next, Forge",
        &format!("selected contact {forge}"),
    )?;
    ui.key_logs(
        "l",
        "l: the next letter's first, Jana",
        &format!("selected contact {jana}"),
    )?;
    ui.key_logs(
        "h",
        "h: back to F's first",
        &format!("selected contact {forge}"),
    )?;
    ui.key_logs(
        "shift-g",
        "G: the last",
        &format!("selected contact {last}"),
    )?;
    ui.key_logs(
        "h",
        "h: T's first, The Weekly Byte",
        &format!("selected contact {weekly}"),
    )?;
    ui.key_logs(
        "g",
        "g: the first, me",
        &format!("selected contact {first}"),
    )?;

    ui.step("⌃D and ⌃U glide half a page down and up, the selection keeping its place on the page");
    let ms = Duration::from_millis;
    ui.wait(ms(300));
    let card = |id: &str| format!("contact {id} in the list");
    let before = ui.at(&card(&first)).expect("the first card drawn");
    ui.key_logs(
        "ctrl-d",
        "⌃D: half a page down",
        "scrolled half a page down",
    )?;
    let picked = ui
        .lines_since()
        .iter()
        .rev()
        .find_map(|line| line.strip_prefix("selected contact ").map(str::to_string));
    ui.check(
        "the selection goes as far, to another card",
        picked.as_ref().is_some_and(|id| *id != first),
    )?;
    let picked = picked.unwrap();
    ui.wait(ms(600));
    let smoothly = ui.moved_smoothly(&card(&picked));
    ui.check("its card glides up to where it goes", smoothly)?;
    let after = ui.at(&card(&picked));
    ui.check(
        &format!("where the first was on the page ({before:?}, {after:?})"),
        after.is_some_and(|(_, y)| (y - before.1).abs() < 60),
    )?;
    ui.shot("half-page-down");
    ui.key_logs(
        "ctrl-u",
        "⌃U: back up, the first selected again",
        &format!("selected contact {first}"),
    )?;
    ui.wait(ms(600));
    let at = ui.at(&card(&first));
    ui.equals("where it was", at, Some(before))?;

    ui.step("⌥Tab goes around the tabs, Contacts the last; the tab and the View menu show it");
    ui.key_logs(
        "alt-tab",
        "⌥Tab from Contacts: the Inbox",
        "showed tab inbox",
    )?;
    ui.key_logs(
        "alt-shift-tab",
        "⇧⌥Tab from the Inbox: Contacts",
        "showed tab contacts",
    )?;
    ui.key_logs("#", "⇧3: News", "showed tab news")?;
    ui.key_logs("alt-tab", "⌥Tab from News: Contacts", "showed tab contacts")?;
    ui.key_logs("@", "⇧2: Writings, on Sent", "showed tab sent")?;
    let tab = ui.at("tab contacts").expect("the Contacts tab");
    ui.log_mark();
    ui.click(tab);
    let clicked = ui.log_since("showed tab contacts");
    ui.check("a click on its tab shows it", clicked)?;
    ui.key_logs("!", "⇧1: the Inbox", "showed tab inbox")?;
    ui.log_mark();
    let picked = ui.menu(&ShowContacts);
    let shown = ui.log_since("showed tab contacts");
    ui.check("View → Contacts shows it", picked && shown)?;

    ui.step(
        "Return on a contact opens their page: their card, and their mail under it, wherever it is",
    );
    ui.key_logs(
        "g l l l",
        "l to J: Jana",
        &format!("selected contact {jana}"),
    )?;
    ui.key_logs(
        "enter",
        "Return opens her page",
        &format!("showed contact {jana}"),
    )?;
    let pulled_out = ui.pulled_out();
    ui.equals(
        "Contacts' drawers along the bottom, hers pulled out",
        pulled_out.as_str(),
        "approved",
    )?;
    let loaded = ui.log_since(&format!("loaded 2 emails for contact {jana}"));
    ui.check(
        "her two threads, the one in the inbox and the archived one",
        loaded,
    )?;
    let selected = ui.selected();
    ui.equals("the newest selected", selected, Some(dinner))?;
    ui.key("j");
    let selected = ui.selected();
    ui.equals("j: the archived one", selected, Some(photos))?;
    ui.wait(Duration::from_millis(600));
    ui.shot("contact");

    ui.step(
        "Her name and addresses on her card are text to select and copy, dragged across past \
         their end; the keys still work",
    );
    let name = ui.at("name on the card").expect("her name");
    ui.drag(name, (name.0 + 900, name.1));
    ui.key("cmd-c");
    let copied = ui.clipboard();
    ui.equals(
        "her name, dragged across: ⌘C copies it",
        copied.as_deref(),
        Some("Jana Nováková"),
    )?;
    let address = ui.at("address 0 on the card").expect("her address");
    ui.drag(address, (address.0 + 900, address.1));
    ui.key("cmd-c");
    let copied = ui.clipboard();
    ui.equals(
        "her address too",
        copied.as_deref(),
        Some("jana.novakova@zoznam.sk"),
    )?;
    ui.wait(Duration::from_millis(300));
    ui.shot("contact-selected");
    ui.key("k");
    let selected = ui.selected();
    ui.equals("k: the one above, as before", selected, Some(dinner))?;
    ui.key("j");

    ui.step("The switch on her card sends her mail to News, and back to the Inbox");
    let switch = ui.at("news switch").expect("the switch's News");
    ui.log_mark();
    ui.click(switch);
    let moved = ui.log_since(&format!("moved contact {jana} to news"));
    ui.check("a click on News: her mail goes to News", moved)?;
    let news = ui.sql(&format!("select news from contacts where id = {jana}"));
    ui.equals("from now on", news.as_str(), "1")?;
    let place = ui.mailbox_of(dinner);
    ui.equals("what's in the inbox moves there", place.as_str(), "news")?;
    let place = ui.mailbox_of(photos);
    ui.equals("what's archived stays", place.as_str(), "archive")?;
    let undo = ui.enabled(&crate::text_field::Undo);
    ui.check("not an action to undo: the switch goes back", !undo)?;
    let switch = ui.at("inbox switch").expect("the switch's Inbox");
    ui.log_mark();
    ui.click(switch);
    let moved = ui.log_since(&format!("moved contact {jana} to inbox"));
    ui.check("a click on Inbox: back", moved)?;
    let place = ui.mailbox_of(dinner);
    ui.equals("her news back in the inbox", place.as_str(), "inbox")?;

    ui.step(
        "A message opened from her page is under the Inbox, its drawers over it, its own pulled \
         out; what the keys do to it goes there",
    );
    ui.key("g");
    ui.log_mark();
    ui.key_logs(
        "enter",
        "Return opens her newest",
        &format!("opened email {dinner}"),
    )?;
    let pulled_out = ui.pulled_out();
    ui.equals(
        "the Inbox's drawers over it, Sort through pulled out",
        pulled_out.as_str(),
        "inbox",
    )?;
    let tab = ui.log_since("open tab: inbox");
    ui.check("the Inbox's tab open", tab)?;
    ui.wait(Duration::from_millis(600));
    ui.shot("contact-message");
    ui.log_mark();
    ui.key("d");
    let flew = ui.log_since(&format!("flew email {dinner} to later"));
    ui.check("d: into Get back to's drawer, there on the page", flew)?;
    let came_up = ui.log_since("came up");
    ui.check("no drawer coming up for it", !came_up)?;
    let on = ui.log_since(&format!("opened email {photos}"));
    ui.check("on to her next message, as from any list", on)?;
    ui.wait(Duration::from_millis(1300));
    let pulled_out = ui.pulled_out();
    ui.equals(
        "the archive's pulled out, its",
        pulled_out.as_str(),
        "archive",
    )?;
    ui.key_logs(
        "cmd-z",
        "⌘Z: back in Sort through, its page back",
        &format!("opened email {dinner}"),
    )?;
    let place = ui.mailbox_of(dinner);
    ui.equals("in the inbox again", place.as_str(), "inbox")?;
    ui.wait(Duration::from_millis(1300));

    ui.step("Back from it goes back to her page, in Contacts, and the page back to the index");
    ui.log_mark();
    ui.key_logs("escape", "Escape: back to her page", "showed list")?;
    let tab = ui.log_since("open tab: contacts");
    ui.check("the Contacts tab open again", tab)?;
    let pulled_out = ui.pulled_out();
    ui.equals("her drawer pulled out", pulled_out.as_str(), "approved")?;
    let selected = ui.selected();
    ui.equals("her message still selected", selected, Some(dinner))?;
    ui.key_logs("escape", "Escape again: the index", "showed contacts")?;
    let listed = ui.at(&format!("contact {jana} in the list")).is_some();
    ui.check("Jana selected there", listed)?;

    ui.step(
        "On a contact's page, l and h open the next and the previous on the index, as they go \
         from thread to thread while reading; back lands on the one open, selected there",
    );
    ui.key_logs(
        "enter",
        "Return: Jana's page again",
        &format!("showed contact {jana}"),
    )?;
    ui.log_mark();
    ui.key_logs(
        "l",
        "l: the next on the index, Launchpad Daily",
        &format!("showed contact {launchpad}"),
    )?;
    let loaded = ui.log_since(&format!("emails for contact {launchpad}"));
    ui.check("their mail under their card", loaded)?;
    let pulled_out = ui.pulled_out();
    ui.equals("their drawer pulled out", pulled_out.as_str(), "approved")?;
    ui.key_logs(
        "l",
        "l again: Maria Chen",
        &format!("showed contact {maria}"),
    )?;
    ui.key_logs(
        "h",
        "h: back to Launchpad Daily",
        &format!("showed contact {launchpad}"),
    )?;
    ui.wait(ms(600));
    ui.shot("next-contact");
    ui.key_logs("escape", "Escape: the index", "showed contacts")?;
    ui.wait(ms(100));
    let dot = last_dot(ui);
    let theirs = format!("gold dot on contact {launchpad}");
    ui.equals(
        "Launchpad Daily selected there, not Jana",
        dot.as_deref(),
        Some(theirs.as_str()),
    )?;
    ui.key_logs(
        "shift-g",
        "G: the last, Tomáš Kováč",
        &format!("selected contact {last}"),
    )?;
    ui.key_logs(
        "enter",
        "Return: his page",
        &format!("showed contact {last}"),
    )?;
    ui.log_mark();
    ui.key("l");
    let shown = ui.log_since("showed contact ");
    ui.check("l on the last: no one after him, his page stays", !shown)?;
    ui.key_logs("escape", "Escape: the index", "showed contacts")?;

    ui.step("A newsletter opened from its sender's page is under News, its drawers over it");
    ui.key_logs(
        "g j",
        "g j: Denník Ráno, after me",
        &format!("selected contact {dennik}"),
    )?;
    ui.key_logs(
        "enter",
        "Return: their page",
        &format!("showed contact {dennik}"),
    )?;
    ui.log_mark();
    ui.key_logs("enter", "Return: their newest", "opened email ")?;
    let pulled_out = ui.pulled_out();
    ui.equals(
        "News's drawers over it, the latest news pulled out",
        pulled_out.as_str(),
        "news",
    )?;
    let tab = ui.log_since("open tab: news");
    ui.check("News's tab open", tab)?;
    ui.wait(Duration::from_millis(600));
    ui.shot("contact-newsletter");
    ui.key_logs("escape", "Escape: back to their page", "showed list")?;
    ui.key_logs("escape", "and to the index", "showed contacts")?;

    ui.step(
        "Approved on her page, a new sender keeps her place on New senders' index: l goes on to \
         the next new sender, as after sorting a message from its page",
    );
    ui.key_logs(
        "shift-s",
        "⇧S: New senders, the first selected",
        &format!("selected contact {emma}"),
    )?;
    ui.key_logs(
        "enter",
        "Return: Emma's page",
        &format!("showed contact {emma}"),
    )?;
    ui.key_logs(
        "q",
        "q approves her",
        &format!("moved contact {emma} to drawer approved"),
    )?;
    ui.wait(ms(1300));
    ui.key_logs(
        "l",
        "l: the next new sender, Lukas Berger",
        &format!("showed contact {lukas}"),
    )?;
    let pulled_out = ui.pulled_out();
    ui.equals("his drawer pulled out", pulled_out.as_str(), "new senders")?;
    ui.log_mark();
    ui.key("h");
    let shown = ui.log_since("showed contact ");
    ui.check("h: no new sender before him now", !shown)?;
    ui.key_logs(
        "cmd-z",
        "⌘Z: Emma a new sender again",
        &format!("undid moving contact {emma} to drawer approved"),
    )?;
    ui.key_logs(
        "h",
        "h: her page, before his",
        &format!("showed contact {emma}"),
    )?;
    ui.key_logs("escape", "Escape: New senders' index", "showed contacts")?;

    ui.step("A new sender's name, picture or address beside their message opens their page; back goes back to the message");
    ui.key_logs("!", "⇧1: the Inbox", "showed tab inbox")?;
    ui.key("g j j j");
    ui.key_logs(
        "enter",
        "a new sender's message",
        &format!("opened email {recruiter}"),
    )?;
    let name = ui.at(&format!("name of email {recruiter}"));
    ui.check("their name is beside the sheet", name.is_some())?;
    ui.log_mark();
    ui.click(name.unwrap());
    let shown = ui.log_since(&format!("showed contact {emma}"));
    ui.check("a click on it shows their page", shown)?;
    let tab = ui.log_since("showed tab");
    ui.check("in the Contacts tab (no other tab shown)", !tab)?;
    let pulled_out = ui.pulled_out();
    ui.equals(
        "New senders' drawer pulled out: theirs",
        pulled_out.as_str(),
        "new senders",
    )?;
    ui.wait(Duration::from_millis(600));
    ui.shot("new-sender-contact");
    ui.key_logs(
        "escape",
        "Escape goes back to the message",
        &format!("went back from contact {emma}"),
    )?;
    let address = ui
        .at(&format!("address of email {recruiter}"))
        .expect("the band's address");
    ui.log_mark();
    ui.click(address);
    let shown = ui.log_since(&format!("showed contact {emma}"));
    ui.check("a click on the band's address shows their page too", shown)?;
    ui.key("escape");
    let picture = ui
        .at(&format!("picture of email {recruiter}"))
        .expect("their picture: their face, with none of their own");
    ui.log_mark();
    ui.click(picture);
    let shown = ui.log_since(&format!("showed contact {emma}"));
    ui.check("and on their picture", shown)?;
    // Opened from a message, h and l go through their drawer, the one pulled out; back still
    // goes to the message (at the end of the next step).
    ui.key_logs(
        "l",
        "l: the next in their drawer, New senders: Lukas Berger",
        &format!("showed contact {lukas}"),
    )?;
    ui.key_logs(
        "h",
        "h: back to their page",
        &format!("showed contact {emma}"),
    )?;

    ui.step(
        "On their page, q approves them, not their message: their card folds onto their \
         picture, which flies to Approved's drawer, and unfolds again; ⌘Z flies it back",
    );
    let ms = Duration::from_millis;
    let flags = |ui: &Ui| {
        ui.sql(&format!(
            "select approved || ',' || blocked from contacts where id = {emma}"
        ))
    };
    ui.log_mark();
    ui.key("q");
    let moved = ui.log_since(&format!("moved contact {emma} to drawer approved"));
    ui.check("q moves them to Approved", moved)?;
    let flew = ui.log_since(&format!("flew contact {emma} to approved"));
    ui.check("their picture flies there", flew)?;
    let now = flags(ui);
    ui.equals("known now", now.as_str(), "1,0")?;
    for group in ["approved", "new senders"] {
        let line = holds(ui, group);
        let counted = ui.log_since(&line);
        ui.check(&format!("the drawers count again: {line}"), counted)?;
    }
    ui.wait(ms(150));
    ui.shot("contact-folding");
    ui.wait(ms(450));
    ui.shot("contact-picture-flying");
    ui.wait(ms(650));
    let flying = format!("picture of contact {emma} flying");
    let on_its_way = ui.on_its_way(&flying);
    ui.check("drawn on its way, frame by frame", on_its_way)?;
    let (end, drawer) = (ui.at_since(&flying), ui.at("drawer approved"));
    let into = end
        .zip(drawer)
        .is_some_and(|(end, at)| (end.0 - at.0).abs() < 30 && (end.1 - at.1).abs() < 30);
    ui.check(
        &format!("into Approved's drawer ({end:?}, {drawer:?})"),
        into,
    )?;
    let pulled_out = ui.pulled_out();
    ui.equals(
        "Approved's drawer pulled out now",
        pulled_out.as_str(),
        "approved",
    )?;
    ui.shot("approved-contact");
    ui.log_mark();
    ui.key_logs(
        "cmd-z",
        "⌘Z: a new sender again",
        &format!("undid moving contact {emma} to drawer approved"),
    )?;
    let back = ui.log_since(&format!("flew contact {emma} back from approved"));
    ui.check("their picture flies back", back)?;
    let now = flags(ui);
    ui.equals("not approved", now.as_str(), "0,0")?;
    ui.wait(ms(450));
    ui.shot("contact-picture-back");
    ui.wait(ms(800));
    let pulled_out = ui.pulled_out();
    ui.equals(
        "New senders' drawer pulled out again",
        pulled_out.as_str(),
        "new senders",
    )?;

    ui.step(
        "Their card's Approve does as q does; s makes them a new sender again; e asks first, \
         and blocks them, their mail to Blocked, ⌘Z letting them in; q approves them",
    );
    let approve = ui.at("approve contact button").expect("the card's Approve");
    ui.log_mark();
    ui.click(approve);
    let approved = ui.log_since(&format!("moved contact {emma} to drawer approved"));
    ui.check("the card's Approve moves them to Approved", approved)?;
    ui.wait(ms(1300));
    ui.key_logs(
        "s",
        "s: New senders",
        &format!("moved contact {emma} to drawer new senders"),
    )?;
    let now = flags(ui);
    ui.equals("a new sender", now.as_str(), "0,0")?;
    let place = ui.mailbox_of(recruiter);
    ui.equals("their message still in the inbox", place.as_str(), "inbox")?;
    ui.wait(ms(1300));
    ui.key_logs(
        "e",
        "e asks first",
        &format!("asked about blocking contact {emma}"),
    )?;
    ui.wait(ms(200));
    ui.shot("block-contact-question");
    ui.key_logs(
        "escape",
        "Escape: no",
        &format!("cancelled blocking contact {emma}"),
    )?;
    ui.key("e");
    ui.log_mark();
    ui.key_logs(
        "enter",
        "Return blocks them",
        &format!("moved contact {emma} to drawer blocked senders"),
    )?;
    let flew = ui.log_since(&format!("flew contact {emma} to blocked senders"));
    ui.check("their picture flies to Blocked", flew)?;
    let place = ui.mailbox_of(recruiter);
    ui.equals("their message in Blocked", place.as_str(), "blocked")?;
    ui.wait(ms(1300));
    let pulled_out = ui.pulled_out();
    ui.equals(
        "Blocked's drawer pulled out",
        pulled_out.as_str(),
        "blocked senders",
    )?;
    ui.shot("blocked-contact");
    ui.key_logs(
        "cmd-z",
        "⌘Z lets them in",
        &format!("undid moving contact {emma} to drawer blocked senders"),
    )?;
    let place = ui.mailbox_of(recruiter);
    ui.equals("their message in the inbox again", place.as_str(), "inbox")?;
    ui.wait(ms(1300));
    ui.key_logs(
        "q",
        "q approves them",
        &format!("moved contact {emma} to drawer approved"),
    )?;
    ui.wait(ms(1300));
    ui.key_logs(
        "escape",
        "back to the message",
        &format!("went back from contact {emma}"),
    )?;
    ui.key_logs("escape", "and to the inbox", "showed list")?;

    ui.step(
        "In Contacts, the search finds contacts, by name or address, diacritics aside; \
         back from one goes back to them",
    );
    ui.key_logs("$", "⇧4: the contacts", "showed tab contacts")?;
    ui.key_logs("/", "/ opens the search", "showed search")?;
    ui.wait(Duration::from_millis(100));
    let dot = last_dot(ui);
    ui.equals(
        "no card selected while the field has the keyboard",
        dot.as_deref(),
        Some("no gold dot on a contact"),
    )?;
    ui.log_mark();
    ui.type_text("novak");
    let found = ui.log_since("loaded 1 contacts for search \"novak\"");
    ui.check("novak finds Jana Nováková", found)?;
    let picked = ui.log_since("gold dot on contact ");
    ui.check("not selected as she's found", !picked)?;
    ui.wait(Duration::from_millis(300));
    ui.shot("contacts-search");
    ui.key("cmd-a");
    ui.type_text("novak OR acme");
    let found = ui.log_since("loaded 3 contacts for search \"novak OR acme\"");
    ui.check("novak OR acme finds Jana and both Maria Chens", found)?;
    ui.wait(Duration::from_millis(300));
    ui.shot("contacts-search-or");
    ui.key("cmd-a");
    ui.type_text("novak or acme");
    let found = ui.log_since("loaded 0 contacts for search \"novak or acme\"");
    ui.check("in lowercase, or is a word: no one has them all", found)?;
    let picked = ui.log_since("gold dot on contact ");
    ui.check("none of them selected as they're found", !picked)?;
    ui.key("cmd-a");
    ui.type_text("acme");
    let found = ui.log_since("loaded 2 contacts for search \"acme\"");
    ui.check(
        "acme finds both Maria Chens, by their addresses, from any drawer (one's a spammer)",
        found,
    )?;
    let title = ui.log_since("title contacts at ");
    ui.check("Contacts over them", title)?;
    let pulled_out = ui.pulled_out();
    ui.equals("no drawer pulled out", pulled_out.as_str(), "none")?;
    let mail = ui.log_since("emails for search");
    ui.check("no mail searched", !mail)?;
    let picked = ui.log_since("gold dot on contact ");
    ui.check("none selected yet", !picked)?;
    ui.key("enter");
    ui.wait(Duration::from_millis(100));
    let first = ui.log_since(&format!("gold dot on contact {maria}"));
    ui.check("Return selects the first found, Maria", first)?;
    ui.key_logs(
        "enter",
        "and Return again opens her page",
        &format!("showed contact {maria}"),
    )?;
    ui.key_logs(
        "escape",
        "Escape goes back to what was found",
        &format!("went back from contact {maria}"),
    )?;
    ui.wait(Duration::from_millis(100));
    let dot = last_dot(ui);
    ui.equals(
        "the field has the keyboard again, no gold dot left on her card",
        dot.as_deref(),
        Some("no gold dot on a contact"),
    )?;
    ui.log_mark();
    ui.key("down");
    ui.wait(Duration::from_millis(100));
    let listed = ui.log_since(&format!("gold dot on contact {maria}"));
    ui.check("↓ selects her card, among them, first", listed)?;
    // In the field, left of the ×, on its text.
    let clear = ui.at("clear search button");
    ui.check("the search has an × in its corner", clear.is_some())?;
    let (x, y) = clear.unwrap();
    ui.log_mark();
    ui.click((x - 400, y));
    ui.wait(Duration::from_millis(100));
    let gone = ui.log_since("no gold dot on a contact");
    ui.check("a click in the field takes the gold dot off her card", gone)?;
    ui.key_logs("escape", "Escape closes the search", "showed contacts")?;
    let approved = ui.log_since(&in_group(ui, "approved"));
    ui.check("the approved again, Emma among them now", approved)?;
    let pulled_out = ui.pulled_out();
    ui.equals("Approved pulled out again", pulled_out.as_str(), "approved")?;

    ui.step("The × empties the contacts' search, the contacts still there to search");
    ui.key_logs("/", "/ opens the search", "showed search")?;
    ui.type_text("novak");
    ui.wait(Duration::from_millis(100));
    let clear = ui.at("clear search button");
    ui.check("the search has an × in its corner", clear.is_some())?;
    ui.log_mark();
    ui.click(clear.unwrap());
    let cleared = ui.log_since("cleared the search");
    ui.check("a click on it empties the search", cleared)?;
    ui.type_text("acme");
    ui.key("enter");
    ui.wait(Duration::from_millis(100));
    let first = ui.log_since(&format!("gold dot on contact {maria}"));
    ui.check("the next words find contacts, on their index", first)?;
    ui.shot("contacts-search-cleared");
    ui.key("escape escape");

    ui.step("Escape from the settings opened over the index: the index again");
    ui.key_logs("$", "⇧4: the contacts", "showed tab contacts")?;
    ui.key_logs("cmd-,", "⌘, shows the settings", "showed settings")?;
    ui.wait(Duration::from_millis(200));
    ui.shot("settings-over-contacts");
    ui.key_logs("escape", "Escape goes back to it", "showed contacts")?;
    let pulled_out = ui.pulled_out();
    ui.equals("Approved pulled out", pulled_out.as_str(), "approved")
}

/// The index's gold dot as last logged since `log_mark`: `gold dot on contact N`, or `no gold
/// dot on a contact`.
fn last_dot(ui: &Ui) -> Option<String> {
    (ui.lines_since().into_iter().rev())
        .find(|line| line.starts_with("gold dot on contact ") || line == "no gold dot on a contact")
}
