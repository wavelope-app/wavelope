//! Cropping a picture chosen for a contact, over the editor: the picture under a circle, the rest
//! of it dimmed around it. Dragging it moves it, as do the arrow keys; the slider under it zooms
//! (as do the scroll wheel, about the mouse, and `=` and `-`). Done (Return) keeps what's in the
//! circle (`contact_picture::cropped`), Cancel (Escape, or a click beside it) keeps nothing.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    App, Bounds, ClickEvent, Context, DispatchPhase, EventEmitter, FocusHandle, Focusable,
    KeyBinding, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ObjectFit, PathBuilder,
    Pixels, Point, RenderImage, ScrollEvent, Window, actions, black, canvas, div, img, point,
    prelude::*, px, white,
};
use image::RgbaImage;

use crate::contact_picture::{self, Crop, MAX_ZOOM};
use crate::debug_log;
use crate::layout;
use crate::theme::{self, theme, ui_px};
use crate::ui::{self, ButtonKind};

actions!(
    picture_crop,
    [
        Done, Cancel, ZoomIn, ZoomOut, MoveLeft, MoveRight, MoveUp, MoveDown
    ]
);

pub fn bind_keys(cx: &mut App) {
    let context = Some("PictureCrop");
    cx.bind_keys([
        KeyBinding::new("enter", Done, context),
        KeyBinding::new("escape", Cancel, context),
        KeyBinding::new("=", ZoomIn, context),
        KeyBinding::new("shift-=", ZoomIn, context),
        KeyBinding::new("-", ZoomOut, context),
        KeyBinding::new("left", MoveLeft, context),
        KeyBinding::new("right", MoveRight, context),
        KeyBinding::new("up", MoveUp, context),
        KeyBinding::new("down", MoveDown, context),
    ]);
}

pub enum PictureCropEvent {
    /// What's in the circle, as it's kept (a PNG), and how many pixels across it is.
    Done(Vec<u8>, u32),
    Cancelled,
}

/// The square the picture shows in, across.
const VIEW: f32 = 300.;
/// The circle in it, across.
const CIRCLE: f32 = 240.;
/// The zoom slider, across.
const TRACK: f32 = 200.;
const KNOB: f32 = 16.;
/// How far an arrow key moves the picture, on the screen.
const MOVE_STEP: f32 = 10.;
/// How much `=` and `-` zoom.
const ZOOM_STEP: f32 = 1.25;
const PADDING: f32 = 28.;

/// What the mouse is dragging, from its button going down to its going up.
enum Dragging {
    /// The picture, from where the mouse was and where the circle was then.
    Picture {
        from: Point<Pixels>,
        center: (f32, f32),
    },
    /// The slider's knob.
    Slider,
}

pub struct PictureCrop {
    image: Arc<RgbaImage>,
    shown: Arc<RenderImage>,
    crop: Crop,
    dragging: Option<Dragging>,
    /// Where the slider was drawn last, for the mouse on it.
    track: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// Where the picture's square was drawn last, for the scroll wheel's point.
    view: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// Done was asked for: what's in the circle is being kept.
    done: bool,
    focus_handle: FocusHandle,
}

impl EventEmitter<PictureCropEvent> for PictureCrop {}

