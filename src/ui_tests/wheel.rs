//! The mouse wheel (`wheel.rs`): a notch scrolls a list, and a thread, frame by frame, as far as
//! it jumps with Reduce Motion; the trackpad's pixels go as they come; a key stops a notch on its
//! way.

use std::time::Duration;

use super::{Checked, Ui};

pub fn run(ui: &mut Ui) -> Checked {
    let ms = Duration::from_millis;
    let middle = (ui.width() / 2, ui.height() / 2);

    ui.step("In Sort through, a notch of the wheel glides the list down the page");
    // The mouse over the list selects the message under it, whose row the list logs.
    ui.mouse_to(middle);
    let selected = ui.selected().expect("a message selected");
    let row = format!("email {selected} in the list");
    let (x, top) = ui.at(&row).expect("its row drawn");
    ui.log_mark();
    ui.wheel(middle, -3.);
    ui.wait(ms(300));
    let glided = ui.on_its_way(&row);
    ui.check("drawn on its way, frame by frame", glided)?;
    let at = ui.at(&row);
    ui.equals(
        "three lines of the list's, 20 points each, as gpui scrolls it",
        at,
        Some((x, top - 60)),
    )?;
    ui.shot("wheel-list");

    ui.step("With Reduce Motion, a notch jumps there, as far");
    ui.reduce_motion(true);
    ui.log_mark();
    ui.wheel(middle, 3.);
    ui.wait(ms(300));
    let places = ui.positions_since(&row);
    ui.equals("back where it was, at once", places, vec![(x, top)])?;
    ui.reduce_motion(false);

    ui.step("The trackpad's pixels go as they come");
    ui.log_mark();
    ui.scroll(middle, -60, 1, 300);
    let places = ui.positions_since(&row);
    ui.equals(
        "60 points up the page, at once",
        places,
        vec![(x, top - 60)],
    )?;

    ui.step("A key stops a notch on its way, where it is");
    ui.log_mark();
    ui.wheel(middle, 3.);
    ui.wait(ms(32));
    // Nothing's bound to y.
    ui.key("y");
    ui.wait(ms(300));
    let (_, stopped) = ui.at(&row).expect("its row drawn");
    if !(top - 60 < stopped && stopped < top) {
        println!("    stopped at {stopped}, from {} to {top}", top - 60);
    }
    ui.check(
        "short of the three lines",
        top - 60 < stopped && stopped < top,
    )?;

    ui.step("In a thread, a notch glides the page as far as it jumps with Reduce Motion");
    let contract = ui.id_of("Contract for the redesign");
    let proposal = ui.id_of("Proposal: website redesign");
    ui.key("shift-g");
    ui.wait(ms(300));
    ui.key("k k k");
    ui.key_logs(
        "enter",
        "the contract's thread opened",
        &format!("opened email {contract}"),
    )?;
    ui.wait(ms(800));
    let sheet = format!("email {proposal} in its thread");
    let before = ui.sheet_at(proposal).expect("the proposal drawn");
    ui.log_mark();
    ui.wheel(middle, 3.);
    ui.wait(ms(300));
    let glided = ui.on_its_way(&sheet);
    ui.check("the proposal, above, drawn on its way down", glided)?;
    let after = ui.sheet_at(proposal).expect("the proposal drawn");
    ui.check("further down the page", after > before)?;
    ui.shot("wheel-thread");
    ui.reduce_motion(true);
    ui.log_mark();
    ui.wheel(middle, -3.);
    ui.wait(ms(300));
    let places: Vec<i32> = ui.positions_since(&sheet).iter().map(|&(_, y)| y).collect();
    ui.equals(
        "a notch back with Reduce Motion: where it was, at once",
        places,
        vec![before],
    )
}
