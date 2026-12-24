//! Small pictures with private details in them, made by hand.

use image::codecs::gif::{GifDecoder, GifEncoder, Repeat};
use image::codecs::png::PngEncoder;
use image::codecs::webp::WebPEncoder;
use image::{AnimationDecoder, Frame};

use super::*;

pub const COMMENT: &str = "SECRET-COMMENT";

/// Degrees, minutes and seconds, as big-endian fractions.
pub fn gps_values() -> Vec<u8> {
    [51u32, 1, 30, 1, 2627, 100]
        .iter()
        .flat_map(|n| n.to_be_bytes())
        .collect()
}

/// Nothing of the private details is left anywhere.
pub fn no_secrets(bytes: &[u8]) {
    let gps = gps_values();
    for secret in [
        &gps[..],
        COMMENT.as_bytes(),
        b"SECRET-",
        b"2026:12:24",
        b"GPSLatitude",
    ] {
        assert!(
            !bytes.windows(secret.len()).any(|w| w == secret),
            "still there: {}",
            String::from_utf8_lossy(secret)
        );
    }
}

struct Entry(u16, u16, u32, Vec<u8>);

/// A TIFF block with the place, camera, date, the small picture and the orientation.
pub fn tiff(turn: u8) -> Vec<u8> {
    fn ifd(out: &mut Vec<u8>, entries: &[Entry]) -> usize {
        out.extend((entries.len() as u16).to_be_bytes());
        let mut data_at = out.len() + entries.len() * 12 + 4;
        let mut data = Vec::<u8>::new();
        for Entry(tag, form, count, value) in entries {
            out.extend(tag.to_be_bytes());
            out.extend(form.to_be_bytes());
            out.extend(count.to_be_bytes());
            if value.len() > 4 {
                out.extend((data_at as u32).to_be_bytes());
                data_at += value.len();
                data.extend(value);
            } else {
                let mut four = value.clone();
                four.resize(4, 0);
                out.extend(four);
            }
        }
        let next = out.len();
        out.extend([0; 4]);
        out.extend(data);
        next
    }
    let text = |s: &str| [s.as_bytes(), &[0]].concat();
    let long = |n: usize| (n as u32).to_be_bytes().to_vec();
    let first = |gps_at: usize| {
        vec![
            Entry(0x010F, 2, 12, text("SECRET-MAKE")),
            Entry(0x0112, 3, 1, vec![0, turn]),
            Entry(0x0132, 2, 20, text("2026:12:24 10:11:12")),
            Entry(0x8825, 4, 1, long(gps_at)),
        ]
    };
    let gps = vec![Entry(0x0002, 5, 3, gps_values())];
    let mut out = b"MM\0*\0\0\0\x08".to_vec();
    let next = ifd(&mut out, &first(0));
    let gps_at = out.len();
    ifd(&mut out, &gps);
    let small_at = out.len();
    let next_small = ifd(&mut out, &[Entry(0x0201, 4, 1, long(0))]);
    let _ = next_small;
    let mut again = b"MM\0*\0\0\0\x08".to_vec();
    ifd(&mut again, &first(gps_at));
    out[..again.len()].copy_from_slice(&again);
    out[next..next + 4].copy_from_slice(&long(small_at));
    out.extend(b"SECRET-THUMBNAIL");
    out
}

pub fn exif(turn: u8) -> Vec<u8> {
    [b"Exif\0\0".to_vec(), tiff(turn)].concat()
}

pub fn xmp() -> Vec<u8> {
    b"http://ns.adobe.com/xap/1.0/\0<x:xmpmeta exif:GPSLatitude=\"SECRET-XMP\"/>".to_vec()
}

pub fn iptc() -> Vec<u8> {
    b"Photoshop 3.0\x008BIM\x04\x04\0\0\0\0SECRET-IPTC".to_vec()
}

/// With these segments after the first one, which is JFIF.
pub fn with_segments(jpeg: &[u8], segments: &[(u8, Vec<u8>)]) -> Vec<u8> {
    let at = 4 + usize::from(u16::from_be_bytes([jpeg[4], jpeg[5]]));
    let mut out = jpeg[..at].to_vec();
    for (marker, data) in segments {
        out.extend([0xFF, *marker]);
        out.extend((data.len() as u16 + 2).to_be_bytes());
        out.extend(data);
    }
    out.extend(&jpeg[at..]);
    out
}

/// Red, green, blue and white quarters.
pub fn quarters(width: u32, height: u32) -> RgbImage {
    RgbImage::from_fn(width, height, |x, y| {
        match (x < width / 2, y < height / 2) {
            (true, true) => Rgb([255, 0, 0]),
            (false, true) => Rgb([0, 255, 0]),
            (true, false) => Rgb([0, 0, 255]),
            (false, false) => Rgb([255, 255, 255]),
        }
    })
}

pub fn noise(width: u32, height: u32) -> RgbImage {
    let mut seed = 7u32;
    RgbImage::from_fn(width, height, |_, _| {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        let [a, b, c, _] = seed.to_be_bytes();
        Rgb([a, b, c])
    })
}

