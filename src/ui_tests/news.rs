//! News: an HTML newsletter through Waterway's own subset of HTML, its images drawn (its sender's
//! approved; inline ones, attachments: nothing comes over the network), the Newsletter sticker, a
//! link and a picture clicked (logged, not opened: `crate::off_screen`); and a newsletter put in
//! Get back to, staying in News too. No drawers in News: none along the bottom of its list, nor of
//! a message from it. Its original (a web view, which needs the real run loop) and a message in a
//! window of its own are the VM's.

use std::time::Duration;

use super::{Checked, MAIL, Ui};

pub fn run(ui: &mut Ui) -> Checked {
    let byte = ui.id_of(
        "Issue #212: Local-first software, five years on, where sync still hurts, and three \
         libraries worth a look",
    );

    ui.step(
        "An HTML newsletter shows through Waterway's own subset of HTML, its images drawn (its sender's approved), a Newsletter sticker on it; a click on a link opens it, and on a picture, the link it's in",
    );
    ui.key_logs("cmd-3", "⌘3 shows the news", "showed tab news")?;
    let title = ui.log_has("title news at ");
    ui.check("its name over it", title)?;
    ui.equals(
        "no drawers along the bottom: none pulled out",
        ui.pulled_out().as_str(),
        "none",
    )?;
    ui.wait(Duration::from_millis(400));
    ui.shot("news-without-drawers");
    let selected = ui.selected();
    ui.equals("the newsletter is first", selected, Some(byte))?;
    ui.key_logs("enter", "Return opens it", &format!("opened email {byte}"))?;
    let pulled_out = ui.pulled_out();
    ui.equals(
        "no drawers over it either: none pulled out",
        pulled_out.as_str(),
        "none",
    )?;
    ui.log_mark();
    ui.key("tab shift-tab");
    let left = ui.log_since("showed tab") || ui.log_since("showed list");
    ui.check("Tab and ⇧Tab keep the newsletter open", !left)?;
    let sticker = ui.log_has(&format!("labels of email {byte}: Newsletter"));
    ui.check("a sticker says it's a newsletter", sticker)?;
    let stuck = ui.stuck_by_sheet("Newsletter", byte);
    ui.check(
        "stuck in the top right, by the sheet, level with the subject",
        stuck,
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
            "and the icon, with no alt text",
            "drew image cid:mastodon@weeklybyte.news",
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

    ui.step("News put in Get back to stays in News, saying so; ⌘Z takes it out of Get back to");
    ui.key_logs("cmd-3", "⌘3 shows the news", "showed tab news")?;
    let loaded = ui.log_has("loaded 4 emails in news");
    ui.check("4 of them", loaded)?;
    let kept = ui.selected().expect("a message selected");
    ui.key_logs(
        "d",
        "d puts it in Get back to",
        &format!("moved email {kept} to later, still in news"),
    )?;
    let flew = ui.log_since(&format!("flew email {kept} to later"));
    ui.check("its envelope flies to Get back to's drawer", flew)?;
    let came = ui.log_since("drawer later came up");
    ui.check(
        "News has no drawers: Get back to's comes up for it, alone, in its mist",
        came,
    )?;
    ui.wait(Duration::from_millis(700));
    let up = ui.at("drawer later").is_some();
    ui.check("it's up", up)?;
    ui.shot("get-back-to-comes-up");
    let places = ui.sql(&format!(
        "select thread_mailbox || ',' || also_in from {MAIL} where id = {kept}"
    ));
    ui.equals(
        "it's in Get back to, and in News too",
        places.as_str(),
        "later,news",
    )?;
    let listed = ui.log_since("loaded 4 emails in news");
    ui.check("News still lists it", listed)?;
    let selected = ui.selected();
    ui.equals("still selected", selected, Some(kept))?;
    ui.wait(Duration::from_millis(600));
    ui.shot("news-in-get-back-to");
    ui.advance(Duration::from_millis(3_200));
    let down = ui.log_since("drawer later went back down");
    ui.check("3 s after, it goes back down", down)?;
    ui.wait(Duration::from_millis(600));
    ui.key_logs(
        "cmd-z",
        "⌘Z takes it out of Get back to",
        &format!("undid Moved to Get back to of email {kept}"),
    )?;
    let came = ui.log_since("drawer later came up");
    ui.check("Get back to's comes up again, to let it out", came)?;
    ui.wait(Duration::from_millis(1_600));
    let places = ui.sql(&format!(
        "select thread_mailbox || ',' || coalesce(also_in, '-') from {MAIL} where id = {kept}"
    ));
    ui.equals("it's only in News again", places.as_str(), "news,-")?;
    ui.log_mark();
    ui.key("tab shift-tab");
    let left = ui.log_since("showed tab");
    ui.check("Tab and ⇧Tab stay on News", !left)?;
    ui.key_logs(
        "a",
        "Archive while Get back to is up",
        "drawer archive came up",
    )?;
    ui.wait(Duration::from_millis(100));
    let sinking = ui.at_since("drawer later").is_some();
    ui.check("Get back to sinks first", sinking)?;
    ui.shot("previous-drawer-sinking");
    ui.wait(Duration::from_millis(500));
    let rose = ui.moved_smoothly("drawer archive");
    ui.check("the archive rises in its own place", rose)?;
    ui.shot("next-drawer-up");
    Ok(())
}
