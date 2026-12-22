//! The archive: a page at a time under date headings (more as it scrolls, the rest with G), l and
//! h by date; its thread of long messages placed by j and k (a short one a little above the middle
//! of the page, a long one at its top), the long unread answer marked read only once G has gone to
//! its end; ⌃U and ⌃D gliding half a page in a thread and in a list, the current message and the
//! selection going as far (j going on from there; a nudge of the mouse leaving it); `a` on what's
//! archived already shaking it; m folding a corner and unfolding it. What moves is drawn on the
//! real clock, frames drawn as real time passes (`Ui::wait`).

use std::time::Duration;

use super::{Checked, MAIL, Ui};

pub fn run(ui: &mut Ui) -> Checked {
    let (width, height) = (ui.width(), ui.height());
    let ms = Duration::from_millis;

    ui.step("The archive: under date headings, a page at a time as it scrolls; l and h by date");
    ui.log_mark();
    ui.key("shift-a");
    ui.wait(ms(120));
    ui.shot("tab-pill-sliding");
    let shown = ui.log_since("showed tab archive");
    ui.check("⇧A shows the archive", shown)?;
    let loaded = ui.log_since("loaded 100 emails in archive");
    ui.check("its first page", loaded)?;
    ui.wait(ms(500));
    ui.shot("archive");
    let newest = ui.selected().expect("a message selected");
    ui.key("l");
    let next = ui.selected();
    ui.check(
        "l jumps to the next date's first message",
        next.is_some() && next != Some(newest),
    )?;
    ui.key("h");
    let selected = ui.selected();
    ui.equals("h back to the first date's", selected, Some(newest))?;
    ui.key_logs(
        "enter",
        "Return opens a message, on its sheet",
        "opened email",
    )?;
    let pulled_out = ui.pulled_out();
    ui.equals(
        "the archive's drawer stays pulled out",
        pulled_out.as_str(),
        "archive",
    )?;
    ui.wait(ms(500));
    ui.shot("archived-message");

    ui.step(
        "A thread of long messages: j and k put a message a little above the middle of the page, or at its top if it's taller",
    );
    let roadmap = ui.id_of("Roadmap for 2027");
    let reply = |mailbox: &str| {
        format!(
            "select id from {MAIL} where subject = 'Re: Roadmap for 2027' and mailbox = '{mailbox}'"
        )
    };
    let question: i64 = ui.sql(&reply("sent")).parse().unwrap();
    let answer: i64 = ui.sql(&reply("archive")).parse().unwrap();
    let thread = ui.log_has(&format!("showed thread of email {answer}: 3 messages"));
    ui.check(
        "the newest in the archive is Sarah's answer, in its thread",
        thread,
    )?;
    // All of it archived: a does nothing (it doesn't go back to the inbox); the message shakes.
    ui.key_logs(
        "a",
        "a on it, archived already, does nothing",
        &format!("refused archive of email {answer}"),
    )?;
    let shook = ui.log_since(&format!("shook email {answer}"));
    ui.check("it shakes", shook)?;
    let mailbox = ui.mailbox_of(answer);
    ui.equals("still in the archive", mailbox.as_str(), "archive")?;
    let left = ui.log_since("showed list");
    ui.check("still on its page", !left)?;
    ui.wait(ms(500));
    ui.key_logs(
        "k",
        "k: the question before it",
        &format!("showed email {question} in its thread"),
    )?;
    ui.wait(ms(800));
    let at = ui.sheet_at(question);
    ui.check(
        "shorter than the page, it's a little above the middle of it",
        at.is_some_and(|y| y > height / 4),
    )?;
    ui.shot("thread-middle");
    ui.key_logs(
        "k",
        "k: the roadmap, the first",
        &format!("showed email {roadmap} in its thread"),
    )?;
    ui.wait(ms(800));
    let at = ui.sheet_at(roadmap);
    ui.check(
        "at the top of everything",
        at.is_some_and(|y| y < height / 4),
    )?;
    ui.key_logs(
        "j j",
        "j j: the answer again",
        &format!("showed email {answer} in its thread"),
    )?;
    ui.wait(ms(800));
    let at = ui.sheet_at(answer);
    ui.check(
        "taller than the page, it's at its top",
        at.is_some_and(|y| y < 150),
    )?;
    ui.shot("thread-top");
    let marking = ui.log_has(&format!("marking email {answer} as read"));
    ui.check(
        "unread, the bottom of its sheet not on the page yet, it isn't being marked read",
        !marking,
    )?;
    let seen = ui.seen_of(answer);
    ui.equals("and it's still unread", seen.as_str(), "0")?;
    ui.log_mark();
    ui.key("shift-g");
    ui.wait(ms(800));
    let marking = ui.log_since(&format!("marking email {answer} as read"));
    ui.check(
        "G on the last message goes to its end: on the page, it starts marking it read",
        marking,
    )?;
    // Half way, its pill on the sheet's edge is green to the middle, the paper's past it (under
    // its words, in its bottom half).
    ui.advance(Duration::from_millis(1500));
    ui.shot("marking-read");
    if let Some((x, y)) = ui.at(&format!("countdown of email {answer}")) {
        let (filled, empty) = (ui.color_at((x - 45, y + 9)), ui.color_at((x + 45, y + 9)));
        ui.check(
            &format!(
                "half way, its pill green on the left, {filled:?}, not on the right, {empty:?}"
            ),
            {
                let [filled, empty] = [filled, empty].map(|color| color.map(i32::from));
                filled[1] > filled[0] + 10 && filled[1] > filled[2] && empty[1] <= empty[0] + 4
            },
        )?;
    }
    ui.advance(Duration::from_millis(1600));
    let seen = ui.log_since(&format!("email {answer} seen after 3 s"));
    ui.check("3 seconds later (on gpui's clock), it's read", seen)?;
    let seen = ui.seen_of(answer);
    ui.equals("in the database too", seen.as_str(), "1")?;
    let countdown = ui.at(&format!("countdown of email {answer}"));
    let corner = ui.at(&format!("bottom left corner of email {answer}"));
    let middle = ui
        .at(&format!("email {answer} in its thread"))
        .map(|(x, _)| x);
    ui.check(
        &format!(
            "its countdown was low on the page, centred on its sheet's bottom edge: {countdown:?}, \
             the corner {corner:?}, the middle {middle:?}"
        ),
        countdown
            .zip(corner)
            .zip(middle)
            .is_some_and(|(((x, y), corner), middle)| {
                y > height / 2 && y < height && (y - corner.1).abs() <= 1 && (x - middle).abs() <= 1
            }),
    )?;
    ui.wait(ms(500));
    ui.shot("thread-end-seen");

    ui.step("⌃U and ⌃D glide half a page up and down, as Neovim does with smooth scrolling");
    let before = ui.sheet_at(answer).expect("the answer drawn");
    let sheet = format!("email {answer} in its thread");
    ui.key_logs("ctrl-u", "⌃U: half a page up", "scrolled half a page up")?;
    ui.wait(ms(600));
    let smoothly = ui.moved_smoothly(&sheet);
    ui.check("gliding there, not jumping", smoothly)?;
    let after = ui.sheet_at(answer).expect("the answer drawn");
    let moved = after - before;
    if !(height / 4 < moved && moved < height * 3 / 4) {
        println!("    from {before} to {after}");
    }
    ui.check(
        "by half the page",
        height / 4 < moved && moved < height * 3 / 4,
    )?;
    ui.shot("half-page-up");
    ui.key_logs(
        "ctrl-d",
        "⌃D: half a page down",
        "scrolled half a page down",
    )?;
    ui.wait(ms(600));
    let smoothly = ui.moved_smoothly(&sheet);
    ui.check("gliding there too", smoothly)?;
    let at = ui.sheet_at(answer);
    ui.equals("back to the end, where it was", at, Some(before))?;
    let lines = ui.lines_since();
    let moved_on = lines.iter().any(|line| line.ends_with("in its thread"));
    ui.check(
        "the answer, at the reading line both ways, is still the current message",
        !moved_on,
    )?;

    ui.step(
        "⌃D takes the current message along, as Neovim's cursor: j goes on from what's on the page",
    );
    ui.key_logs(
        "g",
        "g: the roadmap again, at the top",
        &format!("showed email {roadmap} in its thread"),
    )?;
    ui.wait(ms(800));
    ui.log_mark();
    // Each the one at the reading line as it goes by: the short reply too, if a ⌃D leaves it
    // there (as the sheets' heights fall), on the way to the answer.
    let mut currents = Vec::new();
    for _ in 0..8 {
        ui.key("ctrl-d");
        ui.wait(ms(600));
        currents = (ui.lines_since().iter())
            .filter_map(|line| {
                line.strip_prefix("showed email ")?
                    .strip_suffix(" in its thread")?
                    .parse::<i64>()
                    .ok()
            })
            .collect();
        if currents.last() == Some(&answer) {
            break;
        }
    }
    ui.check(
        &format!(
            "⌃D past the long roadmap, down the thread ({currents:?}): the answer, at the reading \
             line now, is the current message"
        ),
        currents == [answer] || currents == [question, answer],
    )?;
    let (at, reply) = (ui.sheet_at(answer), ui.sheet_at(question));
    ui.check(
        "a little above the middle of the page, the short reply going by above it",
        at.is_some_and(|y| y < height / 2) && reply.is_some_and(|y| y < at.unwrap_or(0)),
    )?;
    ui.shot("thread-half-page-current");
    ui.key_logs(
        "k",
        "k: the reply just above it, not the message before the roadmap's next",
        &format!("showed email {question} in its thread"),
    )?;
    ui.wait(ms(800));
    let at = ui.sheet_at(question);
    ui.check(
        "a little above the middle of the page",
        at.is_some_and(|y| y > height / 4 && y < height / 2),
    )?;
    ui.key_logs(
        "j",
        "j: the answer again",
        &format!("showed email {answer} in its thread"),
    )?;
    ui.wait(ms(800));
    ui.key_logs("escape", "Escape goes back", "showed list")?;
    let selected = ui.selected();
    ui.equals("to the answer, selected", selected, Some(answer))?;
    ui.key_logs(
        "m",
        "m marks it unread again",
        &format!("marked email {answer} unread"),
    )?;
    ui.wait(ms(200));
    let folded = ui.log_since(&format!("folded the corner of email {answer}"));
    ui.check("and its corner folds back down", folded)?;
    ui.shot("archive-corner-folding");
    ui.wait(ms(600));
    ui.log_mark();
    ui.key("m");
    ui.wait(ms(200));
    let unfolded = ui.log_since(&format!("unfolded the corner of email {answer}"));
    ui.check("m: read again, its corner unfolding", unfolded)?;
    let seen = ui.seen_of(answer);
    ui.equals("in the database too", seen.as_str(), "1")?;
    ui.mouse_to((width / 2, height / 2));
    ui.scroll((width / 2, height / 2), -1500, 12, 40);
    let loaded = ui.log_has("loaded 200 emails in archive");
    ui.check("scrolling down loads the next page", loaded)?;
    ui.wait(ms(500));
    ui.shot("archive-scrolled");
    let archived = ui.sql("select count(*) from threads where mailbox = 'archive'");
    let oldest: i64 = ui
        .sql(
            "select (select id from emails where thread_id = t.id
               order by received_at desc, id desc limit 1) from threads t
             where mailbox = 'archive' order by latest_at, id limit 1",
        )
        .parse()
        .unwrap();
    ui.key_logs(
        "shift-g",
        "G loads the rest of the archive",
        &format!("loaded {archived} emails in archive"),
    )?;
    let selected = ui.selected();
    ui.equals(
        "and goes to its last message, the oldest",
        selected,
        Some(oldest),
    )?;
    ui.wait(ms(500));
    ui.shot("archive-end");
    ui.key("g");
    let selected = ui.selected();
    ui.equals("g back to the first", selected, Some(newest))?;

    ui.step(
        "⌃D and ⌃U in a list: half a page down and up, gliding, the selection going as far, keeping its place on the page",
    );
    ui.key("j j j j j");
    ui.wait(ms(500));
    let lower = ui.selected().expect("a message selected");
    ui.check("j five times: a message lower on the page", lower != newest)?;
    let row = format!("email {lower} in the list");
    let before = ui.at(&row).expect("its row drawn");
    // The mouse over it: it's already selected.
    ui.mouse_to(before);
    ui.wait(ms(300));
    ui.key_logs(
        "ctrl-d",
        "⌃D: half a page down",
        "scrolled half a page down",
    )?;
    ui.wait(ms(600));
    let further = ui.selected().expect("a message selected");
    ui.check(
        "the selection goes along, to another message",
        further != lower,
    )?;
    let further_row = format!("email {further} in the list");
    let smoothly = ui.moved_smoothly(&further_row);
    ui.check("gliding there, not jumping", smoothly)?;
    // It came up from under the page, drawn once it was on it.
    let after = ui.at_since(&further_row).expect("its row drawn");
    // The message nearest there: no farther than half the room between two messages' middles,
    // a sheet and its gap, and a date's heading where one falls between them (which one does
    // depends on today's date: the sample mail's dates are from now).
    let (row_apart, with_heading) = {
        use crate::mail_list::{
            HEADING_BOTTOM, HEADING_GAP, HEADING_LINE_HEIGHT, SHEET_GAP, SHEET_HEIGHT,
        };
        let apart = SHEET_HEIGHT + SHEET_GAP;
        let heading = HEADING_GAP + HEADING_LINE_HEIGHT + HEADING_BOTTOM;
        (apart, apart + heading)
    };
    let nearest = (with_heading / 2.).ceil() as i32;
    let off = (after.1 - before.1).abs();
    if off > nearest {
        println!("    at {after:?}, the one selected before at {before:?}");
    }
    ui.check(
        &format!(
            "to where the one selected before was, the message nearest there ({off} off, \
             {nearest} at most)"
        ),
        off <= nearest,
    )?;
    ui.shot("archive-half-page-down");
    ui.mouse_to((before.0, before.1 + 3));
    ui.wait(ms(300));
    let selected = ui.selected();
    ui.equals(
        "a nudge of the mouse, over it now, leaves it selected",
        selected,
        Some(further),
    )?;
    ui.log_mark();
    ui.key("j");
    ui.wait(ms(300));
    let next = ui.selected().expect("a message selected");
    let next_row = format!("email {next} in the list");
    let below = ui.at_since(&next_row);
    let glided = ui.on_its_way(&next_row);
    ui.key_logs("k", "k back to it", &format!("selected email {further}"))?;
    ui.wait(ms(300));
    // Where the row j left is now (a row says where it is while it's selected): j showed the next
    // one whole, low on the page, and the list went up a little if it was under the drawers.
    let left = ui.at_since(&further_row).map_or(after.1, |(_, y)| y);
    ui.check(
        "j went on from there: the next message, just under it",
        next != further
            && below.is_some_and(|(_, y)| {
                // The two centres round independently to whole points.
                [row_apart, with_heading]
                    .iter()
                    .any(|gap| ((y - left) as f32 - gap).abs() <= 1.)
            })
            && !glided,
    )?;
    let nudged = left - after.1;
    ui.key_logs("ctrl-u", "⌃U: half a page up", "scrolled half a page up")?;
    ui.wait(ms(600));
    let selected = ui.selected().expect("a message selected");
    // A row says where it is while it's selected (the last place it said, if it hasn't moved).
    let at = ui.at(&format!("email {selected} in the list"));
    let off = at.map_or(i32::MAX, |(_, y)| (y - left).abs());
    ui.check(
        &format!(
            "the message nearest where the one selected was on the page ({off} off, {nearest} at \
             most)"
        ),
        off <= nearest,
    )?;
    // The one selected before ⌃D, back where it was; but where ⌃D's was more than half a row
    // away from where that one was (a heading between), the one beside it can be nearer.
    let heading_in_the_way = (after.1 - before.1).abs() > (row_apart / 2.) as i32;
    if heading_in_the_way && selected != lower {
        println!("    a heading in the way: {selected}, not {lower} (see the shot)");
        ui.shot("archive-half-page-up");
    } else {
        ui.equals(
            "the message selected before ⌃D again",
            Some(selected),
            Some(lower),
        )?;
        if !at.is_some_and(|(_, y)| (y - before.1 - nudged).abs() <= 1) {
            println!("    at {at:?}, before at {before:?}, nudged {nudged}");
        }
        // Half a page up from where j and k left the list, unless its top stopped it sooner: then
        // its name is back where it was as it opened, and the row higher than half a page up
        // would have put it.
        let expected = before.1 + nudged;
        let at_top = ui
            .at_since("title archive")
            .is_some_and(|title| Some(title) == ui.first_at("title archive"));
        ui.check(
            "where it was on the page (but for j's nudge, and the list's top)",
            at.is_some_and(|(_, y)| (y - expected).abs() <= 1 || (at_top && y < expected)),
        )?;
    }
    ui.key("g");
    let selected = ui.selected();
    ui.equals("g: back to the first", selected, Some(newest))
}
