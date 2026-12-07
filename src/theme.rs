//! Colors, fonts and the System / Light / Dark appearance setting.

use std::borrow::Cow;

use gpui::{
    App, AssetSource, Background, BoxShadow, ColorSpace, Div, Global, Hsla, Pixels, SharedString,
    Styled, Window, WindowAppearance, div, linear_color_stop, linear_gradient, point, prelude::*,
    px,
};

use crate::color::oklch;
use crate::store::Store;

/// The font for everything: Atkinson Hyperlegible Next, compiled in (`fonts.rs`).
pub const SANS: &str = crate::fonts::FAMILY;
/// For e-mail addresses, wherever they show (and code in a message being written): the
/// system's monospaced font, SF Mono.
pub const MONO: &str = ".AppleSystemUIFontMonospaced";

/// How big the interface is against the sizes the code gives it: everything but a message's
/// text, which has a size of its own (`email_view::BODY_SIZE`). Its type, its line heights and
/// what holds a line (a button, a tab's pill, a keycap) grow with it; the room around them
/// stays. 105%, picked with the font in `references/message-fonts.html`.
pub const UI_SCALE: f32 = 1.05;

/// `size` in the interface (`UI_SCALE`), in pixels: a text size, a line height, the height of
/// what holds a line.
pub fn ui_px(size: f32) -> Pixels {
    px(size * UI_SCALE)
}

/// A window's rem, the text size where nothing sets one (gpui's is 16 px), in the interface's
/// scale. Set as the window opens.
pub fn scale_window(window: &mut Window) {
    window.set_rem_size(ui_px(16.));
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeMode {
    System,
    Light,
    Dark,
}

impl ThemeMode {
    pub const ALL: [ThemeMode; 3] = [ThemeMode::System, ThemeMode::Light, ThemeMode::Dark];

    pub fn label(self) -> &'static str {
        match self {
            ThemeMode::System => "System",
            ThemeMode::Light => "Light",
            ThemeMode::Dark => "Dark",
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            ThemeMode::System => "system",
            ThemeMode::Light => "light",
            ThemeMode::Dark => "dark",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            ThemeMode::System => "icons/contrast.svg",
            ThemeMode::Light => "icons/sun.svg",
            ThemeMode::Dark => "icons/moon.svg",
        }
    }

    fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|mode| mode.code() == code)
    }
}

/// Every color is OKLCH (lightness, chroma, hue; see `color.rs`), drawn in Display P3. The blues
/// come from the app icon: a deep ocean blue for the toolbar, a brighter one for the accent.
#[derive(Clone, Debug)]
pub struct Theme {
    pub mode: ThemeMode,
    pub background: Hsla,
    /// Menus, popovers, cards.
    pub surface: Hsla,
    /// The sheet of paper a message is on.
    pub sheet: Hsla,
    /// The sheet's shadow: its darkest layer, the others fainter.
    pub sheet_shadow: Hsla,
    pub text: Hsla,
    /// A section's heading (the inbox's New, a date in the archive, a part of the settings):
    /// a little grayer than the text, so the sheets under it come first.
    pub heading: Hsla,
    pub secondary_text: Hsla,
    pub placeholder: Hsla,
    pub disabled: Hsla,
    pub icon: Hsla,
    pub separator: Hsla,
    pub border: Hsla,
    pub hover: Hsla,
    /// The selected row in a list.
    pub selected_row: Hsla,
    pub accent: Hsla,
    /// Text on an accent background.
    pub accent_text: Hsla,
    pub selection: Hsla,
    pub misspelling: Hsla,
    /// A sender who isn't approved yet: their badge and section, the band over their mail.
    pub new_sender: Hsla,
    pub new_sender_background: Hsla,
    /// The circle a picture of who wrote a message is a placeholder on (`margin.rs`).
    pub picture: Hsla,
    /// An unread message's folded corner (`fold.rs`): its lining, light at the fold and deep at
    /// the corner's tip, and the shadow the corner casts on the sheet (and how dark it gets
    /// standing up, as it turns over).
    pub fold_lining_light: Hsla,
    pub fold_lining: Hsla,
    pub fold_shadow: Hsla,
    /// Spam, and anything else that warns.
    pub danger: Hsla,
    pub danger_background: Hsla,
    /// Something done well: a message marked read after it's been open a while.
    pub success: Hsla,
    /// The frame around the page (the toolbar, and down the window's sides): a gradient from
    /// lagoon cyan at the top to deep sea blue at the bottom (`frame`).
    pub frame_top: Hsla,
    pub frame_bottom: Hsla,
    /// The frame's blue as one color, where text or a badge takes it: its deep end.
    pub toolbar: Hsla,
    /// Icons, labels, typed text and the caret on the toolbar.
    pub toolbar_text: Hsla,
    pub toolbar_placeholder: Hsla,
    /// The search field's fill.
    pub toolbar_field: Hsla,
    /// A toolbar button under the mouse.
    pub toolbar_hover: Hsla,
    /// The open tab's pill, and its name on it: light on the frame's blue, or dark in the dark.
    pub tab_pill: Hsla,
    pub tab_pill_text: Hsla,
    /// Powering through: the strip at the bottom of the window, of yellow glass that what's
    /// under it shows through (lighter at its top: `power_strip`), its bright top edge, and
    /// what's on it.
    pub power_strip_top: Hsla,
    pub power_strip_bottom: Hsla,
    pub power_strip_edge: Hsla,
    pub power_strip_text: Hsla,
    pub power_strip_icon: Hsla,
    /// An image in a message's text (`text_field.rs`): the chip around its icon and alt text,
    /// and the icon, a little picture: sky, sun and a green hill.
    pub image_chip: Hsla,
    pub image_sky: Hsla,
    pub image_sun: Hsla,
    pub image_hill: Hsla,
}

