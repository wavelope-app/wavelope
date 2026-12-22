//! A thread's page: its subject, a new sender's band, then each message under its writer, theirs
//! on the left and mine on the right, on a sheet with its memo, text, quote and attachments.

use rune::{
    Anim, Curve, Drag, Easing, El, Haptic, Phase, ScrollSpec, Span, TextStyle, Transition, Tx, col,
    el, rich, row, text,
};

use crate::art;
use crate::body::{self, Block};
use crate::mail::{Email, ME};
use crate::theme::{Theme, mix};
use crate::{Arrive, Drawer, EdgeBack, Filing, Page, Screen, State, when};

pub fn page(s: &State, id: i64, from: Drawer, key: u64, screen: &Screen, t: &Theme) -> El {
    let all: Vec<&Email> = s.mail.messages(id).collect();
    let subject = all.first().map(|e| e.subject.clone()).unwrap_or_default();
    let mut content = col().w_full().pt(screen.top + 46.0).pb(136.0).child(
        text(subject)
            .font(TextStyle::new(24.0, 700.0).lh(30.0))
            .color(t.text)
            .wrap()
            .mx(20.0)
            .role("heading"),
    );
    if let Some((c, _)) = s.band_closing {
        // Approved: the band folds away.
        let fold = Curve::Tween {
            duration: 0.28,
            easing: Easing::cubic(0.4, 0.0, 0.2, 1.0),
        };
        content = content.child(
            band(s, c, t)
                .animated_height(0.0, fold)
                .opacity(0.0)
                .opacity_motion(fold),
        );
    } else if let Some(c) = s.mail.new_sender_in(id) {
        content = content.child(band(s, c, t));
    }
    let scroll_key = format!("scroll-{key}");
    for e in &all {
        content = content
            .child(writer(s, e, key, &scroll_key, screen, t))
            .child(sheet(s, e, key, screen, t));
    }
    let scroll = col()
        .key(scroll_key.clone())
        .absolute(0.0, 0.0)
        .size(screen.w, screen.h)
        .scroll(ScrollSpec::default())
        .on_scroll_offset_state(|s: &mut State, pos, tx: &mut Tx| {
            let y = pos.offset[1];
            let (was, now) = (crate::list::fade(s.scroll_y), crate::list::fade(y));
            s.scroll_y = y;
            if was == now {
                tx.live_only();
            }
        })
        .child(content);
    let back_name = from.name();
    let back = row()
        .key(format!("back-{key}"))
        .absolute(6.0, screen.top)
        .h(44.0)
        .pl(4.0)
        .pr(12.0)
        .items_center()
        .gap(1.0)
        .radius(12.0)
        .child(art::glyph(&art::BACK, 24.0, 2.2, t.toolbar_text))
        .child(
            text(back_name)
                .font(TextStyle::new(17.0, 500.0))
                .color(t.toolbar_text),
        )
        .press_color(rune::Color {
            a: 0.55 * t.toolbar_text.a,
            ..t.toolbar_text
        })
        .role("button")
        .label(format!("Back to {back_name}"))
        .on_press(|s: &mut State, tx: &mut Tx| {
            if s.flight.is_none() {
                s.back(tx.clock());
            }
        });
    el().key(format!("page-{key}"))
        .absolute(0.0, 0.0)
        .size(screen.w, screen.h)
        .fill(t.background)
        .child(scroll)
        .child(crate::list::top_fade(
            screen,
            t,
            crate::list::fade(s.scroll_y),
        ))
        .child(back)
        .on_edge_drag(rune::SwipeEdge::Left, 22.0, edge_back)
}

