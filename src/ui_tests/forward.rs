//! A message forwarded in another, in a box on its sheet (`email_view.rs`,
//! `references/forwarded-outline.html`, Bead): Maria's note over Tom's notes, his in a hairline
//! box let out into the sheet's padding, his text where hers is, "Forwarded" on its line, its
//! header a memo (From, Sent, To), no one beside it in the margin. It's no stop: j, k, G and the
//! mouse over it go from message to message, the gold dot beside Maria's, and the keys act on
//! hers. A forward of a forward with nothing written over it: the message's memo alone, then one
//! forward's box under the other's, each with its subject where it isn't the thread's. The
//! message's attachments come with the last forward: their box is in its box, 12 in.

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
    // Two files with it, which the sample's hasn't.
    ui.execute(&format!(
        "INSERT INTO attachments (email_id, name, mime_type, size) VALUES \
         ({moodboard}, 'moodboard-v3.pdf', 'application/pdf', 4200000), \
         ({moodboard}, 'logo-variants.zip', 'application/zip', 12800000)"
    ));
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
    let files: Vec<i64> = ui
        .sql(&format!(
            "select id from attachments where email_id = {moodboard} order by id"
        ))
        .lines()
        .map(|id| id.parse().unwrap())
        .collect();
    let first = ui.at(&format!("attachment {}", files[0]));
    let second = ui.at(&format!("attachment {}", files[1]));
    let his_text = ui.at(&format!("text of {forward}"));
    ui.check(
        "its attachments under his text, the second under the first",
        first
            .zip(second)
            .zip(his_text)
            .is_some_and(|((first, second), text)| first.1 > text.1 && second.1 > first.1),
    )?;
    ui.check(
        "in his box, their box 12 in from his: the files 12 in from his text",
        ui.at(&format!("save all attachments of email {moodboard}"))
            .zip(ui.at(&format!("part of {forward}")))
            .is_some_and(|(all, part)| all.1 > part.1),
    )?;
    ui.shot("folded");
    ui.mouse_to(first.unwrap());
    ui.wait(ms(200));
    ui.shot("folded-attachments");
    ui.mouse_to((0, 0));

    ui.step("Her message alone: j passes his forward by, with nowhere else to go");
    ui.log_mark();
    ui.key("j");
    ui.wait(ms(300));
    ui.check("j: no stop on his forward", !ui.log_since("showed"))?;
    ui.check(
        "no gold dot: one message, nothing to go to",
        ui.at(&format!("gold dot on the sheet of email {moodboard}"))
            .is_none(),
    )?;
    let his = ui.at(&part).expect("his part");
    ui.mouse_to((his.0, his.1 + 60));
    ui.key_logs(
        "m",
        "m marks her message unread, the mouse over his part",
        &format!("marked email {moodboard} unread"),
    )?;
    ui.wait(ms(600));
    ui.shot("unread-corner");
    ui.key_logs(
        "m",
        "m again: read",
        &format!("marked email {moodboard} read"),
    )?;

    ui.step("Sarah answers in the thread: j, k and G go from message to message, past his forward");
    ui.log_mark();
    let answer = ui.deliver_reply(
        moodboard,
        "sarah@millerlabs.io",
        "Re: Moodboard for the new site",
        "All three, yes. The wave as a divider is lovely.",
    );
    ui.wait(ms(300));
    ui.check(
        "her answer under it, in the thread",
        ui.log_since(&format!("showed thread of email {moodboard}: 2 messages")),
    )?;
    let dot = ui.at(&format!("gold dot on the sheet of email {moodboard}"));
    let from = ui.at(&format!("memo's From names of {forward}"));
    ui.check(
        "the gold dot beside Maria's message, above his box",
        dot.zip(from).is_some_and(|(dot, from)| dot.1 < from.1),
    )?;
    ui.shot("dot-on-hers");
    ui.key_logs(
        "j",
        "j: past his forward, to Sarah's",
        &format!("showed email {answer} in its thread"),
    )?;
    let skipped = ui.log_since(&format!("showed {forward}"));
    ui.check("never his forward", !skipped)?;
    ui.key_logs(
        "k",
        "k: Maria's again, not his forward",
        &format!("showed email {moodboard} in its thread"),
    )?;
    ui.key_logs(
        "shift-g",
        "G: the last, Sarah's",
        &format!("showed email {answer} in its thread"),
    )?;
    ui.key_logs(
        "g",
        "g: the first, Maria's",
        &format!("showed email {moodboard} in its thread"),
    )?;
    ui.wait(ms(600));

    ui.step("The mouse over his part makes her message the current one: his part is hers");
    ui.key_logs(
        "j",
        "j: Sarah's, the bottom of Maria's sheet above it",
        &format!("showed email {answer} in its thread"),
    )?;
    ui.wait(ms(600));
    // Inside his box, which ends short of the bottom of Maria's sheet, in from its side.
    let corner = ui
        .at(&format!("bottom left corner of email {moodboard}"))
        .expect("the bottom of Maria's sheet");
    let his = (corner.0 + 60, corner.1 - 60);
    ui.log_mark();
    ui.mouse_to(his);
    ui.check(
        "over his part: Maria's",
        ui.log_since(&format!("showed email {moodboard} in its thread")),
    )?;
    ui.check("not his", !ui.log_since(&format!("showed {forward}")))?;
    ui.shot("mouse-on-his-part");
    let answer_text = ui
        .at(&format!("text of email {answer}"))
        .expect("Sarah's text");
    ui.log_mark();
    ui.mouse_to(answer_text);
    ui.check(
        "over Sarah's text: hers",
        ui.log_since(&format!("showed email {answer} in its thread")),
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
    ui.log_mark();
    ui.key("j j");
    ui.wait(ms(300));
    ui.check("j: neither forward a stop", !ui.log_since("showed"))?;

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
