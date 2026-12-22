//! A drawer's list: its name big over it, its line under it in its colour, drawn in as it opens;
//! a sheet for each thread, newest first. A row dragged sideways goes toward its drawer.

use rune::{
    Anim, Curve, Cx, Drag, Easing, El, Haptic, ImpactStrength, InlineAlign, InlineBox, InlineIcon,
    Phase, ScrollSpec, Span, Spring, TextStyle, Transition, Tx, col, el, row, text,
};

use crate::art;
use crate::body;
use crate::mail::ME;
use crate::theme::{Theme, mix};
use crate::{Drawer, Filing, Screen, State, Swipe, when};

/// How far a row goes before it's armed: of its width.
const ARM: f32 = 0.38;

pub fn page(s: &State, d: Drawer, key: u64, screen: &Screen, t: &Theme, _cx: &mut Cx<State>) -> El {
    let mut ids = s.mail.threads_in(d.mailbox());
    // A row flying to its drawer stays, closing up behind its envelope.
    if let Some(f) = &s.flight
        && f.row
        && !ids.contains(&f.thread)
        && s.page == crate::Page::List(d)
    {
        ids.push(f.thread);
        ids.sort_by_key(|&id| std::cmp::Reverse(s.mail.latest(id)));
    }
    let scroll_key = format!("scroll-{key}");
    let mut content = col()
        .w_full()
        .pt(screen.top + 10.0)
        .px(12.0)
        .pb(132.0)
        .child(title(s, d, key, t));
    if ids.is_empty() {
        content = content.child(
            col()
                .w_full()
                .items_center()
                .pt(96.0)
                .child(art::empty(d, t))
                .child(
                    text(d.empty())
                        .font(TextStyle::new(18.0, 600.0))
                        .color(t.heading)
                        .mt(18.0),
                ),
        );
    } else {
        for id in ids {
            content = content.child(row_el(s, id, d, key, t));
        }
    }
    let scrolled = s.scroll_y;
    let saved = s.scrolled.get(&d).copied().unwrap_or(0.0);
    let scroll = col()
        .key(scroll_key.clone())
        .absolute(0.0, 0.0)
        .size(screen.w, screen.h)
        .scroll(ScrollSpec::default())
        .on_scroll_offset_state(move |s: &mut State, pos, tx: &mut Tx| {
            let y = pos.offset[1];
            s.scrolled.insert(d, y);
            // Only the fade and the bar's title follow the scroll: a new view only when they change.
            let (was, now) = (fade(s.scroll_y), fade(y));
            let (was_past, past) = (s.scroll_y > 62.0, y > 62.0);
            s.scroll_y = y;
            if was == now && was_past == past {
                tx.live_only();
            }
        })
        .on_mount(move |_: &mut State, tx: &mut Tx| {
            if saved > 0.0 {
                tx.scroll_to_instant(scroll_key.clone(), 0.0, saved);
            }
        })
        .child(content);
    el().key(format!("page-{key}"))
        .absolute(0.0, 0.0)
        .size(screen.w, screen.h)
        .fill(t.background)
        .child(scroll)
        .child(top_fade(screen, t, fade(scrolled)))
        .child(
            row()
                .absolute(0.0, screen.top)
                .size(screen.w, 44.0)
                .center()
                .child(
                    text(d.name())
                        .font(TextStyle::new(17.0, 600.0))
                        .color(t.heading)
                        .opacity(if scrolled > 62.0 { 1.0 } else { 0.0 })
                        .opacity_motion(Curve::Tween {
                            duration: 0.18,
                            easing: Easing::EASE_OUT,
                        }),
                )
                .a11y_hidden(),
        )
}

/// How much the page fades under the status bar: as it scrolls under it, in steps of a tenth.
pub fn fade(y: f32) -> f32 {
    ((y / 24.0).clamp(0.0, 1.0) * 10.0).round() / 10.0
}

/// The page fading into the status bar and the bar under it, as the Mac's toolbar fades.
pub fn top_fade(screen: &Screen, t: &Theme, opacity: f32) -> El {
    let clear = rune::Color {
        a: 0.0,
        ..t.background
    };
    el().absolute(0.0, 0.0)
        .size(screen.w, screen.top + 52.0)
        .linear_gradient(
            std::f32::consts::PI,
            [(0.0, t.background), (0.58, t.background), (1.0, clear)],
        )
        .opacity(opacity)
        .a11y_hidden()
}

