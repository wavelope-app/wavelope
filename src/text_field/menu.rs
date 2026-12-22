//! The menus over the text: a misspelled word's, with Cut, Copy and Paste, and in read-only text
//! an image's and a link's.

use std::ops::Range;

use gpui::{
    AnyElement, App, ClickEvent, ClipboardItem, Context, ElementId, Hsla, KeyDownEvent,
    MouseDownEvent, Pixels, Point, SharedString, Subscription, Task, Window, anchored, deferred,
    div, point, prelude::*, px,
};

use super::keys::{MenuKey, format_key, menu_key};
use super::{Copy, Cut, DismissMenu, Paste, TextField, TextFieldEvent};
use crate::images::{self, ImageRequest};
use crate::rich;
use crate::spelling::{Spelling, WordList};
use crate::theme::{self, theme};

impl TextField {
    /// The misspelled word whose menu is open (from ⌘S or a right-click), if one is.
    pub fn spelling_menu_word(&self) -> Option<Range<usize>> {
        let misspelling = self.context_menu.as_ref()?.misspelling.as_ref()?;
        Some(misspelling.range.clone())
    }

    /// Selects a misspelled word and opens its menu underneath it (⌘S).
    pub fn open_spelling_menu(
        &mut self,
        range: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.goal_x = None;
        self.move_to(range.start, window, cx);
        self.select_to(range.end, window, cx);
        self.context_menu = Some(self.spelling_menu(MenuAnchor::Text(range.start), range, cx));
        cx.notify();
    }

    /// A short message under the cursor, closed by the next key or click.
    pub fn show_notice(&mut self, notice: &'static str, cx: &mut Context<Self>) {
        self.context_menu = Some(ContextMenu {
            anchor: MenuAnchor::Text(self.cursor_offset()),
            misspelling: None,
            notice: Some(notice),
            read_only: None,
            _suggestions_task: None,
        });
        cx.notify();
    }

    pub fn close_menu(&mut self, cx: &mut Context<Self>) {
        if self.context_menu.take().is_some() {
            cx.notify();
        }
    }

    /// A menu for the misspelled word at `range`; its suggestions arrive in the background.
    fn spelling_menu(
        &self,
        anchor: MenuAnchor,
        range: Range<usize>,
        cx: &mut Context<Self>,
    ) -> ContextMenu {
        let word = self
            .content
            .get(range.clone())
            .unwrap_or_default()
            .to_string();
        let suggestions = Spelling::suggest(cx, self.language, word.clone());
        let task = cx.spawn({
            let word = word.clone();
            async move |this, cx| {
                let suggestions = suggestions.await;
                this.update(cx, |this, cx| {
                    if let Some(misspelling) = this
                        .context_menu
                        .as_mut()
                        .and_then(|menu| menu.misspelling.as_mut())
                        .filter(|misspelling| misspelling.word == word)
                    {
                        misspelling.suggestions = Some(suggestions);
                        cx.notify();
                    }
                })
                .ok();
            }
        });
        ContextMenu {
            anchor,
            misspelling: Some(Misspelling {
                range,
                word,
                suggestions: None,
            }),
            notice: None,
            read_only: None,
            _suggestions_task: Some(task),
        }
    }

    pub(super) fn on_right_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.read_only {
            self.hide_link_tip(cx);
            return self.open_read_only_menu(event.position, window, cx);
        }
        window.focus(&self.focus_handle, cx);
        let offset = self.place_for_mouse_position(event.position).0;
        let misspelled = self
            .misspelled
            .iter()
            .find(|range| range.start <= offset && offset <= range.end)
            .cloned();

