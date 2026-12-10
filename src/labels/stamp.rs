//! A label's stamp (`references/labels.html`, Stamps): its icon and its name in capitals, in a
//! frame with round corners, a little crooked and rough at the edge, as a rubber stamp is on
//! paper. It's SVG, which gpui's `svg()` draws in one color through resvg, the filter roughing it
//! up too: the ink (the frame, the icon and the letters) over the frame filled (in the page's
//! color, so what scrolls under it fades). The letters are the font's own outlines (`fonts::BOLD`):
//! resvg doesn't know the font. Or a sticker (`sticker`), stuck on the page: the same shape and
//! letters, but its edge clean, no frame drawn, filled in its color, the letters and the icon
//! over it, and a soft shadow under it. No gpui: unit tested.

use std::f32::consts::PI;
use std::fmt::Write;

use ttf_parser::{Face, OutlineBuilder};

use crate::fonts;
use crate::theme::UI_SCALE;

/// The frame, upright: its line, its corners, and how high it is outside them (the mockup's 28
/// inside, without the line).
const LINE: f32 = 2.;
const RADIUS: f32 = 6.;
const HEIGHT: f32 = 28. + 2. * LINE;
/// Inside it: the room before the icon and after the name, the icon, and the room between them.
const LEFT: f32 = 8.;
const RIGHT: f32 = 10.;
const ICON: f32 = 14.;
const ICON_GAP: f32 = 6.;
/// The name: its size, in the interface's scale, and the room after each letter (0.1 em).
const TEXT_SIZE: f32 = 12. * UI_SCALE;
const LETTER_SPACING: f32 = 0.1 * TEXT_SIZE;
/// Its icon alone (a message's own window): a square, the icon a little bigger.
const COMPACT: f32 = 32. + 2. * LINE;
const COMPACT_ICON: f32 = 17.;
/// Room round the frame turned in the SVG, for the rough edge; round a sticker, for its shadow.
const ROOM: f32 = 2.;
const STICKER_ROOM: f32 = 7.;
/// A sticker's shadow: blurred this much, and this far under it.
const BLUR: &str = r#"<feGaussianBlur stdDeviation="1.5"/>"#;
const SHADOW_DROP: f32 = 1.5;
/// The rough edge: noise this fine, moving each point of the stamp this far at most (half of it
/// either way), the same noise on every stamp.
const ROUGH: &str = concat!(
    r#"<feTurbulence type="fractalNoise" baseFrequency="0.85" numOctaves="2" seed="7""#,
    r#" result="noise"/>"#,
    r#"<feDisplacementMap in="SourceGraphic" in2="noise" scale="1.8""#,
    r#" xChannelSelector="R" yChannelSelector="G"/>"#,
);
/// An icon's lines, as Lucide draws them.
const STROKES: &str = concat!(
    r#" fill="none" stroke="black" stroke-width="2""#,
    r#" stroke-linecap="round" stroke-linejoin="round""#,
);
/// How crooked each stamp is, in degrees, turn by turn down the column: one way, the other way.
pub const TILTS: [f32; 2] = [-3., 2.];

/// A stamp, laid out upright as its frame (`width` by `height`), and drawn turned (`tilt`) and
/// rough in SVGs a little bigger (`svg_width` by `svg_height`), centered on it.
#[derive(Clone, Debug, PartialEq)]
pub struct Stamp {
    pub width: f32,
    pub height: f32,
    pub svg_width: f32,
    pub svg_height: f32,
    /// The frame's line, the icon and the letters (a sticker's, the icon and the letters).
    pub ink: String,
    /// The frame filled, under the ink.
    pub fill: String,
    /// A sticker's shadow, under all of it: its shape, blurred and a little lower.
    pub shadow: Option<String>,
}

/// The stamp of a label named `name`, with `icon` (a 24 × 24 Lucide SVG, as `assets/icons`
/// has them), turned `tilt` degrees; `compact`, its icon alone.
pub fn stamp(name: &str, icon: &str, tilt: f32, compact: bool) -> Stamp {
    make(name, icon, tilt, compact, false)
}

