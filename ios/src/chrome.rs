//! What's over every page: the drawers along the bottom, Undo over them, and the envelope flying
//! into its drawer.

use rune::{Curve, Cx, Easing, El, Spring, TextStyle, Transition, Tx, canvas, el, row, text};

use crate::art;
use crate::theme::Theme;
use crate::{DRAWERS, Drawer, LANDED, SHRUNK, Screen, State};

/// The drawers' row, up from the screen's bottom edge: over the home indicator.
pub fn drawers_bottom(screen: &Screen) -> f32 {
    (screen.bottom - 8.0).max(12.0)
}

pub fn drawers(s: &State, screen: &Screen, t: &Theme) -> El {
    let bottom = drawers_bottom(screen);
    let height = bottom + 44.0 + 48.0;
    let clear = rune::Color {
        a: 0.0,
        ..t.background
    };
    let open = s.open_drawer();
    // A row dragged past the point of no return lifts the drawer it's going to.
    let target = s
        .swipe
        .filter(|w| w.armed && w.back_until.is_none())
        .and_then(|w| {
            let crate::Page::List(d) = s.page else {
                return None;
            };
            let (left, right) = d.targets();
            Some(if w.dx < 0.0 { left } else { right })
        });
    let mut pills = row()
        .pin(Some(8.0), None, Some(8.0), Some(bottom))
        .justify_center()
        .gap(6.0);
    for d in DRAWERS {
        pills = pills.child(pill(s, d, open == Some(d), target == Some(d), t));
    }
    el().key("drawers")
        .pin(Some(0.0), None, Some(0.0), Some(0.0))
        .h(height)
        .linear_gradient(
            std::f32::consts::PI,
            [(0.0, clear), (0.52, t.background), (1.0, t.background)],
        )
        .child(pills)
}

fn pill(s: &State, d: Drawer, open: bool, target: bool, t: &Theme) -> El {
    let n = s.count(d);
    let counted = d != Drawer::Archive;
    let ink = if open || target {
        t.text
    } else {
        t.toolbar_text
    };
    let mut p = row()
        .key(d.key())
        .h(44.0)
        .radius(22.0)
        .pl(15.0)
        .pr(if counted { 11.0 } else { 15.0 })
        .gap(7.0)
        .items_center()
        .fill(if open || target {
            t.tab_pill
        } else {
            t.drawer_field
        })
        .press_fill(t.tab_pill)
        .child(text(d.name()).font(TextStyle::new(15.5, 500.0)).color(ink));
    if counted {
        if n > 0 {
            let (front, ink, _) = t.drawer(d.color());
            p = p.child(
                row()
                    .min_w(23.0)
                    .h(23.0)
                    .px(6.0)
                    .radius(12.0)
                    .fill(front)
                    .center()
                    .child(
                        text(n.to_string())
                            .font(TextStyle::new(12.5, 700.0))
                            .color(ink),
                    ),
            );
        } else {
            p = p.child(art::glyph(&art::CHECK, 17.0, 2.6, t.check).mr(3.0));
        }
    }
    p = if target {
        t.sheet_shadow(p)
    } else if open {
        t.pill_shadow(p)
    } else {
        t.ghost_shadow(p)
    };
    let pulse = s.pulse.is_some_and(|(p, at)| p == d && s.clock - at < 0.2);
    let scale = if pulse {
        1.26
    } else if target {
        1.06
    } else {
        1.0
    };
    let label = match (counted, n) {
        (false, _) => d.name().to_string(),
        (true, 0) => format!("{}, empty", d.name()),
        (true, n) => format!("{}, {n}", d.name()),
    };
    p.offset(0.0, if target { -5.0 } else { 0.0 })
        .offset_motion(Spring::new(0.25, 0.4))
        .scale(scale)
        .scale_motion(if pulse || s.pulse.is_some() {
            rune::Anim::new(Curve::Tween {
                duration: 0.2,
                easing: Easing::EASE_OUT,
            })
        } else {
            rune::Anim::from(Spring::new(0.25, 0.4))
        })
        .role("button")
        .label(label)
        .on_press(move |s: &mut State, tx: &mut Tx| s.tap_drawer(d, tx))
}

