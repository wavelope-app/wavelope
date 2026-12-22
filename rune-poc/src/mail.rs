//! The sample mail the animations play on: made up, in memory, never the Mac app's database.

use rune::Icon;

use crate::address::Address;
use crate::icons;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Drawer {
    Archive,
    SortThrough,
    GetBackTo,
    Spam,
    Sent,
}

impl Drawer {
    pub const ALL: [Drawer; 5] = [
        Drawer::Archive,
        Drawer::SortThrough,
        Drawer::GetBackTo,
        Drawer::Spam,
        Drawer::Sent,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Drawer::Archive => "Archive",
            Drawer::SortThrough => "Sort through",
            Drawer::GetBackTo => "Get back to",
            Drawer::Spam => "Spam",
            Drawer::Sent => "Sent",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Drawer::Archive => "drawer-archive",
            Drawer::SortThrough => "drawer-sort-through",
            Drawer::GetBackTo => "drawer-get-back-to",
            Drawer::Spam => "drawer-spam",
            Drawer::Sent => "drawer-sent",
        }
    }

    pub fn icon(self) -> &'static Icon {
        match self {
            Drawer::Spam => &icons::BAN,
            Drawer::Archive => &icons::CHECK,
            _ => &icons::MAIL,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Email {
    pub id: u32,
    pub from: Address,
    pub subject: String,
    pub html: String,
    pub unread: bool,
    pub drawer: Drawer,
}

impl Email {
    /// Its first words, in a list.
    pub fn preview(&self) -> String {
        let edit = rune::TextEdit::from_html(&self.html);
        edit.text.replace('\n', " ").chars().take(120).collect()
    }
}

pub fn sample() -> Vec<Email> {
    let email = |id, name: &str, at: &str, subject: &str, html: &str, unread| Email {
        id,
        from: Address::new(name, at),
        subject: subject.into(),
        html: html.into(),
        unread,
        drawer: Drawer::SortThrough,
    };
    vec![
        email(
            1,
            "Jana Nováková",
            "jana.novakova@example.sk",
            "Chata na víkend",
            "<p>Ahoj,</p><p>berieme sánky a <b>teplé čaje</b>. Prídeš aj ty?</p><p>Jana</p>",
            true,
        ),
        email(
            2,
            "Emma Clarke",
            "emma@example.com",
            "The plans for Friday",
            "<p>Here's what we need:</p><ul><li>the drawings</li><li>two chairs</li></ul>\
             <p>See <a href=\"https://example.com/plans\">the plans</a>.</p>",
            true,
        ),
        email(
            3,
            "Peter Kováč",
            "peter@example.sk",
            "Faktúra za november",
            "<p>Dobrý deň, posielam faktúru. S pozdravom, Peter</p>",
            false,
        ),
        email(
            4,
            "Loud Deals",
            "deals@example.net",
            "Last chance!!!",
            "<p>Everything must go, today only.</p>",
            true,
        ),
        email(
            5,
            "Emma Clarke",
            "emma@example.com",
            "Re: Lunch",
            "<p>One o'clock works. See you there!</p>",
            false,
        ),
    ]
}
