//! What's drawn rather than written: Lucide's icons (the Mac's `assets/icons`), a contact's face
//! (faces.rs), an unread message's folded corner (fold.rs), the line under a drawer's name
//! (underline.rs), the empty drawers' drawings (`assets/empty`) and the envelope's flap
//! (flight.rs).

use std::f32::consts::PI;

use rune::{Color, El, Icon, LineCap, Shape, canvas, el, icon, oklch};

use crate::mail::Contact;
use crate::theme::Theme;

macro_rules! lucide {
    ($id:ident, $name:literal, $body:literal) => {
        pub static $id: Icon = Icon {
            name: $name,
            view: 24.0,
            body: concat!(
                r#"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">"#,
                $body,
                "</g>"
            ),
        };
    };
}

lucide!(
    ARCHIVE,
    "archive",
    r#"<rect width="20" height="5" x="2" y="3" rx="1"/><path d="M4 8v11a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8"/><path d="M10 12h4"/>"#
);
lucide!(
    INBOX,
    "inbox",
    r#"<polyline points="22 12 16 12 14 15 10 15 8 12 2 12"/><path d="M5.45 5.11 2 12v6a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2v-6l-3.45-6.89A2 2 0 0 0 16.76 4H7.24a2 2 0 0 0-1.79 1.11z"/>"#
);
lucide!(
    LATER,
    "alarm-clock",
    r#"<circle cx="12" cy="13" r="8"/><path d="M12 9v4l2 2"/><path d="M5 3 2 6"/><path d="m22 6-3-3"/><path d="M6.38 18.7 4 21"/><path d="M17.64 18.67 20 21"/>"#
);
lucide!(BACK, "chevron-left", r#"<path d="m15 18-6-6 6-6"/>"#);
lucide!(CHEVRON, "chevron-right", r#"<path d="m9 18 6-6-6-6"/>"#);
lucide!(
    CHEVRONS,
    "chevrons-right",
    r#"<path d="m6 17 5-5-5-5"/><path d="m13 17 5-5-5-5"/>"#
);
lucide!(
    CLIP,
    "paperclip",
    r#"<path d="m16 6-8.414 8.586a2 2 0 0 0 2.829 2.829l8.414-8.586a4 4 0 1 0-5.657-5.657l-8.379 8.551a6 6 0 1 0 8.485 8.485l8.379-8.551"/>"#
);
lucide!(
    FILE,
    "file",
    r#"<path d="M6 22a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h8a2.4 2.4 0 0 1 1.704.706l3.588 3.588A2.4 2.4 0 0 1 20 8v12a2 2 0 0 1-2 2z"/><path d="M14 2v5a1 1 0 0 0 1 1h5"/>"#
);
lucide!(
    HELP,
    "circle-help",
    r#"<circle cx="12" cy="12" r="10"/><path d="M9.09 9a3 3 0 0 1 5.83 1c0 2-3 3-3 3"/><path d="M12 17h.01"/>"#
);
lucide!(
    SEARCH,
    "user-search",
    r#"<circle cx="10" cy="8" r="5"/><path d="M2 21a8 8 0 0 1 10.434-7.62"/><circle cx="18" cy="18" r="3"/><path d="m22 22-1.9-1.9"/>"#
);
lucide!(CHECK, "check", r#"<path d="M20 6 9 17l-5-5"/>"#);

/// A Lucide icon, `size` across, its lines `width` wide at 24 (Lucide's 2 by default).
pub fn glyph(i: &'static Icon, size: f32, width: f32, color: Color) -> El {
    icon(i, size)
        .color(color)
        .icon_stroke_scale(width / 2.0)
        .a11y_hidden()
}

/// The head, the same for everyone: a warm cream (faces.rs).
const HEAD: (f32, f32, f32) = (0.90, 0.035, 60.0);

/// A contact's picture, `side` across: a head and shoulders on their colour (faces.rs). A new
/// sender has a glowing question mark instead, in their purple.
pub fn picture(contact: Option<&Contact>, new: bool, side: f32, t: &Theme) -> El {
    if new || contact.is_none() {
        return el()
            .size(side, side)
            .center()
            .child(glyph(&HELP, side, 1.9, t.new_sender).drop_shadow(
                0.0,
                0.0,
                2.5,
                t.new_sender_glow,
            ))
            .a11y_hidden();
    }
    let c = contact.expect("a contact");
    let (hue, shirt) = (f32::from(c.hue), f32::from(c.shirt));
    // The shoulders: the top of an ellipse whose middle is the bottom edge's.
    let (rx, ry) = (0.46 * side, 0.40 * side);
    let (cx, cy) = (side / 2.0, side);
    let shoulders = format!(
        "M {} {cy} A {rx} {ry} 0 0 1 {} {cy} A {rx} {ry} 0 0 1 {} {cy} Z",
        cx - rx,
        cx + rx,
        cx - rx
    );
    let head = side * 0.17;
    el().size(side, side)
        .radius(side / 2.0)
        .clip_rounded(side / 2.0)
        .linear_gradient(
            160f32.to_radians(),
            [
                (0.0, oklch(0.80, 0.08, hue)),
                (1.0, oklch(0.56, 0.11, hue + 35.0)),
            ],
        )
        .child(
            canvas(Shape::new().fill_svg(&shoulders, oklch(0.42, 0.06, shirt)))
                .absolute(0.0, 0.0)
                .size(side, side),
        )
        .child(
            el().absolute(side / 2.0 - head, side * 0.39 - head)
                .size(head * 2.0, head * 2.0)
                .radius(head)
                .fill(oklch(HEAD.0, HEAD.1, HEAD.2)),
        )
        .a11y_hidden()
}

/// An unread sheet's folded corner, `side` across, at its top right: the corner cut away in the
/// page's colour and the flap folded over, lined blue, its shadow on the sheet (fold.rs).
/// `bottom_left` turns it round for a message's other corner.
pub fn fold(side: f32, bottom_left: bool, t: &Theme) -> El {
    let s = side;
    let cut = Shape::new().fill(vec![[0.0, 0.0], [s, 0.0], [s, s]], t.background);
    // The flap, below the diagonal: light along its fold, the fold's blue at its tip (the
    // corner), in bands parallel to the fold.
    const BANDS: usize = 8;
    let tip = [0.0, s - 1.0];
    let along = |k: f32| -> ([f32; 2], [f32; 2]) {
        // A line parallel to the fold, `k` of the way from it to the tip.
        let a = [0.0, (s - 1.0) * k];
        let b = [(s - 1.0) * (1.0 - k), s - 1.0];
        (a, b)
    };
    let mut points = vec![];
    let mut colors = vec![];
    for i in 0..BANDS {
        let (k0, k1) = (i as f32 / BANDS as f32, (i + 1) as f32 / BANDS as f32);
        let ((a0, b0), (a1, b1)) = (along(k0), along(k1));
        let c = crate::theme::mix(t.fold_light, t.fold, (k0 + k1) / 2.0);
        if i + 1 == BANDS {
            points.extend([a0, b0, tip]);
            colors.push(c);
        } else {
            points.extend([a0, b0, b1, a0, b1, a1]);
            colors.extend([c, c]);
        }
    }
    let flap = Shape::new().triangles(points, colors);
    let mut corner = el()
        .size(s, s)
        .child(canvas(cut).absolute(0.0, 0.0).size(s, s))
        .child(canvas(flap).absolute(0.0, 0.0).size(s, s).drop_shadow(
            -1.5,
            2.0,
            1.5,
            t.fold_shadow,
        ))
        .a11y_hidden();
    if bottom_left {
        corner = corner.rotate(PI);
    }
    corner
}

/// The line under a drawer's name, as wide as it's laid out: a shallow arc, thickest in the
/// middle, its ends fading out over 22% each, turned 0.6° (underline.rs).
pub fn underline(color: Color) -> El {
    el().h(6.5)
        .shape_with(move |[w, _], _| underline_shape(w, color))
        .rotate(-0.6f32.to_radians())
        .a11y_hidden()
}

fn underline_shape(width: f32, color: Color) -> Shape {
    const BOW: f32 = 2.0;
    const THICK: f32 = 4.5;
    const END: f32 = 3.0;
    const FULL: f32 = 3.0;
    const FADE: f32 = 0.22;
    const STEPS: usize = 48;
    let ends = BOW + THICK - THICK / 2.0;
    let at = |i: usize| {
        let u = -1.0 + 2.0 * i as f32 / STEPS as f32;
        let x = width / 2.0 + width / 2.0 * u;
        let y = ends - BOW * (1.0 - u * u);
        let t = END + (THICK - END) * (1.0 - u.abs().powf(FULL)).max(0.0).sqrt();
        ([x, y - t / 2.0], [x, y + t / 2.0])
    };
    let mut points = Vec::with_capacity(STEPS * 6);
    let mut colors = Vec::with_capacity(STEPS * 2);
    for i in 0..STEPS {
        let ((t0, b0), (t1, b1)) = (at(i), at(i + 1));
        let mid = (i as f32 + 0.5) / STEPS as f32;
        let alpha = (mid / FADE).min((1.0 - mid) / FADE).min(1.0);
        let c = Color {
            a: color.a * alpha,
            ..color
        };
        points.extend([t0, b0, b1, t0, b1, t1]);
        colors.extend([c, c]);
    }
    Shape::new().triangles(points, colors)
}

/// What an empty drawer shows: its drawing, 160 × 120 (`assets/empty`), its paper the sheet and
/// its lines the icons' colour.
pub fn empty(which: crate::Drawer, t: &Theme) -> El {
    let line = t.icon;
    let faint = Color {
        a: line.a * 0.35,
        ..line
    };
    let half = Color {
        a: line.a * 0.5,
        ..line
    };
    let circle = |cx: f32, cy: f32, r: f32| {
        format!(
            "M {} {cy} A {r} {r} 0 1 0 {} {cy} A {r} {r} 0 1 0 {} {cy} Z",
            cx - r,
            cx + r,
            cx - r
        )
    };
    let stroke = |s: Shape, d: &str, w: f32, c: Color| s.stroke_svg(d, w, LineCap::Round, c);
    let shape = match which {
        crate::Drawer::SortThrough => {
            let mut s = Shape::new()
                .fill_svg(
                    &circle(80.0, 64.0, 48.0),
                    Color {
                        a: 0.28,
                        ..t.st_front
                    },
                )
                .fill_svg("M44 56 H116 L128 72 H32 Z", t.sheet)
                .fill_svg(
                    "M32 72 H128 V92 Q128 98 122 98 H38 Q32 98 32 92 Z",
                    t.st_front,
                );
            for d in [
                "M32 72 L44 56 H116 L128 72",
                "M32 72 H128 V92 Q128 98 122 98 H38 Q32 98 32 92 Z",
                "M68 82 H92",
                "M58 28 V38 M53 33 H63",
                "M104 22 V30 M100 26 H108",
                "M118 42 V48 M115 45 H121",
            ] {
                s = stroke(s, d, 3.0, line);
            }
            stroke(s, "M42 66 H118", 3.0, faint)
        }
        crate::Drawer::GetBackTo => {
            let s = Shape::new()
                .fill_svg(
                    &circle(80.0, 64.0, 48.0),
                    Color {
                        a: 0.18,
                        ..t.gb_front
                    },
                )
                .fill_svg(&circle(76.0, 68.0, 28.0), t.sheet);
            let s = stroke(s, &circle(76.0, 68.0, 28.0), 5.0, t.gb_front)
                .fill_svg("M50 46 A12 12 0 0 1 64 36 Z", t.gb_front)
                .fill_svg("M102 46 A12 12 0 0 0 88 36 Z", t.gb_front);
            let s = stroke(s, "M50 46 A12 12 0 0 1 64 36 Z", 3.0, t.gb_front);
            let s = stroke(s, "M102 46 A12 12 0 0 0 88 36 Z", 3.0, t.gb_front);
            let s = stroke(s, "M58 92 L52 100 M94 92 L100 100", 5.0, t.gb_front);
            let s = stroke(s, "M76 68 L66 60 M76 68 L88 60", 3.0, line)
                .fill_svg(&circle(76.0, 68.0, 3.0), line);
            let s = stroke(s, "M76 45 V48 M76 88 V91 M53 68 H56 M96 68 H99", 3.0, half);
            let s = stroke(s, "M110 34 H118 L110 42 H118", 2.5, line);
            stroke(s, "M122 20 H132 L122 30 H132", 2.5, line)
        }
        crate::Drawer::Archive => {
            let s = Shape::new()
                .fill_svg(
                    &circle(80.0, 64.0, 48.0),
                    Color {
                        a: 0.22,
                        ..t.gray_front
                    },
                )
                .fill_svg(
                    "M42 62 H118 V94 Q118 100 112 100 H48 Q42 100 42 94 Z",
                    t.sheet,
                )
                .rounded_rect([36.0, 46.0, 88.0, 16.0], 4.0, t.gray_front);
            let s = stroke(
                s,
                "M40 46 H120 Q124 46 124 50 V58 Q124 62 120 62 H40 Q36 62 36 58 V50 Q36 46 40 46 Z",
                3.0,
                line,
            );
            let s = stroke(
                s,
                "M42 62 V94 Q42 100 48 100 H112 Q118 100 118 94 V62",
                3.0,
                line,
            );
            stroke(
                s,
                "M70.5 72 H89.5 Q94 72 94 76.5 Q94 81 89.5 81 H70.5 Q66 81 66 76.5 Q66 72 70.5 72 Z",
                3.0,
                line,
            )
        }
    };
    canvas(shape).size(160.0, 120.0).a11y_hidden()
}

/// The envelope's flap, a V across its top, `w` × `h` (flight.rs), drawn as its outline.
pub fn flap(w: f32, h: f32, t: &Theme) -> Shape {
    let (sx, sy) = (w / 54.0, h / 40.0);
    Shape::new().stroke(
        vec![
            [6.0 * sx, 8.0 * sy],
            [27.0 * sx, 23.0 * sy],
            [48.0 * sx, 8.0 * sy],
        ],
        2.4 * sx.min(sy).max(0.5),
        t.border,
    )
}
