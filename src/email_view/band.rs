//! The band under the subject: over a new or blocked sender's mail, or in Spam; and the line
//! saying which thread a message held out of one was written in.

use gpui::{Action, AnyElement, ClickEvent, Context, canvas, div, prelude::*, px};

use crate::keys::{ApproveSender, Block};
use crate::layout::log_position;
use crate::root;
use crate::store::Mailbox;
use crate::theme::{Theme, ui_px};
use crate::ui::{self, ButtonKind, icon};

use super::{BAND_GAP, EmailView};

/// The border around a new sender's band.
pub(super) const BAND_BORDER: f32 = 1.;

impl EmailView {
    /// Over a thread with a message from a sender who isn't approved (new, or blocked), under its
    /// subject: who it is, their whole address (the first thing to check on spam: C, or ⌘C with
    /// nothing selected, copies it), what of theirs doesn't load, and Approve and Block (blocked,
    /// Approve alone). In Spam, over anyone's, approved or not (spam goes before a sender being
    /// new), in red: Spam, and Not spam alone (`e` still blocks them). A button acts on their
    /// message (it becomes the current one). A Reply-To that isn't them is in red at the top of
    /// its sheet (`memo.rs`).
    pub(super) fn render_band(&self, theme: &Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        let spam = (self.messages.first())
            .is_some_and(|message| message.email.thread_mailbox == Some(Mailbox::Junk));
        let index = self.messages.iter().position(|message| {
            !message.email.is_outgoing()
                && (spam
                    || message
                        .sender
                        .as_ref()
                        .is_some_and(|sender| !sender.approved))
        })?;
        let message = &self.messages[index];
        let email = &message.email;
        let id = email.id;
        let blocked = message.sender.as_ref().is_some_and(|sender| sender.blocked);
        // The same for every message: what isn't loaded isn't counted.
        let note = if spam {
            "Nothing remote loads from mail in Spam."
        } else if blocked {
            "Nothing remote loads from their mail: they're blocked."
        } else {
            "Nothing remote loads from their mail until you approve them."
        };
        let button = |id: &'static str, label: &'static str, key, kind, action: Box<dyn Action>| {
            ui::key_button(id, label, key, kind, theme)
                .relative()
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.select(index, false, cx);
                    window.dispatch_action(action.boxed_clone(), cx);
                }))
                // Where it is, for the e2e test to click: `approve button`, `not spam button`,
                // `block button`.
                .child(
                    canvas(
                        move |bounds, _, _| log_position(format!("{id} button"), bounds.center()),
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
                )
        };
        let (what_they_are, color, background, border, symbol) = if spam {
            (
                "Spam",
                theme.danger,
                theme.danger_background,
                Some(theme.danger_border),
                "icons/shield-alert.svg",
            )
        } else if blocked {
            (
                "Blocked",
                theme.secondary_text,
                theme.hover,
                None,
                "icons/ban.svg",
            )
        } else {
            (
                "New sender",
                theme.new_sender,
                theme.new_sender_background,
                Some(theme.new_sender_border),
                "icons/user-round-search.svg",
            )
        };
        // A border takes its width from the padding: the band is the same size with one or not.
        let edge = if border.is_some() { BAND_BORDER } else { 0. };
        Some(
            div()
                .id("sender-band")
                .relative()
                .mb(px(BAND_GAP))
                .pl(px(18. - edge))
                .pr(px(16. - edge))
                .py(px(14. - edge))
                .rounded(px(12.))
                .bg(background)
                .when_some(border, |this, border| {
                    this.border(px(BAND_BORDER)).border_color(border)
                })
                .flex()
                .items_center()
                .gap(px(14.))
                .child(icon(symbol, 22., color))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .gap_x(px(7.))
                                .text_size(ui_px(16.))
                                .line_height(ui_px(22.))
                                .child(
                                    div()
                                        .flex_none()
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .text_color(color)
                                        .child(what_they_are),
                                )
                                .child(ui::name_dot(theme))
                                .child({
                                    let address = message.texts.address.clone();
                                    let theirs = email.from.email.clone();
                                    div()
                                        .id("band's address")
                                        // Their card, as the mouse rests on it.
                                        .on_hover(move |hovered: &bool, window, cx| {
                                            crate::hover_card::over_address(
                                                &theirs, *hovered, window, cx,
                                            )
                                        })
                                        .relative()
                                        .min_w_0()
                                        .text_size(ui_px(15.))
                                        .child(address.clone())
                                        // Where its link is, for the tests to click: known
                                        // once it's drawn.
                                        .child(
                                            canvas(
                                                move |_, window, cx| match address
                                                    .read(cx)
                                                    .first_link_position()
                                                {
                                                    Some(at) => log_position(
                                                        format!("address of email {id}"),
                                                        at,
                                                    ),
                                                    None => window.request_animation_frame(),
                                                },
                                                |_, _, _, _| {},
                                            )
                                            .absolute()
                                            .top_0()
                                            .left_0()
                                            .size_full(),
                                        )
                                }),
                        )
                        .child(
                            div()
                                .text_size(ui_px(14.))
                                .line_height(ui_px(20.))
                                .text_color(theme.secondary_text)
                                .child(note),
                        )
                        .children(self.render_written_in(theme)),
                )
                .child(
                    div()
                        .flex_none()
                        .flex()
                        .gap(px(8.))
                        // In Spam, q takes it out (`mail::not_spam`), approving no one.
                        .child(if spam {
                            button(
                                "not spam",
                                "Not spam",
                                "Q",
                                ButtonKind::Plain,
                                Box::new(ApproveSender),
                            )
                        } else {
                            button(
                                "approve",
                                "Approve",
                                "Q",
                                ButtonKind::Plain,
                                Box::new(ApproveSender),
                            )
                        })
                        // Blocked, Approve lets them in: there's no unblocking (e does nothing).
                        // In Spam, Not spam alone: `e` blocks them still, without a button.
                        .children((!blocked && !spam).then(|| {
                            button("block", "Block", "E", ButtonKind::Danger, Box::new(Block))
                        })),
                )
                // Where it is, for the e2e test.
                .child(
                    canvas(
                        move |bounds, _, _| {
                            log_position(format!("band of email {id}"), bounds.center())
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
                )
                .into_any_element(),
        )
    }

    /// Held out of the thread it was written in (Spam and Blocked are about who sent it): "Wrote
    /// in *subject*", a click opening that thread in the main window.
    pub(super) fn render_written_in(&self, theme: &Theme) -> Option<AnyElement> {
        let (open, subject) = self.written_in.clone()?;
        let id = self.id();
        let link = div()
            .id("written-in")
            .relative()
            .min_w_0()
            .text_color(theme.text)
            .underline()
            .cursor_pointer()
            .on_click(move |_, _, cx| {
                cx.defer(move |cx| root::show_in_main_window(open, cx));
            })
            .child(subject)
            // Where it is, for the e2e test to click: `written in link of email N`.
            .child(
                canvas(
                    move |bounds, _, _| {
                        log_position(format!("written in link of email {id}"), bounds.center())
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            );
        Some(
            div()
                .flex()
                .flex_wrap()
                .gap_x(px(5.))
                .text_size(ui_px(14.))
                .line_height(ui_px(20.))
                .text_color(theme.secondary_text)
                .child("Wrote in")
                .child(link)
                .into_any_element(),
        )
    }
}
