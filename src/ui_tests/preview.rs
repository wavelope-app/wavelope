//! The preview's threads (`sample::scenarios`, what `script/preview` adds): at the top of Sort
//! through, their subjects saying what they show; the group thread's memos, mine with a Bcc,
//! their names in line from message to message;
//! fourteen people wrapping onto more lines; people no contact has, no card for them.

use std::time::Duration;

use super::{Checked, Ui};

/// Selects message `id` in the list shown, from its top, with j: `false` if it isn't there.
fn select(ui: &mut Ui, id: i64) -> bool {
    ui.key("g");
    for _ in 0..20 {
        if ui.selected() == Some(id) {
            return true;
        }
        ui.key("j");
    }
    false
}

pub fn run(ui: &mut Ui) -> Checked {
    let ms = Duration::from_millis;
    let group = "Group thread: three people replying to all, Zuzana in Cc, your reply with a Bcc";
    let ids = |ui: &Ui, subject: &str| -> Vec<i64> {
        ui.sql(&format!(
            "select id from emails where subject in ('{subject}', 'Re: {subject}') order by \
             received_at"
        ))
        .lines()
        .filter_map(|id| id.parse().ok())
        .collect()
    };
    let thread = ids(ui, group);
    let [ondrej, katarina, martin, mine] = thread[..] else {
        return ui.check(&format!("the group thread: {thread:?}"), false);
    };

    ui.step("The preview's threads at the top of Sort through, the group thread first");
    ui.wait(ms(300));
    let top = ui.selected_subject();
    ui.check(
        &format!("the first row the group thread's: {top:?}"),
        top.trim_start_matches("Re: ") == group,
    )?;
    ui.shot("sort-through");

    ui.step("The group thread: everyone's memo, mine with a Bcc");
    ui.key_logs(
        "enter",
        "Return opens it, four messages",
        &format!("showed thread of email {martin}: 4 messages"),
    )?;
    ui.wait(ms(500));
    let memos = [
        (
            ondrej,
            "to you, Katarína Slováková, Martin Novotný; cc Zuzana Kráľová",
        ),
        (
            katarina,
            "to you, Ondrej Baláž, Martin Novotný; cc Zuzana Kráľová",
        ),
        (
            martin,
            "to you, Katarína Slováková, Ondrej Baláž; cc Zuzana Kráľová",
        ),
        (
            mine,
            "to Martin Novotný, Katarína Slováková, Ondrej Baláž; cc Zuzana Kráľová; bcc Eva \
             Horáková",
        ),
    ];
    for (id, memo) in memos {
        let logged = ui.log_has(&format!("memo of email {id}: {memo}"));
        ui.check(&format!("email {id}: {memo}"), logged)?;
    }
    let names: Vec<Option<i32>> = (thread.iter())
        .map(|id| {
            ui.at(&format!("memo's To names of email {id}"))
                .map(|at| at.0)
        })
        .collect();
    ui.check(
        &format!("everyone's names in line, mine with a Bcc too: {names:?}"),
        names[0].is_some() && names.iter().all(|x| *x == names[0]),
    )?;
    ui.shot("group-thread");
    ui.key_logs("escape", "Escape: the list", "showed list")?;

    ui.step("Fourteen people: their names wrap onto more lines");
    let fourteen = ui.id_of("Fourteen people: the names wrap onto more lines");
    let found = select(ui, fourteen);
    ui.check("its row", found)?;
    ui.key_logs(
        "enter",
        "Return opens it",
        &format!("opened email {fourteen}"),
    )?;
    ui.wait(ms(500));
    ui.shot("fourteen");
    let at = |ui: &Ui, address: &str| ui.at(&format!("recipient {address} of email {fourteen}"));
    let (first, last) = (
        at(ui, "ondrej@balaz.example"),
        at(ui, "lenka@bielikova.example"),
    );
    ui.check(
        &format!("Ondrej, the first after you, a line over Lenka ({first:?}, {last:?})"),
        matches!((first, last), (Some(first), Some(last)) if last.1 > first.1),
    )?;
    ui.key_logs("escape", "Escape: the list", "showed list")?;

    ui.step("People no contact has, in Cc: their address on a hover, not a card");
    let strangers = ui.id_of("People with no contact in Cc: their address on a hover");
    let found = select(ui, strangers);
    ui.check("its row", found)?;
    ui.key_logs(
        "enter",
        "Return opens it",
        &format!(
            "memo of email {strangers}: to you, Ondrej Baláž; cc Filip Hudec, Petra Moravcová"
        ),
    )?;
    ui.wait(ms(500));
    ui.shot("no-contact");
    let card = |ui: &Ui, address: &str| {
        (ui.at(&format!("recipient {address} of email {strangers}"))).is_some()
    };
    let cards = card(ui, "ondrej@balaz.example")
        && !card(ui, "filip@hudec.example")
        && !card(ui, "petra@moravcova.example");
    ui.check("Ondrej's name his card's; Filip's and Petra's none", cards)?;
    Ok(())
}
