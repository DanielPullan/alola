//! Cleans the pictures that go into a site: private details out, the right way up and
//! not too large. The person's own file is never changed.

use std::fmt;
use std::io::Cursor;
use std::panic::{AssertUnwindSafe, catch_unwind};

use image::codecs::gif::{GifDecoder, GifEncoder};
use image::codecs::jpeg::{JpegDecoder, JpegEncoder};
use image::codecs::png::{PngDecoder, PngEncoder};
use image::codecs::webp::{WebPDecoder, WebPEncoder};
use image::imageops::FilterType;
use image::metadata::Orientation;
use image::{DynamicImage, Frame, ImageDecoder, Limits};

use heif::Converter;
pub use heif::takes_heic;
use meta::{Holds, words};
pub use site::{Done, Found, Placed, clean_in_place, look, place};

mod gif;
mod heif;
mod jpeg;
mod meta;
mod png;
mod site;
#[cfg(test)]
mod tests;
mod webp;

/// The long side of a picture, in pixels, unless the full size is kept.
pub const LONG_SIDE: u32 = 2000;

/// Which kind a picture is, told by its bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Jpeg,
    Png,
    Gif,
    Webp,
}

impl Kind {
    /// The ending of a file of this kind.
    pub fn ending(self) -> &'static str {
        match self {
            Kind::Jpeg => "jpg",
            Kind::Png => "png",
            Kind::Gif => "gif",
            Kind::Webp => "webp",
        }
    }
}

/// What is wrong, and what to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trouble {
    pub text: String,
    pub hint: String,
}

impl Trouble {
    fn new(text: impl Into<String>, hint: impl Into<String>) -> Trouble {
        Trouble {
            text: text.into(),
            hint: hint.into(),
        }
    }
}

impl fmt::Display for Trouble {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ({})", self.text, self.hint)
    }
}

impl std::error::Error for Trouble {}

/// A picture that is fit for the site.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cleaned {
    pub bytes: Vec<u8>,
    pub kind: Kind,
    /// Width and height, as shown.
    pub before: (u32, u32),
    pub after: (u32, u32),
    pub size_before: u64,
    pub size_after: u64,
    /// In words: `place`, `camera`, `date`, `name`, `comment`, `text`, `small copy`,
    /// `extra data`, `other details`.
    pub removed: Vec<&'static str>,
    /// Why a large picture stayed as large as it was, when the full size wasn't asked for.
    pub note: Option<&'static str>,
    /// It was a HEIC or AVIF, which the computer's converter made into a JPEG.
    pub converted: bool,
}

/// The most that a picture's file can have.
pub const LARGEST: usize = 50 * 1024 * 1024;

/// How many pixels a picture can have. The largest phones make half of this.
const MOST_PIXELS: u64 = 100_000_000;

/// What the pixels of a picture can take in memory, and those of the step in between
/// when it is made smaller, which has the new height and still the old width, with 16
/// bytes for each.
const MOST_BYTES: u64 = 400_000_000;
const MOST_BETWEEN: u64 = 20_000_000;

/// From 1 to 100. Higher when only turned, as then all pixels are still there.
const QUALITY: u8 = 82;
const QUALITY_TURNED: u8 = 90;

const STAYS_LARGE: &str = "it would take too much memory to make it smaller";
const ONLY_GROWS: &str = "a smaller one would be a larger file, so it stays as it is";
const PRINT_COLOURS: &str = "it has colours for printing, so it can't be made smaller";

fn too_many_pixels() -> Trouble {
    Trouble::new(
        "This picture has more than 100 million pixels.",
        "Save a smaller one in a picture program.",
    )
}

fn too_much() -> Trouble {
    Trouble::new(
        format!("This file is larger than {} MB.", LARGEST / (1024 * 1024)),
        "Save a smaller one in a picture program.",
    )
}

fn broken() -> Trouble {
    Trouble::new(
        "This picture is broken or of a rare kind.",
        "Open it in a picture program and save it again as JPEG or PNG.",
    )
}

/// A picture taken apart.
struct Parsed {
    /// The file without its private parts, which also says nothing about turning.
    stripped: Vec<u8>,
    holds: Holds,
    /// The EXIF orientation.
    turn: u8,
    /// As stored.
    width: u32,
    height: u32,
    /// The parts that say what the colours are, to go into a new file.
    colours: Vec<u8>,
    moves: bool,
    is_cmyk: bool,
}