/// How a camera stores what should be shown as `shown`, for an EXIF orientation.
pub fn as_stored(shown: &RgbImage, turn: u8) -> RgbImage {
    let (sw, sh) = shown.dimensions();
    let (w, h) = if turn > 4 { (sh, sw) } else { (sw, sh) };
    let mut stored = RgbImage::new(w, h);
    for (x, y, pixel) in shown.enumerate_pixels() {
        let (a, b) = match turn {
            2 => (w - 1 - x, y),
            3 => (w - 1 - x, h - 1 - y),
            4 => (x, h - 1 - y),
            5 => (y, x),
            6 => (y, h - 1 - x),
            7 => (w - 1 - y, h - 1 - x),
            8 => (w - 1 - y, x),
            _ => (x, y),
        };
        stored.put_pixel(a, b, *pixel);
    }
    stored
}

/// What a viewer makes of `stored` with this orientation, at a small size.
pub fn quarters_after(stored: &RgbImage, turn: u8, width: u32, height: u32) -> RgbImage {
    let mut picture = DynamicImage::ImageRgb8(stored.clone());
    picture.apply_orientation(image::metadata::Orientation::from_exif(turn).unwrap());
    picture
        .resize_exact(width, height, image::imageops::FilterType::Nearest)
        .to_rgb8()
}

/// The middle of each quarter has its colour.
pub fn same_picture(bytes: &[u8], wanted: &RgbImage, turn: u8) {
    let found = image::load_from_memory(bytes).unwrap().to_rgb8();
    assert_eq!(found.dimensions(), wanted.dimensions(), "{turn}");
    let (w, h) = wanted.dimensions();
    for (x, y) in [
        (w / 4, h / 4),
        (3 * w / 4, h / 4),
        (w / 4, 3 * h / 4),
        (3 * w / 4, 3 * h / 4),
    ] {
        let (a, b) = (found.get_pixel(x, y).0, wanted.get_pixel(x, y).0);
        assert!(
            a.iter().zip(b).all(|(a, b)| a.abs_diff(b) < 40),
            "{turn}: at {x},{y} {a:?} is not {b:?}"
        );
    }
}

pub fn encode_jpeg(picture: &RgbImage, icc: Option<Vec<u8>>) -> Vec<u8> {
    let mut out = Vec::new();
    let mut encoder = JpegEncoder::new_with_quality(&mut out, 90);
    if let Some(icc) = icc {
        encoder.set_icc_profile(icc).unwrap();
    }
    picture.write_with_encoder(encoder).unwrap();
    out
}

pub fn jpeg(width: u32, height: u32) -> Vec<u8> {
    encode_jpeg(&quarters(width, height), None)
}

pub fn jpeg_icc(bytes: &[u8]) -> Option<Vec<u8>> {
    JpegDecoder::new(Cursor::new(bytes))
        .unwrap()
        .icc_profile()
        .unwrap()
}

/// Enough of a profile for a test: nothing reads more than the colour space.
pub fn icc_profile(len: usize) -> Vec<u8> {
    let mut icc: Vec<u8> = (0..len).map(|i| (i % 251) as u8).collect();
    icc[16..20].copy_from_slice(b"RGB ");
    icc
}

pub fn only_orientation(turn: u8) -> Vec<u8> {
    super::super::meta::only_orientation(turn)
}

pub fn png(picture: &RgbImage, icc: Option<Vec<u8>>) -> Vec<u8> {
    let mut out = Vec::new();
    let mut encoder = PngEncoder::new(&mut out);
    if let Some(icc) = icc {
        encoder.set_icc_profile(icc).unwrap();
    }
    picture.write_with_encoder(encoder).unwrap();
    out
}

fn crc(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for byte in bytes {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xEDB8_8320 & 0u32.wrapping_sub(crc & 1));
        }
    }
    !crc
}

pub fn png_chunk(name: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let named = [name.as_slice(), data].concat();
    [
        (data.len() as u32).to_be_bytes().as_slice(),
        &named,
        &crc(&named).to_be_bytes(),
    ]
    .concat()
}

/// With these chunks after the first one.
pub fn with_chunks(png: &[u8], chunks: &[(&[u8; 4], Vec<u8>)]) -> Vec<u8> {
    let mut out = png[..33].to_vec();
    for (name, data) in chunks {
        out.extend(png_chunk(name, data));
    }
    out.extend(&png[33..]);
    out
}

pub fn chunk(png: &[u8], wanted: &[u8; 4]) -> Option<Vec<u8>> {
    let mut at = 8;
    while at + 12 <= png.len() {
        let length = u32::from_be_bytes(png[at..at + 4].try_into().unwrap()) as usize;
        if &png[at + 4..at + 8] == wanted {
            return Some(png[at + 8..at + 8 + length].to_vec());
        }
        at += 12 + length;
    }
    None
}

