//! The images in a message's text, loaded where they're drawn (Phase 4.11): only in an approved
//! sender's mail, or my own (`Store::remote_content`, which `email_view.rs` asks), from the web,
//! for an inline image (`cid:`) from its attachment, or from the HTML itself (a `data:` URL).
//! Anyone else's mail asks for none: its images are chips (`rich::Rich::without_decoration`).
//!
//! An image is a gpui asset (`MailImage`): loaded once, in the background, and the view that asked
//! for it drawn again when it's there. It stays loaded while a field shows it (`hold`, `release`),
//! and a while after (`RECENT`), so going back to a message doesn't load its images again. One
//! wider than a message's text can show on a Retina display is made that wide as it loads
//! (`WIDEST`): a phone's photo is 24 or 48 megapixels.
//!
//! Square images as big as a setting or smaller (`small_squares`: Settings' Reading, or an
//! image's menu) are left out: a newsletter's social icons, the links around them with them
//! (`rich::is_small_square`).

use std::borrow::Cow;
use std::collections::{HashMap, VecDeque};
use std::io::{Cursor, Read};
use std::path::Path;
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use gpui::{App, Asset, Global, ImageFormat, Pixels, RenderImage, SharedString, Size, Window, px};

use crate::LogErr;
use crate::{debug_log, email_view, layout, rich};
use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageReader, RgbaImage};

/// Where an image comes from.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ImageRequest {
    /// An `http(s)` URL.
    Web(SharedString),
    /// A file: an inline image's attachment, downloaded.
    File(Arc<Path>),
    /// A `data:` URL: the image written into the message's HTML.
    Data(SharedString),
}

impl ImageRequest {
    /// What it's from, for the log.
    fn describe(&self) -> String {
        match self {
            ImageRequest::Web(url) | ImageRequest::Data(url) => short(url).into_owned(),
            ImageRequest::File(path) => path.display().to_string(),
        }
    }
}

/// A URL's server (`https://example.com/a/b?c` → `example.com`), or the URL if it has none.
fn host(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let host = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    // Past any user name and password.
    host.rsplit_once('@').map_or(host, |(_, host)| host)
}

/// An image's source as the log has it: a `data:` URL (the whole image, often thousands of
/// characters) cut after its first few, with how long it is.
pub fn short(source: &str) -> Cow<'_, str> {
    const KEPT: usize = 40;
    let data = (source.get(..5)).is_some_and(|scheme| scheme.eq_ignore_ascii_case("data:"));
    match source.char_indices().nth(KEPT) {
        Some((cut, _)) if data => {
            Cow::Owned(format!("{}… ({} bytes)", &source[..cut], source.len()))
        }
        _ => Cow::Borrowed(source),
    }
}

/// The bytes of a `data:` URL, decoded as a browser does (base64 or percent-encoded).
fn decode_data_url(url: &str) -> anyhow::Result<Vec<u8>> {
    let url = data_url::DataUrl::process(url).map_err(|error| anyhow::anyhow!("{error}"))?;
    let mut bytes = Vec::new();
    url.decode(|chunk| {
        if chunk.len() > LARGEST as usize - bytes.len() {
            return Err(());
        }
        bytes.extend_from_slice(chunk);
        Ok(())
    })
    .map_err(|_| anyhow::anyhow!("invalid or oversized data URL"))?;
    Ok(bytes)
}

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
        load_image(source)
    }
}

/// The image's bytes as they came: fetched again from the web (it waits for them: call it off
/// the main thread), read from its file, or decoded from its `data:` URL. What a right-click on
/// a drawn image saves or takes for a picture (`email_view/image_menu.rs`).
pub fn bytes(request: &ImageRequest) -> anyhow::Result<Vec<u8>> {
    match request {
        ImageRequest::Web(url) => fetch(url),
        ImageRequest::File(path) => read_file(path),
        ImageRequest::Data(url) => decode_data_url(url),
    }
}

