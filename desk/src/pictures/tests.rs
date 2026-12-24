use std::io::Cursor;

use image::codecs::jpeg::{JpegDecoder, JpegEncoder};
use image::{DynamicImage, ImageDecoder, ImageEncoder, Rgb, RgbImage};

use super::*;

mod make;

use make::*;

#[test]
fn a_jpeg_loses_place_camera_date_and_comment_without_being_encoded_again() {
    let plain = jpeg(64, 48);
    let mut comment = Vec::from(COMMENT);
    comment.push(0);
    let dirty = with_segments(&plain, &[(0xE1, exif(1)), (0xFE, comment), (0xE1, xmp()), (0xED, iptc())]);
    let dirty = [dirty, b"SECRET-TRAILER".to_vec()].concat();
    let cleaned = clean(&dirty, false).unwrap();
    assert_eq!(cleaned.kind, Kind::Jpeg);
    assert_eq!(cleaned.bytes, plain);
    assert_eq!(cleaned.before, (64, 48));
    assert_eq!(cleaned.after, (64, 48));
    assert_eq!(cleaned.size_before, dirty.len() as u64);
    assert_eq!(cleaned.size_after, plain.len() as u64);
    for word in ["place", "camera", "date", "comment", "small copy", "extra data", "other details"] {
        assert!(cleaned.removed.contains(&word), "{word}: {:?}", cleaned.removed);
    }
    no_secrets(&cleaned.bytes);
}

#[test]
fn a_plain_jpeg_is_left_as_it_is() {
    let plain = jpeg(64, 48);
    let cleaned = clean(&plain, false).unwrap();
    assert_eq!(cleaned.bytes, plain);
    assert!(cleaned.removed.is_empty(), "{:?}", cleaned.removed);
}

#[test]
fn all_orientations_are_turned_the_right_way_up() {
    let shown = quarters(64, 48);
    for turn in 1..=8 {
        let stored = as_stored(&shown, turn);
        let dirty = with_segments(&encode_jpeg(&stored, None), &[(0xE1, exif(turn))]);
        let cleaned = clean(&dirty, false).unwrap();
        assert_eq!(cleaned.before, (64, 48), "{turn}");
        assert_eq!(cleaned.after, (64, 48), "{turn}");
        same_picture(&cleaned.bytes, &shown, turn);
        no_secrets(&cleaned.bytes);
    }
}

#[test]
fn the_colour_profile_stays_as_it_was() {
    let icc = icc_profile(100_000);
    let plain = encode_jpeg(&quarters(64, 48), Some(icc.clone()));
    for turn in [1, 6] {
        let dirty = with_segments(&plain, &[(0xE1, exif(turn))]);
        let cleaned = clean(&dirty, false).unwrap();
        assert_eq!(jpeg_icc(&cleaned.bytes), Some(icc.clone()), "{turn}");
    }
}

#[test]
fn a_large_jpeg_is_made_smaller_unless_kept() {
    let dirty = with_segments(&jpeg(3000, 1500), &[(0xE1, exif(6))]);
    let cleaned = clean(&dirty, false).unwrap();
    assert_eq!(cleaned.before, (1500, 3000));
    assert_eq!(cleaned.after, (1000, 2000));
    same_picture(&cleaned.bytes, &quarters_after(&quarters(3000, 1500), 6, 1000, 2000), 6);
    let kept = clean(&dirty, true).unwrap();
    assert_eq!(kept.after, (1500, 3000));
    no_secrets(&kept.bytes);
}

#[test]
fn a_picture_that_would_only_grow_keeps_its_pixels() {
    // So poorly saved that a new one would be larger.
    let picture = noise(2100, 300);
    let mut small = Vec::new();
    picture.write_with_encoder(JpegEncoder::new_with_quality(&mut small, 5)).unwrap();
    let cleaned = clean(&small, false).unwrap();
    assert_eq!(cleaned.bytes, small);
    assert_eq!(cleaned.after, (2100, 300));
    assert!(cleaned.note.is_some());
}

#[test]
fn other_kinds_are_refused_with_a_hint() {
    let heic = b"\0\0\0\x18ftypheic\0\0\0\0mif1heic".to_vec();
    let avif = b"\0\0\0\x1cftypavif\0\0\0\0avifmif1miaf".to_vec();
    let svg = b"<?xml version=\"1.0\"?>\n<!-- x --><svg xmlns=\"http://www.w3.org/2000/svg\"/>".to_vec();
    for (bytes, word) in [
        (heic, "HEIC"),
        (avif, "AVIF"),
        (svg, "SVG"),
        (b"BM\0\0\0\0".to_vec(), "BMP"),
        (b"II*\0\x08\0\0\0".to_vec(), "TIFF"),
        (b"hello".to_vec(), "picture"),
        (Vec::new(), "picture"),
    ] {
        let trouble = clean(&bytes, false).unwrap_err();
        assert!(trouble.text.contains(word), "{trouble}");
        assert!(!trouble.hint.is_empty());
    }
}

#[test]
fn a_picture_with_too_many_pixels_is_refused_before_decoding() {
    let mut bomb = jpeg(64, 48);
    let at = bomb.windows(2).position(|w| w == [0xFF, 0xC0]).unwrap();
    bomb[at + 5..at + 9].copy_from_slice(&[0xFF, 0xFF, 0xFF, 0xFF]);
    let trouble = clean(&bomb, false).unwrap_err();
    assert!(trouble.text.contains("pixels"), "{trouble}");
}
