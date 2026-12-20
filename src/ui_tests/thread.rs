//! Reading through the new mail in its thread: the oldest unread opened, the quote at the end of a
//! reply shown and hidden (⌃Q, a click on its button, which stays put), marked read 3 seconds (on
//! gpui's clock) after its end is on the page; j, k, g and G from message to message, the column
//! gliding; the mouse over another message making it the current one, the one under them staying
//! put; m; h going on up the list; an attachment downloaded when opened (not opened:
//! `crate::off_screen`); archiving from a page, going on to the message under it, and ⌘Z bringing
//! it and its page back.

use std::time::Duration;

use super::{Checked, Ui};

pub fn run(ui: &mut Ui) -> Checked {
    let ms = Duration::from_millis;
    let contract = ui.id_of("Contract for the redesign");
    let partnership = ui.id_of("Partnership opportunity");
    let invoice = ui.id_of("Faktúra 2026/11");
    let proposal = ui.id_of("Proposal: website redesign");
    let reply = ui.id_of("Re: Proposal: website redesign");
    let in_thread = |id: i64| format!("showed email {id} in its thread");

    ui.step("Read through the new mail from the oldest unread, in its thread");
    ui.key("shift-g");
    ui.wait(ms(300));
    ui.key("k k k");
    let subject = ui.selected_subject();
    ui.equals(
        "G and k three times: the oldest unread (the read mail is older), the contract's thread",
        subject.as_str(),
        "Contract for the redesign",
    )?;
    ui.key_logs(
        "enter",
        "Return opens it",
        &format!("opened email {contract}"),
    )?;
    let thread = ui.log_since(&format!("showed thread of email {contract}: 3 messages"));
    ui.check(
        "in its thread: the proposal, the reply to it, then the contract",
        thread,
    )?;
    let pulled_out = ui.pulled_out();
    ui.equals(
        "and its drawer, Sort through, still pulled out",
        pulled_out.as_str(),
        "inbox",
    )?;
    ui.wait(ms(500));
    ui.shot("thread");
    // Unread, its sheet's bottom left corner is folded up over it as well as its top right: the
    // corner's tip at its square's top right (24 along each edge), lined blue.
    let corner = |ui: &Ui| {
        ui.at(&format!("bottom left corner of email {contract}"))
            .expect("the contract's sheet's bottom left corner")
    };
    let (left, bottom) = corner(ui);
    let lining = ui.color_at((left + 19, bottom - 19));
    ui.check(
        &format!("unread, its bottom left corner is folded up, lined blue: {lining:?}"),
        lining[2] > lining[0] + 60,
    )?;
    let sheet = ui
        .at(&format!("email {contract} in its thread"))
        .expect("the contract's sheet (14 down from its top)");
    let picture = ui
        .at(&format!("picture of email {contract}"))
        .expect("Maria's picture beside it");
    let below_top = picture.1 - (sheet.1 - 14);
    ui.check(
        &format!(
            "Maria's picture, {} across, centred on the sheet's first line (its middle {below_top} \
             down)",
            crate::margin::PICTURE
        ),
        (below_top - (crate::margin::PICTURE_TOP + crate::margin::PICTURE / 2.) as i32).abs() <= 1,
    )?;
    let face = ui.is_face(picture, crate::margin::PICTURE);
    ui.check(
        "with none of her own, her face: a head and shoulders in her colors",
        face,
    )?;
    let quote = format!("quote of email {contract}");
    let button = ui.at(&quote);
    ui.check(
        "the quote at the end of Maria's reply is hidden: a button where it folds shows it",
        button.is_some(),
    )?;
    ui.log_mark();
    ui.key("q");
    let shown = ui.log_since("showed the quote");
    ui.check("q doesn't show it (it approves a sender)", !shown)?;
    ui.key_logs(
        "ctrl-q",
        "⌃Q shows it",
        &format!("showed the quote of email {contract}"),
    )?;
    ui.wait(ms(400));
    // As high as it was (the sheet may still be shaking from q, side to side).
    let shown_at = ui.at(&quote);
    ui.check(
        "its button stays where it was, the quote opening under it",
        shown_at.map(|at| at.1) == button.map(|at| at.1),
    )?;
    // No Original button beside it (the picture shows it): ⇧O alone opens the original.
    ui.shot("quote-shown");
    ui.key_logs(
        "shift-o",
        "⇧O opens Maria's reply's original, with no button for it",
        &format!("would open the original of email {contract}"),
    )?;
    ui.key_logs(
        "ctrl-q",
        "⌃Q again hides it",
        &format!("hid the quote of email {contract}"),
    )?;
    let hidden_at = ui.at(&quote);
    ui.check(
        "its button still there",
        hidden_at.map(|at| at.1) == button.map(|at| at.1),
    )?;
    ui.log_mark();
    ui.click(hidden_at.unwrap());
    let shown = ui.log_since(&format!("showed the quote of email {contract}"));
    ui.check("a click on the button shows it again", shown)?;
    ui.key_logs(
        "ctrl-q",
        "⌃Q hides it again, as it does while writing",
        &format!("hid the quote of email {contract}"),
    )?;
    // Its end was on the page from the start: once a countdown starts, only another message being
    // the current one stops it.
    ui.advance(ms(3000));
    let seen = ui.log_has(&format!("email {contract} seen after 3 s"));
    ui.check("its end on the page 3 seconds, the contract is read", seen)?;
    ui.wait(ms(650));
    let (left, bottom) = corner(ui);
    let paper = ui.color_at((left + 19, bottom - 19));
    ui.check(
        &format!("and its bottom left corner has unfolded, the sheet whole: {paper:?}"),
        paper.iter().all(|&value| value >= 245),
    )?;

    ui.step("In a thread, j and k go from message to message, g and G to the first and the last");
    ui.key_logs("k", "k: the reply before it", &in_thread(reply))?;
    ui.wait(ms(500));
    ui.shot("thread-previous");
    ui.key_logs("g", "g: the first, the proposal", &in_thread(proposal))?;
    ui.wait(ms(600));
    ui.key_logs("j", "j: the reply again", &in_thread(reply))?;
    ui.wait(ms(600));
    let glided = ui.rose(&format!("email {reply} in its thread"));
    ui.check("the column glides down to it rather than jumping", glided)?;
    let attachment: i64 = ui
        .sql(&format!(
            "select id from attachments where email_id = {proposal}"
        ))
        .parse()
        .unwrap();
    let over = ui.at(&format!("attachment {attachment}"));
    ui.check(
        "the proposal's attachment is on the page, above it",
        over.is_some(),
    )?;
    let contract_at = ui.sheet_at(contract).expect("the contract drawn");
    ui.log_mark();
    ui.mouse_to(over.unwrap());
    let current = ui.log_since(&in_thread(proposal));
    ui.check(
        "the mouse moving over the proposal makes it the current one",
        current,
    )?;
    ui.wait(ms(500));
    let at = ui.sheet_at(contract).expect("the contract drawn");
    if (at - contract_at).abs() > 1 {
        println!("    at {at}, was {contract_at}");
    }
    ui.check(
        "it grows in its place and the reply shrinks in its: the contract under them doesn't move",
        (at - contract_at).abs() <= 1,
    )?;
    ui.key_logs("shift-g", "G: the last, the contract", &in_thread(contract))?;
    let placed = |ui: &Ui| format!("{} {}", ui.mailbox_of(contract), ui.seen_of(contract));
    ui.key("m");
    let unread = ui.log_since(&format!("marked email {contract} unread"));
    ui.check("m marks it unread", unread)?;
    ui.wait(ms(200));
    ui.shot("corners-folding");
    ui.equals(
        "it stays in the inbox, unread",
        placed(ui).as_str(),
        "inbox 0",
    )?;
    ui.key("m");
    let read = ui.log_since(&format!("marked email {contract} read"));
    ui.check("m again marks it read", read)?;
    ui.equals(
        "it stays in the inbox, read",
        placed(ui).as_str(),
        "inbox 1",
    )?;
    let left = ui.log_since("showed list");
    ui.check("and open", !left)?;
    ui.key_logs(
        "h",
        "h goes on to the next thread up the list, a new sender's: by its date, as anyone's",
        &format!("opened email {partnership}"),
    )?;
    let band = ui.at(&format!("band of email {partnership}"));
    ui.check("a band over it says it's from a new sender", band.is_some())?;
    ui.wait(ms(400));
    ui.shot("new-sender-next");
    ui.key_logs(
        "h",
        "h again, the next one up",
        &format!("opened email {invoice}"),
    )?;
    let seen = ui.seen_of(partnership);
    ui.equals(
        "left within 3 seconds, the new sender's is still unread",
        seen.as_str(),
        "0",
    )?;
    let rows = ui.sql(&format!(
        "select (length(rich) - length(replace(rich, '\"Row\"', ''))) / 5 from emails
           where id = {invoice}"
    ));
    ui.equals(
        "its HTML has a table, four rows in columns (see attachment.png)",
        rows.as_str(),
        "4",
    )?;

    ui.step("Attachments download only when opened: a double-click on one, as in Finder");
    let attachment: i64 = ui
        .sql(&format!(
            "select id from attachments where email_id = {invoice}"
        ))
        .parse()
        .unwrap();
    let path = |ui: &Ui| {
        ui.sql(&format!(
            "select coalesce(path, '-') from attachments where id = {attachment}"
        ))
    };
    ui.equals("the invoice's PDF isn't downloaded", path(ui).as_str(), "-")?;
    let row = ui.at(&format!("attachment {attachment}"));
    ui.check("its row is on the page", row.is_some())?;
    let row = row.unwrap();
    ui.shot("attachment");
    ui.log_mark();
    ui.click(row);
    ui.wait(ms(200));
    let clicked = ui.log_since(&format!("downloaded attachment {attachment}"))
        || ui.log_since(&format!("opened attachment {attachment}"));
    ui.check("a click on its row does nothing: it's no button", !clicked)?;
    ui.log_mark();
    ui.double_click(row);
    ui.wait(ms(200));
    let downloaded = ui.log_since(&format!("downloaded attachment {attachment}"));
    ui.check("a double-click downloads it", downloaded)?;
    let opened = ui.log_since(&format!("opened attachment {attachment}"));
    ui.check("and opens it", opened)?;
    let file = std::path::PathBuf::from(path(ui));
    let kept = std::fs::metadata(&file).is_ok_and(|file| file.len() > 0);
    ui.check("the database names the downloaded file", kept)?;
    ui.check(
        "into the Attachments folder",
        file.starts_with(ui.dir.canonicalize().unwrap().join("Attachments"))
            && file.ends_with("faktura-2026-11.pdf"),
    )?;
    ui.advance(ms(3000));
    let seen = ui.log_has(&format!("email {invoice} seen after 3 s"));
    ui.check("open for 3 seconds, the invoice is read", seen)?;

    ui.step("The mouse over its row brings up the download: a copy in Downloads, never over one");
    let downloads = ui.dir.join("Downloads");
    ui.mouse_to(row);
    ui.wait(ms(200));
    ui.shot("attachment-hover");
    let save = ui.at(&format!("attachment {attachment}'s download"));
    ui.check(
        "the download at its right",
        save.is_some_and(|save| save.0 > row.0),
    )?;
    ui.log_mark();
    ui.click(save.unwrap());
    let saved = ui.log_since(&format!("saved attachment {attachment} to Downloads"));
    ui.check("a click saves it to Downloads", saved)?;
    let copy = downloads.join("faktura-2026-11.pdf");
    let same = std::fs::read(&copy).ok() == std::fs::read(&file).ok();
    ui.check("a copy of the file, under its name", copy.exists() && same)?;
    let opened = ui.log_since(&format!("opened attachment {attachment}"));
    ui.check("not opened again", !opened)?;
    ui.shot("attachment-saved");
    ui.click(save.unwrap());
    let again = downloads.join("faktura-2026-11-2.pdf");
    ui.check("again: beside it, as Safari names one", again.exists())?;

    ui.step("Save all to Downloads, on the box's line: a folder named after the subject");
    let all = ui.at(&format!("save all attachments of email {invoice}"));
    ui.check(
        "on the box's top line, at its right",
        all.zip(save)
            .is_some_and(|(all, save)| all.1 < save.1 && all.0 > row.0),
    )?;
    ui.log_mark();
    ui.click(all.unwrap());
    let saved = ui.log_since(&format!(
        "saved 1 attachment of email {invoice} to a folder in Downloads"
    ));
    ui.check("a click saves them all, even one", saved)?;
    let folder = downloads.join("Faktúra 2026_11");
    let inside = folder.join("faktura-2026-11.pdf").exists();
    ui.check("in a folder named after its subject", inside)?;
    ui.click(all.unwrap());
    let again = downloads
        .join("Faktúra 2026_11-2")
        .join("faktura-2026-11.pdf");
    ui.check("again: another folder beside it", again.exists())?;
    ui.mouse_to((row.0, row.1 + 2000));

    ui.step(
        "Archiving from its page goes on to the message under it; ⌘Z brings it back, and its page, its envelope flying back to its sheet",
    );
    let placed = |ui: &Ui| format!("{} {}", ui.mailbox_of(invoice), ui.seen_of(invoice));
    ui.log_mark();
    ui.key("a");
    ui.wait(ms(120));
    ui.shot("sheet-shrinking");
    ui.wait(ms(200));
    ui.shot("archive-flying");
    let archived = ui.log_since(&format!("archived email {invoice}"));
    ui.check("a archives the invoice", archived)?;
    let flew = ui.log_since(&format!("flew email {invoice} to archive"));
    ui.check("it flies to the Archive drawer", flew)?;
    ui.equals("archived and read", placed(ui).as_str(), "archive 1")?;
    let next = ui.log_since(&format!("opened email {partnership}"));
    ui.check(
        "the page goes on to the message under it in the list, the new sender's",
        next,
    )?;
    ui.wait(ms(500));
    let rose = ui.rose(&format!("date of email {partnership}"));
    ui.check(
        "its page slides up into the place of the one archived",
        rose,
    )?;
    ui.key_logs(
        "cmd-z",
        "⌘Z brings it back",
        &format!("undid Archived of email {invoice}"),
    )?;
    ui.equals(
        "in the inbox again, as read as it was",
        placed(ui).as_str(),
        "inbox 1",
    )?;
    let page = ui.log_since(&format!("opened email {invoice}"));
    ui.check("and its page", page)?;
    let selected = ui.selected();
    ui.equals("selected in the list again", selected, Some(invoice))?;
    let back = ui.log_since(&format!("flew email {invoice} back from archive"));
    ui.check("its envelope flying back out of the Archive drawer", back)?;
    ui.wait(ms(500));
    ui.key_logs("escape", "Escape: the list", "showed list")
}
