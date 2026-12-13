//! A contact's picture until they have one of their own: a head and shoulders on a color, as the
//! stand-in pictures of `references/address-pills.html` and `recipients.html` are drawn (the
//! operator's pick). The colors are each contact's own: the background's hue (a gradient from
//! light at the top left to deeper at the bottom right) and the shoulders' (dark, a hue well away
//! from the background's), the head always the same cream.
//!
//! The two hues are kept with the contact (`contacts.face_background`, `face_shirt`), unique
//! together (an index says so), picked as the contact is added (`Store::give_face`) from a
//! sequence that spreads them out, so contacts added one after another differ most: the
//! background's hue goes round by the golden angle (every stretch of it is evenly spread), the
//! shoulders' by another step that never lines up with it (R2's second, from the plastic number).
//! Whole degrees: 360 backgrounds and 181 shoulders for each, 65,160 combinations. No gpui: unit
//! tested.

use std::io::Cursor;

use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};

use crate::color::{self, Oklch, oklch};

/// How many pixels across a face is drawn: twice the biggest it's shown (the editor's, 96 points),
/// for a Retina screen.
pub const SIDE: u32 = 192;

/// The shoulders' hue, from the background's: at least this far round the wheel either way.
const SHIRT_FROM: u16 = 90;
/// How many hues the shoulders can take for each background: from `SHIRT_FROM` to 270° round.
const SHIRTS: u16 = 181;

/// The steps round, of a turn: the golden ratio's inverse (the background), and the plastic
/// number's inverse square (the shoulders: R2's second step).
const STEPS: (f64, f64) = (0.618_033_988_749_894_8, 0.569_840_290_998_053_2);

/// The head, the same for everyone: a warm cream.
pub const HEAD: Oklch = oklch(0.90, 0.035, 60.);

/// A contact's colors: two hues, in degrees.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Face {
    /// The background's, at its top left (its bottom right is 35° on).
    pub background: u16,
    /// The shoulders'.
    pub shirt: u16,
}

impl Face {
    /// The `n`th face of the sequence.
    pub fn nth(n: u64) -> Face {
        let at = |step: f64| (0.5 + n as f64 * step).fract();
        let background = ((at(STEPS.0) * 360.) as u16).min(359);
        let offset = ((at(STEPS.1) * SHIRTS as f64) as u16).min(SHIRTS - 1);
        Face {
            background,
            shirt: (background + SHIRT_FROM + offset) % 360,
        }
    }

    /// The `attempt`th face to try for the contact with id `id`, while those before are taken:
    /// theirs in the sequence first (`id`), then further on, a long way each time.
    pub fn candidate(id: i64, attempt: u64) -> Face {
        Face::nth((id.max(0) as u64).wrapping_add(attempt.wrapping_mul(104_729)))
    }

    /// The background's two colors: the top left's, light, and the bottom right's, deeper.
    fn gradient(self) -> (Oklch, Oklch) {
        let hue = f32::from(self.background);
        (oklch(0.80, 0.08, hue), oklch(0.56, 0.11, hue + 35.))
    }

    fn shirt_color(self) -> Oklch {
        oklch(0.42, 0.06, f32::from(self.shirt))
    }

    /// The face, `side` pixels across (a square: it's drawn in a circle), in Display P3's
    /// values, as the window draws.
    pub fn draw(self, side: u32) -> RgbaImage {
        let (top, bottom) = self.gradient();
        let (top, bottom) = (top.lab(), bottom.lab());
        let shirt = self.shirt_color().lab();
        let head = HEAD.lab();
        let size = side as f32;
        // The background's gradient runs at 160°, as CSS has it (0° up, clockwise): down and a
        // little to the right, over the length that puts its ends at the corners.
        let (sin, cos) = 160f32.to_radians().sin_cos();
        let (dx, dy) = (sin, -cos);
        let length = sin.abs() + cos.abs();
        RgbaImage::from_fn(side, side, |x, y| {
            let (u, v) = ((x as f32 + 0.5) / size, (y as f32 + 0.5) / size);
            let t = (((u - 0.5) * dx + (v - 0.5) * dy) / length + 0.5).clamp(0., 1.);
            let mut lab = mix(top, bottom, t);
            // The shoulders: the top of an ellipse whose middle is the bottom edge's.
            let (rx, ry) = (0.46, 0.40);
            let reach = (((u - 0.5) / rx).powi(2) + ((v - 1.) / ry).powi(2)).sqrt();
            lab = mix(lab, shirt, coverage((0.99 - reach) * ry * size));
            // The head: a circle over them.
            let (hx, hy, radius) = (0.5, 0.39, 0.17);
            let away = ((u - hx).powi(2) + (v - hy).powi(2)).sqrt();
            lab = mix(lab, head, coverage((radius - away) * size));
            let [r, g, b] = color::p3(lab).map(|value| (value * 255.).round() as u8);
            Rgba([r, g, b, 255])
        })
    }