impl Global for Theme {}

impl Theme {
    fn light(mode: ThemeMode) -> Self {
        Self {
            mode,
            background: oklch(0.984, 0.005, 240.).into(),
            surface: oklch(0.996, 0.003, 240.).into(),
            sheet: oklch(1., 0., 0.).into(),
            sheet_shadow: oklch(0.300, 0.050, 255.).hsla().alpha(0.10),
            text: oklch(0.250, 0.020, 255.).into(),
            heading: oklch(0.440, 0.020, 252.).into(),
            secondary_text: oklch(0.520, 0.020, 250.).into(),
            placeholder: oklch(0.700, 0.015, 245.).into(),
            disabled: oklch(0.760, 0.012, 245.).into(),
            icon: oklch(0.560, 0.022, 250.).into(),
            separator: oklch(0.925, 0.008, 240.).into(),
            border: oklch(0.880, 0.010, 240.).into(),
            hover: oklch(0.950, 0.010, 240.).into(),
            selected_row: oklch(0.935, 0.030, 240.).into(),
            accent: oklch(0.580, 0.160, 250.).into(),
            accent_text: oklch(1., 0., 0.).into(),
            selection: oklch(0.580, 0.160, 250.).hsla().alpha(0.2),
            misspelling: oklch(0.641, 0.229, 23.).into(),
            new_sender: oklch(0.560, 0.130, 65.).into(),
            new_sender_background: oklch(0.950, 0.050, 85.).into(),
            picture: oklch(0.925, 0.010, 245.).into(),
            fold_lining_light: oklch(0.780, 0.100, 240.).into(),
            fold_lining: oklch(0.580, 0.160, 250.).into(),
            fold_shadow: oklch(0.300, 0.050, 255.).hsla().alpha(0.30),
            danger: oklch(0.560, 0.190, 25.).into(),
            danger_background: oklch(0.955, 0.025, 25.).into(),
            success: oklch(0.560, 0.140, 150.).into(),
            frame_top: oklch(0.620, 0.120, 225.).into(),
            frame_bottom: oklch(0.420, 0.140, 258.).into(),
            toolbar: oklch(0.420, 0.140, 258.).into(),
            toolbar_text: oklch(0.970, 0.020, 230.).into(),
            toolbar_placeholder: oklch(0.970, 0.020, 230.).hsla().alpha(0.62),
            toolbar_field: oklch(1., 0., 0.).hsla().alpha(0.15),
            toolbar_hover: oklch(1., 0., 0.).hsla().alpha(0.14),
            tab_pill: oklch(0.970, 0.020, 230.).into(),
            tab_pill_text: oklch(0.420, 0.140, 258.).into(),
            power_strip_top: oklch(0.970, 0.110, 102.).hsla().alpha(0.60),
            power_strip_bottom: oklch(0.920, 0.160, 96.).hsla().alpha(0.80),
            power_strip_edge: oklch(1., 0.020, 100.).hsla().alpha(0.85),
            power_strip_text: oklch(0.360, 0.070, 75.).into(),
            power_strip_icon: oklch(0.560, 0.150, 68.).into(),
            image_chip: oklch(0.955, 0.012, 240.).into(),
            image_sky: oklch(0.800, 0.095, 228.).into(),
            image_sun: oklch(0.880, 0.165, 92.).into(),
            image_hill: oklch(0.640, 0.165, 148.).into(),
        }
    }