/// A thread dragged from the screen's left edge goes back to its list past 110 points.
fn edge_back(s: &mut State, d: &mut Drag, tx: &mut Tx) {
    if s.flight.is_some() || !matches!(s.page, Page::Thread { .. }) {
        return;
    }
    let now = tx.clock();
    match d.phase {
        Phase::Down => {}
        Phase::Move => {
            let under = s.edge.map_or_else(|| s.take_key(), |e| e.under);
            s.edge = Some(EdgeBack {
                dx: d.dx.max(0.0),
                under,
                back_until: None,
            });
            tx.instant();
        }
        Phase::Up => {
            let Some(e) = s.edge else { return };
            if d.dx > 110.0 && !d.cancelled() {
                // The list under it is the page now, where it is; the thread goes on off.
                if let Page::Thread { from, .. } = s.page {
                    let (old, old_key) = (s.page, s.page_key);
                    s.page = Page::List(from);
                    s.page_key = e.under;
                    s.arrive = Arrive::Still;
                    s.leaving = Some(crate::Leaving {
                        page: old,
                        key: old_key,
                        how: Arrive::Pop,
                        until: now + 0.36,
                    });
                    s.edge = None;
                    s.entered();
                    tx.haptic(Haptic::Selection);
                }
            } else {
                s.edge = Some(EdgeBack {
                    dx: 0.0,
                    back_until: Some(now + 0.34),
                    ..e
                });
            }
            tx.animated();
        }
    }
}

/// A new sender: who, and Approve or Block. Approved, it folds away.
fn band(s: &State, contact: i64, t: &Theme) -> El {
    let address = s
        .mail
        .contact(contact)
        .map(|c| c.address.clone())
        .unwrap_or_default();
    let what = format!("New sender · {address}");
    let spans = vec![
        Span::new(0, "New sender".len())
            .weight(600.0)
            .color(t.new_sender),
        Span::new(what.len() - address.len(), what.len()).color(t.text),
    ];
    let button = |label: &'static str, color| {
        row()
            .grow(1.0)
            .h(44.0)
            .radius(11.0)
            .fill(t.sheet)
            .press_fill(t.hover)
            .center()
            .child(text(label).font(TextStyle::new(16.0, 600.0)).color(color))
            .role("button")
    };
    let approve =
        t.pill_shadow(button("Approve", t.text))
            .on_press(move |s: &mut State, tx: &mut Tx| {
                s.approve(contact, tx.clock());
            });
    let block =
        t.pill_shadow(button("Block", t.danger))
            .on_press(move |s: &mut State, tx: &mut Tx| {
                let Page::Thread { id, from } = s.page else {
                    return;
                };
                if s.flight.is_some() {
                    return;
                }
                let rect = s
                    .sheets
                    .get(&id_of_last(s, id))
                    .copied()
                    .unwrap_or([12.0, 200.0, 369.0, 400.0]);
                s.file(
                    id,
                    Filing::Blocked(contact),
                    rect,
                    false,
                    Some(from),
                    tx.clock(),
                );
                tx.haptic(Haptic::Impact(rune::ImpactStrength::Medium));
            });
    col()
        .key("band")
        .mt(14.0)
        .mx(12.0)
        .mb(2.0)
        .pt(12.0)
        .px(14.0)
        .pb(12.0)
        .radius(14.0)
        .fill(t.new_sender_bg)
        .border(1.0, t.new_sender_border)
        .clip_y()
        .child(
            row()
                .gap(10.0)
                .child(art::glyph(&art::SEARCH, 22.0, 2.0, t.new_sender).mt(1.0))
                .child(
                    col()
                        .shrink()
                        .child(
                            rich(what, spans)
                                .font(TextStyle::new(15.0, 400.0).lh(21.0))
                                .color(t.text)
                                .wrap(),
                        )
                        .child(
                            text("Nothing remote loads from their mail until you approve them.")
                                .font(TextStyle::new(13.5, 400.0).lh(19.0))
                                .color(t.secondary)
                                .wrap()
                                .mt(2.0),
                        ),
                ),
        )
        .child(row().gap(8.0).mt(12.0).child(approve).child(block))
        .transition(Transition::asymmetric(
            Transition::none(),
            Transition::opacity(),
        ))
        .transition_motion(
            Curve::Instant,
            Curve::Tween {
                duration: 0.28,
                easing: Easing::cubic(0.4, 0.0, 0.2, 1.0),
            },
        )
}

fn id_of_last(s: &State, thread: i64) -> i64 {
    s.mail.messages(thread).last().map_or(0, |e| e.id)
}