/// The drawer's name, centred, its line under it in the drawer's colour, drawn in from the left
/// as the list opens. A long press puts the mail back as it came.
fn title(s: &State, d: Drawer, key: u64, t: &Theme) -> El {
    let (_, _, stroke) = t.drawer(d.color());
    let style = TextStyle::new(30.0, 700.0).lh(36.0);
    let name = text(d.name()).font(style).color(t.heading).role("heading");
    // The line runs 8 past the name each side: the name is padded by 8, the line as wide.
    let line = art::underline(stroke)
        .key(format!("line-{key}"))
        .transition(Transition::asymmetric(
            Transition::reveal(rune::Edge::Leading),
            Transition::none(),
        ))
        .transition_motion(
            Curve::Tween {
                duration: 0.55,
                easing: Easing::cubic(0.3, 0.7, 0.3, 1.0),
            },
            Curve::Instant,
        );
    let _ = s;
    row().w_full().justify_center().pb(24.0).child(
        el().key(format!("title-{key}"))
            .px(8.0)
            .child(name)
            .child(line.absolute(0.0, 36.0 - 3.25).w_full())
            .on_long_press(|s: &mut State, _, tx: &mut Tx| {
                tx.haptic(Haptic::Impact(ImpactStrength::Medium));
                s.reset(tx.clock());
            }),
    )
}

/// A thread's row: a sheet with the subject, when, and its writer › the start of the text.
fn row_el(s: &State, id: i64, d: Drawer, key: u64, t: &Theme) -> El {
    let (left, right) = d.targets();
    let swipe = s.swipe.filter(|w| w.thread == id);
    let dx = swipe.map_or(0.0, |w| w.dx);
    let flying = s.flight.as_ref().is_some_and(|f| f.row && f.thread == id);
    let mut card = card(s, id, t).key(format!("card-{key}-{id}"));
    card = card.offset(dx, 0.0).offset_motion(Spring::new(0.32, 0.25));
    if flying {
        card = card.opacity(0.0).opacity_motion(Anim::INSTANT);
    } else {
        card = card.on_press(move |s: &mut State, tx: &mut Tx| {
            if s.flight.is_none() {
                s.go(
                    crate::Page::Thread { id, from: d },
                    crate::Arrive::Push,
                    tx.clock(),
                );
            }
        });
    }
    let mut row = el().key(format!("row-{key}-{id}")).w_full().pb(10.0);
    if let Some(w) = swipe
        && (w.dx != 0.0 || w.back_until.is_some())
    {
        let side = if w.dx < 0.0 { left } else { right };
        row = row.child(track(side, w.dx < 0.0, w.armed, t));
    }
    row = row.child(card);
    if flying {
        // The rows under it close up once it's an envelope.
        let shrunk = s.flight.as_ref().is_some_and(|f| f.shrunk);
        if shrunk {
            let close = Curve::Tween {
                duration: 0.3,
                easing: Easing::cubic(0.4, 0.0, 0.2, 1.0),
            };
            row = row.animated_height(0.0, close).clip_y();
        }
    } else {
        row = row
            .on_drag(move |s: &mut State, drag: &mut Drag, tx: &mut Tx| {
                swipe_row(s, id, left, right, drag, tx)
            })
            .claims_drag_axis(true);
    }
    if s.restored.is_some_and(|(r, _)| r == id) {
        row = row
            .transition(Transition::scale(0.96).combined(Transition::opacity()))
            .transition_motion(
                Curve::Tween {
                    duration: 0.26,
                    easing: Easing::EASE_OUT,
                },
                Curve::Instant,
            );
    }
    row
}

fn swipe_row(s: &mut State, id: i64, left: Drawer, right: Drawer, d: &mut Drag, tx: &mut Tx) {
    if s.flight.is_some() {
        return;
    }
    match d.phase {
        Phase::Down => {}
        Phase::Move => {
            let dx = d.dx;
            let armed = dx.abs() > d.w * ARM;
            let was = s.swipe.filter(|w| w.thread == id && w.back_until.is_none());
            let was_armed = was.is_some_and(|w| w.armed && (w.dx < 0.0) == (dx < 0.0));
            if armed && !was_armed {
                tx.haptic(Haptic::Impact(ImpactStrength::Light));
            }
            s.swipe = Some(Swipe {
                thread: id,
                dx,
                armed,
                back_until: None,
            });
        }
        Phase::Up => {
            let now = tx.clock();
            let swipe = s.swipe.filter(|w| w.thread == id && w.back_until.is_none());
            match swipe {
                Some(w) if w.armed && !d.cancelled() => {
                    let to = if w.dx < 0.0 { left } else { right };
                    // The card where it is: the row's place, moved by the drag.
                    let origin = [d.window[0] - d.x, d.window[1] - d.y];
                    let rect = [origin[0] + w.dx, origin[1], d.w, d.h - 10.0];
                    s.file(id, Filing::Drawer(to), rect, true, None, now);
                }
                Some(w) => {
                    s.swipe = Some(Swipe {
                        dx: 0.0,
                        armed: false,
                        back_until: Some(now + 0.34),
                        ..w
                    });
                }
                None => {}
            }
            tx.animated();
        }
    }
}

