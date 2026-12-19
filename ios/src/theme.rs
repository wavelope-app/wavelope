//! The colours, as the Mac's `theme.rs` has them (Linen in the light, Warm graphite in the dark),
//! in oklch, and the shadows built from them. `references/ios-poc.html` lists them.

use rune::{Color, El, Shadow, oklch, oklcha};

#[derive(Clone, Copy, Debug)]
pub struct Theme {
    pub background: Color,
    pub sheet: Color,
    pub shadow: Color,
    pub text: Color,
    pub heading: Color,
    pub secondary: Color,
    pub placeholder: Color,
    pub icon: Color,
    pub separator: Color,
    pub border: Color,
    pub hover: Color,
    pub accent: Color,
    pub pill_line: Color,
    pub quote_button: Color,
    pub link: Color,
    pub link_line: Color,
    pub new_sender: Color,
    pub new_sender_bg: Color,
    pub new_sender_border: Color,
    pub new_sender_glow: Color,
    pub fold_light: Color,
    pub fold: Color,
    pub fold_shadow: Color,
    pub danger: Color,
    pub success: Color,
    pub toolbar_text: Color,
    pub tab_pill: Color,
    pub drawer_field: Color,
    pub st_front: Color,
    pub st_text: Color,
    pub st_stroke: Color,
    pub gb_front: Color,
    pub gb_text: Color,
    pub gb_stroke: Color,
    pub gray_front: Color,
    pub gray_text: Color,
    pub gray_stroke: Color,
    pub check: Color,
}

impl Theme {
    pub fn get(dark: bool) -> Theme {
        if dark {
            Theme::graphite()
        } else {
            Theme::linen()
        }
    }

    fn linen() -> Theme {
        Theme {
            background: oklch(0.973, 0.008, 88.0),
            sheet: oklch(0.996, 0.002, 88.0),
            shadow: oklcha(0.300, 0.040, 88.0, 0.11),
            text: oklch(0.250, 0.011, 78.0),
            heading: oklch(0.440, 0.011, 78.0),
            secondary: oklch(0.520, 0.011, 78.0),
            placeholder: oklch(0.700, 0.009, 78.0),
            icon: oklch(0.560, 0.012, 78.0),
            separator: oklch(0.923, 0.012, 88.0),
            border: oklch(0.875, 0.014, 88.0),
            hover: oklch(0.945, 0.012, 88.0),
            accent: oklch(0.580, 0.160, 250.0),
            pill_line: oklch(0.800, 0.070, 245.0),
            quote_button: oklch(0.962, 0.019, 245.0),
            link: oklch(0.455, 0.155, 264.0),
            link_line: oklcha(0.455, 0.155, 264.0, 0.45),
            new_sender: oklch(0.540, 0.200, 305.0),
            new_sender_bg: oklch(0.955, 0.035, 305.0),
            new_sender_border: oklch(0.760, 0.120, 305.0),
            new_sender_glow: oklcha(0.620, 0.230, 305.0, 0.55),
            fold_light: oklch(0.780, 0.100, 240.0),
            fold: oklch(0.580, 0.160, 250.0),
            fold_shadow: oklcha(0.300, 0.040, 88.0, 0.30),
            danger: oklch(0.560, 0.190, 25.0),
            success: oklch(0.560, 0.140, 150.0),
            toolbar_text: oklch(0.440, 0.011, 78.0),
            tab_pill: oklch(0.996, 0.002, 88.0),
            drawer_field: oklch(0.982, 0.006, 88.0),
            st_front: oklch(0.880, 0.155, 93.0),
            st_text: oklch(0.360, 0.080, 75.0),
            st_stroke: oklch(0.840, 0.165, 88.0),
            gb_front: oklch(0.635, 0.195, 27.0),
            gb_text: oklch(0.990, 0.010, 25.0),
            gb_stroke: oklch(0.635, 0.195, 27.0),
            gray_front: oklch(0.790, 0.010, 78.0),
            gray_text: oklch(0.280, 0.012, 78.0),
            gray_stroke: oklch(0.740, 0.012, 78.0),
            check: oklch(0.600, 0.170, 142.0),
        }
    }

