//! Colors are given in OKLCH and drawn in Display P3, the window's color space (`main.rs`).
//!
//! OKLCH is perceptual: equal steps in lightness look equal, and changing the chroma or hue
//! keeps the lightness. See https://bottosson.github.io/posts/oklab/ and CSS Color 4.

use gpui::{Hsla, Rgba};

/// Lightness 0–1, chroma (0 is gray, reading tints stay under 0.04), hue in degrees.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Oklch {
    pub l: f32,
    pub c: f32,
    pub h: f32,
}

pub const fn oklch(l: f32, c: f32, h: f32) -> Oklch {
    Oklch { l, c, h }
}

impl Oklch {
    /// OKLab: lightness and the a/b axes.
    pub fn lab(self) -> [f32; 3] {
        let h = self.h.to_radians();
        [self.l, self.c * h.cos(), self.c * h.sin()]
    }

    /// Linear sRGB. Components outside 0–1 mean the color is outside sRGB.
    pub fn linear_srgb(self) -> [f32; 3] {
        linear_srgb(self.lab())
    }

    /// Gamma-encoded Display P3, clamped to its gamut.
    pub fn p3(self) -> [f32; 3] {
        p3(self.lab())
    }

    pub fn hsla(self) -> Hsla {
        let [r, g, b] = self.p3();
        Rgba { r, g, b, a: 1. }.into()
    }
}

impl From<Oklch> for Hsla {
    fn from(color: Oklch) -> Self {
        color.hsla()
    }
}

/// An OKLab color (lightness and the a/b axes: `Oklch::lab`) in linear sRGB.
fn linear_srgb([lightness, a, b]: [f32; 3]) -> [f32; 3] {
    let l = (lightness + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
    let m = (lightness - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
    let s = (lightness - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
    [
        4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s,
        -1.268_438 * l + 2.609_757_4 * m - 0.341_319_38 * s,
        -0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s,
    ]
}

/// An OKLab color in gamma-encoded Display P3, clamped to its gamut: for pixels mixed in OKLab
/// (a gradient), drawn as the window draws (`faces.rs`).
pub fn p3([lightness, a, b]: [f32; 3]) -> [f32; 3] {
    let [r, g, b] = linear_srgb([lightness, a, b]);
    [
        0.822_462_1 * r + 0.177_538 * g,
        0.033_194_1 * r + 0.966_805_8 * g,
        0.017_082_7 * r + 0.072_397_4 * g + 0.910_519_9 * b,
    ]
    .map(encode)
}

/// The sRGB transfer curve, which Display P3 shares.
fn encode(value: f32) -> f32 {
    let value = value.clamp(0., 1.);
    if value <= 0.003_130_8 {
        value * 12.92
    } else {
        1.055 * value.powf(1. / 2.4) - 0.055
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p3_bytes(color: Oklch) -> [u8; 3] {
        color.p3().map(|value| (value * 255.).round() as u8)
    }

    #[test]
    fn white_black_and_gray_are_neutral() {
        assert_eq!(p3_bytes(oklch(1., 0., 0.)), [255, 255, 255]);
        assert_eq!(p3_bytes(oklch(0., 0., 0.)), [0, 0, 0]);
        let [r, g, b] = p3_bytes(oklch(0.6, 0., 0.));
        assert!(r == g && g == b);
    }

    #[test]
    fn srgb_red_lands_inside_p3() {
        // CSS Color 4: sRGB red is oklch(0.628 0.2577 29.23), color(display-p3 0.9175 0.2003 0.1386).
        let p3 = oklch(0.627_955, 0.257_683, 29.233_9).p3();
        for (value, expected) in p3.iter().zip([0.9175, 0.2003, 0.1386]) {
            assert!((value - expected).abs() < 0.002, "{p3:?}");
        }
    }
}
