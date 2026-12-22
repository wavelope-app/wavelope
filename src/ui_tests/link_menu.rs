//! A right-click on a link in a message's text: its menu, at the mouse, Copy URL alone, which
//! puts the link's URL on the pasteboard. Nothing on the text around it; a key closes it and
//! does nothing else (`a` archives nothing, Escape doesn't leave the message). A new sender's
//! image in a link is a chip: Copy URL there copies the link, and nothing loads. The band's
//! address, a link to its contact's page and no URL, has no menu.
//!
//! The mouse resting on a link shows its URL in a little popup under it (`LinkTip`), not at once;
//! it goes as the mouse leaves the link, and with a key, a scroll or a right-click (the link's menu
//! instead). On the chip, the link's URL.

use std::time::Duration;

use super::attachments::select;
use super::{Checked, Ui};
use crate::text_field::LINK_TIP_AFTER;

/// Maria's: a link in a sentence, and one to write to.
const LINKS: &str = r#"<p>The plans are <a href="https://acme-design.com/plans?rev=3">on our
site</a>, as promised.</p>
<p>Questions go to <a href="mailto:studio@acme-design.com">the studio</a>.</p>"#;

/// A new sender's: an image in a link, a chip till they're approved.
const OFFER: &str = r#"<p><a href="https://new-sender.example/offer"><img
src="https://new-sender.example/banner.png" alt="Spring sale"></a> on everything.</p>"#;

/// Right-clicks the first link of message `id`: its menu, for `url`.
fn right_click_link(ui: &mut Ui, id: i64, url: &str) -> Checked {
    let link = ui.at(&format!("link of email {id}")).expect("its link");
    ui.log_mark();
    ui.right_click(link);
    let opened = ui.log_since(&format!("opened the menu of link {url}"));
    ui.check("a right-click on the link: its menu", opened)
}

/// Moves the mouse onto the first link of message `id`: its URL, `url`, shows under it after a
/// moment (`LINK_TIP_AFTER`), not at once.
fn hover_shows_url(ui: &mut Ui, id: i64, url: &str) -> Checked {
    let link = ui.at(&format!("link of email {id}")).expect("its link");
    ui.log_mark();
    ui.mouse_to(link);
    let shown = format!("showed the URL of link {url}");
    let at_once = ui.log_since(&shown);
    ui.check("the mouse onto a link: its URL not at once", !at_once)?;
    ui.wait(LINK_TIP_AFTER + Duration::from_millis(50));
    let shown = ui.log_since(&shown);
    ui.check("but once it has rested on it", shown)
}

