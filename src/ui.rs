//! Small pieces every window uses: icons, toolbar buttons, menus, badges, buttons.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    Anchor, AnyElement, App, Bounds, BoxShadow, Canvas, ContentMask, Corners, Div, Element,
    ElementId, Font, FontWeight, GlobalElementId, Hsla, InspectorElementId, LayoutId, MouseButton,
    MouseDownEvent, MouseMoveEvent, Pixels, SharedString, Stateful, StyledText, TextRun, Window,
    anchored, canvas, deferred, div, point, prelude::*, px, svg,
};

use crate::address;
use crate::theme::{self, Theme, UI_SCALE, ui_px};

pub const TOOLBAR_HEIGHT: f32 = 56.;
/// Room on the left for the traffic lights.
pub const TRAFFIC_LIGHTS_WIDTH: f32 = 84.;
/// The toolbar's blue on each side of the page, and the page's top corners.
pub const PAGE_INSET: f32 = 8.;
pub const PAGE_RADIUS: f32 = 14.;
/// The room between the top of the page (where the frame ends) and what's on it.
pub const PAGE_TOP: f32 = 40.;
/// The ⋮ menu's labels and separators; its rows are 30 px high (in the interface's scale, as
/// the labels are), as every menu item is.
pub const MENU_LABEL_HEIGHT: f32 = 24. * UI_SCALE;
pub const MENU_SEPARATOR_HEIGHT: f32 = 9.;

/// A window's toolbar is its title bar: dragging it moves the window, a double-click zooms it.
/// Each window's view keeps one and puts it on its toolbar (`TitleBar::on`).
#[derive(Clone, Default)]
pub struct TitleBar {
    /// The mouse went down on the toolbar: the window moves if it then drags.
    pressed: Rc<Cell<bool>>,
}

impl TitleBar {
    pub fn on<E: InteractiveElement>(&self, toolbar: E) -> E {
        let (down, up, up_out, out, drag) = (
            self.pressed.clone(),
            self.pressed.clone(),
            self.pressed.clone(),
            self.pressed.clone(),
            self.pressed.clone(),
        );
        toolbar
            .on_mouse_down(
                MouseButton::Left,
                move |event: &MouseDownEvent, window, _| {
                    window.prevent_default();
                    if event.click_count == 2 {
                        window.titlebar_double_click();
                    } else {
                        down.set(true);
                    }
                },
            )
            // Let go over the toolbar or off it, the press is over.
            .on_mouse_up(MouseButton::Left, move |_, _, _| up.set(false))
            .on_mouse_up_out(MouseButton::Left, move |_, _, _| up_out.set(false))
            .on_mouse_down_out(move |_, _, _| out.set(false))
            // Only a drag moves the window. A move with the button up means the press ended
            // where the toolbar didn't see it (dragged off it fast, or its mouse-up lost): forget
            // it, or the window would start moving with the mouse as it next passes over here.
            .on_mouse_move(move |event: &MouseMoveEvent, window, _| {
                if drag.replace(false) && event.pressed_button == Some(MouseButton::Left) {
                    window.start_window_move();
                }
            })
    }
}

pub fn icon(path: &'static str, size: f32, color: Hsla) -> impl IntoElement {
    svg()
        .path(path)
        .size(px(size))
        .flex_none()
        .text_color(color)
}

/// A button on the toolbar, lit up under the mouse. A click on it isn't the start of a window
/// drag, and keeps the keyboard where it is.
pub fn toolbar_button(id: impl Into<SharedString>, theme: &Theme) -> Stateful<Div> {
    let hover = theme.toolbar_hover;
    nav_button(id).hover(move |style| style.bg(hover))
}

/// A toolbar button that doesn't change under the mouse: a tab.
pub fn nav_button(id: impl Into<SharedString>) -> Stateful<Div> {
    div()
        .id(gpui::ElementId::Name(id.into()))
        .h(px(32.))
        .flex()
        .items_center()
        .rounded(px(8.))
        .cursor_pointer()
        .on_mouse_down(MouseButton::Left, |_, window, cx| {
            window.prevent_default();
            cx.stop_propagation();
        })
}

