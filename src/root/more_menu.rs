//! The ⋮ menu: Drafts, Trash and Blocked, the appearance, the settings and the shortcuts. 0 opens
//! it, and while it's open it has the keyboard (the `MoreMenu` context): j and k go from row to
//! row, g and G to the first and the last, h and l from group to group, Return picks.

use gpui::{AnyElement, ClickEvent, Context, Div, Window, div, prelude::*, px};

use super::{Root, ToolbarMenu};
use crate::debug_log;
use crate::keys::*;
use crate::store::Mailbox;
use crate::theme::{self, Theme, ThemeMode, ui_px};
use crate::ui::{self, icon};

/// The ⋮ menu's width. The e2e script clicks its items.
const MORE_MENU_WIDTH: f32 = 250.;

/// A row of the ⋮ menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MoreItem {
    Mailbox(Mailbox),
    Appearance(ThemeMode),
    Settings,
    Shortcuts,
}

impl MoreItem {
    /// The rows in their groups, in order: what j and k go through, h and l group by group.
    const GROUPS: [&[MoreItem]; 3] = [
        &[
            MoreItem::Mailbox(Mailbox::Drafts),
            MoreItem::Mailbox(Mailbox::Trash),
            MoreItem::Mailbox(Mailbox::Blocked),
        ],
        &[
            MoreItem::Appearance(ThemeMode::System),
            MoreItem::Appearance(ThemeMode::Light),
            MoreItem::Appearance(ThemeMode::Dark),
        ],
        &[MoreItem::Settings, MoreItem::Shortcuts],
    ];

    fn all() -> Vec<MoreItem> {
        Self::GROUPS.concat()
    }

    fn code(self) -> &'static str {
        match self {
            MoreItem::Mailbox(mailbox) => mailbox.code(),
            MoreItem::Appearance(mode) => mode.code(),
            MoreItem::Settings => "settings",
            MoreItem::Shortcuts => "shortcuts",
        }
    }

    /// Where each group starts, by row.
    fn group_starts() -> Vec<usize> {
        Self::GROUPS
            .iter()
            .scan(0, |start, group| {
                let this = *start;
                *start += group.len();
                Some(this)
            })
            .collect()
    }

    /// The first row of the group after (or before) the row at `index`; before the first group,
    /// its first row. `None` past the last.
    fn group_neighbor(index: usize, forward: bool) -> Option<usize> {
        let starts = Self::group_starts();
        let current = starts.iter().rposition(|&start| start <= index)?;
        if forward {
            starts.get(current + 1).copied()
        } else {
            Some(starts[current.saturating_sub(1)])
        }
    }
}

/// The keys that move through the menu, on the element that has the keyboard while it's open.
pub(super) fn on_keys(element: Div, cx: &mut Context<Root>) -> Div {
    element
        .on_action(cx.listener(Root::menu_next))
        .on_action(cx.listener(Root::menu_previous))
        .on_action(cx.listener(Root::menu_first))
        .on_action(cx.listener(Root::menu_last))
        .on_action(cx.listener(Root::menu_next_group))
        .on_action(cx.listener(Root::menu_previous_group))
        .on_action(cx.listener(Root::menu_confirm))
}

impl Root {
    pub(super) fn select_more(&mut self, index: usize, cx: &mut Context<Self>) {
        let items = MoreItem::all();
        let index = index.min(items.len() - 1);
        if self.more_selection != Some(index) {
            debug_log(format_args!("more menu: {}", items[index].code()));
        }
        self.more_selection = Some(index);
        cx.notify();
    }

    fn menu_next(&mut self, _: &MenuNext, _: &mut Window, cx: &mut Context<Self>) {
        let next = self.more_selection.map_or(0, |index| index + 1);
        self.select_more(next, cx);
    }

    fn menu_previous(&mut self, _: &MenuPrevious, _: &mut Window, cx: &mut Context<Self>) {
        let previous = self
            .more_selection
            .map_or(0, |index| index.saturating_sub(1));
        self.select_more(previous, cx);
    }

    fn menu_first(&mut self, _: &MenuFirst, _: &mut Window, cx: &mut Context<Self>) {
        self.select_more(0, cx);
    }

    fn menu_last(&mut self, _: &MenuLast, _: &mut Window, cx: &mut Context<Self>) {
        self.select_more(usize::MAX, cx);
    }

    fn menu_next_group(&mut self, _: &MenuNextGroup, _: &mut Window, cx: &mut Context<Self>) {
        let next = match self.more_selection {
            Some(index) => MoreItem::group_neighbor(index, true),
            None => Some(0),
        };
        if let Some(next) = next {
            self.select_more(next, cx);
        }
    }

    fn menu_previous_group(
        &mut self,
        _: &MenuPreviousGroup,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let previous = self
            .more_selection
            .and_then(|index| MoreItem::group_neighbor(index, false))
            .unwrap_or(0);
        self.select_more(previous, cx);
    }

