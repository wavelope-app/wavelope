//! Who wrote a message, beside its sheet, as in a conversation: their picture (their contact's,
//! or a silhouette: `avatars.rs`), their name and when it came, in the margin on the left of
//! their sheet; mine on the right of mine (and of a message being written). The address isn't
//! there: a new or blocked sender's is in the band over the thread (`EmailView::render_band`).
//! Where the margins have no room for a name (a message's own window), only the picture is in the
//! margin, and the name and the date are on a line above the sheet, on its side.

use std::sync::Arc;

use gpui::{
    AnyElement, ClickEvent, Div, FontWeight, Image, ObjectFit, SharedString, canvas, div, img,
    prelude::*, px,
};

use crate::layout::{Layout, MARGIN_COMPACT_GAP, MARGIN_COMPACT_WIDTH, MARGIN_GAP, log_position};
use crate::store::{ContactId, EmailId};
use crate::theme::{Theme, UI_SCALE, ui_px};
use crate::ui::{self, icon};

/// The picture beside a sheet, across.
const PICTURE: f32 = 44.;
/// The line above a sheet, without room in the margin: its height, and the room under it.
const LINE_HEIGHT: f32 = 24. * UI_SCALE;
const LINE_GAP: f32 = 8.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    /// Someone else's message: the margin on the left.
    Theirs,
    /// Mine: the margin on the right.
    Mine,
}

/// Who wrote a message, and what goes with it.
pub struct Who {
    pub side: Side,
    pub name: SharedString,
    /// Under the name: when it came (or what's being written). (Where the message is, and
    /// whether its sender's new, are its thread's labels, top right: `labels.rs`.)
    pub when: AnyElement,
    /// Under it all, in red: what's worth a warning (a Reply-To that isn't the sender).
    pub warning: Option<AnyElement>,
    /// The current message: its name in the text's color, the others' a little grayer.
    pub current: bool,
    /// Who wrote it, as a contact (theirs, not mine), and the message: a click on the picture or
    /// the name shows their page.
    pub contact: Option<(ContactId, EmailId)>,
    /// Their contact's picture, if they have one (`avatars::of`).
    pub picture: Option<Arc<Image>>,
}

/// Makes `element` (a picture, a name) show contact `id`'s page when it's clicked, and their card
/// as the mouse rests on it (`hover_card.rs`); where it is logged as `what` (`picture of email
/// N`), for the tests to click.
fn to_contact(element: Div, link: Option<(ContactId, EmailId)>, what: &str) -> AnyElement {
    let Some((contact, email)) = link else {
        return element.into_any_element();
    };
    let what = format!("{what} of email {email}");
    element
        .id(SharedString::from(what.clone()))
        .relative()
        .cursor_pointer()
        .on_click(move |_: &ClickEvent, _, cx| {
            crate::root::show_contact_in_main_window(contact, cx)
        })
        .on_hover(move |hovered: &bool, window, cx| {
            crate::hover_card::over(contact, *hovered, window, cx)
        })
        .child(
            canvas(
                move |bounds, _, _| log_position(what.clone(), bounds.center()),
                |_, _, _, _| {},
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        )
        .into_any_element()
}

/// A contact's picture, `size` across, in a circle: `image`, or without one a silhouette.
pub fn picture_of(size: f32, image: Option<Arc<Image>>, theme: &Theme) -> Div {
    let Some(image) = image else {
        return picture(size, theme);
    };
    div()
        .flex_none()
        .size(px(size))
        .rounded_full()
        .overflow_hidden()
        .bg(theme.picture)
        .child(
            img(image)
                .size(px(size))
                .rounded_full()
                .object_fit(ObjectFit::Cover),
        )
}

/// A picture's placeholder, `size` across: a silhouette on a grey circle.
pub fn picture(size: f32, theme: &Theme) -> Div {
    div()
        .flex_none()
        .size(px(size))
        .rounded_full()
        .bg(theme.picture)
        .flex()
        .items_center()
        .justify_center()
        .child(icon(
            "icons/user-round.svg",
            (size * 0.58).round(),
            theme.secondary_text,
        ))
}

/// `sheet`, `width` wide, with who wrote it beside it on their side: in the margin (as wide as
/// `layout` has it), the picture `top` down from the sheet's top, and under it the name, when and
/// the rest; or, without room for names there, the picture alone in the margin and the name and
/// when on a line above the sheet.
pub fn beside(
    sheet: AnyElement,
    width: f32,
    who: Who,
    layout: Layout,
    top: f32,
    theme: &Theme,
) -> Div {
    let mine = who.side == Side::Mine;
    let link = who.contact;
    let hover = theme.text;
    let name = div()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(if who.current {
            theme.text
        } else {
            theme.heading
        })
        .text_size(ui_px(16.))
        .when(link.is_some(), |this| {
            this.hover(move |style| style.text_color(hover))
        })
        .child(who.name);
    let when = div().text_color(theme.secondary_text).child(who.when);
    let warning = who.warning.map(|warning| {
        div()
            .text_size(ui_px(13.))
            .line_height(ui_px(18.))
            .text_color(theme.danger)
            .child(warning)
    });
    let place = div().relative().w(px(width));
    if layout.names {
        let margin = layout.margin;
        let left = if mine {
            width + MARGIN_GAP
        } else {
            -(margin + MARGIN_GAP)
        };
        let column = div()
            .absolute()
            .top(px(top))
            .left(px(left))
            .w(px(margin))
            .flex()
            .flex_col()
            .when(mine, |this| this.items_start())
            .when(!mine, |this| this.items_end().text_right())
            .child(to_contact(
                picture_of(PICTURE, who.picture.clone(), theme).mb(px(10.)),
                link,
                "picture",
            ))
            .child(to_contact(name.line_height(ui_px(21.)), link, "name"))
            .child(
                when.mt(px(2.))
                    .text_size(ui_px(14.))
                    .line_height(ui_px(20.)),
            )
            .children(warning.map(|warning| warning.mt(px(8.))));
        place.child(sheet).child(column)
    } else {
        let left = if mine {
            width + MARGIN_COMPACT_GAP
        } else {
            -(MARGIN_COMPACT_WIDTH + MARGIN_COMPACT_GAP)
        };
        let line = div()
            .h(px(LINE_HEIGHT))
            .mb(px(LINE_GAP))
            .px(px(2.))
            .flex()
            .items_center()
            .gap(px(7.))
            .when(mine, |this| this.justify_end())
            .line_height(px(LINE_HEIGHT))
            .child(to_contact(name.min_w_0().truncate(), link, "name"))
            .child(ui::name_dot(theme))
            .child(when.flex_none().text_size(ui_px(14.)));
        place
            .child(line)
            .children(warning.map(|warning| {
                warning
                    .px(px(2.))
                    .mb(px(LINE_GAP))
                    .when(mine, |this| this.text_right())
            }))
            .child(sheet)
            .child(
                div()
                    .absolute()
                    .top(px((LINE_HEIGHT - MARGIN_COMPACT_WIDTH) / 2.))
                    .left(px(left))
                    .child(to_contact(
                        picture_of(MARGIN_COMPACT_WIDTH, who.picture.clone(), theme),
                        link,
                        "picture",
                    )),
            )
    }
}