/// A square toolbar button with an icon.
pub fn toolbar_icon_button(id: &'static str, path: &'static str, theme: &Theme) -> Stateful<Div> {
    toolbar_button(id, theme)
        .w(px(34.))
        .justify_center()
        .child(icon(path, 18., theme.toolbar_text))
}

/// The toolbar's back button: a chevron and where it goes back to.
pub fn back_button(label: SharedString, theme: &Theme) -> Stateful<Div> {
    toolbar_button("back", theme)
        .gap(px(2.))
        .pl(px(4.))
        .pr(px(10.))
        .child(icon("icons/chevron-left.svg", 20., theme.toolbar_text))
        .child(div().max_w(px(200.)).truncate().child(label))
}

/// A menu row lit when it's the one picked (with the keys, or the mouse over it): a menu that
/// the keyboard moves through keeps which one that is itself.
pub fn menu_row(id: impl Into<SharedString>, lit: bool, theme: &Theme) -> Stateful<Div> {
    div()
        .id(gpui::ElementId::Name(id.into()))
        .flex()
        .items_center()
        .gap(px(8.))
        .px(px(8.))
        .py(px(5.))
        .rounded(px(6.))
        .cursor_pointer()
        .when(lit, |this| this.bg(theme.selected_row))
}

/// A heading over a group of menu rows.
pub fn menu_label(label: &'static str, theme: &Theme) -> impl IntoElement {
    div()
        .h(px(MENU_LABEL_HEIGHT))
        .flex()
        .items_end()
        .px(px(8.))
        .pb(px(3.))
        .text_size(ui_px(12.))
        .line_height(ui_px(16.))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(theme.secondary_text)
        .child(label)
}

pub fn menu_separator(theme: &Theme) -> impl IntoElement {
    div()
        .h(px(MENU_SEPARATOR_HEIGHT))
        .flex()
        .items_center()
        .px(px(8.))
        .child(div().flex_1().h(px(1.)).bg(theme.separator))
}

pub fn check_mark(checked: bool, theme: &Theme) -> impl IntoElement {
    div().size(px(16.)).flex_none().when(checked, |this| {
        this.child(icon("icons/check.svg", 16., theme.accent))
    })
}

/// A menu hanging below the right edge of its (relatively positioned) button.
pub fn dropdown(menu: impl IntoElement) -> impl IntoElement {
    div().absolute().top(px(38.)).right_0().child(
        deferred(
            anchored()
                .anchor(Anchor::TopRight)
                .snap_to_window_with_margin(px(8.))
                .child(menu),
        )
        .priority(layer::MENUS),
    )
}

/// Text with the e-mail addresses in it in the monospaced font (`theme::MONO`), the rest in
/// `theme::SANS`, `color` and `weight` (its runs say so; its size is its element's): a question,
/// a Reply-To, a signature.
pub fn text_with_addresses(
    text: impl Into<SharedString>,
    color: Hsla,
    weight: FontWeight,
) -> StyledText {
    let text = text.into();
    let run = |len: usize, family: &'static str| TextRun {
        len,
        font: Font {
            weight,
            ..gpui::font(family)
        },
        color,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let mut runs = Vec::new();
    let mut at = 0;
    for found in address::find(&text) {
        if found.start > at {
            runs.push(run(found.start - at, theme::SANS));
        }
        runs.push(run(found.len(), theme::MONO));
        at = found.end;
    }
    if at < text.len() {
        runs.push(run(text.len() - at, theme::SANS));
    }
    StyledText::new(text).with_runs(runs)
}

/// The dot between a name and its address, where they're shown together on one line: faint,
/// the space around it the gap of the row it's in.
pub fn name_dot(theme: &Theme) -> Div {
    div()
        .flex_none()
        .text_color(theme.placeholder)
        .child(SharedString::new_static("·"))
}