/// A sticker for a label named `name`: as its stamp is (`stamp`), but stuck on the page.
pub fn sticker(name: &str, icon: &str, tilt: f32, compact: bool) -> Stamp {
    make(name, icon, tilt, compact, true)
}

fn make(name: &str, icon: &str, tilt: f32, compact: bool, sticker: bool) -> Stamp {
    let (width, height, icon_size, letters) = if compact {
        (COMPACT, COMPACT, COMPACT_ICON, None)
    } else {
        let letters = Letters::new(&name.to_uppercase());
        let width = 2. * LINE + LEFT + ICON + ICON_GAP + letters.width + RIGHT;
        (width, HEIGHT, ICON, Some(letters))
    };
    // The icon in the middle of a square stamp; leading the name in a long one.
    let icon_x = if compact {
        (width - icon_size) / 2.
    } else {
        LINE + LEFT
    };
    let icon_y = (height - icon_size) / 2.;
    let mut ink = String::new();
    // A stamp's frame; a sticker's edge is its own.
    if !sticker {
        let (x, w, h, r) = (LINE / 2., width - LINE, height - LINE, RADIUS - LINE / 2.);
        write!(
            ink,
            r#"<rect x="{x}" y="{x}" width="{w}" height="{h}" rx="{r}""#
        )
        .unwrap();
        write!(
            ink,
            r#" fill="none" stroke="black" stroke-width="{LINE}"/>"#
        )
        .unwrap();
    }
    let scale = icon_size / 24.;
    write!(
        ink,
        r#"<g transform="translate({icon_x} {icon_y}) scale({scale})""#
    )
    .unwrap();
    write!(ink, "{STROKES}>{}</g>", inside(icon)).unwrap();
    if let Some(letters) = letters {
        // Their line's middle in the stamp's, as a browser has it (the font's ascent and descent
        // round the baseline): the capitals sit a little above the middle.
        let x = LINE + LEFT + ICON + ICON_GAP;
        let baseline = height / 2. + letters.baseline_below_middle;
        write!(
            ink,
            r#"<path transform="translate({x} {baseline})" d="{d}"/>"#,
            d = letters.path
        )
        .unwrap();
    }
    let fill = format!(r#"<rect width="{width}" height="{height}" rx="{RADIUS}"/>"#);
    // The frame turned takes more room: its bounding box, and some for the rough edge (or the
    // shadow).
    let (sin, cos) = (tilt * PI / 180.).sin_cos();
    let room = if sticker { STICKER_ROOM } else { ROOM };
    let svg_width = (width * cos.abs() + height * sin.abs() + 2. * room).ceil();
    let svg_height = (width * sin.abs() + height * cos.abs() + 2. * room).ceil();
    // Through `filter` (none if it's empty: a filter with nothing in it would hide it all), `drop`
    // lower on the page.
    let svg = |content: &str, filter: &str, drop: f32| {
        let mut svg = String::new();
        let (w, h) = (svg_width, svg_height);
        write!(
            svg,
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}""#
        )
        .unwrap();
        write!(svg, r#" viewBox="0 0 {w} {h}">"#).unwrap();
        // The filter where a browser has it on a box: its region a little bigger than the box,
        // the noise from the box's corner.
        if !filter.is_empty() {
            let (x, y) = (-0.05 * width, -0.2 * height);
            let (w, h) = (1.1 * width, 1.4 * height);
            write!(
                svg,
                r#"<defs><filter id="rough" filterUnits="userSpaceOnUse""#
            )
            .unwrap();
            write!(
                svg,
                r#" x="{x}" y="{y}" width="{w}" height="{h}">{filter}</filter></defs>"#
            )
            .unwrap();
        }
        // Turned round its middle, which is the SVG's.
        let (x, y) = (svg_width / 2., svg_height / 2. + drop);
        let (left, top) = (-width / 2., -height / 2.);
        write!(
            svg,
            r#"<g transform="translate({x} {y}) rotate({tilt}) translate({left} {top})">"#
        )
        .unwrap();
        match filter.is_empty() {
            true => write!(svg, "{content}</g></svg>").unwrap(),
            false => write!(svg, r#"<g filter="url(#rough)">{content}</g></g></svg>"#).unwrap(),
        }
        svg
    };
    // A sticker's edge is clean: nothing through the filter.
    let rough = if sticker { "" } else { ROUGH };
    Stamp {
        width,
        height,
        svg_width,
        svg_height,
        ink: svg(&ink, rough, 0.),
        fill: svg(&fill, rough, 0.),
        shadow: sticker.then(|| svg(&fill, BLUR, SHADOW_DROP)),
    }
}

/// What's inside an icon's `<svg>`: its shapes.
fn inside(icon: &str) -> &str {
    let start = icon.find('>').map_or(0, |end| end + 1);
    let end = icon.rfind("</svg>").unwrap_or(icon.len());
    icon.get(start..end).unwrap_or_default().trim()
}

/// A name in the font's bold letters, as an SVG path from where its baseline starts, each letter
/// as far along as its advance and the room after it.
struct Letters {
    path: String,
    width: f32,
    /// How far below the middle of its line (the font's ascent and descent) the baseline is.
    baseline_below_middle: f32,
}

impl Letters {
    fn new(text: &str) -> Self {
        let mut path = String::new();
        let mut width = 0.;
        let Ok(face) = Face::parse(fonts::BOLD, 0) else {
            return Self {
                path,
                width,
                baseline_below_middle: 0.,
            };
        };
        let scale = TEXT_SIZE / f32::from(face.units_per_em());
        for letter in text.chars() {
            let Some(glyph) = face.glyph_index(letter) else {
                continue;
            };
            face.outline_glyph(
                glyph,
                &mut Outline {
                    path: &mut path,
                    x: width,
                    scale,
                },
            );
            let advance = face.glyph_hor_advance(glyph).unwrap_or(0);
            width += f32::from(advance) * scale + LETTER_SPACING;
        }
        let (ascent, descent) = (f32::from(face.ascender()), f32::from(face.descender()));
        Self {
            path,
            width,
            baseline_below_middle: (ascent + descent) / 2. * scale,
        }
    }
}

/// A glyph's outline (font units, y up) written into an SVG path, `x` along and `scale` down to
/// the name's size (y down).
struct Outline<'a> {
    path: &'a mut String,
    x: f32,
    scale: f32,
}

impl Outline<'_> {
    fn point(&mut self, x: f32, y: f32) {
        let (x, y) = (self.x + x * self.scale, -y * self.scale);
        write!(self.path, "{x:.2} {y:.2} ").unwrap();
    }
}

