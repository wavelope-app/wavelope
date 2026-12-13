//! Where a list is scrolled, in its rows' terms, and ⌃D and ⌃U on it (the mail list, the
//! contacts' index): half a page down or up, the selection going as far, as Neovim's cursor does.
//! A list's rows are given by where each starts, down from the top of the first, and where the
//! last one ends (`tops`).

use gpui::{ListOffset, px};

/// Where each of rows `heights` tall starts, down from the top of the first, and where the last
/// one ends.
pub fn tops(heights: impl IntoIterator<Item = f32>) -> Vec<f32> {
    let mut tops = vec![0.];
    let mut top = 0.;
    for height in heights {
        top += height;
        tops.push(top);
    }
    tops
}

/// How many rows `tops` are of.
fn rows(tops: &[f32]) -> usize {
    tops.len().saturating_sub(1)
}

/// How far down a list is scrolled: from the top of its first row to the top of the page, under
/// the room at its top. gpui's list keeps it as `offset`, a row and how far down into it (and
/// draws that row's top `ui::PAGE_TOP` below the page's, less that).
pub fn scroll_of(tops: &[f32], offset: ListOffset) -> f32 {
    tops[offset.item_ix.min(rows(tops))] + offset.offset_in_item.as_f32()
}

/// gpui's offset for a list scrolled `scroll` down (`scroll_of`).
pub fn list_offset(tops: &[f32], scroll: f32) -> ListOffset {
    let item_ix = tops[..rows(tops)]
        .iter()
        .rposition(|top| *top <= scroll)
        .unwrap_or(0);
    ListOffset {
        item_ix,
        offset_in_item: px((scroll - tops[item_ix]).max(0.)),
    }
}

/// ⌃D (`down`) or ⌃U: how far down (`scroll_of`) a list scrolled `scroll` down, on a `page` that
/// tall (under the room at its top), with `bottom` under its last row, goes: half a page down or
/// up, as far as it goes.
pub fn half_page(tops: &[f32], scroll: f32, page: f32, bottom: f32, down: bool) -> f32 {
    let end = (tops[rows(tops)] + bottom - page).max(0.);
    let half = if down { page / 2. } else { -page / 2. };
    (scroll + half).clamp(0., end)
}

/// ⌃D (`down`) or ⌃U: the row selected (its place) as a list scrolled `scroll` down on a `page`
/// that tall goes half a page down or up from there, of the rows that can be (`selectable`, each
/// `height` tall at its top). The selection goes as far as the page does, from the middle of the
/// selected row (`selected`), to the one whose middle is nearest there: it keeps its place on the
/// page, and where the list can't go as far (at its top or end) it goes on towards the first or
/// the last. A selection off the page (scrolled away from) goes from the page's nearest edge;
/// none, from its top. None with none to select.
pub fn selected_after_half_page(
    tops: &[f32],
    selectable: impl IntoIterator<Item = usize>,
    height: f32,
    selected: Option<usize>,
    scroll: f32,
    page: f32,
    down: bool,
) -> Option<usize> {
    let middle = |row: usize| tops[row] + height / 2.;
    let from = selected
        .map_or(scroll, middle)
        .clamp(scroll, scroll + page.max(0.));
    let to = if down {
        from + page / 2.
    } else {
        from - page / 2.
    };
    selectable
        .into_iter()
        .min_by(|a, b| (middle(*a) - to).abs().total_cmp(&(middle(*b) - to).abs()))
}