/// A small rounded label: "New sender", "Spam", a mailbox's name in search results; `scale`
/// times as big, on a sheet drawn bigger or smaller (a list's lifted one, a thread's others).
pub fn scaled_badge(
    label: impl Into<SharedString>,
    color: Hsla,
    background: Hsla,
    scale: f32,
) -> Div {
    let z = |value: f32| px(value * scale);
    div()
        .flex_none()
        .px(z(6.))
        .py(z(1.))
        .rounded(z(5.))
        .bg(background)
        .text_color(color)
        .font_family(theme::SANS)
        .text_size(z(11. * UI_SCALE))
        .line_height(z(16. * UI_SCALE))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .child(label.into())
}

/// What's drawn after the rest of the window, over it (gpui's `deferred`, by priority), from the
/// bottom up: what `on_top` draws (a list's raised sheets' shadows); menus and a flying envelope; a
/// question over the page.
pub mod layer {
    pub const ON_TOP: usize = 0;
    pub const MENUS: usize = 1;
    pub const QUESTION: usize = 2;
}

/// Draws its child after the rest of the window, over what's beside it (a list's raised sheet's
/// shadow over the sheets around it), but clipped as it would be where it is, unlike gpui's
/// `deferred`: a shadow scrolled up under the toolbar doesn't show over it. Menus and a flying
/// envelope are drawn later still (`layer::MENUS`).
pub fn on_top(child: impl IntoElement) -> OnTop {
    OnTop {
        child: Some(child.into_any_element()),
    }
}

pub struct OnTop {
    child: Option<AnyElement>,
}

impl Element for OnTop {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let child = self.child.as_mut().expect("laid out before it's drawn");
        (child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        _: &mut App,
    ) {
        let child = self.child.take().expect("drawn once");
        let offset = window.element_offset();
        let mask = window.content_mask();
        window.defer_draw(child, offset, layer::ON_TOP, Some(mask));
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        _: &mut Window,
        _: &mut App,
    ) {
    }
}

/// A shadow cast by what's in its bounds, around them and not in them: drawn over what's beside
/// it (`on_top`), the shadow falls on that, and the sheet casting it (drawn where it is, with the
/// rest) shows through. Shadows blend the same in any order, so two sheets beside each other cast
/// theirs on each other, however high each is.
pub fn cast_shadow(shadows: Vec<BoxShadow>) -> Canvas<()> {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            for band in around(bounds, window.scale_factor()) {
                window.with_content_mask(Some(ContentMask { bounds: band }), |window| {
                    window.paint_drop_shadows(bounds, Corners::default(), &shadows);
                });
            }
        },
    )
}

/// How far around its bounds a shadow is drawn: farther than any sheet's reaches.
const SHADOW_REACH: f32 = 400.;

/// Four bands around `bounds` (above, below, left, right), as far as `SHADOW_REACH`, that don't
/// overlap them. A content mask covers whole device pixels (at `scale` to a point), rounding
/// out, so the bands' edges at `bounds` are rounded away from them: the pixel `bounds`' edge is
/// in is left to the sheet (its edge, and the hairline of its shadow there).
fn around(bounds: Bounds<Pixels>, scale: f32) -> [Bounds<Pixels>; 4] {
    let floor = |value: Pixels| px((value.as_f32() * scale).floor() / scale);
    let ceil = |value: Pixels| px((value.as_f32() * scale).ceil() / scale);
    let reach = px(SHADOW_REACH);
    let (left, right) = (floor(bounds.left()), ceil(bounds.right()));
    let (top, bottom) = (floor(bounds.top()), ceil(bounds.bottom()));
    let (far_left, far_right) = (bounds.left() - reach, bounds.right() + reach);
    let from = |x0: Pixels, y0: Pixels, x1: Pixels, y1: Pixels| {
        Bounds::from_corners(point(x0, y0), point(x1, y1))
    };
    [
        from(far_left, bounds.top() - reach, far_right, top),
        from(far_left, bottom, far_right, bounds.bottom() + reach),
        from(far_left, top, left, bottom),
        from(right, top, far_right, bottom),
    ]
}

