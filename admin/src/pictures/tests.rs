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
    let dirty = with_segments(
        &plain,
        &[
            (0xE1, exif(1)),
            (0xFE, comment),
            (0xE1, xmp()),
            (0xED, iptc()),
        ],
    );
    let dirty = [dirty, b"SECRET-TRAILER".to_vec()].concat();
    let cleaned = clean(&dirty, false).unwrap();
    assert_eq!(cleaned.kind, Kind::Jpeg);
    assert_eq!(cleaned.bytes, plain);
    assert_eq!(cleaned.before, (64, 48));
    assert_eq!(cleaned.after, (64, 48));
    assert_eq!(cleaned.size_before, dirty.len() as u64);
    assert_eq!(cleaned.size_after, plain.len() as u64);
    for word in [
        "place",
        "camera",
        "date",
        "comment",
        "small copy",
        "extra data",
        "other details",
    ] {
        assert!(
            cleaned.removed.contains(&word),
            "{word}: {:?}",
            cleaned.removed
        );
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
    same_picture(
        &cleaned.bytes,
        &quarters_after(&quarters(3000, 1500), 6, 1000, 2000),
        6,
    );
    let kept = clean(&dirty, true).unwrap();
    assert_eq!(kept.after, (1500, 3000));
    no_secrets(&kept.bytes);
}

#[test]
fn a_picture_that_would_only_grow_keeps_its_pixels() {
    // So poorly saved that a new one would be larger.
    let picture = noise(2100, 300);
    let mut small = Vec::new();
    picture
        .write_with_encoder(JpegEncoder::new_with_quality(&mut small, 5))
        .unwrap();
    let cleaned = clean(&small, false).unwrap();
    assert_eq!(cleaned.bytes, small);
    assert_eq!(cleaned.after, (2100, 300));
    assert!(cleaned.note.is_some());
}

