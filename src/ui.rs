//! Small pieces every window uses: icons, toolbar buttons, menus, badges, buttons.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    Anchor, AnyElement, App, Div, ElementId, Hsla, MouseButton, MouseDownEvent, MouseMoveEvent,
    SharedString, Stateful, anchored, deferred, div, point, prelude::*, px, svg,
};

use crate::theme::{self, Theme, UI_SCALE, ui_px};

pub const TOOLBAR_HEIGHT: f32 = 56.;
/// The toolbar's type, in the interface's scale (`ui_px`): the tabs' names, the back button's
/// label, what's typed in the search, a message window's subject (`references/toolbar-type.html`,
/// 16). Its menus keep the toolbar's own 14.
pub const TOOLBAR_TEXT: f32 = 16.;
/// The toolbar buttons' icons.
pub const TOOLBAR_ICON: f32 = 19.;
/// Room on the left for the traffic lights.
pub const TRAFFIC_LIGHTS_WIDTH: f32 = 84.;
/// How far the page fades into the toolbar, where it scrolls under it (`theme::toolbar_fade`):
/// less than `PAGE_TOP`, so only what's scrolled fades.
pub const TOOLBAR_FADE: f32 = 14.;
/// The room between the top of the page (under the toolbar) and what's on it: a list's name, a
/// thread's subject, close under the toolbar (`references/heading-top.html`, Level and close).
pub const PAGE_TOP: f32 = 20.;
/// The room the drawers take along the bottom of the page (`root/drawers.rs`): as tall as the
/// toolbar, and 40 more over it, where the page fades in. A list they're over leaves that much
/// under its last row, and a thread under its last sheet (`email_view::BOTTOM_ROOM`).
pub const DRAWERS_HEIGHT: f32 = TOOLBAR_HEIGHT + 40.;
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

/// The page fading into the toolbar along its top, where it scrolls under it: over what's on
/// the page, under the drawers, menus and questions. It takes no clicks.
pub fn toolbar_fade(theme: &Theme) -> Div {
    div()
        .absolute()
        .top_0()
        .left_0()
        .right_0()
        .h(px(TOOLBAR_FADE))
        .bg(theme::toolbar_fade(theme))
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
        .child(icon(path, TOOLBAR_ICON, theme.toolbar_text))
}

/// The toolbar's back button: a chevron and where it goes back to.
pub fn back_button(label: SharedString, theme: &Theme) -> Stateful<Div> {
    toolbar_button("back", theme)
        .gap(px(2.))
        .pl(px(4.))
        .pr(px(10.))
        .text_size(ui_px(TOOLBAR_TEXT))
        .child(icon("icons/chevron-left.svg", 21., theme.toolbar_text))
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

/// A faint dot between two things shown together on one line (a name and when, a status and
/// what it means), the space around it the gap of the row it's in.
pub fn name_dot(theme: &Theme) -> Div {
    div()
        .flex_none()
        .text_color(theme.placeholder)
        .child(SharedString::new_static("·"))
}

/// A small rounded label: "Spam", a mailbox's name in search results; `scale` times its size (1,
/// but for a row shrinking into its envelope).
pub fn badge(label: impl Into<SharedString>, color: Hsla, background: Hsla, scale: f32) -> Div {
    div()
        .flex_none()
        .px(px(6. * scale))
        .py(px(scale))
        .rounded(px(5. * scale))
        .bg(background)
        .text_color(color)
        .font_family(theme::SANS)
        .text_size(ui_px(11.) * scale)
        .line_height(ui_px(16.) * scale)
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .child(label.into())
}

/// What's drawn after the rest of the window, over it (gpui's `deferred`, by priority), from the
/// bottom up: menus and a flying envelope; a question over the page.
pub mod layer {
    pub const MENUS: usize = 1;
    pub const QUESTION: usize = 2;
}

/// The selection's dot, across.
pub const SELECTION_DOT: f32 = 8.;

/// The gold dot beside the first line of the selected message's sheet in a list, and of the
/// current one's in a thread, `SELECTION_DOT` across. The caller puts it in the sheet's padding.
pub fn selection_dot(theme: &Theme) -> Div {
    div()
        .flex_none()
        .size(px(SELECTION_DOT))
        .rounded_full()
        .bg(theme.selection_dot)
}

/// A small button with an icon before its label, and the key that does the same after it, if
/// it has one: Settings' "✓ Add".
pub fn action_button(
    id: impl Into<SharedString>,
    path: &'static str,
    label: impl Into<SharedString>,
    key: Option<&'static str>,
    theme: &Theme,
) -> Stateful<Div> {
    let kind = ButtonKind::Plain;
    pill_button(gpui::ElementId::Name(id.into()), kind, true, theme)
        .pl(px(10.))
        .when(key.is_some(), |this| this.pr(px(6.)))
        .child(icon(path, 15., theme.icon))
        .child(label.into())
        .children(key.map(|key| button_key(key, kind, true, theme)))
}

/// How tall a button is (`references/buttons.html`, Pills, raised), and a small one (Settings',
/// the editor's Choose…), in the interface's scale.
pub const BUTTON_HEIGHT: f32 = 34. * UI_SCALE;
pub const SMALL_BUTTON_HEIGHT: f32 = 30. * UI_SCALE;
/// How tall a `danger_button` is: as any.
pub const DANGER_BUTTON_HEIGHT: f32 = BUTTON_HEIGHT;

/// A button that deletes something for good, red words on the paper (the Trash's "Permanently
/// delete all", and a thread's there, and Spam's "Permanently delete all spam"; each asks first,
/// its answer `Destructive`).
pub fn danger_button(id: &'static str, label: &'static str, theme: &Theme) -> Stateful<Div> {
    pill_button(id, ButtonKind::Danger, false, theme)
        // Keep the keyboard where it is (the list, not the button).
        .child(label)
}

/// What a button does (`references/buttons.html`, the colours reviewed): something ordinary;
/// what the row is for, or an answer that loses nothing (filled in the accent's blue); something
/// that loses what's there (red words: Block, the deletes, asked first); or a question's answer
/// that loses something (filled in red).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ButtonKind {
    Plain,
    Primary,
    Danger,
    Destructive,
}

