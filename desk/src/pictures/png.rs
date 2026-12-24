//! The chunks of a PNG, also one that moves.

use super::meta::{self, Private};
use super::{Parsed, Trouble, broken};

pub(super) const START: &[u8] = b"\x89PNG\r\n\x1a\n";

/// The signature and the header chunk, which has to be first.
const HEADER: usize = 33;

pub(super) fn chunk(name: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut crc = !0u32;
    for byte in name.iter().chain(data) {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xEDB8_8320 & 0u32.wrapping_sub(crc & 1));
        }
    }
    let mut out = (data.len() as u32).to_be_bytes().to_vec();
    out.extend(name);
    out.extend(data);
    out.extend((!crc).to_be_bytes());
    out
}

/// Whether a chunk stays. Notes down what is private in it, and the orientation.
pub(super) fn keep(name: &[u8], data: &[u8], parsed: &mut Parsed) -> Result<bool, Trouble> {
    let held = match name {
        b"IHDR" | b"PLTE" | b"IDAT" | b"IEND" | b"tRNS" | b"bKGD" | b"pHYs" | b"sBIT" | b"hIST" => {
            return Ok(true);
        }
        b"gAMA" | b"cHRM" | b"sRGB" | b"iCCP" | b"cICP" | b"mDCv" | b"cLLi" => return Ok(true),
        b"acTL" => {
            parsed.moves = true;
            return Ok(true);
        }
        b"fcTL" | b"fdAT" => return Ok(true),
        b"eXIf" => {
            parsed.turn = meta::exif(data, &mut parsed.holds);
            return Ok(false);
        }
        b"tEXt" | b"zTXt" | b"iTXt" => {
            if data.starts_with(b"XML:com.adobe.xmp\0") {
                meta::xmp(data, &mut parsed.holds);
            }
            Private::Text
        }
        b"tIME" => Private::Date,
        // A capital says that the picture can't be shown without it.
        _ if name.first().is_some_and(u8::is_ascii_uppercase) => return Err(broken()),
        _ => Private::Details,
    };
    parsed.holds.insert(held);
    Ok(false)
}

fn is_colours(name: &[u8]) -> bool {
    matches!(
        name,
        b"gAMA" | b"cHRM" | b"sRGB" | b"iCCP" | b"cICP" | b"mDCv" | b"cLLi"
    )
}

pub(super) fn parse(bytes: &[u8]) -> Result<Parsed, Trouble> {
    let mut parsed = Parsed::new();
    parsed.stripped.extend(START);
    let mut at = START.len();
    let mut has_pixels = false;
    loop {
        let head = bytes.get(at..at + 8).ok_or_else(broken)?;
        let length = u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as usize;
        let name = &head[4..8];
        let end = at.checked_add(12).and_then(|a| a.checked_add(length));
        let whole = bytes.get(at..end.ok_or_else(broken)?).ok_or_else(broken)?;
        let data = &whole[8..8 + length];
        if at == START.len() {
            if name != b"IHDR" || length != 13 {
                return Err(broken());
            }
            parsed.width = u32::from_be_bytes([data[0], data[1], data[2], data[3]]);
            parsed.height = u32::from_be_bytes([data[4], data[5], data[6], data[7]]);
        }
        at += whole.len();
        has_pixels |= name == b"IDAT";
        if keep(name, data, &mut parsed)? {
            if is_colours(name) {
                parsed.colours.extend(whole);
            }
            parsed.stripped.extend(whole);
        }
        if name == b"IEND" {
            break;
        }
    }
    if !has_pixels {
        return Err(broken());
    }
    if bytes[at..].iter().any(|byte| *byte != 0) {
        parsed.holds.insert(Private::Extra);
    }
    Ok(parsed)
}

fn insert(png: &mut Vec<u8>, chunks: &[u8]) {
    let at = HEADER.min(png.len());
    png.splice(at..at, chunks.iter().copied());
}

/// Says how to turn a picture whose pixels stay as they are.
pub(super) fn add_orientation(png: &mut Vec<u8>, turn: u8) {
    insert(png, &chunk(b"eXIf", &meta::only_orientation(turn)));
}

/// Puts what says the colours of the old picture into a new one.
pub(super) fn add_colours(png: &mut Vec<u8>, colours: &[u8]) {
    insert(png, colours);
}
