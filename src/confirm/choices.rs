//! What contacts being merged differ in (`Store::merging`), in the question about merging them: a
//! line for each, its name and its values to pick from, the picked one filled in. The first of
//! each is picked as it opens, the one they merge into's. A click picks a value; ← and → (or `h`
//! and `l`) the one before and after in the current line, the gold dot's, and ↑, ↓ (`k`, `j`, ⇧Tab,
//! Tab) go to the line above and below.

use gpui::{
    App, ClickEvent, Context, FontWeight, KeyBinding, ScrollHandle, SharedString, Stateful, Window,
    actions, div, prelude::*, px,
};

use super::Question;
use crate::avatars;
use crate::debug_log;
use crate::layout;
use crate::margin;
use crate::store::{MergeChoice, MergeField, MergeOption, MergePick};
use crate::theme::{Theme, ui_px};
use crate::ui;

actions!(
    choices,
    [NextLine, PreviousLine, NextOption, PreviousOption]
);

/// The key context a question with something to pick has beside `Modal`.
pub const CONTEXT: &str = "Choosing";

pub fn bind_keys(cx: &mut App) {
    let context = Some(CONTEXT);
    cx.bind_keys([
        KeyBinding::new("down", NextLine, context),
        KeyBinding::new("j", NextLine, context),
        KeyBinding::new("tab", NextLine, context),
        KeyBinding::new("up", PreviousLine, context),
        KeyBinding::new("k", PreviousLine, context),
        KeyBinding::new("shift-tab", PreviousLine, context),
        KeyBinding::new("right", NextOption, context),
        KeyBinding::new("l", NextOption, context),
        KeyBinding::new("left", PreviousOption, context),
        KeyBinding::new("h", PreviousOption, context),
    ]);
}

/// The lines' names, across, the gold dot before them.
const LABELS: f32 = 104.;
/// A value: how tall it is, and a picture, across, in its ring.
const OPTION: f32 = 28.;
const PICTURE: f32 = 40.;
const RING: f32 = 2.;
/// The room left for the rest of the bubble, and what's around it, in the window: with more to
/// pick than fits in what's over, it scrolls.
const REST: f32 = 300.;
const LEAST: f32 = 120.;

/// What there is to pick, and what's picked.
pub struct Choices {
    choices: Vec<MergeChoice>,
    /// Which of each one's options is picked.
    picked: Vec<usize>,
    /// The line the keys are on.
    line: usize,
    scroll: ScrollHandle,
}

