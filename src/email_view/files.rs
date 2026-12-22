//! A message's attachments, in the box under its text: opening one, saving one or all of them to
//! Downloads, and their rows.

use anyhow::Result;
use gpui::{
    AnyElement, App, ClickEvent, Context, SharedString, canvas, div, prelude::*, px, relative,
};

use crate::attachments;
use crate::debug_log;
use crate::format;
use crate::layout::log_position;
use crate::memo::{self};
use crate::store::{Attachment, EmailId};
use crate::theme::{Theme, ui_px};
use crate::ui::{self, icon};

use super::{
    BOX_ABOVE, BOX_INSET, BOX_LINE, BOX_TOP, EmailView, LABEL_HEIGHT, LABEL_PADDING, Message,
    NESTED_INSET, ROW_BUTTON, ROW_BUTTON_OUT, ROW_GLYPH, ROW_PADDING, SHEET_PADDING, box_label,
    box_line,
};

/// An attachment's row, for its download to come up under the mouse (`group_hover`).
pub(super) const ATTACHMENT_ROW: &str = "attachment row";

/// A message's attachments as listed under it (`attachments::listed`): its files, and those of
/// its inline images that name their file or failed to load.
pub(super) fn listed_attachments(message: &Message) -> Vec<&Attachment> {
    let failed = message.texts.failed.borrow();
    (message.email.attachments.iter())
        .filter(|attachment| attachments::listed(attachment, &message.texts.inline, &failed))
        .collect()
}

impl EmailView {
    /// Opens an attachment, downloaded first if it isn't (from the server, in the background:
    /// its row shows how far it's come).
    pub(super) fn open_attachment(
        &mut self,
        index: usize,
        attachment: Attachment,
        cx: &mut Context<Self>,
    ) {
        let Some(message) = self.messages.get_mut(index) else {
            return;
        };
        message.notice = None;
        let email_id = message.email.id;
        let view = cx.entity().downgrade();
        let name = attachment.name.clone();
        attachments::open(attachment, cx, move |opened, cx| {
            // Closed meanwhile: nothing to show it on.
            view.update(cx, |this, cx| {
                this.opened_attachment(email_id, &name, opened, cx)
            })
            .ok();
        });
        cx.notify();
    }

    /// What became of opening the attachment `name` of message `email_id`: a notice if it
    /// failed, and its row as it is now (downloaded).
    pub(super) fn opened_attachment(
        &mut self,
        email_id: EmailId,
        name: &str,
        opened: Result<()>,
        cx: &mut Context<Self>,
    ) {
        let Some(message) = self.message_mut(email_id) else {
            return;
        };
        if let Err(error) = opened {
            log::error!("failed to open {name}: {error:#}");
            message.notice = Some(format!("Couldn't open {name}: {error:#}.").into());
        }
        message.read_attachments(cx);
        cx.notify();
    }

    /// Saves a copy of `attachment` of the message at `index` to Downloads, downloading it
    /// first if it isn't, under a name that isn't taken there (`attachments::save_copy`).
    pub(super) fn save_attachment(
        &mut self,
        index: usize,
        attachment: Attachment,
        cx: &mut Context<Self>,
    ) {
        let Some(message) = self.messages.get_mut(index) else {
            return;
        };
        message.notice = None;
        let email_id = message.email.id;
        let view = cx.entity().downgrade();
        let dir = attachments::downloads_dir(cx);
        crate::downloads::fetch(&attachment.clone(), cx, move |result, cx| {
            let saved = (result.clone())
                .map_err(anyhow::Error::msg)
                .and_then(|path| attachments::save_copy(&path, &dir, &attachment.name));
            if let Ok(path) = &saved {
                log::info!("saved attachment {} to Downloads", attachment.id);
                debug_log(format_args!(
                    "saved attachment {} as {}",
                    attachment.id,
                    path.display()
                ));
            }
            let outcome = vec![(attachment, saved.map(|_| ()))];
            cx.defer(move |cx| Self::saved_attachments(view, email_id, outcome, cx));
        });
        cx.notify();
    }

