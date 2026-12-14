//! A thread's labels (Phase 4.8, `references/labels.html`: Stamps): where it is and who sent it
//! (New sender, Spam, Blocked, Get back to, Read later, Archived, Deleted, Newsletter), stamped on
//! the page in its top right, beside the sheets where my name is beside mine, the first level
//! with the subject. They stay there as the thread scrolls under them. Who sent it is all of its
//! messages', each once; none under a name in the margin. In a window without room for names in
//! the margins (a message's own), each is its icon alone, its name in a tooltip.
//!
//! Each is a stamp (`stamp.rs`), crooked one way and the next the other, in its ink: New sender
//! purple, Get back to and Read later red, Spam brown, Archived, Deleted and Blocked gray
//! (`theme::LabelColors`). Newsletter (Phase 4.11), on a news sender's thread, is a sticker
//! instead, stuck on the page: News's blue, the letters light on it.

mod stamp;

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use gpui::{AnyElement, Hsla, Window, canvas, div, prelude::*, px, svg};

use crate::layout::{Layout, MARGIN_COMPACT_GAP, MARGIN_GAP, log_position};
use crate::store::{Mailbox, Sender};
use crate::theme::Theme;
use crate::ui;
use stamp::{Stamp, TILTS};

/// A message's label, in the order a thread's are stamped: where it is, then who sent it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Label {
    Spam,
    GetBackTo,
    ReadLater,
    Archived,
    Deleted,
    NewSender,
    Blocked,
    Newsletter,
}

/// Between one stamp and the next, down the column; icons alone, a little closer.
const GAP: f32 = 10.;
const COMPACT_GAP: f32 = 7.;
/// A stamp's opacity: the ink isn't quite solid; and its fill's, in the page's color.
const INK: f32 = 0.92;
const FILL: f32 = 0.75;

impl Label {
    #[cfg(test)]
    const ALL: [Label; 8] = [
        Label::Spam,
        Label::GetBackTo,
        Label::ReadLater,
        Label::Archived,
        Label::Deleted,
        Label::NewSender,
        Label::Blocked,
        Label::Newsletter,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Label::Spam => "Spam",
            Label::GetBackTo => "Get back to",
            Label::ReadLater => "Read later",
            Label::Archived => "Archived",
            Label::Deleted => "Deleted",
            Label::NewSender => "New sender",
            Label::Blocked => "Blocked",
            Label::Newsletter => "Newsletter",
        }
    }

    /// Stuck on the page, not stamped (`stamp::sticker`).
    fn is_sticker(self) -> bool {
        self == Label::Newsletter
    }

    /// Its icon: Spam's shield, the Trash's bin and Blocked's ban, as on their drawers; an alarm
    /// clock, a bookmark, an archive box, the band's person with a magnifying glass, and a
    /// newspaper.
    fn icon(self) -> &'static str {
        match self {
            Label::Spam => include_str!("../assets/icons/shield-alert.svg"),
            Label::GetBackTo => include_str!("../assets/icons/alarm-clock.svg"),
            Label::ReadLater => include_str!("../assets/icons/bookmark.svg"),
            Label::Archived => include_str!("../assets/icons/archive.svg"),
            Label::Deleted => include_str!("../assets/icons/trash-2.svg"),
            Label::NewSender => include_str!("../assets/icons/user-round-search.svg"),
            Label::Blocked => include_str!("../assets/icons/ban.svg"),
            Label::Newsletter => include_str!("../assets/icons/newspaper.svg"),
        }
    }

    /// Its ink: the frame, the icon and the letters (a sticker's, its letters and icon).
    fn ink(self, theme: &Theme) -> Hsla {
        match self {
            Label::Spam => theme.labels.spam,
            Label::GetBackTo | Label::ReadLater => theme.labels.get_back_to,
            Label::NewSender => theme.labels.new_sender,
            Label::Archived | Label::Deleted | Label::Blocked => theme.labels.gray,
            Label::Newsletter => theme.labels.newsletter_text,
        }
    }

    /// What's under its ink: a stamp's frame filled in the page's color, not quite solid; a
    /// sticker, in its own.
    fn fill(self, theme: &Theme) -> Hsla {
        match self {
            Label::Newsletter => theme.labels.newsletter,
            _ => theme.background.opacity(FILL * INK),
        }
    }
}

