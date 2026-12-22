//! Merging contacts: on the index, contacts marked with `v` (or a count's), `m` merges them into
//! the one selected, the gold dot (else the first), once asked (Escape at the question first):
//! its name and its addresses first, the others' addresses its own after them, their mail with
//! them, filed as its is. One alone has nothing to merge with.

use std::time::Duration;

use super::{Checked, Ui};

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
    Ok(())
}