/// Who wrote a message, and when: theirs on the left, mine on the right.
fn writer(s: &State, e: &Email, key: u64, scroll: &str, screen: &Screen, t: &Theme) -> El {
    let mine = e.sent || e.from == ME;
    let contact = s.mail.contact(e.from);
    let new = !mine && s.mail.is_new(e.from);
    let name = if mine {
        "Me".to_string()
    } else {
        contact.map(|c| c.name.clone()).unwrap_or_default()
    };
    let who = col()
        .child(
            text(name)
                .font(TextStyle::new(15.5, 600.0).lh(20.0))
                .color(if new { t.new_sender } else { t.text }),
        )
        .child(
            text(when::long(e.at, s.now))
                .font(TextStyle::new(13.0, 400.0).lh(17.0))
                .color(t.secondary),
        );
    let who = if mine { who.items_end() } else { who };
    let picture = art::picture(contact, new, 34.0, t);
    let id = e.id;
    let mut r = row()
        .key(format!("writer-{key}-{id}"))
        .mt(22.0)
        .mx(16.0)
        .mb(9.0)
        .gap(10.0)
        .items_center();
    r = if mine {
        r.justify_end().child(who).child(picture)
    } else {
        r.child(picture).child(who)
    };
    if s.open_at != Some(id) {
        return r;
    }
    // The thread opens at its oldest unread message: its writer just under the bar.
    let (scroll, under_bar) = (scroll.to_string(), screen.top + 50.0);
    r.on_layout_tx(move |s: &mut State, rect, tx: &mut Tx| {
        tx.live_only();
        if s.open_at == Some(id) {
            s.open_at = None;
            if rect[1] > under_bar {
                tx.scroll_to_instant(scroll.clone(), 0.0, rect[1] - under_bar);
            }
        }
    })
}

/// A message on its sheet.
fn sheet(s: &State, e: &Email, key: u64, screen: &Screen, t: &Theme) -> El {
    let id = e.id;
    let unread = e.unread();
    let body = body::parse(&e.body);
    let mut sheet = col()
        .key(format!("sheet-{key}-{id}"))
        .mx(12.0)
        .pt(12.0)
        .px(18.0)
        .pb(34.0)
        .fill(t.sheet);
    sheet = t.sheet_shadow(sheet);
    sheet = sheet.child(memo(&e.to, t));
    sheet = sheet.child(text_of(&body, t));
    if let Some((header, said)) = &body.quote {
        let shown = s.quotes.contains(&id);
        sheet = sheet.child(quote_button(id, shown, t));
        if shown {
            let mut q = col()
                .mt(16.0)
                .pl(12.0)
                .border_sides([0.0, 0.0, 0.0, 2.0], t.border)
                .border_layout()
                .gap(10.0);
            q = q.child(paragraph(header, t.secondary, t, false));
            for p in said {
                q = q.child(paragraph(p, t.secondary, t, false));
            }
            sheet = sheet.child(q.key(format!("quote-{key}-{id}")));
        }
    }
    if !e.attachments.is_empty() {
        let n = e.attachments.len();
        let mut atts = col().mt(18.0).child(
            row()
                .items_center()
                .gap(6.0)
                .child(art::glyph(&art::CLIP, 14.0, 2.0, t.secondary))
                .child(
                    text(if n == 1 {
                        "1 attachment".to_string()
                    } else {
                        format!("{n} attachments")
                    })
                    .font(TextStyle::new(13.5, 600.0))
                    .color(t.secondary),
                ),
        );
        for a in &e.attachments {
            atts = atts.child(
                row()
                    .mt(8.0)
                    .py(10.0)
                    .px(12.0)
                    .gap(12.0)
                    .items_center()
                    .border(1.0, t.border)
                    .radius(10.0)
                    .child(art::glyph(&art::FILE, 20.0, 1.8, t.secondary))
                    .child(
                        col()
                            .shrink()
                            .child(
                                text(a.name.clone())
                                    .font(TextStyle::new(15.0, 500.0).lh(20.0))
                                    .color(t.text)
                                    .wrap(),
                            )
                            .child(
                                text(format!("{} · Not downloaded", when::size(a.size)))
                                    .font(TextStyle::new(12.5, 400.0).lh(17.0))
                                    .color(t.secondary),
                            ),
                    ),
            );
        }
        sheet = sheet.child(atts);
    }
    let counting = s.countdowns.get(&id).copied();
    let read_at = s.just_read.get(&id).copied();
    if counting.is_some() || read_at.is_some() {
        sheet = sheet.child(countdown(s.clock, counting, read_at, t));
    }
    if unread {
        sheet = sheet
            .child(crate::list::fold_corner(t).key(format!("fold-{id}")).pin(
                None,
                Some(0.0),
                Some(0.0),
                None,
            ))
            .child(
                crate::list::fold_corner(t)
                    .key(format!("fold-bl-{id}"))
                    .rotate(std::f32::consts::PI)
                    .pin(Some(0.0), None, None, Some(0.0)),
            );
    }
    // Where a message's end counts as read: under the bar at the top, over the drawers.
    let (top, bottom) = (
        screen.top + 44.0,
        screen.h - crate::chrome::drawers_bottom(screen) - 66.0,
    );
    if s.flight
        .as_ref()
        .is_some_and(|f| !f.row && f.thread == e.thread)
        && s.mail
            .messages(e.thread)
            .last()
            .is_some_and(|last| last.id == id)
    {
        // Flying off as an envelope.
        sheet = sheet.opacity(0.0).opacity_motion(Anim::INSTANT);
    }
    sheet.on_layout_tx(move |s: &mut State, rect, tx: &mut Tx| {
        tx.live_only();
        s.sheets.insert(id, rect);
        let end = rect[1] + rect[3];
        if unread && s.mail.emails.iter().any(|e| e.id == id && e.unread()) {
            let shown = end <= bottom && end >= top;
            if s.ends.get(&id) != Some(&shown) {
                s.ends.insert(id, shown);
                tx.request_poll();
            }
        }
    })
}