impl Parsed {
    fn new() -> Parsed {
        Parsed {
            stripped: Vec::new(),
            holds: Holds::new(),
            turn: 1,
            width: 0,
            height: 0,
            colours: Vec::new(),
            moves: false,
            is_cmyk: false,
        }
    }
}

fn kind_of(bytes: &[u8]) -> Result<Kind, Trouble> {
    let refused = |text: &str, hint: &str| Err(Trouble::new(text, hint));
    if bytes.starts_with(jpeg::START) {
        return Ok(Kind::Jpeg);
    }
    if bytes.starts_with(png::START) {
        return Ok(Kind::Png);
    }
    if gif::is_start(bytes) {
        return Ok(Kind::Gif);
    }
    if webp::is_start(bytes) {
        return Ok(Kind::Webp);
    }
    if let Some(family) = heif::family(bytes) {
        return Err(heif::refused(family));
    }
    let start = &bytes[..bytes.len().min(1000)];
    let start = start.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(start);
    if start.trim_ascii_start().starts_with(b"<") && memchr::memmem::find(start, b"<svg").is_some()
    {
        return refused(
            "This is an SVG drawing, which can hold scripts.",
            "Save it as PNG in a drawing program. If you trust it, put it in assets/ yourself.",
        );
    }
    if bytes.starts_with(b"BM") {
        return refused("This is a BMP picture, which is very large.", KINDS);
    }
    if bytes.starts_with(b"II*\0") || bytes.starts_with(b"MM\0*") {
        return refused("This is a TIFF picture, which browsers don't show.", KINDS);
    }
    refused("This isn't a picture that Alola can use.", KINDS)
}

const KINDS: &str = "Save it as JPEG, PNG, GIF or WebP, then add that.";

/// Takes the private details out, turns it the right way up and, unless `keep_size`,
/// makes it no larger than [`LONG_SIDE`]. HEIC and AVIF become JPEG where the computer
/// has a converter.
pub fn clean(bytes: &[u8], keep_size: bool) -> Result<Cleaned, Trouble> {
    let converter = heif::family(bytes).and_then(|_| Converter::find());
    clean_with(bytes, keep_size, converter.as_ref())
}

fn clean_with(
    bytes: &[u8],
    keep_size: bool,
    converter: Option<&Converter>,
) -> Result<Cleaned, Trouble> {
    // Whatever is in a file, the app goes on.
    let clean = || {
        if bytes.len() > LARGEST {
            return Err(too_much());
        }
        let (Some(family), Some(converter)) = (heif::family(bytes), converter) else {
            return clean_it(bytes, keep_size, false);
        };
        let jpeg = converter.convert(bytes, family)?;
        let cleaned =
            clean_it(&jpeg, keep_size, converter.turns()).map_err(|_| heif::refused(family))?;
        Ok(Cleaned {
            size_before: bytes.len() as u64,
            converted: true,
            ..cleaned
        })
    };
    catch_unwind(AssertUnwindSafe(clean)).unwrap_or_else(|_| Err(broken()))
}

