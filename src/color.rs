//! The core's colors (`waterway_core::color`) as gpui draws them: in Display P3's values, which is
//! what the window takes them for (`main.rs`).

use gpui::{Hsla, Rgba};
use waterway_core::color;

/// Lightness 0–1, chroma (0 is gray, reading tints stay under 0.04), hue in degrees.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Oklch(color::Oklch);

pub const fn oklch(l: f32, c: f32, h: f32) -> Oklch {
    Oklch(color::oklch(l, c, h))
}

impl Oklch {
    pub fn hsla(self) -> Hsla {
        let [r, g, b] = self.0.p3();
        Rgba { r, g, b, a: 1. }.into()
    }
}

impl From<Oklch> for Hsla {
    fn from(color: Oklch) -> Self {
        color.hsla()
    }
}