/// A button (`references/buttons.html`, Pills, raised): a pill, round at both ends, as tall as
/// any (or `small`), nothing on it yet. Plain and Danger are the open tab's paper with its
/// shadow, Primary and Destructive filled; under the mouse a step lit, pressed down flat. A click
/// on it keeps the keyboard where it is, and doesn't reach what it's on (a sheet that takes the
/// cursor to the end of its text).
pub fn pill_button(
    id: impl Into<ElementId>,
    kind: ButtonKind,
    small: bool,
    theme: &Theme,
) -> Stateful<Div> {
    let (fill, hover, pressed, color) = match kind {
        ButtonKind::Plain => (
            theme.button,
            theme.button_hover,
            theme.button_pressed,
            theme.text,
        ),
        ButtonKind::Danger => (
            theme.button,
            theme.button_hover,
            theme.button_pressed,
            theme.danger,
        ),
        ButtonKind::Primary => (
            theme.primary,
            theme.primary_hover,
            theme.primary_pressed,
            theme.primary_text,
        ),
        ButtonKind::Destructive => (
            theme.destructive,
            theme.destructive_hover,
            theme.destructive_pressed,
            theme.destructive_text,
        ),
    };
    // Pressed, it lies flat on what it's on, a hairline around it.
    let flat = vec![gpui::BoxShadow {
        color: theme.border,
        offset: point(px(0.), px(0.)),
        blur_radius: px(0.),
        spread_radius: px(0.5),
        inset: false,
    }];
    let (height, side, gap, size) = match small {
        true => (SMALL_BUTTON_HEIGHT, 14., 8., 14.),
        false => (BUTTON_HEIGHT, 17., 9., 15.),
    };
    div()
        .id(id.into())
        .relative()
        .flex_none()
        .h(px(height))
        .flex()
        .items_center()
        .gap(px(gap))
        .px(px(side))
        .rounded_full()
        .bg(fill)
        .shadow(theme::pill_shadow(theme))
        .cursor_pointer()
        .text_size(ui_px(size))
        .line_height(ui_px(20.))
        .font_weight(gpui::FontWeight::MEDIUM)
        .text_color(color)
        .hover(move |style| style.bg(hover))
        .active(move |style| style.bg(pressed).shadow(flat))
        .on_mouse_down(MouseButton::Left, |_, window, cx| {
            window.prevent_default();
            cx.stop_propagation();
        })
}

/// A button's key, at its right end, as the drawers have it: a keycap ringed in the button's
/// words' color (Danger's in a lighter red), nothing filled in.
pub fn button_key(key: &'static str, kind: ButtonKind, small: bool, theme: &Theme) -> Div {
    let (color, ring) = match kind {
        ButtonKind::Plain => (theme.secondary_text, theme.border),
        ButtonKind::Danger => (theme.danger, theme.danger_ring),
        ButtonKind::Primary => (theme.primary_text, theme.primary_text.opacity(0.45)),
        ButtonKind::Destructive => (theme.destructive_text, theme.destructive_text.opacity(0.45)),
    };
    let long = key.chars().filter(|c| !c.is_ascii()).count() > 2;
    let size = if small { 20. } else { 22. };
    div()
        .flex_none()
        .min_w(px(size))
        .h(px(size))
        .px(px(if long { 3. } else { 5. }))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(6.))
        .border_1()
        .border_color(ring)
        .text_size(ui_px(match (long, small) {
            (true, _) => 9.5,
            (false, true) => 11.,
            (false, false) => 12.,
        }))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(color)
        .child(key)
}

