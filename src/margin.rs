//! Who wrote a message, beside its sheet, as in a conversation: their picture (their contact's, or
//! their face: `avatars.rs`; mine, my card's: `Contact::me`), their name and when it came, in the
//! margin on the left of their sheet; mine on the right of mine (and of a message being written).
//! The address isn't there: a new or blocked sender's is in the band over the thread
//! (`EmailView::render_band`). Where the margins have no room for a name (a message's own window),
//! only the picture is in the margin, and the name and the date are on a line above the sheet, on
//! its side.

use std::sync::Arc;

use gpui::{
    AnyElement, ClickEvent, Div, FontWeight, Image, ObjectFit, SharedString, canvas, div, img,
    prelude::*, px,
};

use crate::hover_card;
use crate::layout::{Layout, MARGIN_COMPACT_GAP, MARGIN_COMPACT_WIDTH, MARGIN_GAP, log_position};
use crate::store::EmailId;
use crate::theme::{Theme, UI_SCALE, ui_px};
use crate::ui::{self, icon};

/// The picture beside a sheet, across.
pub const PICTURE: f32 = 52.;
/// How far below the sheet's top the picture is: centred on its first line, its memo's To (24 down,
/// 24 high: `email_view.rs`, `memo.rs`), as the gold dot is (`references/picture-margin.html`).
pub const PICTURE_TOP: f32 = 10.;
/// How far below a sheet's top who wrote it ends in the margin, with a picture and their name and
/// when on a line each (`beside`): who wrote what it forwards starts under that.
pub fn column_bottom() -> f32 {
    PICTURE_TOP + PICTURE + 10. + 21. * UI_SCALE + 2. + 20. * UI_SCALE
}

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
    /// Under the name: when it came (or what's being written). (Where the message is, its
    /// drawer pulled out under it; whether its sender's new, the band over it; who it went to,
    /// and a Reply-To that isn't the sender, its memo at the top of its sheet: `memo.rs`.)
    pub when: AnyElement,
    /// The current message: its name in the text's color, the others' a little grayer.
    pub current: bool,
    /// Who wrote it, as a contact (theirs, or mine: me), and the message: a click on the picture
    /// or the name shows their page.
    pub contact: Option<Link>,
    /// Their contact's picture, or their face (`avatars::of`): none, none is drawn.
    pub picture: Option<Arc<Image>>,
    /// Finding words in the thread (`email_view/finding.rs`): how many are in the message, in a
    /// chip under when it came. None, none.
    pub found: Option<usize>,
}

/// A name or picture of a contact, in a message (`email`): whose, as the address it's of (the
/// message's sender's, a recipient's), whose card shows that address alone.
#[derive(Clone)]
pub struct Link {
    pub of: hover_card::Of,
    pub email: EmailId,
}

