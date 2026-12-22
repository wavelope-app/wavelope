//! The band under the subject: over a new or blocked sender's mail, or in Spam; the one over a
//! message that may not be from the approved sender it names; and the line saying which thread a
//! message held out of one was written in.

use gpui::{
    Action, AnyElement, ClickEvent, Context, Div, Hsla, Stateful, canvas, div, prelude::*, px,
};

use crate::LogErr;
use crate::keys::{ApproveSender, Block};
use crate::layout;
use crate::mail;
use crate::root;
use crate::store::{Mailbox, RemoteContent, StoreContext as _};
use crate::theme::{Theme, ui_px};
use crate::ui::{self, ButtonKind, icon};

use super::{BAND_GAP, EmailView};

/// The border around a new sender's band.
pub(super) const BAND_BORDER: f32 = 1.;

/// How a band looks: by what it says of who wrote a message.
struct Look {
    color: Hsla,
    background: Hsla,
    border: Option<Hsla>,
    symbol: &'static str,
}

impl Look {
    /// Spam, or a sender who may not be who they say: in red.
    fn warning(theme: &Theme) -> Self {
        Self {
            color: theme.danger,
            background: theme.danger_background,
            border: Some(theme.danger_border),
            symbol: "icons/shield-alert.svg",
        }
    }
}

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
                .child(layout::logged(format!("{id} button")))
        };
        let look = if spam {
            Look::warning(theme)
        } else if blocked {
            Look {
                color: theme.secondary_text,
                background: theme.hover,
                border: None,
                symbol: "icons/ban.svg",
            }
        } else {
            Look {
                color: theme.new_sender,
                background: theme.new_sender_background,
                border: Some(theme.new_sender_border),
                symbol: "icons/user-round-search.svg",
            }
        };
        let what_they_are = match (spam, blocked) {
            (true, _) => "Spam",
            (_, true) => "Blocked",
            _ => "New sender",
        };
        // In Spam, q takes it out (`mail::not_spam`), approving no one. Blocked, Approve lets
        // them in: there's no unblocking (e does nothing).
        let (id, label) = match spam {
            true => ("not spam", "Not spam"),
            false => ("approve", "Approve"),
        };
        let mut buttons = vec![button(
            id,
            label,
            "Q",
            ButtonKind::Plain,
            Box::new(ApproveSender),
        )];
        // In Spam, Not spam alone: `e` blocks them still, without a button.
        if !blocked && !spam {
            buttons.push(button(
                "block",
                "Block",
                "E",
                ButtonKind::Danger,
                Box::new(Block),
            ));
        }
        let written_in = self.render_written_in(theme);
        Some(
            self.band(index, look, what_they_are, note.into(), written_in, theme)
                .child(div().flex_none().flex().gap(px(8.)).children(buttons))
                // Where it is, for the e2e test.
                .child(layout::logged(format!("band of email {}", email.id)))
                .into_any_element(),
        )
    }

    /// Over the sheet of the message at `index` that says it's an approved sender's, or mine, and
    /// may not be (`Store::doubt`), in red: who it says it is, that the server couldn't confirm
    /// it, and Load images, for this message alone. Over its own sheet, not the thread's top:
    /// forged into a thread of theirs, it's the last.
    pub(super) fn render_doubt(
        &self,
        index: usize,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let message = &self.messages[index];
        let load = message.doubt?;
        let email = &message.email;
        let id = email.id;
        let domain = email.from.email.rsplit('@').next().unwrap_or_default();
        let loads = match load {
            RemoteContent::Allowed => "You had its images load.",
            RemoteContent::Blocked => "Nothing remote loads from it.",
        };
        let note = format!(
            "This may not be from them: Fastmail couldn't confirm that {domain} sent it. {loads}"
        );
        // With no HTML there's nothing to load.
        let button = (load == RemoteContent::Blocked && email.has_html).then(|| {
            ui::pill_button("load images", ButtonKind::Plain, false, theme)
                .flex_none()
                .child("Load images")
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.select(index, false, cx);
                    let loaded = cx.store().load_remote(id);
                    if loaded.log_err("load a message's images").is_some() {
                        log::info!("loading the images of email {id}, not confirmed as theirs");
                        mail::message_changed(cx);
                    }
                }))
                .child(layout::logged("load images button"))
        });
        let look = Look::warning(theme);
        Some(
            self.band(index, look, "Unconfirmed sender", note, None, theme)
                .children(button)
                .child(layout::logged(format!("doubt about email {id}")))
                .into_any_element(),
        )
    }

    /// A band's box, for the message at `index`: its symbol, `what` its sender is and their
    /// address, and the `note` under them. Its buttons are the caller's to add.
    fn band(
        &self,
        index: usize,
        look: Look,
        what: &'static str,
        note: String,
        written_in: Option<AnyElement>,
        theme: &Theme,
    ) -> Stateful<Div> {
        let Look {
            color,
            background,
            border,
            symbol,
        } = look;
        let message = &self.messages[index];
        let id = message.email.id;
        // A border takes its width from the padding: the band is the same size with one or not.
        let edge = if border.is_some() { BAND_BORDER } else { 0. };
        let address = message.texts.address.clone();
        let theirs = message.email.from.email.clone();
        let address = div()
            .id("band's address")
            // Their card, as the mouse rests on it.
            .on_hover(move |hovered: &bool, window, cx| {
                crate::hover_card::over_address(&theirs, *hovered, window, cx)
            })
            .relative()
            .min_w_0()
            .text_size(ui_px(15.))
            .child(address.clone())
            // Where its link is, for the tests to click: known once it's drawn.
            .child(
                canvas(
                    move |_, window, cx| match address.read(cx).first_link_position() {
                        Some(at) => layout::log_position(format!("address of email {id}"), at),
                        None => window.request_animation_frame(),
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            );
        div()
            .id(("sender-band", id.0 as u64))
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
                                    .child(what),
                            )
                            .child(ui::name_dot(theme))
                            .child(address),
                    )
                    .child(
                        div()
                            .text_size(ui_px(14.))
                            .line_height(ui_px(20.))
                            .text_color(theme.secondary_text)
                            .child(note),
                    )
                    .children(written_in),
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
            .child(layout::logged(format!("written in link of email {id}")));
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