    fn graphite() -> Theme {
        Theme {
            background: oklch(0.215, 0.005, 70.0),
            sheet: oklch(0.250, 0.006, 70.0),
            shadow: oklcha(0.0, 0.0, 0.0, 0.45),
            text: oklch(0.880, 0.010, 85.0),
            heading: oklch(0.770, 0.010, 80.0),
            secondary: oklch(0.705, 0.011, 75.0),
            placeholder: oklch(0.530, 0.009, 75.0),
            icon: oklch(0.680, 0.010, 75.0),
            separator: oklch(0.295, 0.006, 70.0),
            border: oklch(0.355, 0.007, 70.0),
            hover: oklch(0.265, 0.006, 70.0),
            accent: oklch(0.720, 0.130, 240.0),
            pill_line: oklch(0.470, 0.075, 245.0),
            quote_button: oklch(0.294, 0.026, 245.0),
            link: oklch(0.800, 0.090, 262.0),
            link_line: oklcha(0.800, 0.090, 262.0, 0.45),
            new_sender: oklch(0.740, 0.150, 305.0),
            new_sender_bg: oklch(0.300, 0.060, 305.0),
            new_sender_border: oklch(0.440, 0.110, 305.0),
            new_sender_glow: oklcha(0.680, 0.200, 305.0, 0.60),
            fold_light: oklch(0.800, 0.090, 235.0),
            fold: oklch(0.620, 0.130, 245.0),
            fold_shadow: oklcha(0.0, 0.0, 0.0, 0.50),
            danger: oklch(0.720, 0.165, 25.0),
            success: oklch(0.780, 0.135, 155.0),
            toolbar_text: oklch(0.770, 0.010, 80.0),
            tab_pill: oklch(0.290, 0.008, 70.0),
            drawer_field: oklch(0.229, 0.005, 70.0),
            st_front: oklch(0.760, 0.125, 90.0),
            st_text: oklch(0.240, 0.045, 80.0),
            st_stroke: oklch(0.740, 0.120, 90.0),
            gb_front: oklch(0.580, 0.140, 27.0),
            gb_text: oklch(0.950, 0.012, 25.0),
            gb_stroke: oklch(0.600, 0.145, 27.0),
            gray_front: oklch(0.500, 0.009, 70.0),
            gray_text: oklch(0.940, 0.005, 70.0),
            gray_stroke: oklch(0.540, 0.009, 70.0),
            check: oklch(0.760, 0.150, 142.0),
        }
    }

    /// `shadow` at `k` of its alpha.
    fn shade(&self, k: f32) -> Color {
        Color {
            a: self.shadow.a * k,
            ..self.shadow
        }
    }

    fn layers(&self, el: El, layers: &[(f32, f32, f32, f32)], k: f32) -> El {
        layers.iter().fold(el, |el, &(dark, y, blur, spread)| {
            el.box_shadow(Shadow {
                x: 0.0,
                y,
                blur,
                spread,
                color: self.shade(dark * k),
                inset: false,
            })
        })
    }

    /// A message's sheet, the undo pill, the drawer something's dragged to.
    pub fn sheet_shadow(&self, el: El) -> El {
        self.layers(el, &SHEET, 1.0)
    }

    /// A row of a list.
    pub fn card_shadow(&self, el: El) -> El {
        self.layers(el, &CARD, 1.0)
    }

    /// The open drawer, a button on a band.
    pub fn pill_shadow(&self, el: El) -> El {
        self.layers(el, &CARD[..2], 1.0)
    }

    /// The drawers that aren't open: ghosts of the open one.
    pub fn ghost_shadow(&self, el: El) -> El {
        self.layers(el, &CARD[..2], 0.4)
    }

    /// A drawer's colours: its line, under a dragged row, its count.
    pub fn drawer(&self, color: DrawerColor) -> (Color, Color, Color) {
        match color {
            DrawerColor::Gray => (self.gray_front, self.gray_text, self.gray_stroke),
            DrawerColor::Yellow => (self.st_front, self.st_text, self.st_stroke),
            DrawerColor::Red => (self.gb_front, self.gb_text, self.gb_stroke),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DrawerColor {
    Gray,
    Yellow,
    Red,
}

/// Shadows' layers (theme.rs): how dark (of `shadow`), how far down, blur, spread.
const SHEET: [(f32, f32, f32, f32); 4] = [
    (0.55, 0.0, 0.0, 0.5),
    (0.6, 1.0, 3.0, 0.0),
    (0.5, 8.0, 24.0, -4.0),
    (0.35, 24.0, 48.0, -12.0),
];
const CARD: [(f32, f32, f32, f32); 3] = [
    (0.55, 0.0, 0.0, 0.5),
    (0.6, 1.0, 3.0, 0.0),
    (0.4, 3.0, 8.0, -2.0),
];

/// `c` mixed into `d` by `t` (0: `c`), in oklab, as CSS's `color-mix(in oklab, …)`.
pub fn mix(c: Color, d: Color, t: f32) -> Color {
    let (a, b) = (c.to_oklab(), d.to_oklab());
    Color::from_oklab(std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t))
}