/// The name an image is saved under: its file's (an inline image's attachment), the last part of
/// its URL's path (`https://example.com/a/hero.png?w=600` → `hero.png`), or `image`. An
/// extension for what `bytes` are follows a name with no image's extension (`photo` →
/// `photo.jpg`). Made to stay inside a folder as it's saved (`attachments::save_bytes`).
pub fn file_name(request: &ImageRequest, bytes: &[u8]) -> String {
    let name = match request {
        ImageRequest::File(path) => path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned()),
        ImageRequest::Web(url) => {
            let path = url.split_once("://").map_or("", |(_, rest)| rest);
            let path = path.split(['?', '#']).next().unwrap_or_default();
            (path.split_once('/'))
                .and_then(|(_, path)| path.rsplit('/').next())
                .map(percent_decoded)
        }
        ImageRequest::Data(_) => None,
    };
    let name = name
        .map(|name| name.trim().to_string())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "image".to_string());
    let has_extension = (name.rsplit_once('.'))
        .is_some_and(|(stem, extension)| !stem.is_empty() && is_image_extension(extension));
    match format_of(bytes).map(extension) {
        Some(extension) if !has_extension => format!("{name}.{extension}"),
        _ => name,
    }
}

/// `%20` and the like decoded (a URL's path), what isn't UTF-8 replaced.
fn percent_decoded(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let hex = (bytes.get(at + 1..at + 3))
            .and_then(|hex| std::str::from_utf8(hex).ok())
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        match (bytes[at], hex) {
            (b'%', Some(byte)) => {
                decoded.push(byte);
                at += 3;
            }
            (byte, _) => {
                decoded.push(byte);
                at += 1;
            }
        }
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

/// The extension a file of `format` has.
fn extension(format: ImageFormat) -> &'static str {
    match format {
        ImageFormat::Png => "png",
        ImageFormat::Jpeg => "jpg",
        ImageFormat::Gif => "gif",
        ImageFormat::Webp => "webp",
        ImageFormat::Bmp => "bmp",
        ImageFormat::Tiff => "tiff",
        ImageFormat::Ico => "ico",
        ImageFormat::Svg => "svg",
        _ => "image",
    }
}

fn is_image_extension(extension: &str) -> bool {
    const IMAGES: [&str; 13] = [
        "png", "jpg", "jpeg", "gif", "webp", "bmp", "tif", "tiff", "ico", "svg", "heic", "heif",
        "avif",
    ];
    IMAGES.contains(&extension.to_lowercase().as_str())
}

async fn load_image(source: ImageRequest) -> Loaded {
    let result = bytes(&source).and_then(|bytes| decode(&bytes));
    match result {
        Ok(loaded) => {
            let natural = loaded.natural;
            let drawn = loaded.image.size(0);
            let narrowed = if drawn.width.0 as f32 == natural.width.as_f32() {
                String::new()
            } else {
                format!(", drawn from {}×{}", drawn.width.0, drawn.height.0)
            };
            debug_log(format_args!(
                "loaded image {}: {}×{}{narrowed}",
                source.describe(),
                natural.width.as_f32(),
                natural.height.as_f32(),
            ));
            Ok(loaded)
        }
        Err(error) => {
            let error = format!("{error:#}");
            debug_log(format_args!(
                "failed to load image {}: {error}",
                source.describe()
            ));
            // The log file has the server alone: a remote image's URL often says who it was
            // sent to (a tracking pixel's).
            let (from, said) = match source {
                ImageRequest::Web(url) => {
                    let host = host(url.as_ref());
                    (host.to_string(), error.replace(url.as_ref(), host))
                }
                ImageRequest::Data(_) => ("a data: URL".to_string(), error.clone()),
                ImageRequest::File(_) => ("an attachment".to_string(), error.clone()),
            };
            crate::app_log::write(
                log::Level::Warn,
                "images",
                &format_args!("failed to load an image from {from}: {said}"),
            );
            Err(error.into())
        }
    }
}

/// How long an image may take to come, all of it.
const TIMEOUT: Duration = Duration::from_secs(20);
/// The most an image may be, in bytes.
const LARGEST: u64 = 25 * 1024 * 1024;

/// Fetches nothing but the image: no cookies, no referrer, a browser's user agent (as Apple
/// Mail's web view says it), its redirects followed. It waits for it, which is fine on gpui's
/// background threads (Grand Central Dispatch's, which make more while some wait).
fn fetch(url: &str) -> anyhow::Result<Vec<u8>> {
    anyhow::ensure!(
        !crate::off_screen(),
        "no network while the UI's tested off screen"
    );
    static AGENT: LazyLock<ureq::Agent> = LazyLock::new(|| {
        let tls = ureq::tls::TlsConfig::builder()
            .provider(ureq::tls::TlsProvider::NativeTls)
            .root_certs(ureq::tls::RootCerts::PlatformVerifier)
            .build();
        ureq::Agent::config_builder()
            .tls_config(tls)
            .timeout_global(Some(TIMEOUT))
            .user_agent(
                "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 \
                 (KHTML, like Gecko)",
            )
            .build()
            .into()
    });
    read_limited(AGENT.get(url).call()?.into_body().into_reader())
}