/// The last message's paper, what the envelope carries off.
pub fn paper(s: &State, thread: i64, t: &Theme) -> El {
    let Some(e) = s.mail.messages(thread).last() else {
        return el();
    };
    col()
        .pt(12.0)
        .px(18.0)
        .pb(34.0)
        .fill(t.sheet)
        .child(memo(&e.to, t))
        .child(text_of(&body::parse(&e.body), t))
}

/// "To you, Maria", over a line fading at its ends.
fn memo(to: &str, t: &Theme) -> El {
    let (mine, others) = body::recipients(to, "me@example.com");
    let mut names = vec![];
    if mine {
        names.push("you".to_string());
    }
    names.extend(others);
    let line = names.join(", ");
    let spans = if mine {
        vec![Span::new(0, 3).weight(700.0)]
    } else {
        vec![]
    };
    let clear = rune::Color {
        a: 0.0,
        ..t.separator
    };
    col()
        .pb(10.0)
        .mb(14.0)
        .child(
            row()
                .gap(10.0)
                .child(
                    text("To")
                        .font(TextStyle::new(14.5, 400.0).lh(20.0))
                        .color(t.secondary),
                )
                .child(
                    rich(line, spans)
                        .font(TextStyle::new(14.5, 400.0).lh(20.0))
                        .color(t.text)
                        .wrap()
                        .shrink(),
                ),
        )
        .child(
            el().pin(Some(0.0), None, Some(0.0), Some(0.0))
                .h(1.0)
                .linear_gradient(
                    std::f32::consts::FRAC_PI_2,
                    [
                        (0.0, clear),
                        (0.14, t.separator),
                        (0.86, t.separator),
                        (1.0, clear),
                    ],
                ),
        )
}

/// The message's own words: paragraphs, lists and its signature.
fn text_of(b: &body::Body, t: &Theme) -> El {
    let mut c = col().gap(13.0);
    for block in &b.blocks {
        c = c.child(match block {
            Block::Paragraph(p) => paragraph(p, t.text, t, true),
            Block::List(items) => {
                let mut l = col().pl(22.0);
                for i in items {
                    l = l.child(
                        el().child(
                            text("•")
                                .font(TextStyle::new(17.0, 400.0).lh(26.0))
                                .color(t.text)
                                .absolute(-14.0, 0.0),
                        )
                        .child(paragraph(i, t.text, t, true)),
                    );
                }
                l
            }
            Block::Signature(sig) => paragraph(sig, t.secondary, t, false),
        });
    }
    c
}