    /// Return: does what the row picked does.
    fn menu_confirm(&mut self, _: &MenuConfirm, window: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = self
            .more_selection
            .and_then(|index| MoreItem::all().get(index).copied())
        else {
            return;
        };
        self.pick_more(item, window, cx);
    }

    /// A row of the ⋮ menu, clicked or picked with Return.
    fn pick_more(&mut self, item: MoreItem, window: &mut Window, cx: &mut Context<Self>) {
        match item {
            MoreItem::Mailbox(mailbox) => self.set_tab(mailbox, window, cx),
            MoreItem::Appearance(mode) => {
                self.set_theme_mode(mode, window, cx);
                self.focus_page(window, cx);
            }
            MoreItem::Settings => self.show_settings(&ShowSettings, window, cx),
            MoreItem::Shortcuts => {
                self.open_menu = Some(ToolbarMenu::Help);
                self.focus_page(window, cx);
                cx.notify();
            }
        }
    }

    pub(super) fn render_more_menu(
        &self,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let drafts_count = self.counts.get(&Mailbox::Drafts).copied().unwrap_or(0);
        let mut index = 0;
        let mut groups: Vec<Vec<AnyElement>> = Vec::new();
        for group in MoreItem::GROUPS {
            let mut rows = Vec::new();
            for &item in group {
                let this_index = index;
                index += 1;
                let lit = self.more_selection == Some(this_index);
                let row = ui::menu_row(item.code(), lit, theme)
                    .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                        if *hovered {
                            this.more_selection = Some(this_index);
                            cx.notify();
                        }
                    }))
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.pick_more(item, window, cx)
                    }));
                let shortcut = |key: &'static str| {
                    div().pl(px(8.)).text_color(theme.secondary_text).child(key)
                };
                let row = match item {
                    MoreItem::Mailbox(mailbox) => {
                        let (path, key, count) = match mailbox {
                            Mailbox::Drafts => ("icons/file.svg", "⌘6", drafts_count),
                            Mailbox::Blocked => ("icons/ban.svg", "⌘8", 0),
                            _ => ("icons/trash-2.svg", "⌘7", 0),
                        };
                        row.child(icon(path, 16., theme.icon))
                            .child(div().flex_1().child(mailbox.name()))
                            .when(count > 0, |this| {
                                this.child(
                                    div()
                                        .min_w(ui_px(18.))
                                        .h(ui_px(18.))
                                        .px(px(5.))
                                        .rounded_full()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .text_size(ui_px(11.))
                                        .font_weight(gpui::FontWeight::BOLD)
                                        .bg(theme.accent)
                                        .text_color(theme.accent_text)
                                        .child(count.to_string()),
                                )
                            })
                            .child(shortcut(key))
                    }
                    MoreItem::Appearance(mode) => row
                        .child(icon(mode.icon(), 16., theme.icon))
                        .child(div().flex_1().child(mode.label()))
                        .child(ui::check_mark(mode == theme.mode, theme)),
                    MoreItem::Settings => row
                        .child(icon("icons/settings.svg", 16., theme.icon))
                        .child(div().flex_1().child("Settings…"))
                        .child(shortcut("⌘,")),
                    MoreItem::Shortcuts => row
                        .child(icon("icons/circle-help.svg", 16., theme.icon))
                        .child(div().flex_1().child("Keyboard Shortcuts"))
                        .child(shortcut("⌘/")),
                };
                rows.push(row.into_any_element());
            }
            groups.push(rows);
        }
        let mut panel = theme::menu_panel(cx).min_w(px(MORE_MENU_WIDTH));
        for (position, rows) in groups.into_iter().enumerate() {
            if position > 0 {
                panel = panel.child(ui::menu_separator(theme));
            }
            if position == 1 {
                panel = panel.child(ui::menu_label("Appearance", theme));
            }
            panel = panel.children(rows);
        }
        ui::dropdown(panel.on_mouse_down_out(cx.listener(Self::close_menu_from_outside)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_more_menu_goes_row_by_row_and_group_by_group() {
        let items = MoreItem::all();
        assert_eq!(items.len(), 8);
        assert_eq!(items[1], MoreItem::Mailbox(Mailbox::Trash));
        assert_eq!(items[2], MoreItem::Mailbox(Mailbox::Blocked));
        assert_eq!(items[7], MoreItem::Shortcuts);
        // Drafts, Trash and Blocked, the appearance, then the settings and the shortcuts.
        assert_eq!(MoreItem::group_starts(), [0, 3, 6]);
        assert_eq!(MoreItem::group_neighbor(0, true), Some(3));
        assert_eq!(MoreItem::group_neighbor(4, true), Some(6));
        assert_eq!(MoreItem::group_neighbor(7, true), None);
        assert_eq!(MoreItem::group_neighbor(7, false), Some(3));
        // In the first group, back to its first row.
        assert_eq!(MoreItem::group_neighbor(1, false), Some(0));
    }
}