/// `is_upright` is for a picture that was turned already, whatever it says itself.
fn clean_it(bytes: &[u8], keep_size: bool, is_upright: bool) -> Result<Cleaned, Trouble> {
    let kind = kind_of(bytes)?;
    let parsed = match kind {
        Kind::Jpeg => jpeg::parse(bytes)?,
        Kind::Png => png::parse(bytes)?,
        Kind::Gif => gif::parse(bytes)?,
        Kind::Webp => webp::parse(bytes)?,
    };
    let (width, height) = (parsed.width, parsed.height);
    if width == 0 || height == 0 {
        return Err(broken());
    }
    // Before anything is unpacked.
    if u64::from(width) * u64::from(height) > MOST_PIXELS {
        return Err(too_many_pixels());
    }
    let turn = if is_upright { 1 } else { parsed.turn };
    let before = shown(width, height, turn);
    let long = width.max(height);
    let wants_smaller = !keep_size && long > LONG_SIDE;
    // Width and height as stored.
    let smaller = (wants_smaller).then(|| {
        let scale =
            |side: u32| (u64::from(side) * u64::from(LONG_SIDE)).div_ceil(u64::from(long)) as u32;
        (scale(width), scale(height))
    });

    let mut note = None;
    let mut after = before;
    // A picture that moves is never unpacked.
    let picture = match parsed.moves {
        true => None,
        false => decode(kind, &parsed.stripped)?,
    };
    let can_change = match (&picture, smaller) {
        _ if parsed.moves => {
            note = wants_smaller.then_some("it moves, so it stays as large as it is");
            false
        }
        (_, Some(_)) if parsed.is_cmyk => {
            note = Some(PRINT_COLOURS);
            false
        }
        _ if parsed.is_cmyk => false,
        (None, _) => {
            note = wants_smaller.then_some(STAYS_LARGE);
            false
        }
        (Some(_), Some((_, down))) if u64::from(width) * u64::from(down) > MOST_BETWEEN => {
            note = Some(STAYS_LARGE);
            false
        }
        _ => turn != 1 || smaller.is_some(),
    };

    let mut out = None;
    if let Some(mut picture) = picture.filter(|_| can_change) {
        if let Some((across, down)) = smaller {
            picture = picture.resize_exact(across, down, FilterType::CatmullRom);
        }
        if let Some(turning) = Orientation::from_exif(turn) {
            picture.apply_orientation(turning);
        }
        let quality = match smaller {
            Some(_) => QUALITY,
            None => QUALITY_TURNED,
        };
        let new = encode(kind, &picture, &parsed.colours, quality)?;
        // A turned one is needed however large it is.
        if turn == 1 && new.len() >= bytes.len() {
            note = Some(ONLY_GROWS);
        } else {
            after = (picture.width(), picture.height());
            out = Some(new);
        }
    }
    let out = out.unwrap_or_else(|| {
        let mut out = parsed.stripped;
        if turn != 1 {
            match kind {
                Kind::Jpeg => jpeg::add_orientation(&mut out, turn),
                Kind::Png => png::add_orientation(&mut out, turn),
                Kind::Webp => webp::add_orientation(&mut out, turn, width, height),
                // A GIF has no way to say it.
                Kind::Gif => {}
            }
        }
        out
    });

    Ok(Cleaned {
        size_before: bytes.len() as u64,
        size_after: out.len() as u64,
        bytes: out,
        kind,
        before,
        after,
        removed: words(&parsed.holds),
        note,
        converted: false,
    })
}

/// Width and height after turning.
fn shown(width: u32, height: u32, turn: u8) -> (u32, u32) {
    match turn {
        5..=8 => (height, width),
        _ => (width, height),
    }
}

/// The pixels, or nothing if they would take too much memory.
fn decode(kind: Kind, bytes: &[u8]) -> Result<Option<DynamicImage>, Trouble> {
    fn unpack(decoder: impl ImageDecoder) -> Result<Option<DynamicImage>, Trouble> {
        if decoder.total_bytes() > MOST_BYTES {
            return Ok(None);
        }
        DynamicImage::from_decoder(decoder)
            .map(Some)
            .map_err(|_| broken())
    }
    let bytes = Cursor::new(bytes);
    match kind {
        Kind::Jpeg => unpack(JpegDecoder::new(bytes).map_err(|_| broken())?),
        Kind::Png => {
            unpack(PngDecoder::with_limits(bytes, Limits::default()).map_err(|_| broken())?)
        }
        Kind::Gif => unpack(GifDecoder::new(bytes).map_err(|_| broken())?),
        Kind::Webp => unpack(WebPDecoder::new(bytes).map_err(|_| broken())?),
    }
}

/// A new file of the same kind, with the colours of the old one.
fn encode(
    kind: Kind,
    picture: &DynamicImage,
    colours: &[u8],
    quality: u8,
) -> Result<Vec<u8>, Trouble> {
    let mut out = Vec::new();
    match kind {
        Kind::Jpeg => {
            picture
                .write_with_encoder(JpegEncoder::new_with_quality(&mut out, quality))
                .map_err(|_| broken())?;
            jpeg::add_colours(&mut out, colours);
        }
        Kind::Png => {
            picture
                .write_with_encoder(PngEncoder::new(&mut out))
                .map_err(|_| broken())?;
            png::add_colours(&mut out, colours);
        }
        Kind::Gif => {
            let frame = Frame::new(picture.to_rgba8());
            GifEncoder::new_with_speed(&mut out, 10)
                .encode_frame(frame)
                .map_err(|_| broken())?;
            gif::add_colours(&mut out, colours);
        }
        Kind::Webp => {
            // The encoder takes only these two.
            let picture = match picture.color().has_alpha() {
                true => DynamicImage::ImageRgba8(picture.to_rgba8()),
                false => DynamicImage::ImageRgb8(picture.to_rgb8()),
            };
            picture
                .write_with_encoder(WebPEncoder::new_lossless(&mut out))
                .map_err(|_| broken())?;
            webp::add_colours(&mut out, colours, picture.width(), picture.height());
        }
    }
    Ok(out)
}