/// Two frames of 64 x 48.
pub fn apng() -> Vec<u8> {
    let first = png(&quarters(64, 48), None);
    let frame = |number: u32| {
        let mut data: Vec<u8> = [number, 64, 48, 0, 0]
            .iter()
            .flat_map(|n| n.to_be_bytes())
            .collect();
        data.extend([0, 1, 0, 10, 0, 0]);
        data
    };
    let data = chunk(&first, b"IDAT").unwrap();
    let mut out = first[..33].to_vec();
    out.extend(png_chunk(b"acTL", &[0, 0, 0, 2, 0, 0, 0, 0]));
    out.extend(png_chunk(b"fcTL", &frame(0)));
    out.extend(png_chunk(b"IDAT", &data));
    out.extend(png_chunk(b"fcTL", &frame(1)));
    out.extend(png_chunk(
        b"fdAT",
        &[&2u32.to_be_bytes()[..], &data].concat(),
    ));
    out.extend(png_chunk(b"IEND", &[]));
    out
}

pub fn gif(picture: &RgbImage, frames: usize) -> Vec<u8> {
    let mut out = Vec::new();
    let mut encoder = GifEncoder::new_with_speed(&mut out, 10);
    if frames > 1 {
        encoder.set_repeat(Repeat::Infinite).unwrap();
    }
    let rgba = DynamicImage::ImageRgb8(picture.clone()).to_rgba8();
    for _ in 0..frames {
        encoder.encode_frame(Frame::new(rgba.clone())).unwrap();
    }
    drop(encoder);
    out
}

/// How long the table of colours at the top is.
pub fn gif_colours(gif: &[u8]) -> usize {
    match gif[10] & 0x80 {
        0 => 0,
        _ => 3 << ((gif[10] & 7) + 1),
    }
}

pub fn gif_frames(gif: &[u8]) -> usize {
    GifDecoder::new(Cursor::new(gif))
        .unwrap()
        .into_frames()
        .collect_frames()
        .unwrap()
        .len()
}

pub fn webp(picture: &RgbImage) -> Vec<u8> {
    let mut out = Vec::new();
    picture
        .write_with_encoder(WebPEncoder::new_lossless(&mut out))
        .unwrap();
    out
}

fn riff(name: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut out = [name.as_slice(), &(data.len() as u32).to_le_bytes(), data].concat();
    if data.len() % 2 == 1 {
        out.push(0);
    }
    out
}

fn riff_file(chunks: &[u8]) -> Vec<u8> {
    let size = (chunks.len() as u32 + 4).to_le_bytes();
    [b"RIFF".as_slice(), &size, b"WEBP", chunks].concat()
}

pub fn riff_chunk(webp: &[u8], wanted: &[u8; 4]) -> Option<Vec<u8>> {
    let mut at = 12;
    while at + 8 <= webp.len() {
        let length = u32::from_le_bytes(webp[at + 4..at + 8].try_into().unwrap()) as usize;
        if &webp[at..at + 4] == wanted {
            return Some(webp[at + 8..at + 8 + length].to_vec());
        }
        at += 8 + length + length % 2;
    }
    None
}

fn extended(flags: u8, width: u32, height: u32) -> Vec<u8> {
    let mut data = vec![flags, 0, 0, 0];
    data.extend(&(width - 1).to_le_bytes()[..3]);
    data.extend(&(height - 1).to_le_bytes()[..3]);
    riff(b"VP8X", &data)
}

/// The same picture with a header for more, a profile and more chunks.
pub fn webp_with(webp: &[u8], icc: Option<&[u8]>, more: &[(&[u8; 4], Vec<u8>)]) -> Vec<u8> {
    let mut flags = 0;
    let mut rest = &webp[12..];
    let (width, height) = image::load_from_memory(webp)
        .map(|p| (p.width(), p.height()))
        .unwrap_or((64, 48));
    if &rest[..4] == b"VP8X" {
        flags = rest[8];
        rest = &rest[18..];
    }
    let mut chunks = Vec::new();
    if let Some(icc) = icc {
        flags |= 0x20;
        chunks.extend(riff(b"ICCP", icc));
    }
    chunks.extend(rest);
    for (name, data) in more {
        flags |= match *name {
            b"EXIF" => 0x08,
            b"XMP " => 0x04,
            _ => 0,
        };
        chunks.extend(riff(name, data));
    }
    riff_file(&[extended(flags, width, height), chunks].concat())
}

/// Two frames of 64 x 48, each with `inside` after its picture.
pub fn moving_webp(inside: &[(&[u8; 4], Vec<u8>)]) -> Vec<u8> {
    let still = webp(&quarters(64, 48));
    let mut chunks = extended(0x02, 64, 48);
    chunks.extend(riff(b"ANIM", &[0; 6]));
    for _ in 0..2 {
        let mut frame = vec![0, 0, 0, 0, 0, 0, 63, 0, 0, 47, 0, 0, 100, 0, 0, 0];
        frame.extend(&still[12..]);
        for (name, data) in inside {
            frame.extend(riff(name, data));
        }
        chunks.extend(riff(b"ANMF", &frame));
    }
    riff_file(&chunks)
}
