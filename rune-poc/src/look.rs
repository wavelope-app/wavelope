//! How things look that the iPhone's theme (`ios/src/theme.rs`, shared) hasn't: the Mac's
//! colours for writing, its sizes, and the buttons and menus made of them (`src/ui.rs`).

use rune::{
    Color, Cursor, El, Icon, Shadow, TextStyle, Transition, Tx, col, el, icon, oklch, oklcha, row,
    text,
};

use crate::theme::{Theme, mix};

/// A message's text, and the sheet's margins (`src/email_view.rs`).
pub const BODY_SIZE: f32 = 20.;
pub const BODY_LINE: f32 = 31.;
pub const SHEET_PADDING: f32 = 44.;
pub const SHEET_WIDTH: f32 = 780.;

/// What writing adds to the shared colours.
#[derive(Clone, Copy, Debug)]
pub struct Ink {
    pub signature: Color,
    pub pill: Color,
    pub pill_text: Color,
    pub selection: Color,
    pub misspelling: Color,
    pub danger_background: Color,
    pub accent_text: Color,
}

impl Ink {
    pub fn get(dark: bool) -> Ink {
        if dark {
            Ink {
                signature: oklch(0.635, 0.010, 75.),
                pill: oklch(0.330, 0.050, 245.),
                pill_text: oklch(0.870, 0.060, 240.),
                selection: oklcha(0.720, 0.130, 240., 0.25),
                misspelling: oklch(0.716, 0.210, 21.),
                danger_background: oklch(0.300, 0.050, 25.),
                accent_text: oklch(0.210, 0.030, 250.),
            }
        } else {
            Ink {
                signature: oklch(0.590, 0.010, 78.),
                pill: oklch(0.935, 0.035, 245.),
                pill_text: oklch(0.430, 0.130, 255.),
                selection: oklcha(0.580, 0.160, 250., 0.2),
                misspelling: oklch(0.641, 0.229, 23.),
                danger_background: oklch(0.955, 0.025, 25.),
                accent_text: oklch(1., 0., 0.),
            }
        }
    }
}

pub fn alpha(color: Color, a: f32) -> Color {
    Color {
        a: color.a * a,
        ..color
    }
}

pub fn style(size: f32, weight: f32) -> TextStyle {
    TextStyle::new(size * 1.05, weight)
}

pub fn words(what: impl Into<String>, size: f32, weight: f32, color: Color) -> El {
    text(what.into()).font(style(size, weight)).color(color)
}

pub fn glyph(which: &'static Icon, size: f32, color: Color) -> El {
    icon(which, size).color(color).a11y_hidden()
}

pub fn hairline(t: &Theme) -> El {
    el().size(1., 18.).fill(t.border)
}

/// A round button with an icon alone; `on`, pressed in, in the pills' tint.
pub fn round_button(key: &'static str, which: &'static Icon, on: bool, t: &Theme, ink: &Ink) -> El {
    let button = row()
        .key(key)
        .h(34.)
        .min_w(34.)
        .radius(17.)
        .center()
        .focusable(false)
        .role("button")
        .cursor(Cursor::Pointer)
        .child(glyph(which, 18., if on { ink.pill_text } else { t.icon }));
    match on {
        true => button.fill(ink.pill),
        false => button.hover_fill(t.hover).press_fill(t.border),
    }
}

/// A button with words, raised off what it's on.
pub fn button(key: &'static str, fill: Color, hover: Color, t: &Theme) -> El {
    let button = row()
        .key(key)
        .h(34.)
        .px(14.)
        .gap(8.)
        .radius(17.)
        .center()
        .focusable(false)
        .role("button")
        .cursor(Cursor::Pointer)
        .fill(fill)
        .hover_fill(hover);
    t.pill_shadow(button)
}

pub fn primary_button(key: &'static str, says: &str, chord: &str, t: &Theme, ink: &Ink) -> El {
    button(key, t.accent, mix(t.accent, t.text, 0.12), t)
        .child(words(says, 15., 500., ink.accent_text))
        .child(words(chord, 12., 400., alpha(ink.accent_text, 0.75)))
        .label(says)
}

/// A menu's panel.
pub fn panel(t: &Theme) -> El {
    col()
        .padding(4.)
        .radius(9.)
        .fill(t.sheet)
        .border(1., t.border)
        .box_shadow(Shadow {
            x: 0.,
            y: 8.,
            blur: 24.,
            spread: -4.,
            color: alpha(t.shadow, 2.),
            inset: false,
        })
}

/// A row of a menu; `lit`, the keys are on it.
pub fn menu_row(key: impl Into<String>, lit: bool, t: &Theme) -> El {
    let row = row()
        .key(key.into())
        .min_h(31.)
        .px(9.)
        .gap(9.)
        .radius(6.)
        .items_center()
        .focusable(false)
        .role("menuitem")
        .hover_fill(t.quote_button);
    if lit { row.fill(t.quote_button) } else { row }
}

/// `panel` over everything, a press anywhere else closing it (`close`).
pub fn popover<S: 'static>(panel: El, close: impl Fn(&mut S, &mut Tx) + 'static) -> El {
    el().key("popover")
        .pin(Some(0.), Some(0.), Some(0.), Some(0.))
        .transition(Transition::none())
        .child(
            el().key("scrim")
                .pin(Some(0.), Some(0.), Some(0.), Some(0.))
                .preserve_focus_on_press(true)
                .focusable(false)
                .on_press(close),
        )
        .child(panel.transition(Transition::none()))
}
