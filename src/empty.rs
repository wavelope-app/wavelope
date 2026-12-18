//! What an empty drawer's or mailbox's list says: a little drawing of what it's for, with nothing
//! in it (an in-tray swept clean for Sort through, an alarm clock asleep for Get back to, a box for
//! the archive…) over a line saying so (`words`). Contacts' drawers have theirs too (`Drawn`): a
//! guest list none of whose boxes are ticked for Approved, a name tag left blank for New senders,
//! a velvet rope with no one behind it for Blocked, and Spam's shield for Spammers
//! (`references/contacts-empty.html`).
//!
//! A drawing is an SVG in `assets/empty/`, named after its mailbox (`Mailbox::code`; News's
//! archive and Read later have the archive's and Get back to's) or its drawer of Contacts
//! (`ContactStatus::code`, a space an underscore), with a group for each ink:
//! `paper`, `tint`, `accent`, `line` and `check`, in the order they're drawn. gpui draws an SVG in
//! one color (as a mask), so each group is drawn on its own, in its color from the theme
//! (`Ink::color`), one over the other: the drawings follow the light and the dark. The colors in
//! the files are only for looking at them; how opaque a shape is counts.

use std::collections::HashMap;
use std::sync::LazyLock;

use gpui::{AnyElement, Hsla, IntoElement, ParentElement, Styled, canvas, div, px, svg};

use crate::layout;
use crate::store::{ContactStatus, Mailbox};
use crate::theme::Theme;

/// What's empty, and drawn so: a mailbox's list, or one of Contacts' drawers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Drawn {
    Mailbox(Mailbox),
    Contacts(ContactStatus),
}

impl Drawn {
    fn all() -> impl Iterator<Item = Drawn> {
        let mailboxes = Mailbox::ALL.into_iter().map(Drawn::Mailbox);
        mailboxes.chain(ContactStatus::DRAWERS.into_iter().map(Drawn::Contacts))
    }

    /// As the log has it: `drawing of empty CODE at X,Y`.
    fn code(self) -> &'static str {
        match self {
            Drawn::Mailbox(mailbox) => mailbox.code(),
            Drawn::Contacts(group) => group.code(),
        }
    }
}

/// How big a drawing is: its SVG's `viewBox`, in pixels.
pub const WIDTH: f32 = 160.;
pub const HEIGHT: f32 = 120.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ink {
    /// What's paper in it, the sheets' white (or their gray in the dark).
    Paper,
    /// Its mailbox's color, faint: a disc behind it.
    Tint,
    /// Its mailbox's color: a drawer's front, a clock's rim.
    Accent,
    /// Its outlines, the icons' gray.
    Line,
    /// A check, the green of an empty drawer's.
    Check,
}

impl Ink {
    /// In the order they're drawn, each over the ones before.
    const ALL: [Ink; 5] = [Ink::Paper, Ink::Tint, Ink::Accent, Ink::Line, Ink::Check];

    fn id(self) -> &'static str {
        match self {
            Ink::Paper => "paper",
            Ink::Tint => "tint",
            Ink::Accent => "accent",
            Ink::Line => "line",
            Ink::Check => "check",
        }
    }

    fn color(self, drawn: Drawn, theme: &Theme) -> Hsla {
        match self {
            Ink::Paper => theme.sheet,
            Ink::Tint | Ink::Accent => accent(drawn, theme),
            Ink::Line => theme.icon,
            Ink::Check => theme.drawer_check,
        }
    }
}

/// A mailbox's own color, the line's under its name (`Theme::section`); but the Trash's white,
/// which wouldn't show on the paper, is the archive's gray. A drawer of Contacts', its line's
/// (`Theme::contacts_drawer`).
fn accent(drawn: Drawn, theme: &Theme) -> Hsla {
    match drawn {
        Drawn::Mailbox(Mailbox::Trash) => theme.gray.stroke,
        Drawn::Mailbox(mailbox) => theme.section(mailbox),
        Drawn::Contacts(group) => theme.contacts_drawer(group).stroke,
    }
}

fn source(drawn: Drawn) -> &'static str {
    let mailbox = match drawn {
        Drawn::Mailbox(mailbox) => mailbox,
        Drawn::Contacts(ContactStatus::Known) => {
            return include_str!("../assets/empty/approved.svg");
        }
        Drawn::Contacts(ContactStatus::New) => {
            return include_str!("../assets/empty/new_senders.svg");
        }
        Drawn::Contacts(ContactStatus::Blocked) => {
            return include_str!("../assets/empty/blocked_senders.svg");
        }
        Drawn::Contacts(ContactStatus::Spammer) => Mailbox::Junk,
    };
    match mailbox {
        Mailbox::Inbox => include_str!("../assets/empty/inbox.svg"),
        Mailbox::Later | Mailbox::ReadLater => include_str!("../assets/empty/later.svg"),
        Mailbox::Archive | Mailbox::NewsArchive => include_str!("../assets/empty/archive.svg"),
        Mailbox::Sent => include_str!("../assets/empty/sent.svg"),
        Mailbox::News => include_str!("../assets/empty/news.svg"),
        Mailbox::Junk => include_str!("../assets/empty/junk.svg"),
        Mailbox::Trash => include_str!("../assets/empty/trash.svg"),
        Mailbox::Blocked => include_str!("../assets/empty/blocked.svg"),
        Mailbox::Drafts => include_str!("../assets/empty/drafts.svg"),
    }
}

