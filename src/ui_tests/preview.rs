//! The preview's threads (`sample::scenarios`, what `script/preview` adds): at the top of Sort
//! through, their subjects saying what they show; the group thread's memos with each contact's
//! face before their name, mine with a Bcc; fourteen people wrapping onto more lines; people no
//! contact has, no picture.

use std::time::Duration;

use super::{Checked, Ui};
use crate::memo::PICTURE;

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

    ui.step("The group thread: everyone's memo, a face before each contact's name, mine a Bcc");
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
    ui.shot("group-thread");
    let zuzana = ui.at(&format!(
        "picture of recipient zuzana@kralova.example of email {martin}"
    ));
    let face = zuzana.is_some_and(|at| ui.is_face(at, PICTURE));
    ui.check(
        "Zuzana in Cc, added by hand: her face before her name",
        face,
    )?;
    ui.key_logs("escape", "Escape: the list", "showed list")?;

    ui.step("Fourteen people: their names wrap onto more lines, each contact's face before it");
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
    let faces = ["ondrej@balaz.example", "lenka@bielikova.example"]
        .iter()
        .all(|address| {
            ui.at(&format!(
                "picture of recipient {address} of email {fourteen}"
            ))
            .is_some_and(|at| ui.is_face(at, PICTURE))
        });
    ui.check("their faces before their names", faces)?;
    ui.key_logs("escape", "Escape: the list", "showed list")?;

    ui.step("People no contact has, in Cc: no picture");
    let strangers = ui.id_of("People with no contact in Cc: no picture, their address on a hover");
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
    let none = ["filip@hudec.example", "petra@moravcova.example"]
        .iter()
        .all(|address| {
            ui.at(&format!(
                "picture of recipient {address} of email {strangers}"
            ))
            .is_none()
        });
    let ondrej_face = ui
        .at(&format!(
            "picture of recipient ondrej@balaz.example of email {strangers}"
        ))
        .is_some_and(|at| ui.is_face(at, PICTURE));
    ui.check("Filip and Petra none; Ondrej his face", none && ondrej_face)?;
    Ok(())
}