        let anchor = MenuAnchor::Mouse(event.position);
        let menu = if let Some(range) = misspelled {
            self.move_to(range.start, window, cx);
            self.select_to(range.end, window, cx);
            self.spelling_menu(anchor, range, cx)
        } else {
            if !(self.selected_range.start <= offset && offset <= self.selected_range.end) {
                self.move_to(offset, window, cx);
            }
            ContextMenu {
                anchor,
                misspelling: None,
                notice: None,
                read_only: None,
                _suggestions_task: None,
            }
        };
        self.context_menu = Some(menu);
        cx.notify();
    }

    /// A right-click in read-only text: on an image drawn there (loaded, not a chip), its menu
    /// (`ImageChoice`); on a link (`link_under`) to the web or a mail address, Copy URL; anywhere
    /// else, nothing. At the mouse.
    fn open_read_only_menu(
        &mut self,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let image = (self.drawn_image_at(position))
            .and_then(|source| Some((self.pictures.get(&source)?.clone(), source)));
        let on = match image {
            Some((request, source)) => MenuOn::Image {
                square: self.square_size(&source),
                source,
                request,
            },
            None => match self.link_under(position) {
                Some(url) if rich::external_link(&url) => MenuOn::Link(url),
                _ => return,
            },
        };
        cx.stop_propagation();
        window.focus(&self.focus_handle, cx);
        match &on {
            MenuOn::Image { source, .. } => crate::debug_log(format_args!(
                "opened the menu of image {}",
                images::short(source)
            )),
            MenuOn::Link(url) => crate::debug_log(format_args!("opened the menu of link {url}")),
        }
        // Any key closes it, in this window, and goes no further.
        let field = cx.entity().downgrade();
        let window_id = window.window_handle().window_id();
        let keys = cx.intercept_keystrokes(move |event, window, cx| {
            let alone = matches!(
                event.keystroke.key.as_str(),
                "shift" | "control" | "alt" | "platform" | "function"
            );
            if window.window_handle().window_id() != window_id || alone {
                return;
            }
            let Some(field) = field.upgrade() else {
                return;
            };
            cx.stop_propagation();
            field.update(cx, |field, cx| field.close_read_only_menu(cx));
        });
        self.context_menu = Some(ContextMenu {
            anchor: MenuAnchor::Mouse(position),
            misspelling: None,
            notice: None,
            read_only: Some(ReadOnlyMenu { on, _keys: keys }),
            _suggestions_task: None,
        });
        cx.notify();
    }

    /// Closes an image's or a link's menu, if one's open: `closed the link menu`.
    pub(super) fn close_read_only_menu(&mut self, cx: &mut Context<Self>) {
        let menu = self.context_menu.take_if(|menu| menu.read_only.is_some());
        if let Some(menu) = menu.and_then(|menu| menu.read_only) {
            crate::debug_log(format_args!("closed the {} menu", menu.on.what()));
            cx.notify();
        }
    }

    /// What an image's or a link's menu is for, taken as an item's picked: the menu closes.
    fn take_read_only_menu(&mut self) -> Option<MenuOn> {
        let menu = self.context_menu.take_if(|menu| menu.read_only.is_some())?;
        Some(menu.read_only?.on)
    }

    /// An item picked in an image's menu: it closes, and the field says what was picked.
    fn choose_image(&mut self, choice: ImageChoice, cx: &mut Context<Self>) {
        let Some(MenuOn::Image {
            source,
            request,
            square,
        }) = self.take_read_only_menu()
        else {
            return;
        };
        crate::debug_log(format_args!(
            "image menu: {} image {}",
            choice.code(),
            images::short(&source)
        ));
        cx.emit(TextFieldEvent::ImageChosen {
            source,
            request,
            choice,
            square,
        });
        cx.notify();
    }

    /// Copy URL, picked in a link's menu: it closes, and the link's URL is on the pasteboard, as
    /// it's written in the message (`mailto:` too).
    fn copy_link(&mut self, cx: &mut Context<Self>) {
        let Some(MenuOn::Link(url)) = self.take_read_only_menu() else {
            return;
        };
        cx.write_to_clipboard(ClipboardItem::new_string(url.clone()));
        crate::debug_log(format_args!("copied link {url}"));
        cx.notify();
    }

    /// While a spelling menu is open, some keys pick from it instead of typing: 1–9 on the number
    /// row a suggestion, L learns the word and I ignores it. (Not key bindings: they'd only match
    /// the digit characters, which the number row doesn't type on layouts like Slovak.)
    ///
    /// In a rich text field, the formatting shortcuts on the number row are read here too, for the
    /// same reason.
    pub(super) fn on_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key_equivalents = crate::keys::key_equivalents(cx);
        if self.spelling_menu_word().is_none() {
            if self.rich
                && !self.read_only
                && let Some(format) = format_key(&event.keystroke, key_equivalents)
            {
                cx.stop_propagation();
                self.apply(format, window, cx);
            }
            return;
        }
        let Some(key) = menu_key(&event.keystroke, key_equivalents) else {
            return;
        };
        cx.stop_propagation();
        match key {
            MenuKey::Learn => self.learn_misspelling(cx),
            MenuKey::Ignore => self.ignore_misspelling(cx),
            // The whole number row belongs to the menu, but there's no suggestion on 0.
            MenuKey::Digit(0) => {}
            MenuKey::Digit(digit) => self.apply_suggestion(digit - 1, window, cx),
        }
    }

    fn apply_suggestion(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        // A number with no suggestion (or pressed before they've arrived) does nothing.
        let Some(replacement) = self
            .context_menu
            .as_ref()
            .and_then(|menu| menu.misspelling.as_ref()?.suggestions.as_ref()?.get(index))
            .cloned()
        else {
            return;
        };
        let Some(menu) = self.context_menu.take() else {
            return;
        };
        let Some(misspelling) = menu.misspelling else {
            return;
        };
        // The text may have changed while the menu was open.
        if self.content.get(misspelling.range.clone()) == Some(misspelling.word.as_str()) {
            self.replace_word(misspelling.range.clone(), &replacement, window, cx);
            resolved(menu.anchor, misspelling.range, replacement.len(), cx);
        }
        cx.notify();
    }

    /// Ignore Spelling: the word isn't marked in any message, whatever its language.
    fn ignore_misspelling(&mut self, cx: &mut Context<Self>) {
        self.add_misspelling_to(WordList::Ignored, cx);
    }

    /// Learn Spelling: the word is correct in every message in this language.
    fn learn_misspelling(&mut self, cx: &mut Context<Self>) {
        self.add_misspelling_to(WordList::Learned(self.language), cx);
    }

    fn add_misspelling_to(&mut self, list: WordList, cx: &mut Context<Self>) {
        if let Some(menu) = self.context_menu.take()
            && let Some(misspelling) = menu.misspelling
        {
            Spelling::add(cx, list, misspelling.word);
            let len = misspelling.range.len();
            resolved(menu.anchor, misspelling.range, len, cx);
        }
        self.refresh_spelling(cx);
        cx.notify();
    }

    pub(super) fn dismiss_menu(
        &mut self,
        _: &DismissMenu,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.context_menu.take().is_some() {
            cx.notify();
        } else if self.link_popup.is_some() {
            self.close_link_popup(window, cx);
        } else {
            cx.propagate();
        }
    }

    pub(super) fn render_context_menu(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let menu = self.context_menu.as_ref()?;
        let position = match menu.anchor {
            MenuAnchor::Mouse(position) => position,
            MenuAnchor::Text(offset) => {
                let layout = self.layout.as_ref()?;
                layout.text_origin
                    + layout.position_for_offset(offset)
                    + point(px(-10.), layout.row_height_at(offset))
            }
        };
        let mut items: Vec<AnyElement> = Vec::new();
        let colors = MenuColors::new(cx);
        if let Some(notice) = menu.notice {
            items.push(menu_label(notice, false, &colors));
        }

        // An image's or a link's: its items alone, each where the tests can click it (`image
        // menu: save to downloads`, `link menu: copy url`).
        match menu.read_only.as_ref().map(|menu| &menu.on) {
            Some(MenuOn::Image { square, .. }) => {
                // Ignore Images This Size and Smaller only on a square one.
                let choices = (ImageChoice::ALL.into_iter())
                    .filter(|choice| *choice != ImageChoice::IgnoreSize || square.is_some());
                items.extend(choices.map(|choice| {
                    let item = menu_item(choice.code(), None, choice.label(), true, &colors)
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.choose_image(choice, cx)
                        }));
                    placed(item, format!("image menu: {}", choice.code()))
                }));
            }
            Some(MenuOn::Link(_)) => {
                let item = menu_item("copy url", None, "Copy URL", true, &colors)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.copy_link(cx)));
                items.push(placed(item, "link menu: copy url".to_string()));
            }
            None => {}
        }

        // With a misspelling, every row has a column for its key (1–9, I, L) so the labels line up.
        let numbered = menu.misspelling.is_some();
        if let Some(misspelling) = &menu.misspelling {
            match &misspelling.suggestions {
                None => items.push(menu_label("Looking for suggestions…", true, &colors)),
                Some(suggestions) if suggestions.is_empty() => {
                    items.push(menu_label("No Guesses Found", true, &colors))
                }
                Some(suggestions) => {
                    for (index, suggestion) in suggestions.iter().take(MAX_SUGGESTIONS).enumerate()
                    {
                        items.push(
                            menu_item(
                                ("suggestion", index),
                                Some(DIGITS[index + 1]),
                                suggestion.clone(),
                                true,
                                &colors,
                            )
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                this.apply_suggestion(index, window, cx)
                            }))
                            .into_any_element(),
                        );
                    }
                }
            }
            items.push(menu_separator(&colors));
            items.push(
                menu_item("ignore", Some("I"), "Ignore Spelling", true, &colors)
                    .on_click(
                        cx.listener(|this, _: &ClickEvent, _, cx| this.ignore_misspelling(cx)),
                    )
                    .into_any_element(),
            );
            items.push(
                menu_item("learn", Some("L"), "Learn Spelling", true, &colors)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.learn_misspelling(cx)))
                    .into_any_element(),
            );
        }

        if menu.read_only.is_none()
            && let MenuAnchor::Mouse(_) = menu.anchor
        {
            if numbered {
                items.push(menu_separator(&colors));
            }
            let key = numbered.then_some("");
            let has_selection = !self.selected_range.is_empty();
            let close_and = |action: fn(&mut Self, &mut Window, &mut Context<Self>)| {
                cx.listener(move |this: &mut Self, _: &ClickEvent, window, cx| {
                    this.context_menu = None;
                    action(this, window, cx);
                })
            };
            items.push(
                menu_item("cut", key, "Cut", has_selection, &colors)
                    .when(has_selection, |item| {
                        item.on_click(close_and(|this, window, cx| this.cut(&Cut, window, cx)))
                    })
                    .into_any_element(),
            );
            items.push(
                menu_item("copy", key, "Copy", has_selection, &colors)
                    .when(has_selection, |item| {
                        item.on_click(close_and(|this, window, cx| this.copy(&Copy, window, cx)))
                    })
                    .into_any_element(),
            );
            items.push(
                menu_item("paste", key, "Paste", true, &colors)
                    // As ⌘V: what the field's in may take what's copied itself (files).
                    .on_click(close_and(|this, window, cx| {
                        window.focus(&this.focus_handle, cx);
                        window.dispatch_action(Box::new(Paste), cx);
                    }))
                    .into_any_element(),
            );
        }

        Some(
            deferred(
                anchored()
                    .position(position)
                    .snap_to_window_with_margin(px(8.))
                    .child(
                        theme::menu_panel(cx)
                            .min_w(px(if menu.notice.is_some() { 0. } else { 220. }))
                            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                                this.close_read_only_menu(cx);
                                this.context_menu = None;
                                cx.notify();
                            }))
                            .children(items),
                    ),
            )
            .priority(crate::ui::layer::MENUS),
        )
    }
}