    /// "Warm graphite" (`references/dark.html`): a neutral grey with a trace of warmth in place
    /// of the blue-grey, the blue left to the frame.
    fn dark(mode: ThemeMode) -> Self {
        Self {
            mode,
            background: oklch(0.215, 0.005, 70.).into(),
            surface: oklch(0.265, 0.006, 70.).into(),
            sheet: oklch(0.250, 0.006, 70.).into(),
            sheet_shadow: oklch(0., 0., 0.).hsla().alpha(0.45),
            text: oklch(0.880, 0.010, 85.).into(),
            heading: oklch(0.770, 0.010, 80.).into(),
            secondary_text: oklch(0.705, 0.011, 75.).into(),
            placeholder: oklch(0.530, 0.009, 75.).into(),
            disabled: oklch(0.460, 0.008, 75.).into(),
            icon: oklch(0.680, 0.010, 75.).into(),
            separator: oklch(0.295, 0.006, 70.).into(),
            border: oklch(0.355, 0.007, 70.).into(),
            hover: oklch(0.265, 0.006, 70.).into(),
            selected_row: oklch(0.310, 0.025, 245.).into(),
            accent: oklch(0.720, 0.130, 240.).into(),
            accent_text: oklch(0.210, 0.030, 250.).into(),
            selection: oklch(0.720, 0.130, 240.).hsla().alpha(0.25),
            misspelling: oklch(0.716, 0.210, 21.).into(),
            new_sender: oklch(0.800, 0.125, 80.).into(),
            new_sender_background: oklch(0.310, 0.050, 75.).into(),
            picture: oklch(0.320, 0.007, 70.).into(),
            fold_lining_light: oklch(0.800, 0.090, 235.).into(),
            fold_lining: oklch(0.620, 0.130, 245.).into(),
            fold_shadow: oklch(0., 0., 0.).hsla().alpha(0.50),
            danger: oklch(0.720, 0.165, 25.).into(),
            danger_background: oklch(0.300, 0.050, 25.).into(),
            success: oklch(0.780, 0.135, 155.).into(),
            frame_top: oklch(0.420, 0.070, 225.).into(),
            frame_bottom: oklch(0.290, 0.080, 258.).into(),
            toolbar: oklch(0.290, 0.080, 258.).into(),
            toolbar_text: oklch(0.910, 0.018, 230.).into(),
            toolbar_placeholder: oklch(0.910, 0.018, 230.).hsla().alpha(0.55),
            toolbar_field: oklch(1., 0., 0.).hsla().alpha(0.10),
            toolbar_hover: oklch(1., 0., 0.).hsla().alpha(0.10),
            // Nearly the page's own dark: the open tab is a window onto it.
            tab_pill: oklch(0.225, 0.009, 70.).into(),
            tab_pill_text: oklch(0.910, 0.018, 230.).into(),
            power_strip_top: oklch(0.560, 0.110, 98.).hsla().alpha(0.55),
            power_strip_bottom: oklch(0.440, 0.095, 90.).hsla().alpha(0.75),
            power_strip_edge: oklch(0.950, 0.120, 100.).hsla().alpha(0.30),
            power_strip_text: oklch(0.960, 0.050, 100.).into(),
            power_strip_icon: oklch(0.890, 0.160, 96.).into(),
            image_chip: oklch(0.300, 0.008, 70.).into(),
            image_sky: oklch(0.620, 0.100, 232.).into(),
            image_sun: oklch(0.860, 0.150, 92.).into(),
            image_hill: oklch(0.600, 0.140, 150.).into(),
        }
    }

    fn resolve(mode: ThemeMode, appearance: WindowAppearance) -> Self {
        let dark = match mode {
            ThemeMode::System => matches!(
                appearance,
                WindowAppearance::Dark | WindowAppearance::VibrantDark
            ),
            ThemeMode::Light => false,
            ThemeMode::Dark => true,
        };
        if dark {
            Self::dark(mode)
        } else {
            Self::light(mode)
        }
    }
}

pub fn theme(cx: &App) -> &Theme {
    cx.global::<Theme>()
}

/// Reads the saved mode and sets the theme before the first window opens.
pub fn init(cx: &mut App) {
    let mode = cx
        .global::<Store>()
        .setting("theme")
        .ok()
        .flatten()
        .and_then(|code| ThemeMode::from_code(&code))
        .unwrap_or(ThemeMode::System);
    cx.set_window_appearance(native_appearance(mode));
    let theme = Theme::resolve(mode, cx.window_appearance());
    cx.set_global(theme);
}

