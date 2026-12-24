//! The blocks of a GIF.

use super::meta::{self, Private};
use super::{MOST_PIXELS, Parsed, Trouble, broken, too_many_pixels};

pub(super) fn is_start(bytes: &[u8]) -> bool {
    bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a")
}

/// How long the table of colours is that these flags announce.
fn table(flags: u8) -> usize {
    match flags & 0x80 {
        0 => 0,
        _ => 3 << ((flags & 7) + 1),
    }
}

/// The short blocks from here, and where they end.
fn blocks(bytes: &[u8], mut at: usize) -> Result<(Vec<&[u8]>, usize), Trouble> {
    let mut found = Vec::new();
    loop {
        let length = usize::from(*bytes.get(at).ok_or_else(broken)?);
        at += 1;
        if length == 0 {
            return Ok((found, at));
        }
        found.push(bytes.get(at..at + length).ok_or_else(broken)?);
        at += length;
    }
}

pub(super) fn parse(bytes: &[u8]) -> Result<Parsed, Trouble> {
    let mut parsed = Parsed::new();
    let screen = bytes.get(..13).ok_or_else(broken)?;
    parsed.width = u16::from_le_bytes([screen[6], screen[7]]).into();
    parsed.height = u16::from_le_bytes([screen[8], screen[9]]).into();
    let mut at = 13 + table(screen[10]);
    parsed
        .stripped
        .extend(bytes.get(..at).ok_or_else(broken)?);
    let mut frames = 0;
    loop {
        let start = at;
        match *bytes.get(at).ok_or_else(broken)? {
            0x3B => {
                parsed.stripped.push(0x3B);
                at += 1;
                break;
            }
            0x2C => {
                let head = bytes.get(at..at + 10).ok_or_else(broken)?;
                let width = u16::from_le_bytes([head[5], head[6]]);
                let height = u16::from_le_bytes([head[7], head[8]]);
                if u64::from(width) * u64::from(height) > MOST_PIXELS {
                    return Err(too_many_pixels());
                }
                // After the colours, one byte says how the pixels are packed.
                at += 10 + table(head[9]) + 1;
                at = blocks(bytes, at)?.1;
                parsed.stripped.extend(&bytes[start..at]);
                frames += 1;
            }
            0x21 => {
                let label = *bytes.get(at + 1).ok_or_else(broken)?;
                let (found, end) = blocks(bytes, at + 2)?;
                at = end;
                let first = found.first().copied().unwrap_or_default();
                match label {
                    // How long a frame is shown, and what is see-through.
                    0xF9 if first.len() >= 4 => {
                        parsed.stripped.extend([0x21, 0xF9, 4]);
                        parsed.stripped.extend(&first[..4]);
                        parsed.stripped.push(0);
                    }
                    0xFF if matches!(first, b"NETSCAPE2.0" | b"ANIMEXTS1.0") => {
                        // How often it plays.
                        let times = found.iter().skip(1).find(|b| b.len() == 3 && b[0] == 1);
                        if let Some(times) = times {
                            parsed.stripped.extend([0x21, 0xFF, 11]);
                            parsed.stripped.extend(first);
                            parsed.stripped.push(3);
                            parsed.stripped.extend(*times);
                            parsed.stripped.push(0);
                        }
                    }
                    0xFF if first == b"ICCRGBG1012" => {
                        parsed.colours.extend(&bytes[start..end]);
                        parsed.stripped.extend(&bytes[start..end]);
                    }
                    0xFF if first == b"XMP DataXMP" => {
                        meta::xmp(&bytes[start..end], &mut parsed.holds);
                    }
                    0xFE | 0x01 => {
                        parsed.holds.insert(Private::Comment);
                    }
                    _ => {
                        parsed.holds.insert(Private::Details);
                    }
                }
            }
            _ => return Err(broken()),
        }
    }
    if frames == 0 {
        return Err(broken());
    }
    parsed.moves = frames > 1;
    if bytes[at..].iter().any(|byte| *byte != 0) {
        parsed.holds.insert(Private::Extra);
    }
    Ok(parsed)
}

/// Puts the profile of the old picture into a new one.
pub(super) fn add_colours(gif: &mut Vec<u8>, colours: &[u8]) {
    let Some(flags) = gif.get(10) else { return };
    let at = (13 + table(*flags)).min(gif.len());
    gif.splice(at..at, colours.iter().copied());
}
