//! Small pieces every window uses: icons, toolbar buttons, menus, badges, buttons.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    Anchor, AnyElement, AnyView, App, AppContext, Context, Div, Hsla, MouseButton, MouseDownEvent,
    SharedString, Stateful, Window, anchored, deferred, div, prelude::*, px, svg,
};

use crate::theme::{self, Theme};

pub const TOOLBAR_HEIGHT: f32 = 56.;
/// Room on the left for the traffic lights.
pub const TRAFFIC_LIGHTS_WIDTH: f32 = 84.;
/// The toolbar's blue on each side of the page, and the page's top corners.
pub const PAGE_INSET: f32 = 8.;
pub const PAGE_RADIUS: f32 = 14.;
/// The room between the top of the page (where the frame ends) and what's on it.
pub const PAGE_TOP: f32 = 40.;
/// The ⋮ menu's labels and separators; its rows are 30 px high, as every menu item is.
pub const MENU_LABEL_HEIGHT: f32 = 24.;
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
        let (down, up, out, drag) = (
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
            .on_mouse_up(MouseButton::Left, move |_, _, _| up.set(false))
            .on_mouse_down_out(move |_, _, _| out.set(false))
            .on_mouse_move(move |_, window, _| {
                if drag.replace(false) {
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

pub fn menu_item(id: impl Into<SharedString>, theme: &Theme) -> Stateful<Div> {
    let hover = theme.hover;
    div()
        .id(gpui::ElementId::Name(id.into()))
        .flex()
        .items_center()
        .gap(px(8.))
        .px(px(8.))
        .py(px(5.))
        .rounded(px(6.))
        .cursor_pointer()
        .hover(move |style| style.bg(hover))
}

/// A heading over a group of menu rows.
pub fn menu_label(label: &'static str, theme: &Theme) -> impl IntoElement {
    div()
        .h(px(MENU_LABEL_HEIGHT))
        .flex()
        .items_end()
        .px(px(8.))
        .pb(px(3.))
        .text_size(px(12.))
        .line_height(px(16.))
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
        .priority(1),
    )
}

/// A small rounded label: "New sender", "Spam", a mailbox's name in search results.
pub fn badge(label: impl Into<SharedString>, color: Hsla, background: Hsla) -> Div {
    div()
        .flex_none()
        .px(px(6.))
        .py(px(1.))
        .rounded(px(5.))
        .bg(background)
        .text_color(color)
        .font_family(theme::SANS)
        .text_size(px(11.))
        .line_height(px(16.))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .child(label.into())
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
        .h(px(30.))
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
        .text_size(px(13.))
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
    let hover = theme.hover;
    let button = div()
        .id(id)
        .h(px(34.))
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
        );
    if labels {
        button
            .w_full()
            .gap(px(10.))
            .px(px(5.))
            .text_size(px(15.))
            .child(div().flex_1().min_w_0().truncate().child(label))
    } else {
        button.w(px(38.)).justify_center()
    }
}

/// The column the keys of the buttons beside a sheet are in.
const SIDE_KEY_WIDTH: f32 = 34.;

/// A side button's key: a keycap a little bigger than `key_hint`'s, leading the button.
fn side_key(key: &'static str, theme: &Theme) -> impl IntoElement {
    div()
        .min_w(px(22.))
        .h(px(22.))
        .px(px(5.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(5.))
        .border_1()
        .border_color(theme.border)
        .bg(theme.sheet)
        .text_size(px(12.))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(theme.secondary_text)
        .child(key)
}

/// A key, drawn like a keycap: `A`, `⌘Z`.
pub fn key_hint(key: &'static str, theme: &Theme) -> AnyElement {
    div()
        .flex_none()
        .px(px(4.))
        .rounded(px(4.))
        .border_1()
        .border_color(theme.border)
        .text_size(px(11.))
        .line_height(px(15.))
        .text_color(theme.secondary_text)
        .child(key)
        .into_any_element()
}

/// A label shown under the mouse after a moment: what an icon button does, and its key.
pub struct Tooltip {
    label: SharedString,
    key: Option<&'static str>,
}

impl Tooltip {
    pub fn view(
        label: impl Into<SharedString>,
        key: Option<&'static str>,
        cx: &mut App,
    ) -> AnyView {
        let label = label.into();
        cx.new(|_| Tooltip { label, key }).into()
    }
}

impl Render for Tooltip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        tooltip_body(self.label.clone(), self.key, cx)
    }
}

/// What a tooltip shows, for a tooltip view of its own (one that reads what it says each time
/// it's drawn).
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
            .text_size(px(12.))
            .line_height(px(16.))
            .shadow_md()
            .child(label)
            .children(key.map(|key| div().opacity(0.7).child(key))),
    )
}
