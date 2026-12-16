//! The images in a message's text, loaded where they're drawn (Phase 4.11): only in an approved
//! sender's mail, or my own (`Store::remote_content`, which `email_view.rs` asks), from the web,
//! for an inline image (`cid:`) from its attachment, or from the HTML itself (a `data:` URL).
//! Anyone else's mail asks for none: its images are chips (`rich::Rich::without_decoration`).
//!
//! An image is a gpui asset (`MailImage`): loaded once, in the background, and the view that asked
//! for it drawn again when it's there. It stays loaded while a field shows it (`hold`, `release`),
//! and a while after (`RECENT`), so going back to a message doesn't load its images again.

use std::borrow::Cow;
use std::collections::{HashMap, VecDeque};
use std::io::{Cursor, Read};
use std::path::Path;
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use gpui::{App, Asset, Global, ImageFormat, RenderImage, SharedString, Window};

use crate::debug_log;
use image::{ImageDecoder, ImageReader, RgbaImage};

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
pub type Loaded = Result<Arc<RenderImage>, SharedString>;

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

async fn load_image(source: ImageRequest) -> Loaded {
    let result = match &source {
        ImageRequest::Web(url) => fetch(url),
        ImageRequest::File(path) => read_file(path),
        ImageRequest::Data(url) => decode_data_url(url),
    }
    .and_then(|bytes| decode(&bytes));
    match result {
        Ok(image) => {
            let size = image.size(0);
            debug_log(format_args!(
                "loaded image {}: {}×{}",
                source.describe(),
                size.width.0,
                size.height.0
            ));
            Ok(image)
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
const MAX_PIXELS: u64 = 16 * 1024 * 1024;

fn check_size(width: u32, height: u32) -> anyhow::Result<()> {
    anyhow::ensure!(
        (1..=MAX_SIDE).contains(&width)
            && (1..=MAX_SIDE).contains(&height)
            && u64::from(width) * u64::from(height) <= MAX_PIXELS,
        "invalid image size"
    );
    Ok(())
}

/// Sheets paint frame zero. Decode only that frame and bound the expanded pixel buffer.
fn decode(bytes: &[u8]) -> anyhow::Result<Arc<RenderImage>> {
    let mut pixels = match format_of(bytes) {
        None => anyhow::bail!("not an image"),
        Some(ImageFormat::Svg) => render_svg(bytes)?,
        Some(_) => {
            let mut reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format()?;
            let mut limits = image::Limits::default();
            limits.max_image_width = Some(MAX_SIDE);
            limits.max_image_height = Some(MAX_SIDE);
            limits.max_alloc = Some(MAX_PIXELS * 8);
            reader.limits(limits);
            let mut decoder = reader.into_decoder()?;
            let (width, height) = decoder.dimensions();
            check_size(width, height)?;
            anyhow::ensure!(decoder.total_bytes() <= MAX_PIXELS * 8, "oversized image");
            let orientation = decoder.orientation()?;
            let mut image = image::DynamicImage::from_decoder(decoder)?;
            image.apply_orientation(orientation);
            image.into_rgba8()
        }
    };
    for pixel in pixels.pixels_mut() {
        pixel.0.swap(0, 2); // gpui uses BGRA.
    }
    Ok(Arc::new(RenderImage::new([image::Frame::new(pixels)])))
}

/// The default SVG resolver reads file paths. Mail must be self-contained, including
/// nested images, which would otherwise bypass the size checks above.
fn render_svg(bytes: &[u8]) -> anyhow::Result<RgbaImage> {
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
    let mut pixmap =
        tiny_skia::Pixmap::new(width, height).ok_or_else(|| anyhow::anyhow!("invalid SVG size"))?;
    resvg::render(
        &tree,
        tiny_skia::Transform::identity(),
        &mut pixmap.as_mut(),
    );
    let mut image = RgbaImage::new(width, height);
    for (out, pixel) in image.pixels_mut().zip(pixmap.pixels()) {
        let color = pixel.demultiply();
        *out = image::Rgba([color.red(), color.green(), color.blue(), color.alpha()]);
    }
    Ok(image)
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
    if let Some(Ok(image)) = &loaded {
        let in_use = cx.default_global::<InUse>();
        if !in_use.loaded.contains_key(request) {
            in_use.loaded.insert(request.clone(), image.clone());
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
            render_svg(svg.as_bytes()).unwrap().get_pixel(0, 0).0,
            [0; 4]
        );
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
}
