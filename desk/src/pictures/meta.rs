//! What the private parts of a picture say, so that the person can be told.

use std::collections::BTreeSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Private {
    Place,
    Camera,
    Date,
    Name,
    Comment,
    Text,
    SmallCopy,
    Extra,
    Details,
}

impl Private {
    pub(super) fn word(self) -> &'static str {
        match self {
            Private::Place => "place",
            Private::Camera => "camera",
            Private::Date => "date",
            Private::Name => "name",
            Private::Comment => "comment",
            Private::Text => "text",
            Private::SmallCopy => "small copy",
            Private::Extra => "extra data",
            Private::Details => "other details",
        }
    }
}

pub(super) type Holds = BTreeSet<Private>;

pub(super) fn words(holds: &Holds) -> Vec<&'static str> {
    holds.iter().map(|held| held.word()).collect()
}

/// Reads a TIFF block, which is what EXIF is, and gives the orientation from 1 to 8.
pub(super) fn exif(tiff: &[u8], holds: &mut Holds) -> u8 {
    let little = match tiff.get(..4) {
        Some(b"II*\0") => true,
        Some(b"MM\0*") => false,
        _ => {
            holds.insert(Private::Details);
            return 1;
        }
    };
    let short = |at: usize| -> Option<u16> {
        let two: [u8; 2] = tiff.get(at..at.checked_add(2)?)?.try_into().ok()?;
        Some(match little {
            true => u16::from_le_bytes(two),
            false => u16::from_be_bytes(two),
        })
    };
    let long = |at: usize| -> Option<usize> {
        let four: [u8; 4] = tiff.get(at..at.checked_add(4)?)?.try_into().ok()?;
        Some(match little {
            true => u32::from_le_bytes(four),
            false => u32::from_be_bytes(four),
        } as usize)
    };
    let mut turn = 1;
    // The first list, the one of the small picture and that of the camera's own.
    let mut lists = vec![(long(4).unwrap_or(0), true)];
    let mut read = 0;
    while let Some((at, is_first)) = lists.pop() {
        read += 1;
        let Some(count) = short(at).filter(|_| at >= 8 && read <= 8) else {
            continue;
        };
        for entry in 0..usize::from(count) {
            let entry = at.saturating_add(2 + entry * 12);
            let Some(tag) = short(entry) else { break };
            let held = match tag {
                0x0112 => {
                    if is_first
                        && let Some(value @ 1..=8) = short(entry.saturating_add(8))
                    {
                        turn = value as u8;
                    }
                    continue;
                }
                0x8769 => {
                    lists.extend(long(entry.saturating_add(8)).map(|at| (at, false)));
                    continue;
                }
                0x8825 => Private::Place,
                0x010F | 0x0110 | 0xA431..=0xA435 => Private::Camera,
                0x0132 | 0x9003 | 0x9004 => Private::Date,
                0x013B | 0x8298 | 0xA430 => Private::Name,
                0x010E | 0x9286 | 0x9C9B..=0x9C9F => Private::Comment,
                0x0201 | 0x0111 => Private::SmallCopy,
                // How the pixels are laid out, which says nothing about anyone.
                0x0100..=0x0103 | 0x011A | 0x011B | 0x0128 | 0x0202 | 0x0213 => continue,
                0x9000 | 0x9101 | 0xA000..=0xA003 | 0xA005 | 0xEA1C => continue,
                _ => Private::Details,
            };
            holds.insert(held);
        }
        if is_first {
            let next = long(at.saturating_add(2 + usize::from(count) * 12));
            lists.extend(next.filter(|next| *next > 0).map(|next| (next, false)));
        }
    }
    turn
}

/// XMP is text, so it is enough to look for the names.
pub(super) fn xmp(xml: &[u8], holds: &mut Holds) {
    let has = |names: &[&str]| {
        names
            .iter()
            .any(|name| memchr::memmem::find(xml, name.as_bytes()).is_some())
    };
    let before = holds.len();
    if has(&["GPSLatitude", "GPSLongitude", "photoshop:City", "Iptc4xmpCore:Location"]) {
        holds.insert(Private::Place);
    }
    if has(&["tiff:Make", "tiff:Model", "aux:Lens"]) {
        holds.insert(Private::Camera);
    }
    if has(&["CreateDate", "DateTimeOriginal", "DateCreated"]) {
        holds.insert(Private::Date);
    }
    if has(&["dc:creator"]) {
        holds.insert(Private::Name);
    }
    if holds.len() == before {
        holds.insert(Private::Details);
    }
}

/// A TIFF block that says nothing but the orientation, for pictures whose pixels
/// can't be turned.
pub(super) fn only_orientation(turn: u8) -> Vec<u8> {
    let mut tiff = b"MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01".to_vec();
    tiff.extend([0, turn, 0, 0, 0, 0, 0, 0]);
    tiff
}
