//! The chunks of a WebP, also one that moves.

use super::meta::{self, Private};
use super::{Parsed, Trouble, broken};

const MOVES: u8 = 0x02;
const HAS_XMP: u8 = 0x04;
const HAS_EXIF: u8 = 0x08;
const ALPHA: u8 = 0x10;
const PROFILE: u8 = 0x20;

pub(super) fn is_start(bytes: &[u8]) -> bool {
    bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP")
}

fn chunk(name: &[u8], data: &[u8]) -> Vec<u8> {
    let mut out = name.to_vec();
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(data);
    out.resize(out.len() + data.len() % 2, 0);
    out
}

fn file(chunks: &[u8]) -> Vec<u8> {
    let mut out = b"RIFF".to_vec();
    out.extend((chunks.len() as u32 + 4).to_le_bytes());
    out.extend(b"WEBP");
    out.extend(chunks);
    out
}

/// The name and data of each chunk.
fn chunks(mut bytes: &[u8]) -> impl Iterator<Item = Result<(&[u8], &[u8]), Trouble>> {
    std::iter::from_fn(move || {
        if bytes.is_empty() {
            return None;
        }
        let one = || {
            let head = bytes.get(..8).ok_or_else(broken)?;
            let length = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize;
            let data = bytes.get(8..8usize.saturating_add(length));
            Ok((&head[..4], data.ok_or_else(broken)?))
        };
        let found = one();
        bytes = match &found {
            Ok((_, data)) => bytes
                .get(8 + data.len() + data.len() % 2..)
                .unwrap_or_default(),
            Err(_) => &[],
        };
        Some(found)
    })
}

fn three(bytes: &[u8]) -> u32 {
    u32::from_le_bytes([bytes[0], bytes[1], bytes[2], 0])
}

/// The size of the whole picture, as the header for more says it.
pub(super) fn canvas(header: &[u8]) -> Option<(u32, u32)> {
    let header = header.get(..10)?;
    Some((three(&header[4..]) + 1, three(&header[7..]) + 1))
}

/// Width and height as the pixels themselves say.
pub(super) fn pixels(name: &[u8], data: &[u8]) -> Option<(u32, u32)> {
    match name {
        b"VP8L" => {
            let head = data.get(..5).filter(|head| head[0] == 0x2F)?;
            let bits = u32::from_le_bytes([head[1], head[2], head[3], head[4]]);
            Some(((bits & 0x3FFF) + 1, ((bits >> 14) & 0x3FFF) + 1))
        }
        b"VP8 " => {
            let head = data
                .get(..10)
                .filter(|head| head[3..6] == [0x9D, 1, 0x2A])?;
            let side = |at: usize| u32::from(u16::from_le_bytes([head[at], head[at + 1]]) & 0x3FFF);
            Some((side(6), side(8)))
        }
        _ => None,
    }
}

/// What EXIF or XMP says. Everything else that isn't the picture is noted down too.
pub(super) fn note(name: &[u8], data: &[u8], parsed: &mut Parsed) {
    match name {
        b"EXIF" => {
            let tiff = data.strip_prefix(b"Exif\0\0").unwrap_or(data);
            parsed.turn = meta::exif(tiff, &mut parsed.holds);
        }
        b"XMP " => meta::xmp(data, &mut parsed.holds),
        _ => {
            parsed.holds.insert(Private::Details);
        }
    }
}

/// A frame without whatever else is in it.
fn frame(data: &[u8], parsed: &mut Parsed) -> Result<Vec<u8>, Trouble> {
    let head = data.get(..16).ok_or_else(broken)?;
    let mut out = head.to_vec();
    let mut size = None;
    for found in chunks(&data[16..]) {
        let (name, data) = found?;
        match name {
            b"ALPH" => {}
            b"VP8 " | b"VP8L" => size = pixels(name, data),
            _ => {
                note(name, data, parsed);
                continue;
            }
        }
        out.extend(chunk(name, data));
    }
    let (width, height) = size.ok_or_else(broken)?;
    if width > parsed.width || height > parsed.height {
        return Err(broken());
    }
    Ok(out)
}

pub(super) fn parse(bytes: &[u8]) -> Result<Parsed, Trouble> {
    let mut parsed = Parsed::new();
    let head = bytes.get(..12).ok_or_else(broken)?;
    let size = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize;
    let end = size.checked_add(8).filter(|end| *end >= 12);
    let inside = end.and_then(|end| bytes.get(12..end)).ok_or_else(broken)?;
    let mut kept = Vec::new();
    let mut header = None;
    let mut still = None;
    let mut frames = 0;
    for found in chunks(inside) {
        let (name, data) = found?;
        match name {
            b"VP8X" if kept.is_empty() => {
                header = Some(canvas(data).ok_or_else(broken)?);
                (parsed.width, parsed.height) = header.unwrap_or_default();
                parsed.moves |= data[0] & MOVES != 0;
                let mut data = data.to_vec();
                data[0] &= !(HAS_EXIF | HAS_XMP);
                kept.extend(chunk(name, &data));
            }
            b"ICCP" => {
                parsed.colours.extend(chunk(name, data));
                kept.extend(chunk(name, data));
            }
            b"ANIM" => {
                parsed.moves = true;
                kept.extend(chunk(name, data));
            }
            b"ANMF" if header.is_some() => {
                parsed.moves = true;
                frames += 1;
                let frame = frame(data, &mut parsed)?;
                kept.extend(chunk(name, &frame));
            }
            b"ALPH" => kept.extend(chunk(name, data)),
            b"VP8 " | b"VP8L" if still.is_none() => {
                still = Some(pixels(name, data).ok_or_else(broken)?);
                kept.extend(chunk(name, data));
            }
            _ => note(name, data, &mut parsed),
        }
    }
    match (parsed.moves, header, still) {
        (true, Some(_), None) if frames > 0 => {}
        (false, None, Some(size)) => (parsed.width, parsed.height) = size,
        (false, Some(header), Some(size)) if header == size => {}
        _ => return Err(broken()),
    }
    if bytes[8 + size..].iter().any(|byte| *byte != 0) {
        parsed.holds.insert(Private::Extra);
    }
    parsed.stripped = file(&kept);
    Ok(parsed)
}

/// The header for more, from the size of a picture.
fn header(flags: u8, width: u32, height: u32) -> Vec<u8> {
    let mut data = vec![flags, 0, 0, 0];
    data.extend(&width.saturating_sub(1).to_le_bytes()[..3]);
    data.extend(&height.saturating_sub(1).to_le_bytes()[..3]);
    chunk(b"VP8X", &data)
}

/// Says how to turn a picture whose pixels stay as they are.
pub(super) fn add_orientation(webp: &mut Vec<u8>, turn: u8, width: u32, height: u32) {
    let mut inside = webp.get(12..).unwrap_or_default().to_vec();
    if !inside.starts_with(b"VP8X") {
        inside.splice(0..0, header(ALPHA, width, height));
    }
    if let Some(flags) = inside.get_mut(8) {
        *flags |= HAS_EXIF;
    }
    inside.extend(chunk(b"EXIF", &meta::only_orientation(turn)));
    *webp = file(&inside);
}

/// Puts the profile of the old picture into a new one, which has none yet.
pub(super) fn add_colours(webp: &mut Vec<u8>, colours: &[u8], width: u32, height: u32) {
    if colours.is_empty() {
        return;
    }
    let mut inside = header(PROFILE | ALPHA, width, height);
    inside.extend(colours);
    inside.extend(webp.get(12..).unwrap_or_default());
    *webp = file(&inside);
}