fn paragraph(p: &str, color: rune::Color, t: &Theme, links: bool) -> El {
    let spans: Vec<Span> = if links {
        body::links(p)
            .into_iter()
            .map(|r| Span {
                underline: Some(t.link_line),
                ..Span::new(r.start, r.end).color(t.link)
            })
            .collect()
    } else {
        vec![]
    };
    rich(p.to_string(), spans)
        .font(TextStyle::new(17.0, 400.0).lh(26.0))
        .color(color)
        .wrap()
        .w_full()
        .selectable(true)
}

/// The round button that shows a reply's quote, turning down as it opens.
fn quote_button(id: i64, shown: bool, t: &Theme) -> El {
    el().mt(14.0)
        .size(32.0, 32.0)
        .radius(16.0)
        .fill(t.quote_button)
        .box_shadow(rune::Shadow {
            x: 0.0,
            y: 0.0,
            blur: 0.0,
            spread: 2.0,
            color: t.pill_line,
            inset: true,
        })
        .center()
        .child(
            art::glyph(&art::CHEVRONS, 17.0, 2.4, t.accent)
                .rotate(if shown {
                    std::f32::consts::FRAC_PI_2
                } else {
                    0.0
                })
                .rotate_motion(Curve::Tween {
                    duration: 0.14,
                    easing: Easing::EASE,
                })
                .key(format!("chevrons-{id}")),
        )
        .press_scale(0.94)
        .role("button")
        .label(if shown {
            "Hide quoted text"
        } else {
            "Show quoted text"
        })
        .on_press(move |s: &mut State, _tx: &mut Tx| {
            if !s.quotes.remove(&id) {
                s.quotes.insert(id);
            }
        })
}

/// "Marking as read" under the message, a ring filling over 3 seconds, fading once it's read.
fn countdown(clock: f64, since: Option<f64>, read_at: Option<f64>, t: &Theme) -> El {
    let progress = match (since, read_at) {
        (_, Some(_)) => 1.0,
        (Some(at), None) => ((clock - at) / 3.0).clamp(0.0, 1.0) as f32,
        _ => 0.0,
    };
    let fading = read_at.map_or(1.0, |at| {
        (1.0 - ((clock - at - 0.5) / 0.2).clamp(0.0, 1.0)) as f32
    });
    let track = mix(
        t.success,
        rune::Color {
            a: 0.0,
            ..t.success
        },
        0.75,
    );
    let success = t.success;
    let ring = el().size(13.0, 13.0).shape_with(move |[w, h], _| {
        let (cx, cy, r) = (w / 2.0, h / 2.0, 5.5);
        let mut s = rune::Shape::new().stroke(circle_points(cx, cy, r, 0.0, 1.0), 2.0, track);
        if progress > 0.0 {
            s = s.stroke(circle_points(cx, cy, r, 0.0, progress), 2.0, success);
        }
        s
    });
    row()
        .pin(Some(30.0), None, None, Some(7.0))
        .items_center()
        .gap(6.0)
        .child(ring)
        .child(
            text("Marking as read")
                .font(TextStyle::new(13.0, 500.0))
                .color(t.success),
        )
        .opacity(fading)
        .transition(Transition::opacity())
        .transition_motion(
            Curve::Tween {
                duration: 0.2,
                easing: Easing::EASE_OUT,
            },
            Anim::INSTANT,
        )
        .a11y_hidden()
}

/// Points along a circle from its top, clockwise, from `from` to `to` of the way round.
fn circle_points(cx: f32, cy: f32, r: f32, from: f32, to: f32) -> Vec<[f32; 2]> {
    let steps = ((to - from) * 48.0).ceil().max(2.0) as usize;
    (0..=steps)
        .map(|i| {
            let a = (from + (to - from) * i as f32 / steps as f32) * std::f32::consts::TAU
                - std::f32::consts::FRAC_PI_2;
            [cx + r * a.cos(), cy + r * a.sin()]
        })
        .collect()
}
