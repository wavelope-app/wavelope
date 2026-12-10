//! A message's labels (Phase 4.8, `references/labels.html`: Stamps): where its thread is and who
//! sent it (New sender, Spam, Blocked, Get back to, Archived, Deleted), stamped on the page in its
//! top right, beside the sheets where my name is beside mine, the first level with the subject.
//! They stay there as the thread scrolls under them. A thread's are all of its messages', each once;
//! none under a name in the margin. In a window without room for names in the margins (a
//! message's own), each is its icon alone, its name in a tooltip.
//!
//! Each is a stamp (`stamp.rs`), crooked one way and the next the other, in its ink: New sender
//! purple, Get back to red, Spam brown, Archived, Deleted and Blocked gray
//! (`theme::LabelColors`).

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
    Archived,
    Deleted,
    NewSender,
    Blocked,
}

/// Between one stamp and the next, down the column; icons alone, a little closer.
const GAP: f32 = 10.;
const COMPACT_GAP: f32 = 7.;
/// A stamp's opacity: the ink isn't quite solid; and its fill's, in the page's color.
const INK: f32 = 0.92;
const FILL: f32 = 0.75;

impl Label {
    #[cfg(test)]
    const ALL: [Label; 6] = [
        Label::Spam,
        Label::GetBackTo,
        Label::Archived,
        Label::Deleted,
        Label::NewSender,
        Label::Blocked,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Label::Spam => "Spam",
            Label::GetBackTo => "Get back to",
            Label::Archived => "Archived",
            Label::Deleted => "Deleted",
            Label::NewSender => "New sender",
            Label::Blocked => "Blocked",
        }
    }

    /// Its icon: Spam's shield, the Trash's bin and Blocked's ban, as on their drawers; an alarm
    /// clock, an archive box, and the band's person with a magnifying glass.
    fn icon(self) -> &'static str {
        match self {
            Label::Spam => include_str!("../assets/icons/shield-alert.svg"),
            Label::GetBackTo => include_str!("../assets/icons/alarm-clock.svg"),
            Label::Archived => include_str!("../assets/icons/archive.svg"),
            Label::Deleted => include_str!("../assets/icons/trash-2.svg"),
            Label::NewSender => include_str!("../assets/icons/user-round-search.svg"),
            Label::Blocked => include_str!("../assets/icons/ban.svg"),
        }
    }

    fn ink(self, theme: &Theme) -> Hsla {
        match self {
            Label::Spam => theme.labels.spam,
            Label::GetBackTo => theme.labels.get_back_to,
            Label::NewSender => theme.labels.new_sender,
            Label::Archived | Label::Deleted | Label::Blocked => theme.labels.gray,
        }
    }
}

/// The labels of a thread (or of a message on its own) from where each of its messages is and
/// who sent it (`None`: me, or no one on record): Spam, Get back to, the archive, the Trash or
/// Blocked; someone not approved yet (as a list has them: not in Blocked), or blocked. Each once,
/// in `Label::ALL`'s order. Sort through (the inbox), Sent and News say nothing. (A thread has
/// what's in the Trash only when it's opened from there: `Store::thread`.)
pub fn of<'a>(messages: impl IntoIterator<Item = (Mailbox, Option<&'a Sender>)>) -> Vec<Label> {
    let mut labels = Vec::new();
    for (mailbox, sender) in messages {
        labels.extend(match mailbox {
            Mailbox::Junk => Some(Label::Spam),
            Mailbox::Later => Some(Label::GetBackTo),
            Mailbox::Archive => Some(Label::Archived),
            Mailbox::Trash => Some(Label::Deleted),
            Mailbox::Blocked => Some(Label::Blocked),
            _ => None,
        });
        if let Some(sender) = sender {
            if sender.blocked {
                labels.push(Label::Blocked);
            } else if !sender.approved && mailbox != Mailbox::Blocked {
                labels.push(Label::NewSender);
            }
        }
    }
    labels.sort();
    labels.dedup();
    labels
}