/// Each drawing's layers, split once.
static LAYERS: LazyLock<HashMap<Drawn, Vec<(Ink, String)>>> = LazyLock::new(|| {
    Drawn::all()
        .map(|drawn| (drawn, layers(source(drawn))))
        .collect()
});

/// An SVG of the groups of each ink, in the order they're drawn (`Ink::ALL`): the file's start
/// (the `<svg>` element and anything before its first group) and each group of that ink, which
/// mustn't have groups inside it. An ink with no group has no layer.
fn layers(source: &str) -> Vec<(Ink, String)> {
    let start = source.find("<g").unwrap_or(source.len());
    let mut groups: Vec<(&str, &str)> = Vec::new();
    let mut rest = &source[start..];
    while let Some(open) = rest.find("<g") {
        let Some(close) = rest[open..].find("</g>") else {
            break;
        };
        let group = &rest[open..open + close + "</g>".len()];
        if let Some(id) = attribute(group, "id") {
            groups.push((id, group));
        }
        rest = &rest[open + close + "</g>".len()..];
    }
    Ink::ALL
        .into_iter()
        .filter_map(|ink| {
            let inked: Vec<&str> = groups
                .iter()
                .filter(|(id, _)| *id == ink.id())
                .map(|(_, group)| *group)
                .collect();
            (!inked.is_empty())
                .then(|| (ink, format!("{}{}</svg>", &source[..start], inked.concat())))
        })
        .collect()
}

/// The value of an attribute of the element `tag` starts with.
fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let head = &tag[..tag.find('>')?];
    let at = head.find(&format!(" {name}=\""))? + name.len() + 3;
    let len = head[at..].find('"')?;
    Some(&head[at..at + len])
}

/// The drawing for what's empty, its layers one over the other.
pub fn drawing(drawn: Drawn, theme: &Theme) -> AnyElement {
    let layers = LAYERS.get(&drawn).map(Vec::as_slice).unwrap_or_default();
    div()
        .relative()
        .flex_none()
        .w(px(WIDTH))
        .h(px(HEIGHT))
        .children(layers.iter().map(|(ink, layer)| {
            svg()
                .data(layer.as_bytes())
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .text_color(ink.color(drawn, theme))
        }))
        // Where it is, for the e2e test to see it's there.
        .child(
            canvas(
                move |bounds, _, _| {
                    let what = format!("drawing of empty {}", drawn.code());
                    layout::log_position(what, bounds.center());
                },
                |_, _, _, _| {},
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        )
        .into_any_element()
}

/// What an empty `mailbox` says, in one line, and nothing else: no word on what puts mail there.
pub fn words(mailbox: Mailbox) -> &'static str {
    match mailbox {
        Mailbox::Inbox => "All sorted.",
        Mailbox::Later => "Nothing to get back to.",
        Mailbox::Archive => "Nothing archived yet.",
        Mailbox::Sent => "Nothing sent yet.",
        Mailbox::News => "No news.",
        Mailbox::NewsArchive => "No news archived yet.",
        Mailbox::ReadLater => "Nothing to read later.",
        Mailbox::Junk => "No spam.",
        Mailbox::Trash => "The Trash is empty.",
        Mailbox::Blocked => "Nothing blocked.",
        Mailbox::Drafts => "No drafts.",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_mailbox_and_drawer_of_contacts_has_a_drawing_of_paper_and_lines_in_known_inks() {
        for drawn in Drawn::all() {
            let source = source(drawn);
            let layers = layers(source);
            let inks: Vec<Ink> = layers.iter().map(|(ink, _)| *ink).collect();
            assert!(inks.contains(&Ink::Paper), "{drawn:?}");
            assert!(inks.contains(&Ink::Line), "{drawn:?}");
            // Every group is one of the inks: none is left out.
            let groups = source.matches("<g ").count();
            let in_layers: usize = layers
                .iter()
                .map(|(_, layer)| layer.matches("<g ").count())
                .sum();
            assert_eq!(groups, in_layers, "{drawn:?}");
            for (_, layer) in &layers {
                assert!(layer.starts_with("<svg "), "{drawn:?}");
                assert!(layer.trim_end().ends_with("</svg>"), "{drawn:?}");
                assert_eq!(layer.matches("<svg").count(), 1, "{drawn:?}");
            }
            // One sentence.
            if let Drawn::Mailbox(mailbox) = drawn {
                let words = words(mailbox);
                assert!(words.ends_with('.'), "{mailbox:?}");
                assert_eq!(words.matches('.').count(), 1, "{mailbox:?}");
            }
        }
    }

    #[test]
    fn a_layer_has_only_its_inks_groups_drawn_in_order() {
        let source = r##"<svg viewBox="0 0 10 10"><g id="line" stroke="#000"><path d="M0 0"/></g><g id="paper" fill="#fff"><rect/></g><g id="line"><circle/></g></svg>"##;
        let layers = layers(source);
        assert_eq!(
            layers.iter().map(|(ink, _)| *ink).collect::<Vec<_>>(),
            [Ink::Paper, Ink::Line]
        );
        assert_eq!(
            layers[0].1,
            r##"<svg viewBox="0 0 10 10"><g id="paper" fill="#fff"><rect/></g></svg>"##
        );
        assert_eq!(
            layers[1].1,
            r##"<svg viewBox="0 0 10 10"><g id="line" stroke="#000"><path d="M0 0"/></g><g id="line"><circle/></g></svg>"##
        );
    }
}