/// A button on the page: an icon, a label, and the key that does the same.
pub fn action_button(
    id: impl Into<SharedString>,
    path: &'static str,
    label: impl Into<SharedString>,
    key: Option<&'static str>,
    theme: &Theme,
) -> Stateful<Div> {
    let hover = theme.hover;
    div()
        .id(gpui::ElementId::Name(id.into()))
        .flex_none()
        .h(ui_px(30.))
        .flex()
        .items_center()
        .gap(px(6.))
        .px(px(10.))
        .rounded(px(7.))
        .border_1()
        .border_color(theme.border)
        .bg(theme.surface)
        .cursor_pointer()
        .hover(move |style| style.bg(hover))
        .text_size(ui_px(13.))
        .text_color(theme.text)
        .child(icon(path, 15., theme.icon))
        .child(label.into())
        .children(key.map(|key| key_hint(key, theme)))
        // Keep the keyboard where it is (the message, not the button).
        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
}

/// A button beside a message's sheet: its key, then its label when there's room (`labels`);
/// otherwise only the key (give it a tooltip). The keys line up in a column of their own.
pub fn side_button(
    id: &'static str,
    label: &'static str,
    key: &'static str,
    labels: bool,
    theme: &Theme,
) -> Stateful<Div> {
    let button = keyed_button(id, key, theme);
    if labels {
        button
            .w_full()
            .gap(px(10.))
            .px(px(5.))
            .text_size(ui_px(15.))
            .child(div().flex_1().min_w_0().truncate().child(label))
    } else {
        button.w(px(38.)).justify_center()
    }
}

/// A side button in a line of its own (beside a heading): its key, then its label, as wide as
/// they are.
pub fn inline_side_button(
    id: &'static str,
    label: &'static str,
    key: &'static str,
    theme: &Theme,
) -> Stateful<Div> {
    keyed_button(id, key, theme)
        .flex_none()
        .gap(px(10.))
        .pl(px(5.))
        .pr(px(12.))
        .text_size(ui_px(15.))
        .font_weight(gpui::FontWeight::NORMAL)
        .child(label)
}

/// What a side button is: led by its key, lit under the mouse.
fn keyed_button(id: &'static str, key: &'static str, theme: &Theme) -> Stateful<Div> {
    let hover = theme.hover;
    div()
        .id(id)
        .h(ui_px(34.))
        .flex()
        .items_center()
        .rounded(px(8.))
        .cursor_pointer()
        .text_color(theme.text)
        .hover(move |style| style.bg(hover))
        // Keep the keyboard where it is (the message, not the button).
        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
        .child(
            div()
                .flex_none()
                .w(px(SIDE_KEY_WIDTH))
                .flex()
                .justify_center()
                .child(side_key(key, theme)),
        )
}

/// The column the keys of the buttons beside a sheet are in.
const SIDE_KEY_WIDTH: f32 = 34. * UI_SCALE;

/// A side button's key: a keycap a little bigger than `key_hint`'s, leading the button. A key of
/// three symbols (⇧⌘⌫) is in smaller type, to fit the column of keys.
fn side_key(key: &'static str, theme: &Theme) -> impl IntoElement {
    keycap(key, theme.sheet, theme.border, theme.secondary_text)
}

fn keycap(key: &'static str, background: Hsla, border: Hsla, color: Hsla) -> Div {
    let long = key.chars().filter(|c| !c.is_ascii()).count() > 2;
    div()
        .flex_none()
        .min_w(ui_px(22.))
        .h(ui_px(22.))
        .px(px(if long { 3. } else { 5. }))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(5.))
        .border_1()
        .border_color(border)
        .bg(background)
        .text_size(ui_px(if long { 9.5 } else { 12. }))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(color)
        .child(key)
}

/// What a `key_button` does: something ordinary, something that loses what's there (in red),
/// or what the row is for (in the accent's blue).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ButtonKind {
    Plain,
    Danger,
    Primary,
}

