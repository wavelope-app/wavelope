//! News: an HTML newsletter through Wavelope's own subset of HTML, its images drawn (its sender's
//! approved; inline ones, attachments: nothing comes over the network), a link and a picture
//! clicked (logged, not opened: `crate::off_screen`). News's drawers along the
//! bottom of its pages, as the inbox's: its archive, the latest news (pulled out over its list and
//! a message from it) and Read later; `a`, `s` and `d` sorting a newsletter among them, none
//! coming up; ⇧A, ⇧S and ⇧D on its pages opening them, Tab and ⇧Tab going round them. A
//! newsletter deleted has the Trash's drawer come up (News's sinking first), and ⇧N on another,
//! its sender out of the news, Sort through's after the Trash's has sunk. Its original (a web
//! view, which needs the real run loop) and a message in a window of its own are the VM's.

use std::time::Duration;

use super::{Checked, MAIL, Ui};

pub fn run(ui: &mut Ui) -> Checked {
    let byte = ui.id_of(
        "Issue #212: Local-first software, five years on, where sync still hurts, and three \
         libraries worth a look",
    );

    ui.step(
        "An HTML newsletter shows through Wavelope's own subset of HTML, its images drawn (its sender's approved); a click on a link opens it, and on a picture, the link it's in",
    );
    ui.key_logs("#", "⇧3 shows the news", "showed tab news")?;
    let title = ui.log_has("title news at ");
    ui.check("its name over it", title)?;
    ui.equals(
        "News's drawers along the bottom, the latest news' pulled out",
        ui.pulled_out().as_str(),
        "news",
    )?;
    for drawer in ["news_archive", "news", "read_later"] {
        let shown = ui.at(&format!("drawer {drawer}")).is_some();
        ui.check(&format!("{drawer}'s drawer"), shown)?;
    }
    let counted = ui.log_has("drawer news holds 4") && ui.log_has("drawer read_later holds 1");
    ui.check(
        "the latest news and Read later say how many they hold",
        counted,
    )?;
    ui.wait(Duration::from_millis(400));
    ui.shot("news-drawers");
    let selected = ui.selected();
    ui.equals("the newsletter is first", selected, Some(byte))?;
    ui.key_logs("enter", "Return opens it", &format!("opened email {byte}"))?;
    let pulled_out = ui.pulled_out();
    ui.equals(
        "the latest news' drawer pulled out over it too",
        pulled_out.as_str(),
        "news",
    )?;
    let link = ui.log_has(&format!("link of email {byte} at "));
    ui.check("its first link is on the page", link)?;
    let images = ui.sql(&format!(
        "select (length(rich) - length(replace(rich, '\"Image\"', ''))) / 7 from emails
           where id = {byte}"
    ));
    ui.equals(
        "four images in its text (the logo, the picture, the icon and a pixel that doesn't say it's one; not the one that does)",
        images.as_str(),
        "4",
    )?;
    // The images load on gpui's background tasks: a few frames.
    ui.wait(Duration::from_millis(300));
    for (what, line) in [
        (
            "the picture is drawn",
            "drew image cid:hero@weeklybyte.news",
        ),
        ("and the logo", "drew image cid:logo@weeklybyte.news"),
        (
            "the icon, 24 pixels square, left out (up to 32: Settings' Reading)",
            &format!("left out small squares of email {byte}: 1"),
        ),
        (
            "the pixel loaded is too small to be a picture: not drawn",
            "skipped image cid:open@weeklybyte.news: 1×1, too small to show",
        ),
    ] {
        let logged = ui.log_has(line);
        ui.check(what, logged)?;
    }
    let pixel = ui.log_has("drew image cid:open@weeklybyte.news");
    ui.check("never", !pixel)?;
    let icon = ui.log_has("drew image cid:mastodon@weeklybyte.news");
    ui.check("nor the icon", !icon)?;
    let picture = ui.at("image cid:hero@weeklybyte.news");
    ui.check("the picture is on the page", picture.is_some())?;
    ui.wait(Duration::from_millis(500));
    ui.shot("html-newsletter");
    let link = ui.at(&format!("link of email {byte}")).unwrap();
    ui.log_mark();
    ui.click(link);
    let opened = ui.log_since("opened link https://weeklybyte.news/");
    ui.check("a click on the link opens it in the browser", opened)?;
    ui.log_mark();
    ui.click(picture.unwrap());
    let opened = ui.log_since("opened link https://weeklybyte.news/212/crdts");
    ui.check(
        "a click on the picture opens the link it's in, not the picture",
        opened,
    )?;

    ui.step(
        "d puts a newsletter in Read later, a in News's archive, s back in the latest news, each flying into its own drawer, none coming up; ⇧D, ⇧A and ⇧S open them; ⌘Z puts it back",
    );
    ui.key_logs("#", "⇧3 shows the news", "showed tab news")?;
    let loaded = ui.log_has("loaded 4 emails in news");
    ui.check("4 of them", loaded)?;
    let seen = |ui: &Ui| ui.sql(&format!("select seen from emails where id = {byte}"));
    let unread = seen(ui);
    let place = |ui: &Ui| {
        ui.sql(&format!(
            "select thread_mailbox from {MAIL} where id = {byte}"
        ))
    };
    let selected = ui.selected();
    ui.equals("the newsletter selected", selected, Some(byte))?;
    ui.key_logs(
        "d",
        "d puts it in Read later",
        &format!("moved email {byte} to read_later"),
    )?;
    let flew = ui.log_since(&format!("flew email {byte} to read_later"));
    ui.check("its envelope flies to Read later's drawer", flew)?;
    let came = ui.log_since("came up");
    ui.check("no drawer comes up: it's on the page", !came)?;
    ui.equals("it's in Read later", place(ui).as_str(), "read_later")?;
    ui.wait(Duration::from_millis(700));
    let counted = ui.log_since("drawer read_later holds 2") && ui.log_since("drawer news holds 3");
    ui.check("Read later holds 2, the latest news 3", counted)?;
    ui.shot("news-into-read-later");
    ui.key_logs("shift-d", "⇧D opens Read later", "showed tab read_later")?;
    ui.equals(
        "its drawer pulled out",
        ui.pulled_out().as_str(),
        "read_later",
    )?;
    let selected = ui.selected();
    ui.equals("the newsletter first there", selected, Some(byte))?;
    ui.wait(Duration::from_millis(400));
    ui.shot("read-later");
    ui.key_logs(
        "a",
        "a puts it in News's archive",
        &format!("moved email {byte} to news_archive"),
    )?;
    let flew = ui.log_since(&format!("flew email {byte} to news_archive"));
    ui.check("its envelope flies to News's archive's drawer", flew)?;
    ui.equals("read, archived", seen(ui).as_str(), "1")?;
    ui.key_logs(
        "shift-a",
        "⇧A opens News's archive",
        "showed tab news_archive",
    )?;
    let selected = ui.selected();
    ui.equals("the newsletter first there", selected, Some(byte))?;
    ui.key_logs(
        "s",
        "s puts it back in the latest news",
        &format!("moved email {byte} to news"),
    )?;
    ui.key_logs("shift-s", "⇧S opens the latest news", "showed tab news")?;
    ui.key_logs(
        "s",
        "s there does nothing",
        &format!("refused sort through of email {byte}"),
    )?;
    for (key, to) in [
        ("tab", "read_later"),
        ("tab", "news_archive"),
        ("tab", "news"),
        ("shift-tab", "news_archive"),
        ("shift-tab", "read_later"),
        ("shift-tab", "news"),
    ] {
        ui.key_logs(
            key,
            &format!("{key} goes round News's drawers, to {to}"),
            &format!("showed tab {to}"),
        )?;
    }
    for undone in ["Moved to Latest news", "Archived", "Moved to Read later"] {
        ui.key_logs(
            "cmd-z",
            &format!("⌘Z undoes {undone}"),
            &format!("undid {undone} of email {byte}"),
        )?;
        ui.wait(Duration::from_millis(1_200));
    }
    ui.equals("back in the latest news", place(ui).as_str(), "news")?;
    ui.equals("read as it was", seen(ui), unread)?;

    ui.step(
        "⌫ on a newsletter: the Trash's drawer comes up for it, News's sinking first, and goes back down 3 s after; ⌘Z brings it up again; ⇧N on another, its sender out of the news, has Sort through's come up once the Trash's has sunk",
    );
    ui.key_logs("#", "⇧3 shows the news", "showed tab news")?;
    let selected = ui.selected();
    ui.equals("the newsletter selected", selected, Some(byte))?;
    ui.key_asked(
        "backspace",
        &format!("moving email {byte} to trash"),
        "⌫ deletes it",
        "drawer trash came up",
    )?;
    ui.wait(Duration::from_millis(700));
    let up = ui.at("drawer trash").is_some();
    ui.check("it's up", up)?;
    ui.shot("trash-comes-up");
    // Its stay counts from the end of the flight.
    ui.wait(Duration::from_millis(600));
    ui.advance(Duration::from_millis(3_200));
    let down = ui.log_since("drawer trash went back down");
    ui.check("3 s after, it goes back down", down)?;
    ui.wait(Duration::from_millis(600));
    ui.key_logs(
        "cmd-z",
        "⌘Z takes it out of the Trash",
        &format!("undid Moved to Trash of email {byte}"),
    )?;
    let came = ui.log_since("drawer trash came up");
    ui.check("the Trash's comes up again, to let it out", came)?;
    ui.wait(Duration::from_millis(1_600));
    ui.equals("it's in the latest news again", place(ui).as_str(), "news")?;
    ui.key_asked(
        "backspace",
        &format!("moving email {byte} to trash"),
        "⌫ deletes it again, into the Trash's drawer still up",
        &format!("flew email {byte} to trash"),
    )?;
    ui.wait(Duration::from_millis(400));
    let next = ui.selected().expect("the next newsletter selected");
    let sender = ui.sql(&format!(
        "select from_address from emails where id = {next}"
    ));
    ui.key_logs(
        "shift-n",
        "⇧N on the next asks first, as moving a sender into the news does",
        &format!("asked about moving sender {sender} to inbox"),
    )?;
    ui.wait(Duration::from_millis(300));
    let pointed = ui.log_since(&format!("question points at the row of email {next}"));
    ui.check("in a bubble under its row", pointed)?;
    ui.shot("out-of-news-question");
    ui.key_logs(
        "enter",
        "Return takes its sender out of the news, it to Sort through",
        &format!("flew email {next} to inbox"),
    )?;
    let came = ui.log_since("drawer inbox came up");
    ui.check("Sort through's drawer comes up", came)?;
    ui.wait(Duration::from_millis(100));
    let sinking = ui.at_since("drawer trash").is_some();
    ui.check("the Trash's sinks first", sinking)?;
    ui.shot("previous-drawer-sinking");
    ui.wait(Duration::from_millis(500));
    let rose = ui.moved_smoothly("drawer inbox");
    ui.check("Sort through's rises in its own place", rose)?;
    ui.shot("next-drawer-up");
    Ok(())
}