impl Choices {
    pub fn new(choices: Vec<MergeChoice>) -> Self {
        Self {
            picked: vec![0; choices.len()],
            choices,
            line: 0,
            scroll: ScrollHandle::new(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.choices.is_empty()
    }

    /// What's picked, of each.
    pub fn picks(&self) -> Vec<MergePick> {
        (self.choices.iter().zip(&self.picked))
            .filter_map(|(choice, &at)| Some((choice.field, choice.options.get(at)?.of)))
            .collect()
    }

    /// Up or down a line, as far as they go.
    fn go(&mut self, down: bool) {
        let last = self.choices.len().saturating_sub(1);
        self.line = match down {
            true => (self.line + 1).min(last),
            false => self.line.saturating_sub(1),
        };
        self.scroll.scroll_to_item(self.line);
        if let Some(choice) = self.choices.get(self.line) {
            debug_log(format_args!("choosing the {}", choice.field.code()));
        }
    }

    /// The value after the one picked in the current line, or before, as far as they go.
    fn step(&mut self, forward: bool) {
        let (Some(choice), Some(&at)) = (self.choices.get(self.line), self.picked.get(self.line))
        else {
            return;
        };
        let to = match forward {
            true => (at + 1).min(choice.options.len() - 1),
            false => at.saturating_sub(1),
        };
        self.pick(self.line, to);
    }

    /// Picks line `line`'s value `at`.
    fn pick(&mut self, line: usize, at: usize) {
        self.line = line;
        let option = (self.choices.get(line)).and_then(|choice| choice.options.get(at));
        if let Some(option) = option
            && self.picked[line] != at
        {
            let field = self.choices[line].field.code();
            debug_log(format_args!("picked the {field} of contact {}", option.of));
            self.picked[line] = at;
        }
    }
}

impl Question {
    pub(super) fn next_line(&mut self, _: &NextLine, _: &mut Window, cx: &mut Context<Self>) {
        self.choices.go(true);
        cx.notify();
    }

    pub(super) fn previous_line(
        &mut self,
        _: &PreviousLine,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.choices.go(false);
        cx.notify();
    }

    pub(super) fn next_option(&mut self, _: &NextOption, _: &mut Window, cx: &mut Context<Self>) {
        self.choices.step(true);
        cx.notify();
    }

    pub(super) fn previous_option(
        &mut self,
        _: &PreviousOption,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.choices.step(false);
        cx.notify();
    }

    /// The lines, under the question's words.
    pub(super) fn render_choices(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let tallest = (f32::from(window.viewport_size().height) - REST).max(LEAST);
        let several = self.choices.choices.len() > 1;
        let lines = (self.choices.choices.iter().enumerate()).map(|(line, choice)| {
            let current = several && line == self.choices.line;
            let height = match choice.field {
                MergeField::Picture => PICTURE + 4. * RING,
                _ => OPTION,
            };
            let label = div()
                .flex_none()
                .w(px(LABELS))
                .h(px(height))
                .flex()
                .items_center()
                .gap(px(7.))
                .text_size(ui_px(13.5))
                .line_height(ui_px(18.))
                .text_color(match current {
                    true => theme.text,
                    false => theme.secondary_text,
                })
                .when(several, |this| {
                    this.child(ui::selection_dot(theme).opacity(if current { 1. } else { 0. }))
                })
                .child(choice.field.label());
            let picked = self.choices.picked[line];
            let options = (choice.options.iter().enumerate()).map(|(at, option)| {
                self.render_option(choice.field, option, (line, at), at == picked, theme, cx)
            });
            div().flex_none().flex().items_start().child(label).child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_wrap()
                    .gap(px(6.))
                    .children(options),
            )
        });
        div()
            .id("choices")
            .mt(px(12.))
            .max_h(px(tallest))
            .overflow_y_scroll()
            .track_scroll(&self.choices.scroll)
            .flex()
            .flex_col()
            .gap(px(8.))
            .children(lines)
    }

    /// One value, `at` its line and its place in it: a picture in a ring, or its words in a pill.
    fn render_option(
        &self,
        field: MergeField,
        option: &MergeOption,
        at: (usize, usize),
        picked: bool,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let code = field.code();
        let says = SharedString::from(option.says.clone());
        let hover = theme.hover;
        let what = format!("{code} of contact {}", option.of);
        let option_at = div()
            .id(SharedString::from(what.clone()))
            .relative()
            .flex_none()
            .rounded_full()
            .cursor_pointer()
            .tooltip(ui::tooltip_text(says.clone()))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.choices.pick(at.0, at.1);
                cx.notify();
            }));
        let option_at = match field {
            MergeField::Picture => option_at
                .p(px(RING))
                .border(px(RING))
                .border_color(match picked {
                    true => theme.primary,
                    false => theme.primary.opacity(0.),
                })
                .when(!picked, |this| this.hover(move |style| style.bg(hover)))
                .child(margin::picture_of(
                    PICTURE,
                    avatars::of(option.of, cx),
                    theme,
                )),
            _ => option_at
                .max_w_full()
                .h(px(OPTION))
                .px(px(11.))
                .flex()
                .items_center()
                .border_1()
                .text_size(ui_px(13.5))
                .line_height(ui_px(18.))
                .map(|this| match picked {
                    true => this
                        .bg(theme.primary)
                        .border_color(theme.primary)
                        .text_color(theme.primary_text)
                        .font_weight(FontWeight::MEDIUM),
                    false => this
                        .border_color(theme.border)
                        .hover(move |style| style.bg(hover)),
                })
                .child(div().min_w_0().truncate().child(says)),
        };
        option_at.child(layout::logged(what))
    }
}
