//! Merging contacts: on the index, contacts marked with `v` (or a count's), `m` merges them into
//! the one selected, the gold dot (else the first), once asked (Escape at the question first):
//! its name and its addresses first, the others' addresses its own after them, their mail with
//! them, filed as its is. One alone has nothing to merge with. What they differ in (a name, a
//! picture, a company, where their mail goes, their language) is picked in the question, with the
//! keys or a click, the one's they merge into picked at first.

use std::time::Duration;

use super::{Checked, Ui};
use crate::store::{ContactEdit, ContactId, PictureEdit};

pub fn run(ui: &mut Ui) -> Checked {
    let id_of = |ui: &Ui, address: &str| -> String {
        ui.sql(&format!(
            "select contact_id from contact_addresses where address = '{address}'"
        ))
    };
    let jana = id_of(ui, "jana.novakova@zoznam.sk");
    let digest = id_of(ui, "digest@rustdigest.org");
    let issue = ui.id_of("This week in Rust: GPU-rendered UIs and faster builds");
    // Down the index with j to `id`'s card.
    let go_to = |ui: &mut Ui, id: &str| -> Checked {
        ui.log_mark();
        for _ in 0..20 {
            if ui.log_since(&format!("selected contact {id}")) {
                break;
            }
            ui.key("j");
        }
        let there = ui.log_since(&format!("selected contact {id}"));
        ui.check(&format!("j down to contact {id}"), there)
    };

    ui.step("On the index (Approved: both are), m on a contact alone has nothing to merge it with");
    ui.key_logs("$", "⇧4 shows the contacts", "showed tab contacts")?;
    ui.key("g");
    go_to(ui, &jana)?;
    ui.key_logs(
        "m",
        "m: nothing to merge",
        &format!("nothing to merge contact {jana} with"),
    )?;
    let asked = ui.log_since("asked about merging");
    ui.check("nothing asked", !asked)?;

    ui.step(
        "Jana and Rust Digest marked, in two stretches; m asks first, about merging into Rust Digest, the gold dot; Escape leaves them",
    );
    ui.key_logs(
        "v",
        "v marks from Jana",
        &format!("marking from contact {jana}"),
    )?;
    ui.key_logs("v", "v again stops", "stopped marking")?;
    go_to(ui, &digest)?;
    ui.key_logs(
        "v",
        "Rust Digest marked too",
        &format!("marked contacts: {jana}, {digest}"),
    )?;
    ui.key_logs("v", "v again stops", "stopped marking")?;
    ui.wait(Duration::from_millis(300));
    ui.shot("marked");
    ui.log_mark();
    ui.key_logs("m", "m asks first", "asked about merging 2 contacts")?;
    let into = ui.log_since(&format!("asked to merge into contact {digest}"));
    ui.check("into Rust Digest, with the gold dot on it", into)?;
    for (field, from) in [
        ("name", format!("{digest}, {jana}")),
        ("mail", format!("{digest}, {jana}")),
        ("language", format!("{digest}, {jana}")),
    ] {
        let line = format!("the {field} to pick, of contacts {from}");
        let asked = ui.log_since(&line);
        ui.check(&format!("their {field} to pick, its first"), asked)?;
    }
    let more = ui.log_since("the picture to pick") || ui.log_since("the company to pick");
    ui.check("neither has a picture or a company: not asked", !more)?;
    ui.wait(Duration::from_millis(300));
    ui.shot("asked");
    ui.key_logs("escape", "Escape: no", "cancelled merging 2 contacts")?;
    let count = ui.sql("select count(*) from contacts where not me");
    ui.equals("nothing merged", count.as_str(), "17")?;
    let unmarked = ui.log_since("marked contacts: none");
    ui.check("both still marked", !unmarked)?;

    ui.step(
        "k up to Jana, the gold dot on her: Return merges them into her, Rust Digest's address hers, its mail too",
    );
    ui.log_mark();
    for _ in 0..20 {
        if ui.log_since(&format!("selected contact {jana}")) {
            break;
        }
        ui.key("k");
    }
    let there = ui.log_since(&format!("gold dot on contact {jana}"));
    ui.check("k up to Jana", there)?;
    ui.log_mark();
    ui.key("m");
    let into = ui.log_since(&format!("asked to merge into contact {jana}"));
    ui.check("m asks about merging into her", into)?;
    ui.key_logs(
        "enter",
        "Return merges them",
        &format!("merged contacts {digest} into {jana}"),
    )?;
    let theirs = id_of(ui, "digest@rustdigest.org");
    ui.equals("its address Jana's", theirs, jana.clone())?;
    let addresses = ui.sql(&format!(
        "select group_concat(address, ' ') from (select address from contact_addresses \
         where contact_id = {jana} order by position)"
    ));
    ui.equals(
        "after her own",
        addresses.as_str(),
        "jana.novakova@zoznam.sk digest@rustdigest.org",
    )?;
    let name = ui.sql(&format!("select name from contacts where id = {jana}"));
    ui.equals("her name", name.as_str(), "Jana Nováková")?;
    let gone = ui.sql(&format!(
        "select count(*) from contacts where id = {digest}"
    ));
    ui.equals("Rust Digest's contact gone", gone.as_str(), "0")?;
    let place = ui.mailbox_of(issue);
    ui.equals(
        "its issue filed as hers is: out of News, in Sort through",
        place.as_str(),
        "inbox",
    )?;
    let listed = ui.log_since("loaded 10 contacts in approved");
    ui.check("one contact fewer in Approved (me among them)", listed)?;
    let unmarked = ui.log_since("marked contacts: none");
    ui.check("none marked any more", unmarked)?;
    let moved = ui.log_since("gold dot on contact") || ui.log_since("no gold dot");
    ui.check("the gold dot stays on Jana", !moved)?;
    ui.wait(Duration::from_millis(300));
    ui.shot("merged");
    ui.key_logs(
        "enter",
        "her page",
        &format!("loaded 3 emails for contact {jana}"),
    )?;

    ui.step("A count merges as many from the selected one down: 2m asks about two");
    ui.key_logs("escape", "Escape: the index", "showed contacts")?;
    ui.key("g");
    ui.key_logs("2 m", "2m asks", "asked about merging 2 contacts")?;
    ui.key_logs("escape", "Escape: no", "cancelled merging 2 contacts")?;
    let count = ui.sql("select count(*) from contacts where not me");
    ui.equals("nothing merged", count.as_str(), "16")?;
    pick(ui, &id_of, &go_to)
}

