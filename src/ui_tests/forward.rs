//! A message forwarded in another, in a box on its sheet (`email_view.rs`,
//! `references/forwarded-outline.html`, Bead): Maria's note over Tom's notes, his in a hairline
//! box let out into the sheet's padding, his text where hers is, "Forwarded" on its line, its
//! header a memo (From, Sent, To), no one beside it in the margin. j and k stop on it, the gold
//! dot on its line, the mouse over it too, and the keys act on Maria's message. A forward of a
//! forward with nothing written over it: the message's memo alone, then one forward's box under
//! the other's, each with its subject where it isn't the thread's.

use std::time::Duration;

use super::{Checked, Ui};
use crate::store::Mailbox;

/// Selects message `id` in the list shown, from its top, with j: `false` if it isn't there.
fn select(ui: &mut Ui, id: i64) -> bool {
    ui.key("g");
    for _ in 0..30 {
        if ui.selected() == Some(id) {
            return true;
        }
        ui.key("j");
    }
    false
}

/// Whether `what` was drawn below `other` (both logged where they are).
fn below(ui: &Ui, what: &str, other: &str) -> bool {
    match (ui.at(what), ui.at(other)) {
        (Some(what), Some(other)) => what.1 > other.1,
        _ => false,
    }
}

/// The sum of a color's channels: the lower, the darker.
fn darkness(color: [u8; 3]) -> i32 {
    -color.iter().map(|&channel| channel as i32).sum::<i32>()
}

/// Whether the gold dot at `dot` is on its box's line: gold; the line going on above and below
/// it, darker than the sheet beside it; the sheet round the dot, parting the line.
fn on_the_line(ui: &mut Ui, dot: (i32, i32)) -> bool {
    let gold = ui.color_at(dot);
    let line = (-1..=1)
        .map(|dx| darkness(ui.color_at((dot.0 + dx, dot.1 + 24))))
        .max()
        .unwrap_or(i32::MIN);
    let sheet = ui.color_at((dot.0 + 12, dot.1 + 24));
    let ring = ui.color_at((dot.0, dot.1 - 6));
    let beside = ui.color_at((dot.0 + 12, dot.1 - 6));
    gold[0] as i32 > gold[2] as i32 + 40
        && line > darkness(sheet) + 30
        && (0..3).all(|i| ring[i].abs_diff(beside[i]) <= 6)
}

/// Tom forwarding Lukas's quote to Maria, who forwards it on with nothing written over it.
const QUOTE: &str = "---------- Forwarded message ---------\nFrom: Tom Baker \
                     <tom@acme-design.com>\nDate: Sun, Dec 13, 2026 at 9:40 AM\nSubject: Fwd: \
                     Quote: brochures A5\nTo: Maria Chen <maria@acme-design.com>\n\n\nMaria,\n\n\
                     The printer's quote, below. Higher than last year's: the paper, mostly.\n\n\
                     Tom\n\n---------- Forwarded message ---------\nFrom: Lukas Horák \
                     <lukas@tlaciaren-horak.sk>\nDate: Sat, Dec 12, 2026 at 2:05 PM\nSubject: \
                     Quote: brochures A5\nTo: Tom Baker <tom@acme-design.com>\n\n\nHello Tom,\n\n\
                     As promised: 500 brochures, A5, 24 pages on 150 g matt paper.\n\nLukas Horák\n";