/// Under a dragged row: where it goes, its colour, icon and name, the icon growing once armed.
fn track(to: Drawer, to_left: bool, armed: bool, t: &Theme) -> El {
    let (front, ink, _) = t.drawer(to.color());
    let glyph = art::glyph(to.icon(), 22.0, 2.0, ink)
        .scale(if armed { 1.22 } else { 1.0 })
        .scale_motion(Spring::new(0.16, 0.45));
    let name = text(to.name()).font(TextStyle::new(15.5, 600.0)).color(ink);
    let mut r = row()
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .items_center()
        .gap(8.0)
        .px(24.0)
        .fill(front);
    // The track's height is the card's: the row's padding under it is the gap to the next.
    r = r.mb(10.0);
    if to_left {
        r.justify_end().child(name).child(glyph)
    } else {
        r.child(glyph).child(name)
    }
    .a11y_hidden()
}

/// The sheet itself; the envelope carries it too.
pub fn card(s: &State, id: i64, t: &Theme) -> El {
    let all: Vec<&crate::mail::Email> = s.mail.messages(id).collect();
    let Some(rep) = s.mail.representative(id) else {
        return el();
    };
    let unread = s.mail.thread_unread(id);
    let subject = all.first().map(|e| e.subject.as_str()).unwrap_or("");
    let attachments = all.iter().any(|e| !e.attachments.is_empty());
    let when = s
        .mail
        .latest(id)
        .map(|at| when::short(at, s.now))
        .unwrap_or_default();

    let mut head = row().w_full().items_center().gap(6.0).pr(10.0).child(
        text(subject.to_string())
            .font(TextStyle::new(17.0, if unread { 700.0 } else { 400.0 }).lh(23.0))
            .color(t.text)
            .truncate()
            .shrink()
            .min_w(0.0),
    );
    if all.len() > 1 {
        head = head.child(chip(all.len(), t));
    }
    if attachments {
        head = head.child(art::glyph(&art::CLIP, 15.0, 2.0, t.icon));
    }
    head = head.child(el().grow(1.0)).child(
        text(when)
            .font(TextStyle::new(13.0, 400.0))
            .color(t.secondary)
            .pl(2.0),
    );

    let from = rep.from;
    let contact = s.mail.contact(from);
    let name = if from == ME {
        "Me".to_string()
    } else {
        contact.map(|c| c.name.clone()).unwrap_or_default()
    };
    let new = s.mail.is_new(from);
    let snippet = body::snippet(&rep.body);
    let line = format!("{name}{snippet_sep}{snippet}", snippet_sep = " ");
    let name_end = name.len();
    let spans =
        vec![
            Span::new(0, name_end)
                .weight(500.0)
                .color(if new { t.new_sender } else { t.text }),
        ];
    let snip = rune::rich(line, spans)
        .font(TextStyle::new(15.0, 400.0).lh(21.0))
        .color(t.heading)
        .max_lines(2)
        .w_full()
        .mt(5.0)
        .inline(
            0,
            InlineBox::new(26.0, 20.0).align(InlineAlign::TextCenter),
            el().size(26.0, 20.0)
                .child(crate::art::picture(contact, new, 20.0, t)),
        )
        .inline_icon(
            name_end,
            InlineIcon::glyph(&art::CHEVRON)
                .size(13.0)
                .gap(3.0)
                .color(t.placeholder),
        );

    let mut card = col()
        .w_full()
        .pt(13.0)
        .px(16.0)
        .pb(14.0)
        .fill(t.sheet)
        .press_fill(mix(t.sheet, t.hover, 0.6))
        .child(head)
        .child(snip)
        .role("button")
        .label(format!("{subject}, {name}"));
    card = t.card_shadow(card);
    if unread {
        card = card.child(fold_corner(t).pin(None, Some(0.0), Some(0.0), None));
    }
    card
}

/// An unread sheet's corner, which unfolds as it's read.
pub fn fold_corner(t: &Theme) -> El {
    art::fold(22.0, false, t)
        .transition(Transition::scale(0.2).combined(Transition::opacity()))
        .transition_motion(
            Curve::Instant,
            Curve::Tween {
                duration: 0.52,
                easing: Easing::EASE_OUT,
            },
        )
}

/// How many messages a thread has, on a little stack of pages.
fn chip(n: usize, t: &Theme) -> El {
    let page = |e: El| {
        e.min_w(19.0)
            .h(18.0)
            .radius(5.0)
            .border(1.3, t.border)
            .fill(t.sheet)
    };
    el().child(page(el()).absolute(2.5, -2.5))
        .child(
            page(row()).px(5.0).center().child(
                text(n.to_string())
                    .font(TextStyle::new(11.5, 700.0))
                    .color(t.secondary),
            ),
        )
        .a11y_hidden()
}