/// Switches the mode, remembers it, and makes the native window chrome follow along.
pub fn set_mode(mode: ThemeMode, window: &mut Window, cx: &mut App) {
    cx.global::<Store>().set_setting("theme", mode.code());
    cx.set_window_appearance(native_appearance(mode));
    let theme = Theme::resolve(mode, window.appearance());
    cx.set_global(theme);
    cx.refresh_windows();
}

/// Called when the window's appearance changes (the system switched, or an override applied).
pub fn appearance_changed(window: &mut Window, cx: &mut App) {
    let mode = theme(cx).mode;
    let theme = Theme::resolve(mode, window.appearance());
    cx.set_global(theme);
    window.refresh();
}

fn native_appearance(mode: ThemeMode) -> Option<WindowAppearance> {
    match mode {
        ThemeMode::System => None,
        ThemeMode::Light => Some(WindowAppearance::Light),
        ThemeMode::Dark => Some(WindowAppearance::Dark),
    }
}

/// The frame's background, for a window's outermost element: "Lagoon to sea", top to bottom,
/// blended in Oklab (`references/frame.html`).
pub fn frame(theme: &Theme) -> Background {
    linear_gradient(
        180.,
        linear_color_stop(theme.frame_top, 0.),
        linear_color_stop(theme.frame_bottom, 1.),
    )
    .color_space(ColorSpace::Oklab)
}

/// The power through strip's glass: lighter at its top, like light on it.
pub fn power_strip(theme: &Theme) -> Background {
    linear_gradient(
        180.,
        linear_color_stop(theme.power_strip_top, 0.),
        linear_color_stop(theme.power_strip_bottom, 1.),
    )
    .color_space(ColorSpace::Oklab)
}

/// Under the strip's bright edge, a fine darker line; above it, a soft shadow on the page.
pub fn power_strip_shadow(theme: &Theme) -> Vec<BoxShadow> {
    [(0.35, -1., 0.), (0.30, -4., 18.)]
        .into_iter()
        .map(|(alpha, y, blur)| BoxShadow {
            color: theme.sheet_shadow.opacity(alpha),
            offset: point(px(0.), px(y)),
            blur_radius: px(blur),
            spread_radius: px(0.),
            inset: false,
        })
        .collect()
}

/// A sheet of paper's shadow: a hairline at its edge, a close soft shadow, and a wide faint
/// one below, as if it lay a little above the page.
pub fn sheet_shadow(theme: &Theme) -> Vec<BoxShadow> {
    shadow(theme, &SHEET_SHADOW)
}

/// A shadow's layers: how dark (of `Theme::sheet_shadow`), how far down, blur and spread.
type ShadowLayers = [(f32, f32, f32, f32); 4];

const SHEET_SHADOW: ShadowLayers = [
    (0.55, 0., 0., 0.5),
    (0.6, 1., 3., 0.),
    (0.5, 8., 24., -4.),
    (0.35, 24., 48., -12.),
];
/// A message's sheet in a list, lying with the others: the hairline and a close shadow.
const CARD_SHADOW: ShadowLayers = [
    (0.55, 0., 0., 0.5),
    (0.6, 1., 3., 0.),
    (0.4, 3., 8., -2.),
    (0., 24., 48., -12.),
];
/// The selected one, lifted: higher than a message open lies.
const LIFTED_CARD_SHADOW: ShadowLayers = [
    (0.55, 0., 0., 0.5),
    (0.6, 1., 3., 0.),
    (0.8, 10., 28., -4.),
    (0.55, 26., 56., -12.),
];

/// A list's sheet's shadow has two parts: the near layers (the hairline and a close shadow), the
/// same lying or lifted, and the far ones, which lifting it changes.
const NEAR: usize = 2;

/// A message's sheet in a list, lying with the others (`lift` 0), lifted (1, the selected one) or
/// on its way between: the shadow drawn with it, under the sheet after it. Its far layers fade as
/// it rises, for the ones it casts on the sheets around it (`cast_card_shadow`).
pub fn card_shadow(theme: &Theme, lift: f32) -> Vec<BoxShadow> {
    let mut layers = CARD_SHADOW;
    for layer in &mut layers[NEAR..] {
        layer.0 *= 1. - lift;
    }
    shadow(theme, &layers)
}