pub fn read_file(path: &Path) -> anyhow::Result<Vec<u8>> {
    read_limited(std::fs::File::open(path)?)
}

fn read_limited(reader: impl Read) -> anyhow::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    reader.take(LARGEST + 1).read_to_end(&mut bytes)?;
    anyhow::ensure!(bytes.len() as u64 <= LARGEST, "larger than {LARGEST} bytes");
    Ok(bytes)
}

const MAX_SIDE: u32 = 8192;
/// A 48-megapixel phone camera's photo (8064×6048) and a little more.
const MAX_PIXELS: u64 = 50 * 1024 * 1024;
/// Decoded whole before it's made smaller: 8-bit RGBA at the most pixels, or fewer at 16 bits a
/// channel.
const MAX_BYTES: u64 = MAX_PIXELS * 4;

/// How many of a display's pixels a point is at most on a Mac: a Retina display's 2.
const RETINA: f32 = 2.;
/// The most pixels across an image is drawn from: a message's text at its widest (the sheet's
/// width less its padding, 792 points) on a Retina display. Drawn smaller (a narrower window, a
/// display that isn't Retina, a size its HTML gives), it's scaled down as it's drawn.
const WIDEST: u32 = ((layout::SHEET_WIDTH - 2. * email_view::SHEET_PADDING) * RETINA) as u32;

/// What the image crate may decode: no side longer than `MAX_SIDE`, nothing bigger than
/// `MAX_BYTES` (`check_size` says how many pixels, once it's read them).
pub fn limits() -> image::Limits {
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(MAX_BYTES);
    limits
}

/// Whether an image that big may be decoded: a small file can say it's a billion pixels.
pub fn check_size(width: u32, height: u32) -> anyhow::Result<()> {
    anyhow::ensure!(
        (1..=MAX_SIDE).contains(&width)
            && (1..=MAX_SIDE).contains(&height)
            && u64::from(width) * u64::from(height) <= MAX_PIXELS,
        "invalid image size"
    );
    Ok(())
}

/// The size an image `width` × `height` is drawn from: no wider than `WIDEST`, its shape kept,
/// at least a pixel high.
fn narrowed(width: u32, height: u32) -> (u32, u32) {
    if width <= WIDEST {
        return (width, height);
    }
    let height = (u64::from(height) * u64::from(WIDEST) + u64::from(width) / 2) / u64::from(width);
    (WIDEST, (height as u32).max(1))
}

/// Sheets paint frame zero. Decode only that frame and bound the expanded pixel buffer.
fn decode(bytes: &[u8]) -> anyhow::Result<LoadedImage> {
    let (mut pixels, (width, height)) = match format_of(bytes) {
        None => anyhow::bail!("not an image"),
        Some(ImageFormat::Svg) => render_svg(bytes)?,
        Some(_) => {
            let mut reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format()?;
            reader.limits(limits());
            let mut decoder = reader.into_decoder()?;
            let (width, height) = decoder.dimensions();
            check_size(width, height)?;
            anyhow::ensure!(decoder.total_bytes() <= MAX_BYTES, "oversized image");
            let orientation = decoder.orientation()?;
            let mut image = DynamicImage::from_decoder(decoder)?;
            // Its sides as it's shown, upright.
            let turned = matches!(
                orientation,
                Orientation::Rotate90
                    | Orientation::Rotate270
                    | Orientation::Rotate90FlipH
                    | Orientation::Rotate270FlipH
            );
            let natural = if turned {
                (height, width)
            } else {
                (width, height)
            };
            let drawn = narrowed(natural.0, natural.1);
            if drawn != natural {
                // Made smaller before it's turned upright, which copies it. Each pixel the
                // average of those it covers: a filter's resize holds the image again as floats.
                let (width, height) = if turned { (drawn.1, drawn.0) } else { drawn };
                image = image.thumbnail_exact(width, height);
            }
            image.apply_orientation(orientation);
            (image.into_rgba8(), natural)
        }
    };
    for pixel in pixels.pixels_mut() {
        pixel.0.swap(0, 2); // gpui uses BGRA.
    }
    Ok(LoadedImage {
        image: Arc::new(RenderImage::new([image::Frame::new(pixels)])),
        natural: gpui::size(px(width as f32), px(height as f32)),
    })
}