impl PictureCrop {
    /// `image` (upright, as `contact_picture::load` reads it), its circle in its middle, as wide
    /// as it can be; it has the keyboard.
    pub fn new(image: RgbaImage, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (width, height) = image.dimensions();
        debug_log(format_args!("cropping a picture: {width}×{height}"));
        // gpui draws BGRA.
        let mut bgra = image.clone();
        for pixel in bgra.pixels_mut() {
            pixel.0.swap(0, 2);
        }
        let shown = Arc::new(RenderImage::new(vec![image::Frame::new(bgra)]));
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);
        Self {
            crop: Crop::middle((width, height)),
            image: Arc::new(image),
            shown,
            dragging: None,
            track: Rc::default(),
            view: Rc::default(),
            done: false,
            focus_handle,
        }
    }

    fn size(&self) -> (u32, u32) {
        self.image.dimensions()
    }

    /// Screen pixels to one of the picture's.
    fn scale(&self) -> f32 {
        CIRCLE / self.crop.side(self.size())
    }

    fn set(&mut self, crop: Crop, cx: &mut Context<Self>) {
        if crop != self.crop {
            self.crop = crop;
            cx.notify();
        }
    }

    /// Moves the picture `by` on the screen (the circle the other way on it).
    fn move_picture(&mut self, by: (f32, f32), cx: &mut Context<Self>) {
        let scale = self.scale();
        let crop = self.crop.moved((-by.0 / scale, -by.1 / scale), self.size());
        self.set(crop, cx);
    }

    /// Zooms to `zoom`, the point `at` on the screen staying where it is (the circle's middle
    /// with none).
    fn zoom_to(&mut self, zoom: f32, at: Option<Point<Pixels>>, cx: &mut Context<Self>) {
        let scale = self.scale();
        let anchor = match (at, self.view.get()) {
            (Some(at), Some(view)) => {
                let from_middle = at - view.center();
                (
                    self.crop.center.0 + from_middle.x.as_f32() / scale,
                    self.crop.center.1 + from_middle.y.as_f32() / scale,
                )
            }
            _ => self.crop.center,
        };
        let crop = self.crop.zoomed(zoom, anchor, self.size());
        self.set(crop, cx);
    }

    /// The slider's knob to `x`, on the screen.
    fn slide_to(&mut self, x: Pixels, cx: &mut Context<Self>) {
        let Some(track) = self.track.get() else {
            return;
        };
        let along = ((x - track.left()).as_f32() / track.size.width.as_f32()).clamp(0., 1.);
        self.zoom_to(1. + along * (MAX_ZOOM - 1.), None, cx);
    }

    fn mouse_moved(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        match &self.dragging {
            Some(Dragging::Picture { from, center }) => {
                let scale = self.scale();
                let by = position - *from;
                let crop = Crop {
                    center: (
                        center.0 - by.x.as_f32() / scale,
                        center.1 - by.y.as_f32() / scale,
                    ),
                    ..self.crop
                }
                .clamped(self.size());
                self.set(crop, cx);
            }
            Some(Dragging::Slider) => self.slide_to(position.x, cx),
            None => {}
        }
    }

    /// Done: what's in the circle is kept (made small out of the way: a moment's work).
    fn done(&mut self, cx: &mut Context<Self>) {
        if self.done {
            return;
        }
        self.done = true;
        let (image, crop) = (self.image.clone(), self.crop);
        let (left, top, side) = crop.square(self.size());
        debug_log(format_args!(
            "cropped the picture at zoom {:.2}: {side}×{side} at {left},{top}",
            crop.zoom
        ));
        let cropped = cx.background_spawn(async move { contact_picture::cropped(&image, crop) });
        cx.spawn(async move |this, cx| {
            let cropped = cropped.await;
            this.update(cx, |this, cx| match cropped {
                Ok((png, side)) => cx.emit(PictureCropEvent::Done(png, side)),
                Err(error) => {
                    debug_log(format_args!("couldn't take the picture: {error}"));
                    this.done = false;
                }
            })
            .ok();
        })
        .detach();
    }

    fn cancel(&mut self, cx: &mut Context<Self>) {
        cx.emit(PictureCropEvent::Cancelled);
    }

    /// The picture, under the circle; dragged, it moves; the scroll wheel zooms about the mouse.
    fn render_view(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (width, height) = self.size();
        let scale = self.scale();
        let (x, y) = self.crop.center;
        let half = VIEW / 2.;
        let this = cx.entity().downgrade();
        let view = self.view.clone();
        div()
            .id("crop view")
            .relative()
            .flex_none()
            .size(px(VIEW))
            .overflow_hidden()
            .bg(black())
            .cursor_grab()
            .child(
                img(self.shown.clone())
                    .absolute()
                    .left(px(half - x * scale))
                    .top(px(half - y * scale))
                    .w(px(width as f32 * scale))
                    .h(px(height as f32 * scale))
                    .object_fit(ObjectFit::Fill),
            )
            .child(
                canvas(
                    move |bounds, _, _| {
                        view.set(Some(bounds));
                        layout::log_position("picture crop".into(), bounds.center());
                    },
                    move |bounds, _, window, _| {
                        paint_circle(bounds, window);
                        // The mouse anywhere, once a drag started here or on the slider.
                        let moved = this.clone();
                        window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                            if phase == DispatchPhase::Bubble {
                                moved
                                    .update(cx, |this, cx| this.mouse_moved(event.position, cx))
                                    .ok();
                            }
                        });
                        let up = this.clone();
                        window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                            if phase == DispatchPhase::Bubble {
                                up.update(cx, |this, _| this.dragging = None).ok();
                            }
                        });
                    },
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    window.focus(&this.focus_handle, cx);
                    cx.stop_propagation();
                    this.dragging = Some(Dragging::Picture {
                        from: event.position,
                        center: this.crop.center,
                    });
                }),
            )
            .on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| {
                let dy = event.delta.pixel_delta(px(16.)).y.as_f32();
                let zoom = this.crop.zoom * (1. + dy / 200.);
                this.zoom_to(zoom, Some(event.position), cx);
            }))
    }

    /// The slider (zoomed out on its left, in on its right), with − and + at its ends.
    fn render_slider(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = theme(cx).clone();
        let along = (self.crop.zoom - 1.) / (MAX_ZOOM - 1.);
        let track = self.track.clone();
        let step = |id: &'static str, label: &'static str, by: f32| {
            div()
                .id(id)
                .flex_none()
                .size(px(26.))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .cursor_pointer()
                .text_size(ui_px(18.))
                .text_color(theme.secondary_text)
                .hover(|style| style.bg(theme.hover).text_color(theme.text))
                .child(label)
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.zoom_to(this.crop.zoom * by, None, cx)
                }))
        };
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .child(step("zoom out", "−", 1. / ZOOM_STEP))
            .child(
                div()
                    .id("zoom slider")
                    .relative()
                    .w(px(TRACK))
                    .h(px(KNOB + 6.))
                    .cursor_pointer()
                    .child(
                        div()
                            .absolute()
                            .left_0()
                            .top(px((KNOB + 6.) / 2. - 1.5))
                            .w_full()
                            .h(px(3.))
                            .rounded_full()
                            .bg(theme.separator),
                    )
                    .child(
                        div()
                            .absolute()
                            .left_0()
                            .top(px((KNOB + 6.) / 2. - 1.5))
                            .w(px(TRACK * along))
                            .h(px(3.))
                            .rounded_full()
                            .bg(theme.accent),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(px(TRACK * along - KNOB / 2.))
                            .top(px(3.))
                            .size(px(KNOB))
                            .rounded_full()
                            .bg(theme.sheet)
                            .border_1()
                            .border_color(theme.border)
                            .shadow_sm(),
                    )
                    .child(
                        canvas(
                            move |bounds, _, _| {
                                track.set(Some(bounds));
                                layout::log_position("zoom slider".into(), bounds.center());
                            },
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full(),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, event: &MouseDownEvent, window, cx| {
                            window.focus(&this.focus_handle, cx);
                            cx.stop_propagation();
                            this.dragging = Some(Dragging::Slider);
                            this.slide_to(event.position.x, cx);
                        }),
                    ),
            )
            .child(step("zoom in", "+", ZOOM_STEP))
    }
}