/// A button in a row, led by its key on a keycap, as wide as they are: a message being written
/// has them along the bottom of its sheet, a new sender's band its Approve and Block. A click on
/// it keeps the keyboard where it is, and doesn't reach what it's on (a sheet that takes the
/// cursor to the end of its text).
pub fn key_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    key: &'static str,
    kind: ButtonKind,
    theme: &Theme,
) -> Stateful<Div> {
    let (background, border, color, hover) = match kind {
        ButtonKind::Plain => (theme.sheet, theme.border, theme.text, theme.hover),
        ButtonKind::Danger => (theme.sheet, theme.border, theme.danger, theme.hover),
        ButtonKind::Primary => (
            theme.accent,
            theme.accent,
            theme.accent_text,
            theme.accent.opacity(0.88),
        ),
    };
    let cap = match kind {
        ButtonKind::Primary => keycap(
            key,
            theme.accent,
            theme.accent_text.opacity(0.45),
            theme.accent_text,
        ),
        _ => keycap(key, theme.sheet, theme.border, theme.secondary_text),
    };
    div()
        .id(id.into())
        .flex_none()
        .h(ui_px(34.))
        .flex()
        .items_center()
        .gap(px(8.))
        .pl(px(6.))
        .pr(px(12.))
        .rounded(px(9.))
        .border_1()
        .border_color(border)
        .bg(background)
        .cursor_pointer()
        .text_size(ui_px(15.))
        .line_height(ui_px(20.))
        .font_weight(gpui::FontWeight::MEDIUM)
        .text_color(color)
        .hover(move |style| style.bg(hover))
        .on_mouse_down(MouseButton::Left, |_, window, cx| {
            window.prevent_default();
            cx.stop_propagation();
        })
        .child(cap)
        .child(label.into())
}

/// A key, drawn like a keycap: `A`, `⌘Z`.
pub fn key_hint(key: &'static str, theme: &Theme) -> AnyElement {
    scaled_key_hint(key, theme, 1.)
}

/// A key hint `scale` times as big: on a sheet drawn smaller.
pub fn scaled_key_hint(key: &'static str, theme: &Theme, scale: f32) -> AnyElement {
    let z = |value: f32| px(value * scale);
    div()
        .flex_none()
        .px(z(4.))
        .rounded(z(4.))
        .border_1()
        .border_color(theme.border)
        .text_size(z(11. * UI_SCALE))
        .line_height(z(15. * UI_SCALE))
        .text_color(theme.secondary_text)
        .child(key)
        .into_any_element()
}

/// What a tooltip shows, for a tooltip view of its own (one that reads what it says each time
/// it's drawn: a message's date).
pub fn tooltip_body(label: SharedString, key: Option<&'static str>, cx: &App) -> impl IntoElement {
    let theme = theme::theme(cx);
    // Out of the way of the mouse, below and to the right of it.
    div().pl(px(12.)).pt(px(16.)).child(
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(8.))
            .py(px(4.))
            .rounded(px(6.))
            .bg(theme.text)
            .text_color(theme.background)
            .font_family(theme::SANS)
            .text_size(ui_px(12.))
            .line_height(ui_px(16.))
            .shadow_md()
            .child(label)
            .children(key.map(|key| div().opacity(0.7).child(key))),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shadow_is_cast_around_its_bounds_not_on_them() {
        // A sheet at a fraction of a pixel, on a Retina screen.
        let sheet = Bounds::from_corners(point(px(10.3), px(20.6)), point(px(110.3), px(80.6)));
        let bands = around(sheet, 2.);
        for band in &bands {
            assert!(
                band.intersect(&sheet).is_empty(),
                "{band:?} is on the sheet"
            );
        }
        // All around it, but for the pixels its edges are in (in whole device pixels, as the
        // content mask will be).
        let [above, below, left, right] = bands;
        assert_eq!(above.bottom(), px(20.5));
        assert_eq!(below.top(), px(81.));
        assert_eq!((left.right(), right.left()), (px(10.), px(110.5)));
        assert_eq!((left.top(), left.bottom()), (above.bottom(), below.top()));
    }
}