pub fn run(ui: &mut Ui) -> Checked {
    let ms = Duration::from_millis;

    ui.step(
        "An approved sender's link: the mouse resting on it shows its URL; off it, a key or a scroll hide it",
    );
    let (plans, _) = ui.deliver_html("maria@acme-design.com", "Site plans", LINKS, &[]);
    let found = select(ui, plans);
    ui.check("the message, in the inbox", found)?;
    ui.key_logs("enter", "Return opens it", &format!("opened email {plans}"))?;
    ui.wait(ms(100));
    let text = ui.at(&format!("text of email {plans}")).expect("its text");
    let url = "https://acme-design.com/plans?rev=3";
    hover_shows_url(ui, plans, url)?;
    ui.shot("link-url");
    ui.log_mark();
    ui.mouse_to(text);
    let hid = ui.log_since(&format!("hid the URL of link {url}"));
    ui.check("the mouse off the link: it goes", hid)?;
    hover_shows_url(ui, plans, url)?;
    ui.log_mark();
    ui.key("cmd-c");
    let hid = ui.log_since(&format!("hid the URL of link {url}"));
    ui.check("a key hides it", hid)?;
    hover_shows_url(ui, plans, url)?;
    ui.log_mark();
    let link = ui.at(&format!("link of email {plans}")).expect("its link");
    ui.scroll(link, -4, 1, 16);
    let hid = ui.log_since(&format!("hid the URL of link {url}"));
    ui.check("a scroll hides it", hid)?;

    ui.step(
        "A right-click on the link opens its menu (its URL goes), Copy URL alone; one on the text nothing; a key closes it and does nothing else",
    );
    ui.log_mark();
    ui.right_click(text);
    let opened = ui.log_since("opened the menu of");
    ui.check("a right-click on the text: no menu", !opened)?;
    hover_shows_url(ui, plans, url)?;
    right_click_link(ui, plans, url)?;
    let hid = ui.log_since(&format!("hid the URL of link {url}"));
    ui.check("and the link's URL goes", hid)?;
    ui.wait(ms(100));
    let copy = ui.at("link menu: copy url");
    ui.check("Copy URL, in it", copy.is_some())?;
    let image_items = ui.log_since("image menu: ");
    ui.check("and nothing of an image's", !image_items)?;
    ui.shot("link-menu");
    let drawer = ui.drawer_of(plans);
    ui.log_mark();
    ui.key("a");
    let closed = ui.log_since("closed the link menu");
    ui.check("a closes it", closed)?;
    let after = ui.drawer_of(plans);
    ui.equals("and archives nothing", after.as_str(), drawer.as_str())?;
    right_click_link(ui, plans, url)?;
    ui.log_mark();
    ui.key("escape");
    let closed = ui.log_since("closed the link menu");
    ui.check("Escape closes it", closed)?;
    let left = ui.log_since("showed list");
    ui.check("and leaves the message open", !left)?;
    right_click_link(ui, plans, url)?;
    ui.log_mark();
    ui.click(text);
    let closed = ui.log_since("closed the link menu");
    ui.check("a click beside it closes it", closed)?;

    ui.step("Copy URL puts the link's URL on the pasteboard, and the menu closes");
    right_click_link(ui, plans, url)?;
    ui.wait(ms(100));
    let copy = ui.at("link menu: copy url").expect("Copy URL");
    ui.log_mark();
    ui.click(copy);
    let copied = ui.log_since(&format!("copied link {url}"));
    ui.check("a click on Copy URL copies it", copied)?;
    let clipboard = ui.clipboard();
    ui.equals(
        "the URL, on the pasteboard",
        clipboard.as_deref(),
        Some(url),
    )?;
    let opened = ui.log_since(&format!("opened link {url}"));
    ui.check("not opened", !opened)?;
    ui.wait(ms(100));
    ui.shot("copied");
    ui.key("a");
    let archived = ui.log_since(&format!("archived email {plans}"));
    ui.check("the menu's gone: a archives the message again", archived)?;

    ui.step(
        "A new sender's image in a link is a chip: Copy URL copies the link; the band's address has no menu",
    );
    ui.key_logs("escape", "Escape: the list", "showed list")?;
    let (offer, _) = ui.deliver_html("someone@new-sender.example", "Spring sale", OFFER, &[]);
    let found = select(ui, offer);
    ui.check("their message, in the inbox", found)?;
    ui.key_logs("enter", "Return opens it", &format!("opened email {offer}"))?;
    ui.wait(ms(100));
    let link = "https://new-sender.example/offer";
    hover_shows_url(ui, offer, link)?;
    ui.shot("chip-url");
    right_click_link(ui, offer, link)?;
    ui.wait(ms(100));
    let copy = ui.at("link menu: copy url").expect("Copy URL");
    ui.click(copy);
    let clipboard = ui.clipboard();
    ui.equals(
        "the link's URL, not the image's",
        clipboard.as_deref(),
        Some(link),
    )?;
    let loaded = ui.log_has("drew image https://new-sender.example/banner.png");
    ui.check("the image not loaded", !loaded)?;
    let address = ui.at(&format!("address of email {offer}"));
    ui.check("the band's address is on the page", address.is_some())?;
    ui.log_mark();
    ui.right_click(address.unwrap());
    let opened = ui.log_since("opened the menu of");
    ui.check("a right-click on it: no menu", !opened)
}