/// The drawer a thread is in, pulled out over its page (`root/drawers.rs`), from where its
/// messages are, oldest first: its newest message's that's in one (`Mailbox::DRAWERS`), as a
/// thread's labels are all of its messages'. None if none is (mine, in Sent; News).
pub fn drawer(mailboxes: impl DoubleEndedIterator<Item = Mailbox>) -> Option<Mailbox> {
    mailboxes
        .rev()
        .find(|mailbox| Mailbox::DRAWERS.contains(mailbox))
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
                Rc::new(stamp::stamp(
                    label.name(),
                    label.icon(),
                    TILTS[turn],
                    compact,
                ))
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

/// A stamp, as big as its frame upright, drawn turned over it: the fill, the ink over it. Its
/// icon alone, its name shows under the mouse.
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
        .child(layer(&stamp.fill, theme.background.opacity(FILL * INK)))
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
            address: "someone@example.com".into(),
            name: "Someone".into(),
            approved,
            news: false,
            blocked,
            first_seen_at: None,
        }
    }

    #[test]
    fn a_message_says_where_it_is_and_who_sent_it() {
        let approved = sender(true, false);
        let new = sender(false, false);
        let blocked = sender(false, true);
        // Sort through, Sent and News say nothing; nor does an approved sender.
        for mailbox in [Mailbox::Inbox, Mailbox::Sent, Mailbox::News] {
            assert_eq!(of([(mailbox, Some(&approved))]), []);
            assert_eq!(of([(mailbox, None)]), []);
        }
        assert_eq!(of([(Mailbox::Inbox, Some(&new))]), [Label::NewSender]);
        assert_eq!(of([(Mailbox::Later, None)]), [Label::GetBackTo]);
        assert_eq!(of([(Mailbox::Archive, Some(&approved))]), [Label::Archived]);
        assert_eq!(of([(Mailbox::Trash, Some(&approved))]), [Label::Deleted]);
        assert_eq!(
            of([(Mailbox::Trash, None)]),
            [Label::Deleted],
            "a draft discarded"
        );
        // Where it is first, then who sent it.
        assert_eq!(
            of([(Mailbox::Junk, Some(&new))]),
            [Label::Spam, Label::NewSender]
        );
        // Blocked: once, where it is and who sent it both; in Blocked, a sender not approved
        // isn't new there (as in a list).
        assert_eq!(of([(Mailbox::Blocked, Some(&blocked))]), [Label::Blocked]);
        assert_eq!(of([(Mailbox::Blocked, Some(&new))]), [Label::Blocked]);
        assert_eq!(
            of([(Mailbox::Inbox, Some(&blocked))]),
            [Label::Blocked],
            "unblocked before its mail moved"
        );
    }

    #[test]
    fn a_thread_has_all_of_its_messages_labels_once() {
        let new = sender(false, false);
        let approved = sender(true, false);
        // The proposal archived, my answer in Sent, the newest in Sort through.
        let thread = [
            (Mailbox::Archive, Some(&approved)),
            (Mailbox::Sent, None),
            (Mailbox::Inbox, Some(&approved)),
        ];
        assert_eq!(of(thread), [Label::Archived]);
        let thread = [
            (Mailbox::Junk, Some(&new)),
            (Mailbox::Archive, Some(&approved)),
            (Mailbox::Junk, Some(&new)),
            (Mailbox::Archive, None),
        ];
        assert_eq!(of(thread), [Label::Spam, Label::Archived, Label::NewSender]);
        assert_eq!(names(&of(thread)), "Spam, Archived, New sender");
        // Opened from the Trash, the message deleted with the rest of its thread.
        let thread = [
            (Mailbox::Archive, Some(&approved)),
            (Mailbox::Trash, Some(&new)),
            (Mailbox::Inbox, Some(&approved)),
        ];
        assert_eq!(
            of(thread),
            [Label::Archived, Label::Deleted, Label::NewSender]
        );
        assert_eq!(names(&[]), "none");
    }

    #[test]
    fn a_thread_is_in_the_drawer_its_newest_message_in_one_is_in() {
        assert_eq!(drawer([Mailbox::Inbox].into_iter()), Some(Mailbox::Inbox));
        assert_eq!(drawer([Mailbox::Trash].into_iter()), Some(Mailbox::Trash));
        // The proposal archived, my answer in Sent, the contract in Sort through.
        let thread = [Mailbox::Archive, Mailbox::Sent, Mailbox::Inbox];
        assert_eq!(drawer(thread.into_iter()), Some(Mailbox::Inbox));
        // My answer the newest: the one before it.
        let thread = [Mailbox::Later, Mailbox::Archive, Mailbox::Sent];
        assert_eq!(drawer(thread.into_iter()), Some(Mailbox::Archive));
        // In none: Sent, News.
        let thread = [Mailbox::News, Mailbox::Sent];
        assert_eq!(drawer(thread.into_iter()), None);
    }

    #[test]
    fn every_label_has_a_stamp_and_an_ink_of_its_own_but_the_grays() {
        let theme = Theme::light(crate::theme::ThemeMode::Light);
        for label in Label::ALL {
            let stamp = stamp_of(label, false, 0);
            assert!(stamp.width > stamp.height);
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