/// An SVG drawn no wider than `WIDEST`, and its own size.
///
/// The default SVG resolver reads file paths. Mail must be self-contained, including
/// nested images, which would otherwise bypass the size checks above.
fn render_svg(bytes: &[u8]) -> anyhow::Result<(RgbaImage, (u32, u32))> {
    use resvg::{tiny_skia, usvg};
    let options = usvg::Options {
        image_href_resolver: usvg::ImageHrefResolver {
            resolve_string: Box::new(|_, _| None),
            resolve_data: Box::new(|_, _, _| None),
        },
        ..Default::default()
    };
    let tree = usvg::Tree::from_str(std::str::from_utf8(bytes)?, &options)?;
    let size = tree.size().to_int_size();
    let (width, height) = (size.width(), size.height());
    check_size(width, height)?;
    let (drawn_width, drawn_height) = narrowed(width, height);
    let mut pixmap = tiny_skia::Pixmap::new(drawn_width, drawn_height)
        .ok_or_else(|| anyhow::anyhow!("invalid SVG size"))?;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(
            drawn_width as f32 / width as f32,
            drawn_height as f32 / height as f32,
        ),
        &mut pixmap.as_mut(),
    );
    let mut image = RgbaImage::new(drawn_width, drawn_height);
    for (out, pixel) in image.pixels_mut().zip(pixmap.pixels()) {
        let color = pixel.demultiply();
        *out = image::Rgba([color.red(), color.green(), color.blue(), color.alpha()]);
    }
    Ok((image, (width, height)))
}

/// What kind of image `bytes` are, by how they start (a server's Content-Type is often wrong).
fn format_of(bytes: &[u8]) -> Option<ImageFormat> {
    let starts = |prefix: &[u8]| bytes.starts_with(prefix);
    if starts(b"\x89PNG\r\n\x1a\n") {
        Some(ImageFormat::Png)
    } else if starts(b"\xff\xd8\xff") {
        Some(ImageFormat::Jpeg)
    } else if starts(b"GIF87a") || starts(b"GIF89a") {
        Some(ImageFormat::Gif)
    } else if starts(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        Some(ImageFormat::Webp)
    } else if starts(b"BM") {
        Some(ImageFormat::Bmp)
    } else if starts(b"II*\0") || starts(b"MM\0*") {
        Some(ImageFormat::Tiff)
    } else if starts(b"\0\0\x01\0") {
        Some(ImageFormat::Ico)
    } else {
        let text = String::from_utf8_lossy(&bytes[..bytes.len().min(1024)]).to_lowercase();
        text.contains("<svg").then_some(ImageFormat::Svg)
    }
}

/// The setting square images are left out up to (`small_squares`), in pixels; kept on the server
/// with the others that aren't the Mac's (`store::records::SETTINGS`).
pub const SMALL_SQUARES_SETTING: &str = "small_squares";

/// Up to how big square images are left out where nothing's set: most social networks' icons in
/// mail are 14 to 32 pixels; a shop's product pictures, from 40.
pub const SMALL_SQUARES: u32 = 32;

/// Up to how big square images are left out of a message's text (`small_squares`): read at
/// launch, changed in Settings or by an image's menu. Every message open shows it again.
struct SmallSquares(u32);

impl Global for SmallSquares {}

/// Reads the setting, once at launch: `SMALL_SQUARES` where none's set, or it isn't a number.
pub fn init(cx: &mut App) {
    let setting = cx
        .global::<crate::store::Store>()
        .setting(SMALL_SQUARES_SETTING);
    let setting = (setting.log_err("read up to how big square images are left out")).flatten();
    let limit = setting.and_then(|limit| limit.trim().parse::<u32>().ok());
    cx.set_global(SmallSquares(
        limit.map_or(SMALL_SQUARES, |limit| limit.min(rich::MOST_SMALL_SQUARE)),
    ));
}

/// Up to how big, in pixels, square images are left out of a message's text: 0 for none.
pub fn small_squares(cx: &App) -> u32 {
    cx.try_global::<SmallSquares>()
        .map_or(SMALL_SQUARES, |limit| limit.0)
}

