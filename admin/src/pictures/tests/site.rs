//! Putting pictures into a site, and finding and cleaning those that are there.

use std::fs;
use std::path::Path;

use tempfile::TempDir;

use super::make::*;
use super::*;

fn put(root: &Path, file: &str, bytes: &[u8]) {
    let path = root.join(file);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

fn names(folder: &Path) -> Vec<String> {
    let mut names: Vec<_> = fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[test]
fn a_picture_gets_a_plain_name_with_the_right_ending() {
    let site = TempDir::new().unwrap();
    let jpeg = jpeg(8, 8);
    for (given, wanted) in [
        ("My Holiday  Photo.JPEG", "my-holiday-photo.jpg"),
        ("Café à côté.png", "cafe-a-cote.jpg"),
        ("../../etc/passwd", "passwd.jpg"),
        ("C:\\Users\\me\\IMG_1.HEIC", "img_1.jpg"),
        (".hidden", "picture.jpg"),
        ("CON.jpg", "con-picture.jpg"),
        ("lpt1.final.jpg", "lpt1-picture-final.jpg"),
        ("雪.jpg", "picture.jpg"),
    ] {
        let folder = TempDir::new_in(site.path()).unwrap();
        let placed = place(folder.path(), given, &jpeg).unwrap();
        assert_eq!(placed.file, format!("assets/{wanted}"), "{given}");
        assert_eq!(names(&folder.path().join("assets")), [wanted], "{given}");
    }
    let placed = place(site.path(), &"long ".repeat(100), &jpeg).unwrap();
    assert!(placed.file.len() < 80, "{}", placed.file);
}

#[test]
fn a_picture_never_goes_over_another_file() {
    let site = TempDir::new().unwrap();
    put(site.path(), "assets/Photo.JPG", b"theirs");
    let (first, second) = (jpeg(8, 8), jpeg(16, 8));
    let placed = place(site.path(), "photo.jpg", &first).unwrap();
    assert_eq!(
        (placed.file.as_str(), placed.was_there),
        ("assets/photo-2.jpg", false)
    );
    let placed = place(site.path(), "photo.jpg", &second).unwrap();
    assert_eq!(placed.file, "assets/photo-3.jpg");
    let placed = place(site.path(), "Photo.jpg", &first).unwrap();
    assert_eq!(
        (placed.file.as_str(), placed.was_there),
        ("assets/photo-2.jpg", true)
    );
    assert_eq!(
        names(&site.path().join("assets")),
        ["Photo.JPG", "photo-2.jpg", "photo-3.jpg"]
    );
    assert_eq!(
        fs::read(site.path().join("assets/Photo.JPG")).unwrap(),
        b"theirs"
    );
    assert_eq!(
        fs::read(site.path().join("assets/photo-2.jpg")).unwrap(),
        first
    );
}

#[test]
fn only_pictures_are_placed() {
    let site = TempDir::new().unwrap();
    assert!(place(site.path(), "a.jpg", b"<?php").is_err());
    assert!(!site.path().join("assets/a.jpg").exists());
}

#[cfg(unix)]
#[test]
fn no_link_leads_out_of_assets() {
    use std::os::unix::fs::symlink;
    let site = TempDir::new().unwrap();
    let outside = TempDir::new().unwrap();
    symlink(outside.path(), site.path().join("assets")).unwrap();
    assert!(place(site.path(), "a.jpg", &jpeg(8, 8)).is_err());
    assert!(names(outside.path()).is_empty());

    fs::remove_file(site.path().join("assets")).unwrap();
    fs::create_dir(site.path().join("assets")).unwrap();
    symlink(
        outside.path().join("new.jpg"),
        site.path().join("assets/a.jpg"),
    )
    .unwrap();
    let placed = place(site.path(), "a.jpg", &jpeg(8, 8)).unwrap();
    assert_eq!(placed.file, "assets/a-2.jpg");
    assert!(names(outside.path()).is_empty());

    let dirty = with_segments(&jpeg(8, 8), &[(0xE1, exif(1))]);
    put(outside.path(), "theirs.jpg", &dirty);
    symlink(outside.path(), site.path().join("content")).unwrap();
    symlink(
        outside.path().join("theirs.jpg"),
        site.path().join("assets/link.jpg"),
    )
    .unwrap();
    assert!(look(site.path()).unwrap().is_empty());
    let kept = TempDir::new().unwrap();
    for file in ["assets/link.jpg", "content/theirs.jpg"] {
        let done = clean_in_place(site.path(), &[file.to_owned()], kept.path()).unwrap();
        assert!(done[0].cleaned.is_err(), "{file}");
    }
    assert_eq!(fs::read(outside.path().join("theirs.jpg")).unwrap(), dirty);
}

fn site_with_pictures() -> TempDir {
    let site = TempDir::new().unwrap();
    let root = site.path();
    let exif_jpeg = with_segments(&jpeg(64, 48), &[(0xE1, exif(6))]);
    put(root, "assets/place.jpg", &exif_jpeg);
    put(root, "assets/fine.jpg", &jpeg(64, 48));
    put(root, "assets/big.png", &png(&noise(2600, 100), None));
    put(root, "assets/notes.txt", b"SECRET-NOTES");
    let text = [b"Comment\0".as_slice(), COMMENT.as_bytes()].concat();
    put(
        root,
        "content/blog/text.png",
        &with_chunks(&png(&quarters(8, 8), None), &[(b"tEXt", text)]),
    );
    put(
        root,
        "content/trailer.jpg",
        &[jpeg(8, 8), b"SECRET-TRAILER".to_vec()].concat(),
    );
    put(
        root,
        "content/padded.jpg",
        &[jpeg(8, 8), vec![0; 100]].concat(),
    );
    let webp = webp_with(&webp(&quarters(8, 8)), None, &[(b"EXIF", tiff(1))]);
    put(root, "content/place.webp", &webp);
    put(root, "content/moving.gif", &gif(&noise(2600, 4), 2));
    put(root, "content/index.md", b"---\nTitle: Home\n---\n");
    put(root, "themes/x/logo.jpg", &exif_jpeg);
    site
}

#[test]
fn looking_finds_what_holds_private_details_or_is_far_too_large() {
    let site = site_with_pictures();
    let found = look(site.path()).unwrap();
    let files: Vec<_> = found.iter().map(|f| f.file.as_str()).collect();
    assert_eq!(
        files,
        [
            "assets/big.png",
            "assets/place.jpg",
            "content/blog/text.png",
            "content/place.webp",
            "content/trailer.jpg",
        ]
    );
    let [big, place, text, webp, trailer] = &found[..] else {
        panic!()
    };
    assert!(big.too_large && big.holds.is_empty());
    assert_eq!(big.dimensions, (2600, 100));
    assert_eq!(place.dimensions, (48, 64));
    assert!(place.holds.contains(&"place") && !place.too_large);
    assert_eq!(
        place.size,
        fs::metadata(site.path().join(&place.file)).unwrap().len()
    );
    assert_eq!(text.holds, ["text"]);
    assert!(webp.holds.contains(&"place"));
    assert_eq!(trailer.holds, ["extra data"]);
}

#[test]
fn cleaning_in_place_keeps_a_copy_of_each_original_first() {
    let site = site_with_pictures();
    let kept = TempDir::new().unwrap();
    let keep_in = kept.path().join("originals");
    let files: Vec<String> = look(site.path())
        .unwrap()
        .into_iter()
        .map(|f| f.file)
        .collect();
    let originals: Vec<_> = files
        .iter()
        .map(|f| fs::read(site.path().join(f)).unwrap())
        .collect();
    let done = clean_in_place(site.path(), &files, &keep_in).unwrap();
    for ((file, original), done) in files.iter().zip(&originals).zip(&done) {
        let cleaned = done.cleaned.as_ref().unwrap();
        assert_eq!(&done.file, file);
        assert_eq!(fs::read(keep_in.join(file)).unwrap(), *original);
        assert_eq!(fs::read(site.path().join(file)).unwrap(), cleaned.bytes);
        no_secrets(&cleaned.bytes);
    }
    assert!(look(site.path()).unwrap().is_empty());
    assert_eq!(
        names(&site.path().join("assets")),
        ["big.png", "fine.jpg", "notes.txt", "place.jpg"]
    );

    // Again, with another picture of the same name: the first copy stays.
    let again = with_segments(&jpeg(32, 32), &[(0xE1, exif(1))]);
    put(site.path(), "assets/place.jpg", &again);
    clean_in_place(site.path(), &["assets/place.jpg".to_owned()], &keep_in).unwrap();
    assert_eq!(
        fs::read(keep_in.join("assets/place.jpg")).unwrap(),
        originals[1]
    );
    assert_eq!(fs::read(keep_in.join("assets/place-2.jpg")).unwrap(), again);
}

#[test]
fn cleaning_stays_inside_the_site_and_the_copies_outside() {
    let site = site_with_pictures();
    let kept = TempDir::new().unwrap();
    let before = fs::read(site.path().join("assets/place.jpg")).unwrap();
    for keep_in in [site.path().join("originals"), site.path().join("assets")] {
        assert!(clean_in_place(site.path(), &["assets/place.jpg".to_owned()], &keep_in).is_err());
    }
    assert!(!site.path().join("originals").exists());
    for file in [
        "themes/x/logo.jpg",
        "assets/../themes/x/logo.jpg",
        "/etc/hosts",
        "assets",
        "assets/none.jpg",
        "assets/notes.txt",
    ] {
        let done = clean_in_place(site.path(), &[file.to_owned()], kept.path()).unwrap();
        assert!(done[0].cleaned.is_err(), "{file}");
    }
    assert!(names(kept.path()).is_empty());
    assert_eq!(
        fs::read(site.path().join("assets/place.jpg")).unwrap(),
        before
    );
}

#[test]
fn what_is_too_large_to_clean_still_shows_and_says_so() {
    let site = TempDir::new().unwrap();
    let mut large = with_segments(&jpeg(8, 8), &[(0xE1, exif(1))]);
    large.resize(LARGEST + 1, 0);
    put(site.path(), "assets/large.jpg", &large);
    let found = look(site.path()).unwrap();
    assert!(found[0].holds.contains(&"place"), "{found:?}");
    let kept = TempDir::new().unwrap();
    let done = clean_in_place(site.path(), &["assets/large.jpg".into()], kept.path()).unwrap();
    let trouble = done[0].cleaned.as_ref().unwrap_err();
    assert_eq!(trouble.text, "This file is larger than 50 MB.");
}