/// How many suggestions the spelling menu lists: one for each of the keys 1–9.
const MAX_SUGGESTIONS: usize = 9;

/// What the menu of an image drawn in a message's text does (a right-click on it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageChoice {
    /// Opens it in the default browser: its URL, or its file.
    OpenInBrowser,
    /// Takes it for the picture of the contact who sent the message, under the editor's circle.
    UseAsPicture,
    /// Saves a copy of it in Downloads.
    SaveToDownloads,
    /// Leaves square images as big as it or smaller out of messages from now on
    /// (`images::set_small_squares`): only on a square one (`rich::is_square`), up to
    /// `rich::MOST_SMALL_SQUARE`.
    IgnoreSize,
}

impl ImageChoice {
    /// The menu's items, in their order.
    pub const ALL: [ImageChoice; 4] = [
        ImageChoice::OpenInBrowser,
        ImageChoice::UseAsPicture,
        ImageChoice::SaveToDownloads,
        ImageChoice::IgnoreSize,
    ];

    pub(super) fn label(self) -> &'static str {
        match self {
            ImageChoice::OpenInBrowser => "Open Image in Browser",
            ImageChoice::UseAsPicture => "Use as Contact's Picture",
            ImageChoice::SaveToDownloads => "Save to Downloads",
            ImageChoice::IgnoreSize => "Ignore Images This Size and Smaller",
        }
    }

    /// As the log has it.
    pub fn code(self) -> &'static str {
        match self {
            ImageChoice::OpenInBrowser => "open in browser",
            ImageChoice::UseAsPicture => "use as picture",
            ImageChoice::SaveToDownloads => "save to downloads",
            ImageChoice::IgnoreSize => "ignore this size",
        }
    }
}