/// Leaves square images out up to `limit` pixels from now on (at most `rich::MOST_SMALL_SQUARE`),
/// in every message open, and remembers it.
pub fn set_small_squares(limit: u32, cx: &mut App) {
    let limit = limit.min(rich::MOST_SMALL_SQUARE);
    if small_squares(cx) == limit {
        return;
    }
    (cx.global::<crate::store::Store>())
        .set_setting(SMALL_SQUARES_SETTING, &limit.to_string())
        .log_err("save up to how big square images are left out");
    cx.set_global(SmallSquares(limit));
    log::info!("square images left out up to {limit} pixels");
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
    fn the_log_file_has_an_images_server_not_its_url() {
        assert_eq!(
            host("https://t.example.com/open/abc?to=me%40example.com"),
            "t.example.com"
        );
        assert_eq!(
            host("http://user:pass@example.com:8080/x"),
            "example.com:8080"
        );
        assert_eq!(host("https://example.com"), "example.com");
        assert_eq!(host("https://example.com#x"), "example.com");
    }

    #[test]
    fn limits_expanded_images_and_ignores_local_svg_references() {
        assert!(check_size(8192, 8192).is_err());
        assert!(
            decode(br#"<svg xmlns="http://www.w3.org/2000/svg" width="100000" height="100"/>"#)
                .is_err()
        );
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("pixel.png");
        RgbaImage::from_pixel(1, 1, image::Rgba([255; 4]))
            .save(&file)
            .unwrap();
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="1" height="1">
            <image href="{}" width="1" height="1"/></svg>"#,
            file.display()
        );
        assert_eq!(
            render_svg(svg.as_bytes()).unwrap().0.get_pixel(0, 0).0,
            [0; 4]
        );
    }

    /// A JPEG `width` × `height`, its left half red and its right half blue, and its EXIF
    /// orientation `exif` (1 upright, 6 to be turned a quarter clockwise), if any.
    fn jpeg(width: u32, height: u32, exif: Option<u16>) -> Vec<u8> {
        use image::ImageEncoder;
        // A row, repeated: built pixel by pixel, unoptimized, it takes seconds.
        let row: Vec<u8> = (0..width)
            .flat_map(|x| {
                if x < width / 2 {
                    [255, 0, 0]
                } else {
                    [0, 0, 255]
                }
            })
            .collect();
        let pixels = image::RgbImage::from_raw(width, height, row.repeat(height as usize)).unwrap();
        let mut bytes = Vec::new();
        let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 60);
        if let Some(exif) = exif {
            // Big-endian TIFF: one IFD with one entry, the orientation (0x0112), a SHORT.
            let mut tiff = b"MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01".to_vec();
            tiff.extend_from_slice(&exif.to_be_bytes());
            tiff.extend_from_slice(&[0; 6]);
            encoder.set_exif_metadata(tiff).unwrap();
        }
        (encoder.write_image(&pixels, width, height, image::ExtendedColorType::Rgb8)).unwrap();
        bytes
    }

    /// What's drawn (its pixels' width and height) and the size it's laid out by.
    fn sizes(loaded: &LoadedImage) -> ((i32, i32), (f32, f32)) {
        let drawn = loaded.image.size(0);
        let natural = loaded.natural;
        (
            (drawn.width.0, drawn.height.0),
            (natural.width.as_f32(), natural.height.as_f32()),
        )
    }

    #[test]
    fn a_phones_photo_is_drawn_as_wide_as_the_text_on_a_retina_display() {
        assert_eq!(WIDEST, 1584, "792 points, twice");
        // A 48-megapixel camera's photo is let in, and nothing much bigger.
        assert!(check_size(8064, 6048).is_ok());
        assert!(check_size(8192, 7000).is_err());
        assert!(check_size(8193, 100).is_err());

        // A 24-megapixel phone's photo, as it came in a message (5712×4284): made 1584 across,
        // its shape kept; laid out by its own size.
        let photo = decode(&jpeg(5712, 4284, None)).unwrap();
        assert_eq!(sizes(&photo), ((1584, 1188), (5712., 4284.)));
        // Its halves where they were (gpui's BGRA): red on the left, blue on the right.
        let pixels = &photo.image.as_bytes(0).unwrap();
        let at = |x: usize| &pixels[x * 4..x * 4 + 3];
        assert!(at(10)[2] > 200 && at(10)[0] < 60, "red: {:?}", at(10));
        assert!(
            at(1570)[0] > 200 && at(1570)[2] < 60,
            "blue: {:?}",
            at(1570)
        );

        // Turned upright (as it was taken, held up), it's its height that's across.
        let held_up = decode(&jpeg(4000, 1000, Some(6))).unwrap();
        assert_eq!(sizes(&held_up), ((1000, 4000), (1000., 4000.)));
        let held_up = decode(&jpeg(1000, 4000, Some(6))).unwrap();
        assert_eq!(sizes(&held_up), ((1584, 396), (4000., 1000.)));

        // One no wider than that stays as it is; a thin strip keeps a pixel.
        let narrow = decode(&jpeg(1584, 300, None)).unwrap();
        assert_eq!(sizes(&narrow), ((1584, 300), (1584., 300.)));
        assert_eq!(narrowed(8000, 2), (1584, 1));

        // An SVG is drawn at that width, not drawn big and made smaller.
        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="3168" height="100">
            <rect width="1584" height="100" fill="red"/></svg>"#;
        let (pixels, natural) = render_svg(svg).unwrap();
        assert_eq!((pixels.dimensions(), natural), ((1584, 50), (3168, 100)));
        assert_eq!(pixels.get_pixel(780, 25).0, [255, 0, 0, 255]);
        assert_eq!(pixels.get_pixel(800, 25).0[3], 0);
    }

    #[test]
    fn an_image_is_what_its_bytes_start_with() {
        assert_eq!(format_of(b"\x89PNG\r\n\x1a\n...."), Some(ImageFormat::Png));
        assert_eq!(format_of(b"\xff\xd8\xff\xe0"), Some(ImageFormat::Jpeg));
        assert_eq!(format_of(b"GIF89a\x01\0"), Some(ImageFormat::Gif));
        assert_eq!(format_of(b"RIFF\0\0\0\0WEBPVP8 "), Some(ImageFormat::Webp));
        assert_eq!(
            format_of(b"<?xml version=\"1.0\"?>\n<svg xmlns=\"http://www.w3.org/2000/svg\">"),
            Some(ImageFormat::Svg)
        );
        assert_eq!(format_of(b"<html><body>Not found</body></html>"), None);
        assert_eq!(format_of(b""), None);
    }

    #[test]
    fn an_image_written_into_the_html_is_its_data_url_decoded() {
        let png = decode_data_url("data:image/png;base64,iVBORw0K\n GgoA").unwrap();
        assert_eq!(png, b"\x89PNG\r\n\x1a\n\0");
        assert_eq!(format_of(&png), Some(ImageFormat::Png));
        let svg = decode_data_url("data:image/svg+xml,%3Csvg%20xmlns='x'/%3E").unwrap();
        assert_eq!(svg, b"<svg xmlns='x'/>");
        assert!(decode_data_url("data:image/png;base64,!!").is_err());
        assert!(decode_data_url("https://x.sk/a.png").is_err());
    }

    #[test]
    fn the_log_cuts_a_data_url_short() {
        let url = format!("data:image/png;base64,{}", "A".repeat(1000));
        assert_eq!(
            short(&url),
            "data:image/png;base64,AAAAAAAAAAAAAAAAAA… (1022 bytes)"
        );
        assert_eq!(short("data:,x"), "data:,x");
        let long = format!("https://x.sk/{}", "a".repeat(100));
        assert_eq!(short(&long), long);
    }

    #[test]
    fn an_image_is_saved_under_its_urls_name_or_its_files_with_an_extension_for_its_bytes() {
        let png = b"\x89PNG\r\n\x1a\n....";
        let jpeg = b"\xff\xd8\xff....";
        let web = |url: &str| ImageRequest::Web(url.to_string().into());
        assert_eq!(
            file_name(&web("https://cdn.example.com/a/hero.png?w=600#top"), png),
            "hero.png"
        );
        assert_eq!(
            file_name(&web("https://example.com/photos/My%20Photo"), jpeg),
            "My Photo.jpg"
        );
        // An image's extension is kept, whatever the bytes are (a CDN's WebP in a `.jpg`).
        assert_eq!(
            file_name(&web("https://example.com/IMG_1.JPG"), png),
            "IMG_1.JPG"
        );
        assert_eq!(
            file_name(&web("https://example.com/open.php?id=7"), png),
            "open.php.png"
        );
        assert_eq!(file_name(&web("https://example.com/"), png), "image.png");
        assert_eq!(file_name(&web("https://example.com"), png), "image.png");
        let data = ImageRequest::Data("data:image/png;base64,iVBORw0KGgo=".into());
        assert_eq!(file_name(&data, png), "image.png");
        let file = ImageRequest::File(Path::new("/tmp/1-abc/IMG_4278.jpg").into());
        assert_eq!(file_name(&file, png), "IMG_4278.jpg");
        let unknown = ImageRequest::File(Path::new("/tmp/1-abc/scan").into());
        assert_eq!(file_name(&unknown, b"????"), "scan");
    }
}