#[test]
fn other_kinds_are_refused_with_a_hint() {
    let heic = b"\0\0\0\x18ftypheic\0\0\0\0mif1heic".to_vec();
    let avif = b"\0\0\0\x1cftypavif\0\0\0\0avifmif1miaf".to_vec();
    let svg =
        b"<?xml version=\"1.0\"?>\n<!-- x --><svg xmlns=\"http://www.w3.org/2000/svg\"/>".to_vec();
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

#[test]
fn a_png_loses_its_text_and_exif_and_keeps_its_pixels() {
    let plain = png(&quarters(64, 48), None);
    let dirty = with_chunks(
        &plain,
        &[
            (
                b"tEXt",
                [b"Comment\0".as_slice(), COMMENT.as_bytes()].concat(),
            ),
            (
                b"iTXt",
                b"XML:com.adobe.xmp\0\0\0\0\0<x exif:GPSLatitude=\"SECRET-XMP\"/>".to_vec(),
            ),
            (b"zTXt", b"Author\0\0SECRET-ZIPPED".to_vec()),
            (b"eXIf", tiff(1)),
            (b"tIME", vec![7, 234, 12, 24, 1, 2, 3]),
            (b"prVt", b"SECRET-OWN".to_vec()),
        ],
    );
    let dirty = [dirty, b"SECRET-TRAILER".to_vec()].concat();
    let cleaned = clean(&dirty, false).unwrap();
    assert_eq!(cleaned.kind, Kind::Png);
    assert_eq!(cleaned.bytes, plain);
    for word in ["place", "camera", "date", "text", "extra data"] {
        assert!(
            cleaned.removed.contains(&word),
            "{word}: {:?}",
            cleaned.removed
        );
    }
    no_secrets(&cleaned.bytes);
}

#[test]
fn a_png_is_turned_and_keeps_what_says_its_colours() {
    let icc = icc_profile(3000);
    let gamma = 45455u32.to_be_bytes().to_vec();
    let shown = quarters(64, 48);
    let plain = png(&as_stored(&shown, 6), Some(icc.clone()));
    let dirty = with_chunks(&plain, &[(b"gAMA", gamma.clone()), (b"eXIf", tiff(6))]);
    let cleaned = clean(&dirty, false).unwrap();
    assert_eq!(cleaned.after, (64, 48));
    same_picture(&cleaned.bytes, &shown, 6);
    assert_eq!(chunk(&cleaned.bytes, b"gAMA"), Some(gamma));
    assert_eq!(chunk(&cleaned.bytes, b"iCCP"), chunk(&plain, b"iCCP"));
    assert_eq!(chunk(&cleaned.bytes, b"eXIf"), None);
    no_secrets(&cleaned.bytes);
}

#[test]
fn large_still_pictures_of_each_kind_are_made_smaller() {
    let picture = quarters(2600, 1300);
    for bytes in [png(&picture, None), gif(&picture, 1), webp(&picture)] {
        let cleaned = clean(&bytes, false).unwrap();
        // Flat colours compress so well that a smaller one may not be a smaller file.
        if cleaned.note.is_none() {
            assert_eq!(cleaned.after, (2000, 1000), "{:?}", cleaned.kind);
            same_picture(&cleaned.bytes, &quarters(2000, 1000), 1);
        } else {
            assert_eq!(cleaned.bytes, bytes, "{:?}", cleaned.kind);
        }
        assert_eq!(clean(&bytes, true).unwrap().after, (2600, 1300));
    }
    for bytes in [
        png(&noise(2600, 100), None),
        gif(&noise(2600, 100), 1),
        webp(&noise(2600, 100)),
    ] {
        let cleaned = clean(&bytes, false).unwrap();
        assert_eq!(
            cleaned.after,
            (2000, 77),
            "{:?} {:?}",
            cleaned.kind,
            cleaned.note
        );
    }
}

#[test]
fn a_moving_png_keeps_moving() {
    let moving = apng();
    let dirty = with_chunks(
        &moving,
        &[(
            b"tEXt",
            [b"Comment\0".as_slice(), COMMENT.as_bytes()].concat(),
        )],
    );
    let cleaned = clean(&dirty, false).unwrap();
    assert_eq!(cleaned.bytes, moving);
    let turned = with_chunks(&moving, &[(b"eXIf", tiff(6))]);
    let cleaned = clean(&turned, false).unwrap();
    assert_eq!(chunk(&cleaned.bytes, b"eXIf"), Some(only_orientation(6)));
    assert!(chunk(&cleaned.bytes, b"fdAT").is_some());
    assert_eq!(cleaned.after, (48, 64));
    no_secrets(&cleaned.bytes);
}

#[test]
fn a_moving_gif_keeps_moving_and_loses_its_comments() {
    let plain = gif(&quarters(64, 48), 3);
    let mut blocks = vec![0x21, 0xFE, COMMENT.len() as u8];
    blocks.extend(COMMENT.as_bytes());
    blocks.push(0);
    blocks.extend(b"\x21\xFF\x0bXMP DataXMP\x0cSECRET-XMP!!\0");
    let at = 13 + gif_colours(&plain);
    let mut dirty = plain.clone();
    dirty.splice(at..at, blocks);
    dirty.extend(b"SECRET-TRAILER");
    let cleaned = clean(&dirty, false).unwrap();
    assert_eq!(cleaned.kind, Kind::Gif);
    assert_eq!(cleaned.bytes, plain);
    assert!(cleaned.removed.contains(&"comment"));
    assert!(cleaned.removed.contains(&"extra data"));
    assert_eq!(gif_frames(&cleaned.bytes), 3);
    no_secrets(&cleaned.bytes);
}

#[test]
fn a_webp_loses_exif_and_xmp() {
    let plain = webp(&quarters(64, 48));
    let dirty = webp_with(
        &plain,
        None,
        &[
            (b"EXIF", tiff(1)),
            (b"XMP ", xmp()),
            (b"JUNK", b"SECRET-JUNK".to_vec()),
        ],
    );
    let dirty = [dirty, b"SECRET-TRAILER".to_vec()].concat();
    let cleaned = clean(&dirty, false).unwrap();
    assert_eq!(cleaned.kind, Kind::Webp);
    for word in ["place", "camera", "date", "extra data"] {
        assert!(
            cleaned.removed.contains(&word),
            "{word}: {:?}",
            cleaned.removed
        );
    }
    assert_eq!(riff_chunk(&cleaned.bytes, b"EXIF"), None);
    assert_eq!(riff_chunk(&cleaned.bytes, b"XMP "), None);
    assert_eq!(
        riff_chunk(&cleaned.bytes, b"VP8L"),
        riff_chunk(&plain, b"VP8L")
    );
    assert_eq!(riff_chunk(&cleaned.bytes, b"VP8X").unwrap()[0], 0);
    same_picture(&cleaned.bytes, &quarters(64, 48), 1);
    no_secrets(&cleaned.bytes);
}

#[test]
fn a_webp_is_turned_and_keeps_its_profile() {
    let icc = icc_profile(3001);
    let shown = quarters(64, 48);
    let dirty = webp_with(
        &webp(&as_stored(&shown, 8)),
        Some(&icc),
        &[(b"EXIF", tiff(8))],
    );
    let cleaned = clean(&dirty, false).unwrap();
    assert_eq!(cleaned.after, (64, 48));
    same_picture(&cleaned.bytes, &shown, 8);
    assert_eq!(riff_chunk(&cleaned.bytes, b"ICCP"), Some(icc));
    no_secrets(&cleaned.bytes);
}

#[test]
fn a_moving_webp_keeps_moving() {
    let moving = moving_webp(&[]);
    let dirty = moving_webp(&[(b"SECR", b"SECRET-INNER".to_vec())]);
    let dirty = webp_with(&dirty, None, &[(b"EXIF", tiff(1))]);
    let cleaned = clean(&dirty, false).unwrap();
    assert_eq!(cleaned.bytes, moving);
    no_secrets(&cleaned.bytes);
    let turned = webp_with(&moving, None, &[(b"EXIF", tiff(6))]);
    let cleaned = clean(&turned, false).unwrap();
    assert_eq!(
        riff_chunk(&cleaned.bytes, b"EXIF"),
        Some(only_orientation(6))
    );
    assert_eq!(riff_chunk(&cleaned.bytes, b"VP8X").unwrap()[0] & 0x0A, 0x0A);
    assert_eq!(cleaned.after, (48, 64));
    no_secrets(&cleaned.bytes);
}

fn samples() -> Vec<Vec<u8>> {
    let picture = quarters(16, 12);
    vec![
        with_segments(&jpeg(16, 12), &[(0xE1, exif(6))]),
        with_chunks(
            &png(&picture, Some(icc_profile(200))),
            &[(b"eXIf", tiff(6))],
        ),
        gif(&picture, 2),
        webp_with(&webp(&picture), None, &[(b"EXIF", tiff(6))]),
        moving_webp(&[]),
        apng(),
    ]
}

#[test]
fn a_cut_off_picture_is_trouble() {
    for sample in samples() {
        assert!(clean(&sample, false).is_ok());
        for length in 0..sample.len() {
            assert!(
                clean(&sample[..length], false).is_err(),
                "{length} of {:?}",
                &sample[..4]
            );
        }
    }
}

#[test]
fn damaged_and_random_files_never_stop_the_app() {
    let mut seed = 1u64;
    let mut random = move |below: usize| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        (seed >> 33) as usize % below
    };
    for sample in samples() {
        for _ in 0..400 {
            let mut damaged = sample.clone();
            for _ in 0..1 + random(4) {
                let at = random(damaged.len());
                damaged[at] = random(256) as u8;
            }
            let _ = clean(&damaged, false);
        }
    }
    for start in [
        &[0xFF, 0xD8, 0xFF][..],
        b"\x89PNG\r\n\x1a\n",
        b"GIF89a",
        b"RIFF\x40\0\0\0WEBP",
        b"",
    ] {
        for _ in 0..200 {
            let mut bytes = start.to_vec();
            bytes.extend((0..random(300)).map(|_| random(256) as u8));
            let _ = clean(&bytes, false);
        }
    }
}

mod heif;
mod site;