    /// The face as `draw` has it, a PNG.
    pub fn png(self, side: u32) -> Vec<u8> {
        let mut png = Vec::new();
        DynamicImage::ImageRgba8(self.draw(side))
            .write_to(&mut Cursor::new(&mut png), ImageFormat::Png)
            .expect("a PNG in memory");
        png
    }
}

/// How much of a pixel a shape covers, from how far inside its edge the pixel's middle is (in
/// pixels; outside, less than 0): a pixel's width of soft edge.
fn coverage(inside: f32) -> f32 {
    (inside + 0.5).clamp(0., 1.)
}

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t)
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    fn away(a: u16, b: u16) -> u16 {
        let d = a.abs_diff(b) % 360;
        d.min(360 - d)
    }

    #[test]
    fn the_sequence_has_thousands_of_faces_the_shoulders_well_away_from_the_background() {
        let mut seen = HashSet::new();
        for n in 0..5000 {
            let face = Face::nth(n);
            assert!(face.background < 360 && face.shirt < 360, "{face:?}");
            assert!(away(face.background, face.shirt) >= SHIRT_FROM, "{face:?}");
            seen.insert(face);
        }
        // Whole degrees: a few land on one another, and the store tries the next.
        assert!(seen.len() > 4900, "{} of 5000 unique", seen.len());
    }

    #[test]
    fn faces_one_after_another_differ() {
        // The first twelve contacts' backgrounds: none within 10° of another.
        let hues: Vec<u16> = (1..=12).map(|n| Face::nth(n).background).collect();
        for (i, a) in hues.iter().enumerate() {
            for b in &hues[i + 1..] {
                assert!(away(*a, *b) >= 10, "{hues:?}");
            }
        }
        // And the next candidate for a contact is somewhere else again.
        assert_ne!(Face::candidate(7, 0), Face::candidate(7, 1));
        assert_eq!(Face::candidate(7, 0), Face::nth(7));
    }

    #[test]
    fn a_face_is_a_head_and_shoulders_on_its_gradient() {
        let face = Face {
            background: 30,
            shirt: 210,
        };
        let image = face.draw(SIDE);
        assert_eq!(image.dimensions(), (SIDE, SIDE));
        let at = |u: f32, v: f32| {
            let pixel = image.get_pixel((u * SIDE as f32) as u32, (v * SIDE as f32) as u32);
            [pixel[0], pixel[1], pixel[2]]
        };
        let bytes = |color: Oklch| color.p3().map(|value| (value * 255.).round() as u8);
        let close = |a: [u8; 3], b: [u8; 3]| (0..3).all(|i| a[i].abs_diff(b[i]) <= 2);
        assert!(close(at(0.5, 0.39), bytes(HEAD)), "the head, cream");
        assert!(
            close(at(0.5, 0.97), bytes(face.shirt_color())),
            "the shoulders"
        );
        // The background: lighter at the top left than at the bottom right.
        let light = |rgb: [u8; 3]| rgb.iter().map(|&c| u32::from(c)).sum::<u32>();
        assert!(light(at(0.1, 0.1)) > light(at(0.95, 0.75)) + 60);
        // Between the head and the shoulders, the background.
        assert!(!close(at(0.5, 0.585), bytes(HEAD)));
        assert!(!close(at(0.5, 0.585), bytes(face.shirt_color())));
        // A PNG of it reads back the same.
        let png = image::load_from_memory(&face.png(64)).unwrap().to_rgba8();
        assert_eq!(png, face.draw(64));
    }
}