/// Three who differ in everything, merged into The Weekly Byte: Peter's name, Maria's picture,
/// its own company, Maria's place for mail and Peter's language.
fn pick(
    ui: &mut Ui,
    id_of: &impl Fn(&Ui, &str) -> String,
    go_to: &impl Fn(&mut Ui, &str) -> Checked,
) -> Checked {
    ui.step(
        "Maria, Peter and The Weekly Byte marked, with pictures and companies: m has all they differ in to pick",
    );
    let maria = id_of(ui, "maria@acme-design.com");
    let peter = id_of(ui, "peter@horvath.sk");
    let byte = id_of(ui, "hello@weeklybyte.news");
    let hero = include_bytes!("../../assets/sample/weekly-byte-hero.png");
    let logo = include_bytes!("../../assets/sample/weekly-byte-logo.png");
    ui.cx.update(|cx| {
        for (id, name, address, company, picture) in [
            (
                &maria,
                "Maria Chen",
                "maria@acme-design.com",
                "",
                Some(&hero[..]),
            ),
            (
                &peter,
                "Peter Horváth",
                "peter@horvath.sk",
                "Horváth účtovníctvo a daňové poradenstvo s.r.o., Banská Bystrica",
                None,
            ),
            (
                &byte,
                "The Weekly Byte",
                "hello@weeklybyte.news",
                "Byte Media",
                Some(&logo[..]),
            ),
        ] {
            let edit = ContactEdit {
                id: Some(ContactId(id.parse().unwrap())),
                name: name.into(),
                company: company.into(),
                addresses: vec![address.into()],
                picture: picture.map_or(PictureEdit::Keep, |png| PictureEdit::Set(png.to_vec())),
                ..Default::default()
            };
            crate::mail::mail(cx).update(cx, |mail, cx| {
                mail.save_contact(&edit, cx).expect("save them");
            });
        }
    });
    ui.settle();
    ui.key("g");
    for id in [&maria, &peter, &byte] {
        go_to(ui, id)?;
        ui.key_logs("v", "v marks", "marked contacts:")?;
        ui.key_logs("v", "v again stops", "stopped marking")?;
    }
    ui.log_mark();
    ui.key_logs("m", "m asks first", "asked about merging 3 contacts")?;
    for (field, from) in [
        ("name", format!("{byte}, {maria}, {peter}")),
        ("picture", format!("{byte}, {maria}")),
        ("company", format!("{byte}, {peter}")),
        ("mail", format!("{byte}, {maria}")),
        ("language", format!("{byte}, {peter}")),
    ] {
        let line = format!("the {field} to pick, of contacts {from}");
        let asked = ui.log_since(&line);
        ui.check(&format!("their {field} to pick"), asked)?;
    }
    ui.wait(Duration::from_millis(300));
    ui.shot("to-pick");

    ui.step(
        "→ and ← pick in the current line, ↓ and ↑ (j, k, Tab) go to another, a click picks too",
    );
    let picked = |field: &str, id: &str| format!("picked the {field} of contact {id}");
    ui.key_logs("right", "→: Maria's name", &picked("name", &maria))?;
    ui.key_logs("l", "l: Peter's", &picked("name", &peter))?;
    ui.log_mark();
    ui.key("right");
    let stays = !ui.log_since("picked the");
    ui.check("→ at the last: it stays", stays)?;
    ui.key_logs("down", "↓: the picture", "choosing the picture")?;
    ui.key_logs("right", "→: Maria's", &picked("picture", &maria))?;
    ui.key_logs("j", "j: the company", "choosing the company")?;
    ui.key_logs("right", "→: Peter's", &picked("company", &peter))?;
    ui.key_logs("h", "h: its own again", &picked("company", &byte))?;
    let inbox = ui.at(&format!("mail of contact {maria}")).expect("Inbox");
    ui.log_mark();
    ui.click(inbox);
    let clicked = ui.log_since(&picked("mail", &maria));
    ui.check("a click on Inbox picks it", clicked)?;
    let open = !ui.log_since("cancelled");
    ui.check("the question still open", open)?;
    ui.key_logs(
        "tab",
        "Tab, from there: the language",
        "choosing the language",
    )?;
    ui.key_logs("right", "→: Peter's", &picked("language", &peter))?;
    ui.key_logs("up", "↑: back", "choosing the mail")?;
    ui.mouse_to((5, 5));
    ui.wait(Duration::from_millis(300));
    ui.shot("picked");

    ui.step("Return merges them, what's picked kept");
    ui.key_logs(
        "enter",
        "Return merges them",
        &format!("merged contacts {maria}, {peter} into {byte}"),
    )?;
    let kept = ui.sql(&format!(
        "select name || ', ' || company || ', ' || approved || news || blocked from contacts \
         where id = {byte}"
    ));
    ui.equals(
        "Peter's name, its own company, Maria's place for mail",
        kept.as_str(),
        "Peter Horváth, Byte Media, 100",
    )?;
    let picture = ui.cx.update(|cx| {
        use crate::store::StoreContext as _;
        cx.store().contact_picture(ContactId(byte.parse().unwrap()))
    });
    let hers = picture.unwrap().as_deref() == Some(&hero[..]);
    ui.check("Maria's picture", hers)?;
    let slovak = ui.sql(
        "select group_concat(pattern, ' ') from (select pattern from language_rules \
         where language = 'sk_SK' order by pattern)",
    );
    ui.equals(
        "mail to all of its addresses in Peter's language (his by .sk), Rust Digest's in Jana's",
        slovak.as_str(),
        ".sk digest@rustdigest.org hello@weeklybyte.news maria@acme-design.com",
    )?;
    let news = ui.sql(&format!(
        "select count(*) from emails e join threads t on t.id = e.thread_id \
         join contact_addresses a on a.id = e.from_address_id \
         where a.contact_id = {byte} and t.mailbox = 'news'"
    ));
    ui.equals("none of its mail in the latest news", news.as_str(), "0")?;
    ui.wait(Duration::from_millis(300));
    ui.shot("merged-picked");
    Ok(())
}