    /// Saves all the attachments of the message at `index` (as listed: `listed_attachments`) to
    /// a new folder in Downloads named after its subject (`attachments::make_folder`),
    /// downloading those that aren't first. The folder is made once they've come, if any has.
    pub(super) fn save_all_attachments(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(message) = self.messages.get_mut(index) else {
            return;
        };
        message.notice = None;
        let email_id = message.email.id;
        let subject = message.email.subject.clone();
        let listed: Vec<Attachment> = listed_attachments(message).into_iter().cloned().collect();
        let view = cx.entity().downgrade();
        let dir = attachments::downloads_dir(cx);
        crate::downloads::fetch_each(listed, cx, move |fetched, cx| {
            let any = fetched.iter().any(|(_, result)| result.is_ok());
            let folder = match any {
                true => {
                    attachments::make_folder(&dir, &subject).map_err(|error| format!("{error:#}"))
                }
                false => Err(String::new()),
            };
            let outcome: Vec<(Attachment, Result<()>)> = fetched
                .into_iter()
                .map(|(attachment, result)| {
                    let saved = result
                        .and_then(|path| folder.clone().map(|folder| (path, folder)))
                        .map_err(anyhow::Error::msg)
                        .and_then(|(path, folder)| {
                            attachments::save_copy(&path, &folder, &attachment.name)
                        });
                    (attachment, saved.map(|_| ()))
                })
                .collect();
            if let Ok(folder) = &folder {
                let count = match outcome.iter().filter(|(_, saved)| saved.is_ok()).count() {
                    1 => "1 attachment".to_string(),
                    count => format!("{count} attachments"),
                };
                log::info!("saved {count} of email {email_id} to a folder in Downloads");
                debug_log(format_args!(
                    "saved the attachments of email {email_id} in {}",
                    folder.display()
                ));
            }
            cx.defer(move |cx| Self::saved_attachments(view, email_id, outcome, cx));
        });
        cx.notify();
    }

    /// What became of saving attachments of message `email_id` to Downloads: each row saved
    /// says so, and those that weren't, why, under them.
    pub(super) fn saved_attachments(
        view: gpui::WeakEntity<Self>,
        email_id: EmailId,
        outcome: Vec<(Attachment, Result<()>)>,
        cx: &mut App,
    ) {
        let updated = view.update(cx, |this, cx| {
            let Some(message) = this.message_mut(email_id) else {
                return;
            };
            let mut failed = Vec::new();
            for (attachment, saved) in outcome {
                match saved {
                    Ok(()) => {
                        message.saved.insert(attachment.id);
                    }
                    Err(error) => {
                        log::error!("failed to save {}: {error:#}", attachment.name);
                        failed.push(format!("Couldn't save {}: {error:#}.", attachment.name));
                    }
                }
            }
            if !failed.is_empty() {
                message.notice = Some(failed.join(" ").into());
            }
            message.read_attachments(cx);
            cx.notify();
        });
        // Closed meanwhile: nothing to show it on.
        updated.ok();
    }