/// The picture dimmed around the circle, and the circle's edge.
fn paint_circle(bounds: Bounds<Pixels>, window: &mut Window) {
    let center = bounds.center();
    let radius = px(CIRCLE / 2.);
    let circle = |path: &mut PathBuilder| {
        let radii = point(radius, radius);
        path.move_to(point(center.x + radius, center.y));
        path.arc_to(
            radii,
            px(0.),
            false,
            true,
            point(center.x - radius, center.y),
        );
        path.arc_to(
            radii,
            px(0.),
            false,
            true,
            point(center.x + radius, center.y),
        );
        path.close();
    };
    let mut dim = PathBuilder::fill();
    dim.move_to(bounds.origin);
    dim.line_to(bounds.top_right());
    dim.line_to(bounds.bottom_right());
    dim.line_to(bounds.bottom_left());
    dim.close();
    // Even-odd: the circle is a hole in it.
    circle(&mut dim);
    if let Ok(path) = dim.build() {
        window.paint_path(path, black().opacity(0.55));
    }
    let mut edge = PathBuilder::stroke(px(1.5));
    circle(&mut edge);
    if let Ok(path) = edge.build() {
        window.paint_path(path, white().opacity(0.85));
    }
}

impl Focusable for PictureCrop {
    fn focus_handle(&self, _: &App) -> gpui::FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for PictureCrop {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx).clone();
        let view = self.render_view(cx);
        let slider = self.render_slider(cx);
        let button = |id: &'static str, label: &'static str, key: &'static str, kind| {
            ui::key_button(id, label, key, kind, &theme)
                .relative()
                .child(position(format!("{id} button")))
        };
        div()
            .id("picture crop")
            .key_context("PictureCrop Modal")
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(|this, _: &Done, _, cx| this.done(cx)))
            .on_action(cx.listener(|this, _: &Cancel, _, cx| this.cancel(cx)))
            .on_action(cx.listener(|this, _: &ZoomIn, _, cx| {
                this.zoom_to(this.crop.zoom * ZOOM_STEP, None, cx)
            }))
            .on_action(cx.listener(|this, _: &ZoomOut, _, cx| {
                this.zoom_to(this.crop.zoom / ZOOM_STEP, None, cx)
            }))
            .on_action(
                cx.listener(|this, _: &MoveLeft, _, cx| this.move_picture((-MOVE_STEP, 0.), cx)),
            )
            .on_action(
                cx.listener(|this, _: &MoveRight, _, cx| this.move_picture((MOVE_STEP, 0.), cx)),
            )
            .on_action(
                cx.listener(|this, _: &MoveUp, _, cx| this.move_picture((0., -MOVE_STEP), cx)),
            )
            .on_action(
                cx.listener(|this, _: &MoveDown, _, cx| this.move_picture((0., MOVE_STEP), cx)),
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            // Nothing under it takes the mouse; a click beside the sheet cancels.
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.cancel(cx)),
            )
            .bg(black().opacity(0.2))
            .flex()
            .items_center()
            .justify_center()
            .font_family(theme::SANS)
            .text_color(theme.text)
            .child(
                div()
                    .id("picture crop sheet")
                    .p(px(PADDING))
                    .bg(theme.sheet)
                    .shadow(theme::sheet_shadow(&theme))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(16.))
                    // A click on the sheet stays there (and keeps the keyboard here).
                    .on_mouse_down(MouseButton::Left, |_, window, cx| {
                        window.prevent_default();
                        cx.stop_propagation();
                    })
                    .child(
                        div()
                            .w_full()
                            .text_size(ui_px(20.))
                            .line_height(ui_px(26.))
                            .font_weight(gpui::FontWeight::BOLD)
                            .child("Move and zoom"),
                    )
                    .child(view)
                    .child(slider)
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .justify_end()
                            .gap(px(10.))
                            .child(
                                button("crop cancel", "Cancel", "Esc", ButtonKind::Plain).on_click(
                                    cx.listener(|this, _: &ClickEvent, _, cx| this.cancel(cx)),
                                ),
                            )
                            .child(
                                button("crop done", "Done", "↩", ButtonKind::Primary).on_click(
                                    cx.listener(|this, _: &ClickEvent, _, cx| this.done(cx)),
                                ),
                            ),
                    ),
            )
    }
}

/// Where `what` is drawn, for the tests to click (`layout::log_position`).
fn position(what: String) -> impl IntoElement {
    canvas(
        move |bounds, _, _| layout::log_position(what.clone(), bounds.center()),
        |_, _, _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}