pub fn run(ui: &mut Ui) -> Checked {
    let ms = Duration::from_millis;
    let moodboard = ui.id_of("Moodboard for the new site");

    ui.step("Maria's note, and Tom's notes she forwards in a box under it on the same sheet");
    let found = select(ui, moodboard);
    ui.check("Maria's moodboard message, in the inbox", found)?;
    ui.log_mark();
    ui.key("enter");
    ui.wait(ms(500));
    ui.check(
        "its memo, Tom's forward's: from him, when, to Maria (the subject is the thread's)",
        ui.log_since(&format!(
            "forward 1 of email {moodboard}: from Tom Baker; sent Monday, 7 December 2026 at \
             16:12; to Maria Chen"
        )),
    )?;
    let forward = format!("forward 1 of email {moodboard}");
    let part = format!("part of {forward}");
    ui.check(
        "his box under her text",
        below(ui, &part, &format!("text of email {moodboard}")),
    )?;
    ui.check(
        "his text under his memo's",
        below(
            ui,
            &format!("text of {forward}"),
            &format!("memo's To names of {forward}"),
        ),
    )?;
    ui.check(
        "his memo's From and Sent over its To",
        below(
            ui,
            &format!("memo's To names of {forward}"),
            &format!("memo's Sent names of {forward}"),
        ) && below(
            ui,
            &format!("memo's Sent names of {forward}"),
            &format!("memo's From names of {forward}"),
        ),
    )?;
    let his = ui.at(&format!("text of {forward}"));
    let hers = ui.at(&format!("text of email {moodboard}"));
    let picture = ui.at(&format!("picture of email {moodboard}"));
    ui.check(
        "his text where hers is",
        his.zip(hers).is_some_and(|(his, hers)| his.0 == hers.0),
    )?;
    ui.check(
        "no one beside his box in the margin: hers is the only picture, beside her memo",
        picture
            .zip(hers)
            .is_some_and(|(picture, hers)| picture.1 < hers.1),
    )?;
    ui.shot("folded");

    ui.step("j and k stop on the forward; the keys act on her message");
    ui.key_logs("j", "j: Tom's forward", &format!("showed {forward}"))?;
    ui.wait(ms(600));
    let dot = ui.at(&format!("gold dot on {forward}"));
    let from = ui.at(&format!("memo's From names of {forward}"));
    let on_it = dot.is_some_and(|dot| on_the_line(ui, dot));
    ui.check("the gold dot on his box's line", on_it)?;
    ui.check(
        "level with his memo's first row",
        // The names logged where they start: their row's middle half its line further down.
        dot.zip(from).is_some_and(|(dot, from)| {
            let middle = from.1 + (crate::memo::LINE_HEIGHT * crate::theme::UI_SCALE / 2.) as i32;
            dot.1.abs_diff(middle) <= 2
        }),
    )?;
    ui.shot("on-the-forward");
    ui.log_mark();
    ui.key("j");
    ui.check(
        "j again: nowhere further (it's the last stop)",
        !ui.log_since("showed"),
    )?;
    ui.key_logs(
        "m",
        "m marks her message unread, from his part",
        &format!("marked email {moodboard} unread"),
    )?;
    ui.wait(ms(600));
    ui.shot("unread-corner-on-his-part");
    ui.key_logs(
        "m",
        "m again: read",
        &format!("marked email {moodboard} read"),
    )?;
    ui.key_logs(
        "k",
        "k: back to her note",
        &format!("showed email {moodboard} in its thread"),
    )?;
    ui.key_logs(
        "shift-g",
        "G: the last stop, his",
        &format!("showed {forward}"),
    )?;
    ui.key_logs(
        "g",
        "g: the first, hers",
        &format!("showed email {moodboard} in its thread"),
    )?;
    ui.wait(ms(600));

    ui.step("The mouse over his part makes it the current stop, over hers, hers");
    let his = ui.at(&part).expect("his part");
    ui.log_mark();
    ui.mouse_to((his.0, his.1 + 60));
    ui.check(
        "over his part: his",
        ui.log_since(&format!("showed {forward}")),
    )?;
    let hers = ui
        .at(&format!("text of email {moodboard}"))
        .expect("her text");
    ui.log_mark();
    ui.mouse_to(hers);
    ui.check(
        "over her text: hers",
        ui.log_since(&format!("showed email {moodboard} in its thread")),
    )?;
    ui.mouse_to((his.0, his.1 + 2000));
    ui.key_logs("escape", "Escape: the list", "showed list")?;

    ui.step("A forward of a forward with nothing written over it");
    ui.log_mark();
    let quote = ui.deliver_written(
        Mailbox::Inbox,
        "maria@acme-design.com",
        "Brochures for the launch",
        QUOTE,
    );
    let found = select(ui, quote);
    ui.check("Maria's forward, come in", found)?;
    ui.log_mark();
    ui.key("enter");
    ui.wait(ms(500));
    ui.check(
        "Tom's, with its subject (not the thread's)",
        ui.log_since(&format!(
            "forward 1 of email {quote}: from Tom Baker; sent Sunday, 13 December 2026 at 09:40; \
             to Maria Chen; subject Fwd: Quote: brochures A5"
        )),
    )?;
    ui.check(
        "the printer's in it, by name: no contact",
        ui.log_since(&format!(
            "forward 2 of email {quote}: from Lukas Horák; sent Saturday, 12 December 2026 at \
             14:05; to Tom Baker; subject Quote: brochures A5"
        )),
    )?;
    ui.check(
        "her part, her memo alone: no text",
        ui.at(&format!("text of email {quote}")).is_none(),
    )?;
    ui.check(
        "the printer's box under Tom's",
        below(
            ui,
            &format!("part of forward 2 of email {quote}"),
            &format!("text of forward 1 of email {quote}"),
        ),
    )?;
    ui.shot("nothing-written");
    ui.key_logs(
        "j",
        "j: Tom's",
        &format!("showed forward 1 of email {quote}"),
    )?;
    ui.key_logs(
        "j",
        "j: the printer's",
        &format!("showed forward 2 of email {quote}"),
    )?;
    ui.wait(ms(600));
    let dot = ui.at(&format!("gold dot on forward 2 of email {quote}"));
    let on_it = dot.is_some_and(|dot| on_the_line(ui, dot));
    ui.check("the gold dot on the printer's box's line", on_it)?;
    ui.shot("the-printers");
    ui.key_logs(
        "k",
        "k: Tom's again",
        &format!("showed forward 1 of email {quote}"),
    )?;

    ui.step("f forwards it on: what's written, the signature, then the message under it");
    ui.key_logs("f", "f forwards Maria's message", "opened compose (Forward")?;
    ui.wait(ms(500));
    ui.type_text("peter@horvath.sk");
    // Past the subject, to the text above the message forwarded.
    ui.key("tab tab");
    ui.type_text("Pozri.");
    ui.key_logs(
        "down down",
        "↓ from the text's last line goes into the message forwarded, under the signature",
        "compose: cursor under the signature",
    )?;
    ui.key("up");
    ui.shot("forwarding");
    ui.log_mark();
    ui.key("cmd-enter");
    ui.wait(ms(300));
    let sent = ui.log_since("sent email");
    ui.check("⌘Return sends it", sent)?;
    let body = ui.sql("select body from emails where subject = 'Fwd: Brochures for the launch'");
    let lines: Vec<&str> = body.lines().collect();
    let marker = lines
        .iter()
        .position(|line| line.starts_with("---------- Forwarded"));
    let signed = lines.starts_with(&["Pozri.", "", "-- "])
        && marker.is_some_and(|at| at > 3 && lines[at - 1].is_empty())
        && marker.is_some_and(|at| lines[3..at - 1].iter().all(|line| !line.is_empty()));
    if !signed {
        println!("    {body:?}");
    }
    ui.check(
        "sent as what's written, the signature, a blank line, then the message forwarded",
        signed,
    )?;
    let from = marker.and_then(|at| lines.get(at + 1));
    ui.check(
        "Maria's, from her",
        from.is_some_and(|line| line.starts_with("From: Maria Chen")),
    )?;
    Ok(())
}
