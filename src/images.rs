//! The images in a message's text (`wavelope_core::images`), loaded where they're drawn (Phase
//! 4.11): only in an approved sender's mail, or my own (`Store::remote_content`, which
//! `email_view.rs` asks). Anyone else's mail asks for none: its images are chips
//! (`rich::Rich::without_decoration`).
//!
//! An image is a gpui asset (`MailImage`): loaded once, in the background, and the view that asked
//! for it drawn again when it's there. It stays loaded while a field shows it (`hold`, `release`),
//! and a while after (`RECENT`), so going back to a message doesn't load its images again. One
//! wider than a message's text can show on a Retina display is made that wide as it loads
//! (`WIDEST`).

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use gpui::{App, Asset, Global, Pixels, RenderImage, SharedString, Size, Window, px, size};

use crate::store::StoreContext as _;
use crate::{email_view, layout, rich};
use wavelope_core::images as core;
pub use wavelope_core::images::{ImageRequest, bytes, file_name, read_file, short};

/// An image loaded for a message's text, or why it isn't.
pub type Loaded = Result<LoadedImage, SharedString>;

/// An image loaded: its pixels, no wider than `WIDEST`, and how big it is as it came.
#[derive(Clone)]
pub struct LoadedImage {
    pub image: Arc<RenderImage>,
    /// Its size as it came, upright, its pixels as the page's (as a browser has them): what it's
    /// laid out by, and what tells a tracking pixel.
    pub natural: Size<Pixels>,
}

/// The asset an image in a message's text is: its bytes fetched (or read) and decoded off the
/// main thread.
pub enum MailImage {}

impl Asset for MailImage {
    type Source = ImageRequest;
    type Output = Loaded;

    fn load(
        source: Self::Source,
        _cx: &mut App,
    ) -> impl std::future::Future<Output = Self::Output> + Send + 'static {
        load(source)
    }
}

/// Loads an image on whichever of gpui's background threads runs it.
async fn load(source: ImageRequest) -> Loaded {
    Ok(drawable(core::load(&source, WIDEST)?))
}

/// `picture` as gpui draws it.
fn drawable(picture: core::Picture) -> LoadedImage {
    let core::Picture {
        mut pixels,
        natural: (width, height),
    } = picture;
    for pixel in pixels.pixels_mut() {
        pixel.0.swap(0, 2); // gpui uses BGRA.
    }
    LoadedImage {
        image: Arc::new(RenderImage::new([image::Frame::new(pixels)])),
        natural: size(px(width as f32), px(height as f32)),
    }
}

/// How many of a display's pixels a point is at most on a Mac: a Retina display's 2.
const RETINA: f32 = 2.;
/// The most pixels across an image is drawn from: a message's text at its widest (the sheet's
/// width less its padding, 792 points) on a Retina display. Drawn smaller (a narrower window, a
/// display that isn't Retina, a size its HTML gives), it's scaled down as it's drawn.
const WIDEST: u32 = ((layout::SHEET_WIDTH - 2. * email_view::SHEET_PADDING) * RETINA) as u32;

/// Up to how big square images are left out of a message's text (`small_squares`): read at
/// launch, changed in Settings or by an image's menu. Every message open shows it again.
struct SmallSquares(u32);

impl Global for SmallSquares {}

/// Reads the setting, once at launch.
pub fn init(cx: &mut App) {
    cx.set_global(SmallSquares(core::small_squares(cx.store())));
}

/// Up to how big, in pixels, square images are left out of a message's text: 0 for none.
pub fn small_squares(cx: &App) -> u32 {
    cx.try_global::<SmallSquares>()
        .map_or(core::SMALL_SQUARES, |limit| limit.0)
}

/// Leaves square images out up to `limit` pixels from now on (at most `rich::MOST_SMALL_SQUARE`),
/// in every message open, and remembers it.
pub fn set_small_squares(limit: u32, cx: &mut App) {
    let limit = limit.min(rich::MOST_SMALL_SQUARE);
    if small_squares(cx) == limit {
        return;
    }
    core::set_small_squares(limit, cx.store());
    cx.set_global(SmallSquares(limit));
}

/// Calls `f` whenever the setting changes (`set_small_squares`): a view showing messages shows
/// them again.
pub fn observe_small_squares<V: 'static>(
    cx: &mut gpui::Context<V>,
    mut f: impl FnMut(&mut V, &mut gpui::Context<V>) + 'static,
) -> gpui::Subscription {
    cx.observe_global::<SmallSquares>(move |view, cx| f(view, cx))
}

/// How many images no field shows any more stay loaded, the last ones let go.
const RECENT: usize = 48;

/// The images fields show, and how many show each; the last ones no field shows any more, still
/// loaded; and each one loaded, to free its texture when it's forgotten.
#[derive(Default)]
struct InUse {
    count: HashMap<ImageRequest, usize>,
    recent: VecDeque<ImageRequest>,
    loaded: HashMap<ImageRequest, Arc<RenderImage>>,
}

impl Global for InUse {}

/// An image as it is now, for a view to draw: `None` while it loads, the view drawn again when
/// it's there.
pub fn state(request: &ImageRequest, window: &mut Window, cx: &mut App) -> Option<Loaded> {
    let loaded = window.use_asset::<MailImage>(request, cx);
    if let Some(Ok(loaded)) = &loaded {
        let in_use = cx.default_global::<InUse>();
        if !in_use.loaded.contains_key(request) {
            in_use.loaded.insert(request.clone(), loaded.image.clone());
        }
    }
    loaded
}

/// A field shows these images: they stay loaded until it doesn't (`release`).
pub fn hold<'a>(requests: impl IntoIterator<Item = &'a ImageRequest>, cx: &mut App) {
    let in_use = cx.default_global::<InUse>();
    for request in requests {
        *in_use.count.entry(request.clone()).or_default() += 1;
        in_use.recent.retain(|recent| recent != request);
    }
}

/// A field doesn't show these images any more: once no field does, they're among the last let
/// go, and the oldest of those is forgotten (loaded again if it's needed again), its texture freed.
pub fn release<'a>(requests: impl IntoIterator<Item = &'a ImageRequest>, cx: &mut App) {
    let mut forget = Vec::new();
    {
        let in_use = cx.default_global::<InUse>();
        for request in requests {
            let Some(count) = in_use.count.get_mut(request) else {
                continue;
            };
            *count -= 1;
            if *count == 0 {
                in_use.count.remove(request);
                in_use.recent.push_back(request.clone());
            }
        }
        while in_use.recent.len() > RECENT {
            if let Some(request) = in_use.recent.pop_front() {
                let image = in_use.loaded.remove(&request);
                forget.push((request, image));
            }
        }
    }
    for (request, image) in forget {
        if let Some(image) = image {
            cx.drop_image(image, None);
        }
        cx.remove_asset::<MailImage>(&request);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_image_is_drawn_in_gpuis_bgra_as_wide_as_the_text_on_a_retina_display() {
        assert_eq!(WIDEST, 1584, "792 points, twice");
        let picture = core::Picture {
            pixels: image::RgbaImage::from_pixel(2, 1, image::Rgba([255, 128, 0, 200])),
            natural: (4, 2),
        };
        let loaded = drawable(picture);
        assert_eq!(loaded.image.as_bytes(0).unwrap()[..4], [0, 128, 255, 200]);
        assert_eq!(loaded.image.size(0).width.0, 2);
        assert_eq!(loaded.natural, size(px(4.), px(2.)), "laid out as it came");
    }
}