/// The labels of a thread (or of a message on its own) from where it is (`ThreadState::mailbox`)
/// and who sent its messages (`None`: me, or no one on record): Spam, Get back to, Read later,
/// the archives (the Inbox's and News's), the Trash or Blocked; someone not approved yet (as a
/// list has them: not in Blocked, nor in Spam, which goes before it), or blocked; a newsletter,
/// in News's drawers or from a news sender, wherever it is. Each once, in `Label::ALL`'s order.
/// Sort through, the latest news and no drawer (mine, in Sent) say nothing of where it is.
pub fn of<'a>(
    mailbox: Option<Mailbox>,
    senders: impl IntoIterator<Item = Option<&'a Sender>>,
) -> Vec<Label> {
    let mut labels: Vec<Label> = match mailbox {
        Some(Mailbox::Junk) => Some(Label::Spam),
        Some(Mailbox::Later) => Some(Label::GetBackTo),
        Some(Mailbox::ReadLater) => Some(Label::ReadLater),
        Some(Mailbox::Archive | Mailbox::NewsArchive) => Some(Label::Archived),
        Some(Mailbox::Trash) => Some(Label::Deleted),
        Some(Mailbox::Blocked) => Some(Label::Blocked),
        _ => None,
    }
    .into_iter()
    .collect();
    if mailbox.is_some_and(Mailbox::is_news) {
        labels.push(Label::Newsletter);
    }
    for sender in senders.into_iter().flatten() {
        if sender.blocked {
            labels.push(Label::Blocked);
        } else if !sender.approved && !matches!(mailbox, Some(Mailbox::Blocked | Mailbox::Junk)) {
            labels.push(Label::NewSender);
        }
        if sender.news && !sender.blocked {
            labels.push(Label::Newsletter);
        }
    }
    labels.sort();
    labels.dedup();
    labels
}

/// The drawer a thread in `mailbox` is in, pulled out over its page (`root/drawers.rs`): the
/// Inbox's or News's. None for a thread in no drawer (mine, in Sent).
pub fn drawer(mailbox: Option<Mailbox>) -> Option<Mailbox> {
    mailbox.filter(|mailbox| Mailbox::DRAWERS.contains(mailbox) || mailbox.is_news())
}

/// The labels as the log has them: "Spam, New sender", or "none".
pub fn names(labels: &[Label]) -> String {
    if labels.is_empty() {
        return "none".into();
    }
    labels
        .iter()
        .map(|label| label.name())
        .collect::<Vec<_>>()
        .join(", ")
}

thread_local! {
    /// Every stamp drawn, made once: by label, icon alone or not, and how it's turned.
    static STAMPS: RefCell<HashMap<(Label, bool, usize), Rc<Stamp>>> = RefCell::default();
}

fn stamp_of(label: Label, compact: bool, turn: usize) -> Rc<Stamp> {
    STAMPS.with(|stamps| {
        stamps
            .borrow_mut()
            .entry((label, compact, turn))
            .or_insert_with(|| {
                let make = match label.is_sticker() {
                    true => stamp::sticker,
                    false => stamp::stamp,
                };
                Rc::new(make(label.name(), label.icon(), TILTS[turn], compact))
            })
            .clone()
    })
}

/// The labels over a page laid out as `layout` has it, the first one's middle `middle` down from
/// its top (the subject's first line's): a column on the right of the sheets, where my name is
/// beside mine, that doesn't scroll with them. Nothing without labels.
pub fn render(labels: &[Label], layout: Layout, middle: f32, theme: &Theme) -> Option<AnyElement> {
    let first = labels.first()?;
    let compact = !layout.names;
    let top = middle - stamp_of(*first, compact, 0).height / 2.;
    let gap = if compact {
        MARGIN_COMPACT_GAP
    } else {
        MARGIN_GAP
    };
    let stamps = labels.iter().enumerate().map(|(index, &label)| {
        render_stamp(label, stamp_of(label, compact, index % TILTS.len()), theme)
    });
    Some(
        // The sheets' column, in the middle of the page as theirs is, and the stamps beside it.
        div()
            .absolute()
            .top(px(top))
            .left_0()
            .right_0()
            .flex()
            .justify_center()
            .child(
                div().relative().w(px(layout.sheet_width)).child(
                    div()
                        .absolute()
                        .left(px(layout.sheet_width + gap))
                        .flex()
                        .flex_col()
                        .gap(px(if compact { COMPACT_GAP } else { GAP }))
                        .children(stamps),
                ),
            )
            .into_any_element(),
    )
}