/// The shadow a raised sheet in a list casts on the sheets around it (`ui::cast_shadow`): its far
/// layers, from none lying with the others (`lift` 0) to a lifted sheet's (1). With what
/// `card_shadow` draws with it, it's the lifted sheet's shadow at the top, and the others' when
/// it's down.
pub fn cast_card_shadow(theme: &Theme, lift: f32) -> Vec<BoxShadow> {
    let mut layers = between(CARD_SHADOW, LIFTED_CARD_SHADOW, lift);
    for (layer, lifted) in layers.iter_mut().zip(LIFTED_CARD_SHADOW).skip(NEAR) {
        layer.0 = lifted.0 * lift;
    }
    shadow(theme, &layers[NEAR..])
}

/// A message's sheet in a thread: the current one (`lift` 1) lies as a message on its own does,
/// the others (0) as low as a list's.
pub fn thread_shadow(theme: &Theme, lift: f32) -> Vec<BoxShadow> {
    shadow(theme, &between(CARD_SHADOW, SHEET_SHADOW, lift))
}

/// Layers `t` of the way from `from` to `to`.
fn between(from: ShadowLayers, to: ShadowLayers, t: f32) -> ShadowLayers {
    let lerp = |a: f32, b: f32| a + (b - a) * t;
    let mut layers = from;
    for (layer, to) in layers.iter_mut().zip(to) {
        *layer = (
            lerp(layer.0, to.0),
            lerp(layer.1, to.1),
            lerp(layer.2, to.2),
            lerp(layer.3, to.3),
        );
    }
    layers
}

fn shadow(theme: &Theme, layers: &[(f32, f32, f32, f32)]) -> Vec<BoxShadow> {
    layers
        .iter()
        .map(|&(alpha, y, blur, spread)| BoxShadow {
            color: theme.sheet_shadow.opacity(alpha),
            offset: point(px(0.), px(y)),
            blur_radius: px(blur),
            spread_radius: px(spread),
            inset: false,
        })
        .collect()
}

/// Rounded panel with a shadow, used for menus.
pub fn menu_panel(cx: &App) -> Div {
    let theme = theme(cx);
    div()
        .occlude()
        .flex()
        .flex_col()
        .p_1()
        .bg(theme.surface)
        .rounded(px(9.))
        .border_1()
        .border_color(theme.border)
        .shadow_lg()
        .font_family(SANS)
        .text_size(ui_px(14.))
        .line_height(ui_px(20.))
        .text_color(theme.text)
}

/// SVG icons compiled into the binary (Lucide, ISC license).
pub struct Assets;

macro_rules! icons {
    ($($name:literal),* $(,)?) => {
        fn icon_bytes(path: &str) -> Option<&'static [u8]> {
            match path {
                $(concat!("icons/", $name, ".svg") => {
                    Some(include_bytes!(concat!("../assets/icons/", $name, ".svg")))
                })*
                _ => None,
            }
        }
    };
}

icons!(
    "ban",
    "check",
    "chevron-down",
    "chevron-left",
    "circle-help",
    "contrast",
    "ellipsis-vertical",
    "file",
    "image-off",
    "mail",
    "moon",
    "paperclip",
    "search",
    "send",
    "settings",
    "spell-check",
    "square-pen",
    "sun",
    "trash-2",
    "user-round",
    "user-round-search",
    "x",
    "zap",
);

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        Ok(icon_bytes(path).map(Cow::Borrowed))
    }

    fn list(&self, _path: &str) -> gpui::Result<Vec<SharedString>> {
        Ok(Vec::new())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cards_shadow_and_the_one_it_casts_make_the_lifted_one() {
        let theme = Theme::light(ThemeMode::Light);
        // The near layers are the same lying or lifted: only the far ones are cast.
        assert_eq!(CARD_SHADOW[..NEAR], LIFTED_CARD_SHADOW[..NEAR]);
        // Lying with the others, it casts nothing, and its shadow is what it always was.
        assert_eq!(card_shadow(&theme, 0.), shadow(&theme, &CARD_SHADOW));
        assert!(
            cast_card_shadow(&theme, 0.)
                .iter()
                .all(|layer| layer.color.a == 0.)
        );
        // Lifted, the two together are the lifted shadow.
        let lifted = [card_shadow(&theme, 1.), cast_card_shadow(&theme, 1.)];
        assert_eq!(
            lifted[0][..NEAR],
            shadow(&theme, &LIFTED_CARD_SHADOW)[..NEAR]
        );
        assert!(lifted[0][NEAR..].iter().all(|layer| layer.color.a == 0.));
        assert_eq!(lifted[1], shadow(&theme, &LIFTED_CARD_SHADOW)[NEAR..]);
    }
}