/// A button with its label, then the key that does the same at its right end: a message being
/// written has them along the bottom of its sheet, a new sender's band its Approve and Block.
pub fn key_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    key: &'static str,
    kind: ButtonKind,
    theme: &Theme,
) -> Stateful<Div> {
    pill_button(id, kind, false, theme)
        .pr(px(7.))
        .child(label.into())
        .child(button_key(key, kind, false, theme))
}

/// A small button with its label, then its key: a question's answers.
pub fn small_key_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    key: &'static str,
    kind: ButtonKind,
    theme: &Theme,
) -> Stateful<Div> {
    pill_button(id, kind, true, theme)
        .pr(px(6.))
        .child(label.into())
        .child(button_key(key, kind, true, theme))
}

/// A small button with no key of its own, as wide as its label: Settings' "Copy the rule".
pub fn text_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    kind: ButtonKind,
    theme: &Theme,
) -> Stateful<Div> {
    pill_button(id, kind, true, theme).child(label.into())
}

/// How wide a round button is: as tall as a button, or a small one.
pub const ROUND_BUTTON: f32 = 34.;
pub const SMALL_ROUND_BUTTON: f32 = 28.;

/// A round button with an icon alone, nothing around it until the mouse is on it (Quiet): the
/// formatting of a message being written, its bin, a rule's remove. `on`, it's pressed in, in
/// the pills' blue tint. The icon's the caller's (`group` lights it under the mouse).
pub fn round_button(
    id: impl Into<SharedString>,
    small: bool,
    on: bool,
    theme: &Theme,
) -> Stateful<Div> {
    let id = id.into();
    let (hover, pressed) = (theme.hover, theme.button_pressed);
    div()
        .id(gpui::ElementId::Name(id.clone()))
        .group(id)
        .relative()
        .flex_none()
        .size(px(if small {
            SMALL_ROUND_BUTTON
        } else {
            ROUND_BUTTON
        }))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .cursor_pointer()
        .when(on, |this| this.bg(theme.pill))
        .when(!on, |this| {
            this.hover(move |style| style.bg(hover))
                .active(move |style| style.bg(pressed))
        })
}

/// A key, drawn like a keycap: `A`, `⌘Z`.
pub fn key_hint(key: &'static str, theme: &Theme) -> AnyElement {
    div()
        .flex_none()
        .px(px(4.))
        .rounded(px(4.))
        .border_1()
        .border_color(theme.border)
        .text_size(ui_px(11.))
        .line_height(ui_px(15.))
        .text_color(theme.secondary_text)
        .child(key)
        .into_any_element()
}

/// A tooltip that says `text` (a line break in it starts another line), for `.tooltip(…)`.
pub fn tooltip_text(
    text: impl Into<SharedString>,
) -> impl Fn(&mut gpui::Window, &mut App) -> gpui::AnyView + 'static {
    let text = text.into();
    move |_, cx| {
        let text = text.clone();
        cx.new(|_| TextTooltip(text, None)).into()
    }
}

/// A tooltip that says `text`, then the key that does the same, for `.tooltip(…)`.
pub fn tooltip_with_key(
    text: impl Into<SharedString>,
    key: &'static str,
) -> impl Fn(&mut gpui::Window, &mut App) -> gpui::AnyView + 'static {
    let text = text.into();
    move |_, cx| {
        let text = text.clone();
        cx.new(|_| TextTooltip(text, Some(key))).into()
    }
}

struct TextTooltip(SharedString, Option<&'static str>);

impl Render for TextTooltip {
    fn render(&mut self, _: &mut gpui::Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
        tooltip_body(self.0.clone(), self.1, cx)
    }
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

/// How wide a link's URL is at most (`url_tip`): a longer one wraps.
const URL_TIP_WIDTH: f32 = 480.;

/// A link's whole URL, as the mouse rests on it in a message (`text_field::LinkTip`): as a
/// tooltip looks (`tooltip_body`), wrapping past `URL_TIP_WIDTH`.
pub fn url_tip(url: SharedString, cx: &App) -> impl IntoElement {
    let theme = theme::theme(cx);
    div()
        .max_w(px(URL_TIP_WIDTH))
        .px(px(8.))
        .py(px(4.))
        .rounded(px(6.))
        .bg(theme.text)
        .text_color(theme.background)
        .font_family(theme::SANS)
        .text_size(ui_px(12.))
        .line_height(ui_px(16.))
        .shadow_md()
        .child(url)
}