    /// The attachments of the message at `index` (not the inline images its text draws), in a
    /// hairline box as a forward's (`references/attachments-outline.html`, Rows): how many on its
    /// top line at the left, "Save all to Downloads" at its right (into a folder named after its
    /// subject); a row each, hairlines between them, its kind's icon, name, size and state, and
    /// what went wrong under them. A row is no button: a double-click downloads and opens it, as
    /// a file in Finder, and the mouse over it brings up the download at its right (a copy to
    /// Downloads). Let out into the sheet's padding as a forward's box is; `nested` in the last
    /// forward's (they came with it), its line `NESTED_INSET` in from that one's.
    pub(super) fn render_attachments(
        &self,
        index: usize,
        nested: bool,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let message = &self.messages[index];
        let listed = listed_attachments(message);
        if listed.is_empty() {
            return None;
        }
        let id = message.email.id;
        let count = listed.len();
        let words = match count {
            1 => "1 attachment".to_string(),
            count => format!("{count} attachments"),
        };
        let mut rows = Vec::new();
        for (at, attachment) in listed.into_iter().enumerate() {
            if at > 0 {
                rows.push(memo::hairline(theme));
            }
            let saved = message.saved.contains(&attachment.id);
            rows.push(self.render_attachment_row(index, attachment, saved, theme, cx));
        }
        // Its sides, the line's included: the files where the text is (nested, in from it).
        let inside = SHEET_PADDING - BOX_INSET;
        let out = match nested {
            true => inside - NESTED_INSET,
            false => inside,
        };
        let save_all = div()
            .id(("save all attachments", id.0 as u64))
            .absolute()
            .top(px((BOX_LINE - LABEL_HEIGHT) / 2.))
            .right(px(inside - LABEL_PADDING))
            .h(px(LABEL_HEIGHT))
            .px(px(LABEL_PADDING))
            .flex()
            .items_center()
            .bg(theme.sheet)
            .text_size(ui_px(13.))
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .text_color(theme.accent)
            .cursor_pointer()
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                if event.click_count() == 1 {
                    this.save_all_attachments(index, cx);
                }
            }))
            .child("Save all to Downloads")
            .child(
                canvas(
                    move |bounds, _, _| {
                        let what = format!("save all attachments of email {id}");
                        log_position(what, bounds.center())
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            );
        let notice = message.notice.clone().map(|notice| {
            div()
                .mt(px(12.))
                .text_size(ui_px(13.))
                .text_color(theme.danger)
                .child(notice)
        });
        Some(
            div()
                .relative()
                .mt(px(BOX_ABOVE))
                .mx(px(-out))
                .when(nested, |this| this.mb(px(-out)))
                .px(px(inside))
                .pt(px(BOX_LINE + BOX_TOP))
                .pb(px(inside))
                .child(box_line(theme))
                .child(box_label("icons/paperclip.svg", words, inside, theme))
                .child(save_all)
                .child(div().flex().flex_col().children(rows))
                .children(notice)
                .into_any_element(),
        )
    }

    /// `attachment`'s row: its kind's icon, its name over its size and state (`saved`: to
    /// Downloads), and along its foot, while it downloads, how far it's come. A double-click
    /// downloads and opens it; the mouse over it brings up the download at its right.
    pub(super) fn render_attachment_row(
        &self,
        index: usize,
        attachment: &Attachment,
        saved: bool,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let progress = crate::downloads::progress(attachment.id, cx);
        let state: SharedString = match progress {
            Some(bytes) if attachment.size > 0 => {
                format!("Downloading… {}%", (bytes * 100 / attachment.size).min(99)).into()
            }
            Some(_) => "Downloading…".into(),
            None if saved => "Saved to Downloads".into(),
            None if self.messages[index].is_downloaded(attachment, cx) => "Downloaded".into(),
            None => "Not downloaded".into(),
        };
        let come = progress
            .filter(|_| attachment.size > 0)
            .map(|bytes| (bytes as f32 / attachment.size as f32).clamp(0., 1.));
        let id = attachment.id;
        let (opened, saving) = (attachment.clone(), attachment.clone());
        let hover = theme.hover;
        let save = div()
            .id(("save attachment", id as u64))
            .flex_none()
            .size(px(ROW_BUTTON))
            .mr(px(-ROW_BUTTON_OUT))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(7.))
            .cursor_pointer()
            .hover(move |style| style.bg(hover))
            .invisible()
            .group_hover(ATTACHMENT_ROW, |style| style.visible())
            .tooltip(ui::tooltip_text("Save to Downloads"))
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                // Not the row's: a second click there would open it.
                cx.stop_propagation();
                if event.click_count() == 1 {
                    this.save_attachment(index, saving.clone(), cx);
                }
            }))
            .child(icon("icons/download.svg", ROW_GLYPH, theme.accent))
            .child(
                // Never "… attachment {id} at": the tests find a row by that, in any line.
                canvas(
                    move |bounds, _, _| {
                        log_position(format!("attachment {id}'s download"), bounds.center())
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            );
        div()
            .id(("attachment", id as u64))
            .group(ATTACHMENT_ROW)
            .relative()
            .flex()
            .items_center()
            .gap(px(12.))
            .py(px(ROW_PADDING))
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                if event.click_count() == 2 {
                    this.open_attachment(index, opened.clone(), cx);
                }
            }))
            // Where it is, for the tests to double-click (logged once per position).
            .child(
                canvas(
                    move |bounds, _, _| log_position(format!("attachment {id}"), bounds.center()),
                    |_, _, _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            )
            .child(icon(attachments::kind_icon(attachment), 20., theme.icon))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_size(ui_px(14.))
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .truncate()
                            .child(attachment.name.clone()),
                    )
                    .child(
                        div()
                            .text_size(ui_px(12.))
                            .text_color(theme.secondary_text)
                            .child(format!("{} · {state}", format::size(attachment.size))),
                    ),
            )
            .child(save)
            .children(come.map(|come| {
                div()
                    .absolute()
                    .left_0()
                    .bottom_0()
                    .h(px(2.))
                    .w(relative(come))
                    .rounded(px(1.))
                    .bg(theme.accent)
            }))
            .into_any_element()
    }
}