/// Makes `element` (a picture, a name) show the contact's page when it's clicked, and their card
/// (`link.of`: for the address it's of) as the mouse rests on it (`hover_card.rs`); where it is
/// logged as `what` (`picture of email N`), for the tests to click.
pub fn to_contact(element: Div, link: Option<Link>, what: &str) -> AnyElement {
    let Some(Link { of, email }) = link else {
        return element.into_any_element();
    };
    let contact = of.contact;
    let what = format!("{what} of email {email}");
    element
        .id(SharedString::from(what.clone()))
        .relative()
        .cursor_pointer()
        .on_click(move |_: &ClickEvent, _, cx| {
            crate::root::show_contact_in_main_window(contact, cx)
        })
        .on_hover(move |hovered: &bool, window, cx| {
            hover_card::over(of.clone(), *hovered, window, cx)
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

/// A picture, `size` across, in a circle: `image`, its edge fading into what it's on
/// (`feather.rs`), or without one a silhouette (a contact being added, who has no face yet).
pub fn picture_of(size: f32, image: Option<Arc<Image>>, theme: &Theme) -> Div {
    picture_made(size, size, image, theme)
}

/// `picture_of`, made `made` across and drawn `size`: a picture whose size changes as it moves
/// (a flight's) is made once.
pub fn picture_made(size: f32, made: f32, image: Option<Arc<Image>>, theme: &Theme) -> Div {
    let Some(image) = image else {
        return picture(size, theme);
    };
    // Its grey till it's made (a moment), and if it can't be.
    let grey = theme.picture;
    let circle = move || div().size_full().rounded_full().bg(grey).into_any_element();
    div().flex_none().size(px(size)).child(
        img(crate::feather::circle(image, made, grey))
            .size(px(size))
            .object_fit(ObjectFit::Cover)
            .with_loading(circle)
            .with_fallback(circle),
    )
}

/// Who wrote a message forwarded in another (`who`), beside its part of the sheet (`part`,
/// positioned relatively, `width` wide), whose first line's middle is `first_line` down: in the
/// margin, as `beside` puts a message's writer, their picture centred on that line and their name
/// and when under it; without room for names there, the picture alone (the name is in the
/// part's memo). Anyone who isn't a contact has a silhouette.
pub fn beside_part(
    part: Div,
    width: f32,
    who: Who,
    first_line: f32,
    layout: Layout,
    theme: &Theme,
) -> Div {
    let Who {
        side,
        name,
        when,
        current,
        contact: link,
        picture,
        found: _,
    } = who;
    let mine = side == Side::Mine;
    let size = if layout.names {
        PICTURE
    } else {
        MARGIN_COMPACT_WIDTH
    };
    let picture = match picture {
        Some(image) => picture_of(size, Some(image), theme),
        None => self::picture(size, theme),
    };
    let top = px(first_line - size / 2.);
    if layout.names {
        let (name, when) = name_and_when(name, when, current, link.is_some(), theme);
        let column = column(mine, Some(picture), name, when, None, link, width, layout).top(top);
        part.child(column)
    } else {
        let left = if mine {
            width + MARGIN_COMPACT_GAP
        } else {
            -(MARGIN_COMPACT_WIDTH + MARGIN_COMPACT_GAP)
        };
        part.child(
            div()
                .absolute()
                .top(top)
                .left(px(left))
                .child(to_contact(picture, link, "picture")),
        )
    }
}

/// Who wrote a message: their `name` (in the text's color when it's the `current` one, a little
/// grayer otherwise; `linked` to their page, the text's color under the mouse) and `when`, as the
/// margin has them.
fn name_and_when(
    name: SharedString,
    when: AnyElement,
    current: bool,
    linked: bool,
    theme: &Theme,
) -> (Div, Div) {
    let hover = theme.text;
    let name = div()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(if current { theme.text } else { theme.heading })
        .text_size(ui_px(16.))
        .when(linked, |this| {
            this.hover(move |style| style.text_color(hover))
        })
        .child(name);
    let when = div().text_color(theme.secondary_text).child(when);
    (name, when)
}

/// The margin's column beside a sheet `width` wide, on its side (`mine`: the right), positioned
/// at its top by the caller: the picture, then the name and `when` under it.
#[allow(clippy::too_many_arguments)]
fn column(
    mine: bool,
    picture: Option<Div>,
    name: Div,
    when: Div,
    found: Option<Div>,
    link: Option<Link>,
    width: f32,
    layout: Layout,
) -> Div {
    let margin = layout.margin;
    let left = if mine {
        width + MARGIN_GAP
    } else {
        -(margin + MARGIN_GAP)
    };
    div()
        .absolute()
        .left(px(left))
        .w(px(margin))
        .flex()
        .flex_col()
        .when(mine, |this| this.items_start())
        .when(!mine, |this| this.items_end().text_right())
        .children(picture.map(|picture| to_contact(picture.mb(px(10.)), link.clone(), "picture")))
        .child(to_contact(name.line_height(ui_px(21.)), link, "name"))
        .child(
            when.mt(px(2.))
                .text_size(ui_px(14.))
                .line_height(ui_px(20.)),
        )
        .children(found)
}

/// Under who wrote a message, while finding words in the thread: how many are in it ("5 found"),
/// in a soft yellow chip.
fn found_chip(count: usize, theme: &Theme) -> Div {
    let what = if count == 1 {
        "1 found".to_string()
    } else {
        format!("{count} found")
    };
    div()
        .mt(px(10.))
        .h(ui_px(24.))
        .px(px(9.))
        .flex()
        .items_center()
        .rounded_full()
        .bg(theme.found_chip)
        .text_color(theme.found_chip_text)
        .text_size(ui_px(13.))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .child(what)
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
/// `layout` has it), the picture centred on the sheet's first line (`PICTURE_TOP`), and under it
/// the name and when; or, without room for names there, the picture alone in the margin and the
/// name and when on a line above the sheet. Without a picture, the name and when start at the
/// sheet's top (or the margin is empty).
pub fn beside(sheet: AnyElement, width: f32, who: Who, layout: Layout, theme: &Theme) -> Div {
    let Who {
        side,
        name,
        when,
        current,
        contact: link,
        picture,
        found,
    } = who;
    let mine = side == Side::Mine;
    let (name, when) = name_and_when(name, when, current, link.is_some(), theme);
    let place = div().relative().w(px(width));
    if layout.names {
        let top = if picture.is_some() { PICTURE_TOP } else { 0. };
        let picture = picture.map(|image| picture_of(PICTURE, Some(image), theme));
        let found = found.map(|count| found_chip(count, theme));
        let column = column(mine, picture, name, when, found, link, width, layout).top(px(top));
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
            .child(to_contact(name.min_w_0().truncate(), link.clone(), "name"))
            .child(ui::name_dot(theme))
            // Cut short only if it's long (a message not sent saying why: `email_view.rs`).
            .child(when.min_w_0().truncate().text_size(ui_px(14.)));
        place
            .child(line)
            .child(sheet)
            .children(picture.map(|image| {
                div()
                    .absolute()
                    .top(px((LINE_HEIGHT - MARGIN_COMPACT_WIDTH) / 2.))
                    .left(px(left))
                    .child(to_contact(
                        picture_of(MARGIN_COMPACT_WIDTH, Some(image), theme),
                        link,
                        "picture",
                    ))
            }))
    }
}