impl OutlineBuilder for Outline<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        self.path.push('M');
        self.point(x, y);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.path.push('L');
        self.point(x, y);
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.path.push('Q');
        self.point(x1, y1);
        self.point(x, y);
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.path.push('C');
        self.point(x1, y1);
        self.point(x2, y2);
        self.point(x, y);
    }

    fn close(&mut self) {
        self.path.push('Z');
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BAN: &str = include_str!("../../assets/icons/ban.svg");

    /// The stamp's ink as resvg draws it (as gpui does), `scale` times its size: how much ink
    /// each pixel has (0 to 255), row by row.
    fn draw(svg: &str, scale: f32) -> (u32, u32, Vec<u8>) {
        use resvg::{tiny_skia, usvg};
        let tree = usvg::Tree::from_str(svg, &usvg::Options::default()).unwrap();
        let size = tree.size().to_int_size().scale_by(scale).unwrap();
        let mut pixmap = tiny_skia::Pixmap::new(size.width(), size.height()).unwrap();
        resvg::render(
            &tree,
            tiny_skia::Transform::from_scale(scale, scale),
            &mut pixmap.as_mut(),
        );
        let alpha = pixmap.pixels().iter().map(|pixel| pixel.alpha()).collect();
        (size.width(), size.height(), alpha)
    }

    #[test]
    fn a_stamp_is_as_wide_as_its_name_and_its_icon_alone_a_square() {
        let blocked = stamp("Blocked", BAN, TILTS[0], false);
        let new_sender = stamp("New sender", BAN, TILTS[0], false);
        assert_eq!(blocked.height, 32.);
        assert!(new_sender.width > blocked.width + 20., "{new_sender:?}");
        // The frame, the room and the icon, and the letters: more than a few pixels each.
        assert!(blocked.width > 2. * LINE + LEFT + ICON + ICON_GAP + RIGHT + 7. * 7.);
        // Lettered in capitals, the outlines in the path.
        assert!(blocked.ink.contains("<path transform="));
        let compact = stamp("Blocked", BAN, TILTS[1], true);
        assert_eq!((compact.width, compact.height), (36., 36.));
        assert!(!compact.ink.contains("<path transform="), "no letters");
        // The icon's shapes are in it, scaled down from Lucide's 24.
        assert!(compact.ink.contains(r#"<circle cx="12" cy="12" r="10"/>"#));
        assert!(compact.ink.contains("scale(0.7083"));
    }

    #[test]
    fn turned_and_rough_it_fits_in_its_svg() {
        for tilt in TILTS {
            for (compact, sticker) in [(false, false), (true, false), (false, true), (true, true)] {
                let stamp = make("Get back to", BAN, tilt, compact, sticker);
                assert!(stamp.svg_width > stamp.width && stamp.svg_height > stamp.height);
                for svg in [&stamp.ink, &stamp.fill].into_iter().chain(&stamp.shadow) {
                    let (width, height, alpha) = draw(svg, 2.);
                    // Inked in the middle (the fill all over, the ink along the frame)...
                    assert!(alpha.iter().filter(|&&a| a > 128).count() > 100);
                    // ...and nothing on the SVG's edges: no corner cut off.
                    let edge = |x: u32, y: u32| alpha[(y * width + x) as usize];
                    for x in 0..width {
                        assert_eq!(
                            (edge(x, 0), edge(x, height - 1)),
                            (0, 0),
                            "{tilt} {compact}"
                        );
                    }
                    for y in 0..height {
                        assert_eq!((edge(0, y), edge(width - 1, y)), (0, 0), "{tilt} {compact}");
                    }
                }
            }
        }
    }

    #[test]
    fn its_edge_is_rough() {
        // Upright, a frame drawn straight has its top line on the same rows all along; roughed
        // up, the rows its ink starts on wander.
        let stamp = stamp("Archived", BAN, 0., false);
        let (width, height, alpha) = draw(&stamp.ink, 4.);
        let tops: Vec<u32> = (width / 4..width * 3 / 4)
            .filter_map(|x| (0..height).find(|&y| alpha[(y * width + x) as usize] > 128))
            .collect();
        let (low, high) = (tops.iter().min().unwrap(), tops.iter().max().unwrap());
        assert!(high - low >= 2, "the top edge from row {low} to {high}");
    }

    #[test]
    fn a_sticker_is_clean_cut_with_a_shadow_under_it_and_no_frame() {
        let sticker = sticker("Newsletter", BAN, 0., false);
        let stamp = stamp("Newsletter", BAN, 0., false);
        assert_eq!((sticker.width, sticker.height), (stamp.width, stamp.height));
        assert!(stamp.shadow.is_none());
        assert!(
            !sticker.ink.contains("<rect"),
            "no frame: the icon's own rect only"
        );
        assert!(sticker.ink.contains("<path transform="), "its letters");
        // Its fill's top edge on the same row all along.
        let (width, height, alpha) = draw(&sticker.fill, 4.);
        let tops: Vec<u32> = (width / 4..width * 3 / 4)
            .filter_map(|x| (0..height).find(|&y| alpha[(y * width + x) as usize] > 128))
            .collect();
        assert_eq!(tops.iter().min(), tops.iter().max());
        // The shadow shows a little under its bottom edge.
        let shadow = sticker.shadow.as_deref().unwrap();
        let (_, _, under) = draw(shadow, 4.);
        let bottom = |alpha: &[u8]| {
            (0..height)
                .rev()
                .find(|&y| alpha[(y * width + width / 2) as usize] > 16)
                .unwrap()
        };
        assert!(bottom(&under) > bottom(&alpha));
    }
}
