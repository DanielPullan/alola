//! The parts of a JPEG.

use super::meta::{self, Holds, Private};
use super::{Parsed, Trouble, broken};

pub(super) const START: &[u8] = &[0xFF, 0xD8, 0xFF];

/// More would take very long to decode. Cameras and editors stay far below.
const MOST_SCANS: usize = 100;

const APP0: u8 = 0xE0;
const APP1: u8 = 0xE1;
const APP2: u8 = 0xE2;
const APP13: u8 = 0xED;
const APP14: u8 = 0xEE;
const COM: u8 = 0xFE;
const SOS: u8 = 0xDA;
const EOI: u8 = 0xD9;

const ICC: &[u8] = b"ICC_PROFILE\0";

fn push(out: &mut Vec<u8>, marker: u8, data: &[u8]) {
    out.extend([0xFF, marker]);
    out.extend((data.len() as u16 + 2).to_be_bytes());
    out.extend(data);
}

/// Width, height and the number of colours, if this segment starts a frame.
pub(super) fn frame(marker: u8, data: &[u8]) -> Option<(u32, u32, u8)> {
    let is_frame = matches!(marker, 0xC0..=0xCF) && !matches!(marker, 0xC4 | 0xC8 | 0xCC);
    let data = data.get(..6).filter(|_| is_frame)?;
    let height = u16::from_be_bytes([data[1], data[2]]);
    let width = u16::from_be_bytes([data[3], data[4]]);
    Some((width.into(), height.into(), data[5]))
}

/// What stays of a segment. Notes down what is private in it, and the orientation.
pub(super) fn keep(marker: u8, data: &[u8], holds: &mut Holds, turn: &mut u8) -> Option<Vec<u8>> {
    let held = match marker {
        APP0 if data.starts_with(b"JFIF\0") && data.len() >= 14 => {
            if data.len() > 14 || data[12] != 0 || data[13] != 0 {
                holds.insert(Private::SmallCopy);
            }
            // Without its own small picture.
            return Some([&data[..12], &[0, 0]].concat());
        }
        APP0 if data.starts_with(b"JFXX\0") => Private::SmallCopy,
        APP1 if data.starts_with(b"Exif\0\0") => {
            *turn = meta::exif(&data[6..], holds);
            return None;
        }
        APP1 if data.starts_with(b"http://ns.adobe.com/") => {
            meta::xmp(data, holds);
            return None;
        }
        APP2 if data.starts_with(ICC) => return Some(data.to_vec()),
        // More pictures after the first: small ones, depth or brightness.
        APP2 if data.starts_with(b"MPF\0") => Private::Extra,
        // Says how the colours are stored.
        APP14 if data.starts_with(b"Adobe") && data.len() >= 12 => {
            return Some(data[..12].to_vec());
        }
        APP13 => Private::Details,
        COM => Private::Comment,
        APP0..=0xEF => Private::Details,
        _ => return Some(data.to_vec()),
    };
    holds.insert(held);
    None
}

pub(super) fn parse(bytes: &[u8]) -> Result<Parsed, Trouble> {
    let mut parsed = Parsed::new();
    let out = &mut parsed.stripped;
    out.extend(&START[..2]);
    let mut at = 2;
    let mut scans = 0;
    let mut size = None;
    loop {
        if bytes.get(at) != Some(&0xFF) {
            return Err(broken());
        }
        // There may be more than one.
        while bytes.get(at) == Some(&0xFF) {
            at += 1;
        }
        let marker = *bytes.get(at).ok_or_else(broken)?;
        at += 1;
        if marker == EOI {
            out.extend([0xFF, EOI]);
            break;
        }
        if marker < 0xC0 || (0xD0..=0xD8).contains(&marker) {
            return Err(broken());
        }
        let length = bytes.get(at..at + 2).ok_or_else(broken)?;
        let length = usize::from(u16::from_be_bytes([length[0], length[1]]));
        let data = bytes.get(at + 2..at + length.max(2)).ok_or_else(broken)?;
        at += length.max(2);
        if let Some((width, height, colours)) = frame(marker, data) {
            if size.replace((width, height)).is_some() {
                return Err(broken());
            }
            parsed.is_cmyk = colours == 4;
        }
        if let Some(kept) = keep(marker, data, &mut parsed.holds, &mut parsed.turn) {
            if marker == APP2 {
                push(&mut parsed.colours, marker, &kept);
            }
            push(out, marker, &kept);
        }
        if marker == SOS {
            scans += 1;
            if scans > MOST_SCANS {
                return Err(broken());
            }
            // The picture itself goes up to the next marker. In it, FF is followed
            // by a zero, or starts a restart.
            let start = at;
            loop {
                let found = memchr::memchr(0xFF, bytes.get(at..).ok_or_else(broken)?);
                at += found.ok_or_else(broken)?;
                match bytes.get(at + 1) {
                    Some(0x00 | 0xD0..=0xD7) => at += 2,
                    Some(0xFF) => at += 1,
                    Some(_) => break,
                    None => return Err(broken()),
                }
            }
            out.extend(&bytes[start..at]);
        }
    }
    if bytes[at..].iter().any(|byte| !matches!(byte, 0 | 0xFF)) {
        parsed.holds.insert(Private::Extra);
    }
    (parsed.width, parsed.height) = size.ok_or_else(broken)?;
    Ok(parsed)
}

/// Where new segments go: after JFIF, which has to be first.
fn after_first(jpeg: &[u8]) -> usize {
    match jpeg.get(2..6) {
        Some([0xFF, APP0, high, low]) => 4 + usize::from(u16::from_be_bytes([*high, *low])),
        _ => 2,
    }
}

fn insert(jpeg: &mut Vec<u8>, segments: &[u8]) {
    let at = after_first(jpeg).min(jpeg.len());
    jpeg.splice(at..at, segments.iter().copied());
}

/// Says how to turn a picture whose pixels stay as they are.
pub(super) fn add_orientation(jpeg: &mut Vec<u8>, turn: u8) {
    let mut segment = Vec::new();
    let data = [b"Exif\0\0".to_vec(), meta::only_orientation(turn)].concat();
    push(&mut segment, APP1, &data);
    insert(jpeg, &segment);
}

/// Puts the profile of the old picture into a new one.
pub(super) fn add_colours(jpeg: &mut Vec<u8>, colours: &[u8]) {
    insert(jpeg, colours);
}