/// "Moved to Archive · Undo", for five seconds over the drawers.
pub fn undo(s: &State, screen: &Screen, t: &Theme) -> El {
    let bottom = drawers_bottom(screen) + 58.0;
    let mut layer = row()
        .key("undo-layer")
        .pin(Some(0.0), None, Some(0.0), Some(bottom))
        .justify_center();
    if let Some(u) = &s.undo {
        let button = row()
            .h(32.0)
            .px(12.0)
            .radius(16.0)
            .fill(t.quote_button)
            .press_fill(t.pill_line)
            .center()
            .child(
                text("Undo")
                    .font(TextStyle::new(14.5, 600.0))
                    .color(t.accent),
            )
            .key("undo-button")
            .role("button")
            .on_press(|s: &mut State, tx: &mut Tx| s.undo(tx.clock()));
        let show = !matches!(u.what, crate::Undone::Reset);
        let mut pill = row()
            .key("undo")
            .h(40.0)
            .pl(16.0)
            .pr(if show { 6.0 } else { 16.0 })
            .gap(14.0)
            .items_center()
            .radius(20.0)
            .fill(t.sheet)
            .child(
                text(u.text.clone())
                    .font(TextStyle::new(14.5, 400.0))
                    .color(t.text),
            )
            .transition(Transition::offset(0.0, 8.0).combined(Transition::opacity()))
            .transition_motion(
                Curve::Tween {
                    duration: 0.2,
                    easing: Easing::EASE_OUT,
                },
                Curve::Tween {
                    duration: 0.2,
                    easing: Easing::EASE_OUT,
                },
            );
        if show {
            pill = pill.child(button);
        }
        layer = layer.child(t.sheet_shadow(pill));
    }
    layer
}

/// The sheet filed, flying: it shrinks into an envelope where it is (340 ms), the paper fading
/// and the flap's V coming, then flies on an arc into its drawer, smaller (480 ms).
pub fn flyer(s: &State, screen: &Screen, t: &Theme, cx: &mut Cx<State>) -> Option<El> {
    let f = s.flight.as_ref()?;
    let age = (s.clock - f.start).max(0.0) as f32;
    if age as f64 >= LANDED {
        return None;
    }
    let mut from = f.from;
    let mut paper_dy = 0.0;
    if !f.row {
        // As much of the sheet as is on the screen, between the bars.
        let top = from[1].max(screen.top + 44.0);
        let bottom = (from[1] + from[3]).min(screen.h - drawers_bottom(screen) - 66.0);
        paper_dy = from[1] - top;
        from = [from[0], top, from[2], (bottom - top).max(60.0)];
    }
    let cx_ = (from[0] + from[2] / 2.0).clamp(40.0, screen.w - 40.0);
    let cy_ = (from[1] + from[3] / 2.0).clamp(130.0, screen.h - 160.0);
    let envelope = [cx_ - 27.0, cy_ - 20.0, 54.0, 40.0];
    let to =
        f.to.and_then(|d| cx.window_layout(d.key()))
            .map(|r| [r[0] + r[2] / 2.0, r[1] + r[3] / 2.0]);
    let [tx, ty] = to.unwrap_or([screen.w + 27.0, screen.h + 48.0]);
    let shrink = SHRUNK as f32;
    let (rect, radius, opacity) = if age < shrink {
        let p = Easing::cubic(0.4, 0.0, 0.2, 1.0).eval(age / shrink);
        let lerp = |a: f32, b: f32| a + (b - a) * p;
        (
            [
                lerp(from[0], envelope[0]),
                lerp(from[1], envelope[1]),
                lerp(from[2], 54.0),
                lerp(from[3], 40.0),
            ],
            7.0 * p,
            1.0,
        )
    } else {
        let q = Easing::cubic(0.45, 0.0, 0.3, 1.0).eval(((age - shrink) / 0.48).min(1.0));
        let (qx, qy) = ((cx_ + tx) / 2.0, cy_.min(ty) - 50.0);
        let u = 1.0 - q;
        let x = u * u * cx_ + 2.0 * u * q * qx + q * q * tx;
        let y = u * u * cy_ + 2.0 * u * q * qy + q * q * ty;
        let (w, h) = (54.0 + (24.0 - 54.0) * q, 40.0 + (18.0 - 40.0) * q);
        (
            [x - w / 2.0, y - h / 2.0, w, h],
            7.0 - 3.0 * q,
            if to.is_some() { 1.0 } else { 1.0 - 0.8 * q },
        )
    };
    let paper_opacity = (1.0 - age / 0.18).max(0.0);
    let flap_opacity = ((age - 0.16) / 0.18).clamp(0.0, 1.0);
    let paper = if f.row {
        crate::list::card(s, f.thread, t).w(from[2])
    } else {
        crate::thread::paper(s, f.thread, t).w(from[2])
    };
    let (w, h) = (rect[2], rect[3]);
    let flyer = el()
        .key("flyer")
        .absolute(rect[0], rect[1])
        .size(w, h)
        .radius(radius)
        .fill(t.sheet)
        .opacity(opacity)
        .child(
            el().absolute(0.0, 0.0)
                .size(w, h)
                .clip_rounded(radius)
                .child(paper.absolute(0.0, paper_dy).opacity(paper_opacity))
                .child(
                    canvas(art::flap(w, h, t))
                        .absolute(0.0, 0.0)
                        .size(w, h)
                        .opacity(flap_opacity),
                ),
        )
        .transition(Transition::none())
        .instant_changes()
        .a11y_hidden();
    Some(t.sheet_shadow(flyer))
}