/// A stamp, as big as its frame upright, drawn turned over it: the fill, the ink over it (a
/// sticker's shadow under both). Its icon alone, its name shows under the mouse.
fn render_stamp(label: Label, stamp: Rc<Stamp>, theme: &Theme) -> AnyElement {
    let layer = |svg_text: &str, color: Hsla| {
        svg()
            .data(svg_text.as_bytes())
            .absolute()
            .left(px((stamp.width - stamp.svg_width) / 2.))
            .top(px((stamp.height - stamp.svg_height) / 2.))
            .w(px(stamp.svg_width))
            .h(px(stamp.svg_height))
            .text_color(color)
    };
    let name = label.name();
    div()
        .id(name)
        .flex_none()
        .relative()
        .w(px(stamp.width))
        .h(px(stamp.height))
        .when_some(stamp.shadow.as_ref(), |this, shadow| {
            this.child(layer(shadow, theme.drawer_shadow))
        })
        .child(layer(&stamp.fill, label.fill(theme)))
        .child(layer(&stamp.ink, label.ink(theme).opacity(INK)))
        // Where it is, for the e2e test: `label New sender`.
        .child(
            canvas(
                move |bounds, _, _| log_position(format!("label {name}"), bounds.center()),
                |_, _, _, _| {},
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        )
        .when(stamp.width == stamp.height, |this| {
            this.tooltip(move |_, cx| cx.new(|_| LabelTooltip(name)).into())
        })
        .into_any_element()
}

/// A label's name, under the mouse over its icon.
struct LabelTooltip(&'static str);

impl Render for LabelTooltip {
    fn render(&mut self, _: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
        ui::tooltip_body(self.0.into(), None, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sender(approved: bool, blocked: bool) -> Sender {
        Sender {
            address_id: crate::store::AddressId(1),
            address: "someone@example.com".into(),
            name: "Someone".into(),
            approved,
            news: false,
            blocked,
            spam: false,
            first_seen_at: None,
            contact_id: crate::store::ContactId(1),
            me: false,
        }
    }

    #[test]
    fn a_thread_says_where_it_is_and_who_sent_it() {
        let approved = sender(true, false);
        let new = sender(false, false);
        let blocked = sender(false, true);
        // Sort through and no drawer say nothing; nor does an approved sender.
        for mailbox in [Some(Mailbox::Inbox), None] {
            assert_eq!(of(mailbox, [Some(&approved)]), []);
            assert_eq!(of(mailbox, [None]), []);
        }
        // News is a newsletter, and a news sender's mail anywhere, after where it is.
        assert_eq!(
            of(Some(Mailbox::News), [Some(&approved)]),
            [Label::Newsletter]
        );
        let news = Sender {
            news: true,
            ..approved.clone()
        };
        assert_eq!(of(Some(Mailbox::News), [Some(&news)]), [Label::Newsletter]);
        assert_eq!(
            of(Some(Mailbox::Later), [Some(&news)]),
            [Label::GetBackTo, Label::Newsletter]
        );
        // News's other drawers: Read later and Archived, a newsletter whoever sent it.
        assert_eq!(
            of(Some(Mailbox::ReadLater), [Some(&approved)]),
            [Label::ReadLater, Label::Newsletter]
        );
        assert_eq!(
            of(Some(Mailbox::NewsArchive), [Some(&news)]),
            [Label::Archived, Label::Newsletter]
        );
        assert_eq!(
            of(Some(Mailbox::Archive), [Some(&news), None]),
            [Label::Archived, Label::Newsletter]
        );
        assert_eq!(of(Some(Mailbox::Inbox), [Some(&new)]), [Label::NewSender]);
        assert_eq!(of(Some(Mailbox::Later), [None]), [Label::GetBackTo]);
        assert_eq!(
            of(Some(Mailbox::Archive), [Some(&approved)]),
            [Label::Archived]
        );
        assert_eq!(
            of(Some(Mailbox::Trash), [Some(&approved)]),
            [Label::Deleted]
        );
        assert_eq!(
            of(Some(Mailbox::Trash), [None]),
            [Label::Deleted],
            "a draft"
        );
        // Where it is first, then who sent it.
        assert_eq!(
            of(Some(Mailbox::Trash), [Some(&new)]),
            [Label::Deleted, Label::NewSender]
        );
        // In Spam, spam goes before a sender being new (as in a list).
        assert_eq!(of(Some(Mailbox::Junk), [Some(&new)]), [Label::Spam]);
        // Blocked: once, where it is and who sent it both; in Blocked, a sender not approved
        // isn't new there (as in a list).
        assert_eq!(
            of(Some(Mailbox::Blocked), [Some(&blocked)]),
            [Label::Blocked]
        );
        assert_eq!(of(Some(Mailbox::Blocked), [Some(&new)]), [Label::Blocked]);
        assert_eq!(
            of(Some(Mailbox::Inbox), [Some(&blocked)]),
            [Label::Blocked],
            "unblocked before its mail moved"
        );
    }

    #[test]
    fn a_thread_is_in_one_place_and_has_each_of_its_senders_labels_once() {
        let new = sender(false, false);
        let approved = sender(true, false);
        // The proposal, my answer, the contract: in Sort through, nothing to say.
        let thread = [Some(&approved), None, Some(&approved)];
        assert_eq!(of(Some(Mailbox::Inbox), thread), []);
        assert_eq!(of(Some(Mailbox::Archive), thread), [Label::Archived]);
        let thread = [Some(&new), Some(&approved), Some(&new), None];
        assert_eq!(
            of(Some(Mailbox::Later), thread),
            [Label::GetBackTo, Label::NewSender]
        );
        assert_eq!(
            names(&of(Some(Mailbox::Later), thread)),
            "Get back to, New sender"
        );
        assert_eq!(names(&[]), "none");
    }

    #[test]
    fn a_thread_is_in_the_drawer_it_is_in() {
        for mailbox in Mailbox::DRAWERS.into_iter().chain(Mailbox::NEWS) {
            assert_eq!(drawer(Some(mailbox)), Some(mailbox));
        }
        // In none: mine in no drawer.
        assert_eq!(drawer(None), None);
    }

    #[test]
    fn every_label_has_a_stamp_and_an_ink_of_its_own_but_the_grays_and_the_reds() {
        let theme = Theme::light(crate::theme::ThemeMode::Light);
        for label in Label::ALL {
            let stamp = stamp_of(label, false, 0);
            assert!(stamp.width > stamp.height);
            assert_eq!(
                stamp.shadow.is_some(),
                label == Label::Newsletter,
                "{label:?}"
            );
            assert_eq!(
                stamp_of(label, true, 1).width,
                stamp_of(label, true, 1).height
            );
        }
        let ink = |label: Label| label.ink(&theme);
        for gray in [Label::Archived, Label::Deleted, Label::Blocked] {
            assert_eq!(ink(gray), theme.heading, "{gray:?} is gray");
        }
        assert_eq!(ink(Label::NewSender), theme.new_sender, "the band's purple");
        assert_eq!(
            ink(Label::ReadLater),
            ink(Label::GetBackTo),
            "Get back to's red"
        );
        // The sticker in News's blue, its letters light on it.
        assert_ne!(Label::Newsletter.fill(&theme), Label::Archived.fill(&theme));
        assert!(ink(Label::Newsletter).l > Label::Newsletter.fill(&theme).l);
        let inks = [
            Label::Spam,
            Label::GetBackTo,
            Label::NewSender,
            Label::Archived,
        ]
        .map(ink);
        for (index, ink) in inks.iter().enumerate() {
            assert!(!inks[..index].contains(ink), "{index}");
        }
    }
}