pub(super) struct ContextMenu {
    anchor: MenuAnchor,
    pub(super) misspelling: Option<Misspelling>,
    /// A message shown instead of any items (⌘S found nothing to fix).
    notice: Option<&'static str>,
    /// An image drawn in read-only text, or a link in it, right-clicked: its menu alone.
    pub(super) read_only: Option<ReadOnlyMenu>,
    _suggestions_task: Option<Task<()>>,
}

/// A right-click's menu in read-only text, and what it's for. While it's open it has the
/// keyboard, as a menu of macOS's does: a key closes it and does nothing else (`keys`).
pub(super) struct ReadOnlyMenu {
    on: MenuOn,
    _keys: Subscription,
}

enum MenuOn {
    /// An image drawn there: its source, what it's loaded from (`ImageChoice`), and how big it
    /// is if it's square (`square_size`).
    Image {
        source: String,
        request: ImageRequest,
        square: Option<u32>,
    },
    /// A link, or a chip a click opens in the browser: its URL (Copy URL).
    Link(String),
}

impl MenuOn {
    /// As the log has it: `closed the link menu`.
    fn what(&self) -> &'static str {
        match self {
            MenuOn::Image { .. } => "image",
            MenuOn::Link(_) => "link",
        }
    }
}

#[derive(Clone, Copy)]
enum MenuAnchor {
    /// Right-click: at the mouse, with Cut, Copy and Paste below the spelling items.
    Mouse(Point<Pixels>),
    /// ⌘S: under the text at this offset, with only the spelling items.
    Text(usize),
}

pub(super) struct Misspelling {
    range: Range<usize>,
    word: String,
    suggestions: Option<Vec<String>>,
}

const DIGITS: [&str; 10] = ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"];

#[derive(Clone, Copy)]
struct MenuColors {
    text: Hsla,
    disabled: Hsla,
    accent: Hsla,
    accent_text: Hsla,
    separator: Hsla,
}

impl MenuColors {
    pub(super) fn new(cx: &App) -> Self {
        let theme = theme(cx);
        Self {
            text: theme.text,
            disabled: theme.disabled,
            accent: theme.accent,
            accent_text: theme.accent_text,
            separator: theme.separator,
        }
    }
}

/// Width of the column on the left of a spelling menu that shows each row's key.
const KEY_COLUMN: f32 = 18.;

/// A menu row. `key` adds the key column: the key that picks the row, or `Some("")` for none.
fn menu_item(
    id: impl Into<ElementId>,
    key: Option<&'static str>,
    label: impl Into<SharedString>,
    enabled: bool,
    colors: &MenuColors,
) -> gpui::Stateful<gpui::Div> {
    let colors = *colors;
    div()
        .id(id)
        .group("menu-item")
        .flex()
        .px_2()
        .py(px(3.))
        .rounded(px(5.))
        .text_color(if enabled {
            colors.text
        } else {
            colors.disabled
        })
        .when(enabled, |item| {
            item.cursor_pointer()
                .hover(move |style| style.bg(colors.accent).text_color(colors.accent_text))
        })
        .children(key.map(|key| {
            div()
                .w(px(KEY_COLUMN))
                .flex_none()
                .font_weight(gpui::FontWeight::NORMAL)
                .text_color(colors.disabled)
                .group_hover("menu-item", move |style| {
                    style.text_color(colors.accent_text.opacity(0.75))
                })
                .child(key)
        }))
        .child(label.into())
}

/// A menu row that logs where it's drawn, as `what`, for the tests to click.
pub(super) fn placed(item: gpui::Stateful<gpui::Div>, what: String) -> AnyElement {
    let at = gpui::canvas(
        move |bounds, _, _| crate::layout::log_position(what, bounds.center()),
        |_, _, _, _| {},
    );
    (item.relative())
        .child(at.absolute().top_0().left_0().size_full())
        .into_any_element()
}

/// `placed` for a box with no id.
pub(super) fn placed_div(item: gpui::Div, what: &'static str) -> AnyElement {
    let at = gpui::canvas(
        move |bounds, _, _| crate::layout::log_position(what.to_string(), bounds.center()),
        |_, _, _, _| {},
    );
    (item.relative())
        .child(at.absolute().top_0().left_0().size_full())
        .into_any_element()
}

fn menu_label(label: &'static str, indented: bool, colors: &MenuColors) -> AnyElement {
    div()
        .px_2()
        .py(px(3.))
        .when(indented, |label| label.pl(px(8. + KEY_COLUMN)))
        .text_color(colors.disabled)
        .child(label)
        .into_any_element()
}

fn menu_separator(colors: &MenuColors) -> AnyElement {
    div()
        .my_1()
        .mx_2()
        .h(px(1.))
        .bg(colors.separator)
        .into_any_element()
}

/// A ⌘S menu's word was dealt with: lets the editor take the cursor back (see `SpellingResolved`).
fn resolved(anchor: MenuAnchor, range: Range<usize>, new_len: usize, cx: &mut Context<TextField>) {
    if let MenuAnchor::Text(_) = anchor {
        cx.emit(TextFieldEvent::SpellingResolved { range, new_len });
    }
}
