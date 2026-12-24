//! HEIC and AVIF, which the computer's own converter makes into JPEG.

use std::fs;
use std::path::Path;

use tempfile::TempDir;

use super::make::*;
use super::*;

fn boxed(name: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let size = (data.len() as u32 + 8).to_be_bytes();
    [size.as_slice(), name, data].concat()
}

/// The start of a HEIC that says how large it is, without any pixels.
pub fn heic(brand: &[u8; 4], width: u32, height: u32) -> Vec<u8> {
    let size = [[0; 4], width.to_be_bytes(), height.to_be_bytes()].concat();
    let properties = boxed(b"iprp", &boxed(b"ipco", &boxed(b"ispe", &size)));
    let meta = boxed(b"meta", &[vec![0; 4], properties].concat());
    let kinds = [brand.as_slice(), &[0; 4], b"mif1", brand].concat();
    [boxed(b"ftyp", &kinds), meta].concat()
}

#[cfg(unix)]
mod stand_in {
    use std::time::{Duration, Instant};

    use super::super::super::heif::{Converter, Tool};
    use super::*;

    struct StandIn {
        dir: TempDir,
        converter: Converter,
    }

    /// A shell script in place of the converter. `$3` is what it reads, `$4` what it
    /// writes.
    fn stand_in(script: &str) -> StandIn {
        let dir = TempDir::new().unwrap();
        fs::write(dir.path().join("script"), script).unwrap();
        fs::write(dir.path().join("result.jpg"), jpeg_with_place()).unwrap();
        fs::create_dir(dir.path().join("temp")).unwrap();
        let converter = Converter {
            program: "/bin/sh".into(),
            first: vec![dir.path().join("script").into()],
            temp: dir.path().join("temp"),
            time: Duration::from_secs(20),
            ..Converter::heif("/bin/sh".into())
        };
        StandIn { dir, converter }
    }

    impl StandIn {
        fn clean(&self) -> Result<Cleaned, Trouble> {
            let heic = heic(b"heic", 64, 48);
            let cleaned = clean_with(&heic, false, Some(&self.converter));
            // Whatever happened, nothing with the place in it stays behind.
            let left: Vec<_> = fs::read_dir(self.dir.path().join("temp"))
                .unwrap()
                .collect();
            assert!(left.is_empty(), "{left:?}");
            cleaned
        }

        fn result(&self) -> String {
            format!("'{}'", self.dir.path().join("result.jpg").display())
        }
    }

    fn jpeg_with_place() -> Vec<u8> {
        with_segments(&jpeg(64, 48), &[(0xE1, exif(1))])
    }

    #[test]
    fn what_the_converter_makes_is_cleaned() {
        let one = stand_in("");
        let seen = one.dir.path().join("seen");
        let script = format!(
            "read line && exit 3\nls -ld . > '{0}'\nls . >> '{0}'\necho \"$@\" >> '{0}'\ncp {1} \"$4\"",
            seen.display(),
            one.result()
        );
        fs::write(one.dir.path().join("script"), script).unwrap();
        let cleaned = one.clean().unwrap();
        assert!(cleaned.converted);
        assert_eq!(cleaned.kind, Kind::Jpeg);
        assert_eq!(cleaned.size_before, heic(b"heic", 64, 48).len() as u64);
        assert!(cleaned.removed.contains(&"place"));
        no_secrets(&cleaned.bytes);
        let seen = fs::read_to_string(seen).unwrap();
        assert!(seen.starts_with("drwx------"), "{seen}");
        assert!(seen.contains("\nin.heic\n"), "{seen}");
        assert!(seen.contains("-q 90 "), "{seen}");
    }

    #[test]
    fn a_picture_that_the_converter_turned_is_not_turned_again() {
        // As in Debian 12: the pixels are turned, and the JPEG still says to turn them.
        let mut one = stand_in("");
        let turned = with_segments(&jpeg(48, 64), &[(0xE1, exif(6))]);
        fs::write(one.dir.path().join("result.jpg"), turned).unwrap();
        let script = format!("cp {} \"$4\"", one.result());
        fs::write(one.dir.path().join("script"), script).unwrap();
        assert_eq!(one.clean().unwrap().after, (48, 64));
        // sips leaves the pixels as they are.
        one.converter.tool = Tool::Sips;
        let script = format!("cp {} out.jpg", one.result());
        fs::write(one.dir.path().join("script"), script).unwrap();
        assert_eq!(one.clean().unwrap().after, (64, 48));
    }

    #[test]
    fn a_second_picture_in_the_file_does_not_matter() {
        let one = stand_in("");
        let script = format!("cp {0} out-1.jpg\ncp {0} out-2.jpg", one.result());
        fs::write(one.dir.path().join("script"), script).unwrap();
        assert!(one.clean().unwrap().converted);
    }

    #[test]
    fn a_converter_that_fails_is_trouble() {
        let failing = stand_in("");
        let script = format!("cp {} \"$4\"\nexit 1", failing.result());
        fs::write(failing.dir.path().join("script"), script).unwrap();
        for one in [failing, stand_in("exit 0"), stand_in("echo no > \"$4\"")] {
            let trouble = one.clean().unwrap_err();
            assert!(trouble.text.contains("HEIC"), "{trouble}");
            assert!(trouble.hint.contains("iPhone"), "{trouble}");
        }
        let mut gone = stand_in("");
        gone.converter.program = "/no/such/program".into();
        assert!(gone.clean().is_err());
    }

    #[test]
    fn a_converter_that_takes_too_long_is_stopped() {
        let mut slow = stand_in("exec sleep 60");
        slow.converter.time = Duration::from_millis(300);
        let start = Instant::now();
        assert!(slow.clean().is_err());
        assert!(start.elapsed() < Duration::from_secs(20));
    }

    #[test]
    fn a_converter_that_writes_too_much_is_stopped() {
        for script in [
            "exec dd if=/dev/zero of=\"$4\" bs=1000 count=100000000",
            "dd if=/dev/zero of=\"$4\" bs=1000 count=3000 2>/dev/null",
        ] {
            let mut big = stand_in(script);
            big.converter.most = 1_000_000;
            let start = Instant::now();
            assert!(big.clean().is_err());
            assert!(start.elapsed() < Duration::from_secs(15));
        }
    }

    #[test]
    fn a_bomb_is_refused_before_the_converter_runs() {
        let one = stand_in("");
        let ran = one.dir.path().join("ran");
        fs::write(
            one.dir.path().join("script"),
            format!("touch '{}'", ran.display()),
        )
        .unwrap();
        let bomb = heic(b"heic", 100_000, 100_000);
        let trouble = clean_with(&bomb, false, Some(&one.converter)).unwrap_err();
        assert!(trouble.text.contains("pixels"), "{trouble}");
        // Nor what doesn't say its size, or is cut off.
        let whole = heic(b"heic", 64, 48);
        for length in 12..whole.len() {
            assert!(clean_with(&whole[..length], false, Some(&one.converter)).is_err());
        }
        assert!(!ran.exists());
    }
}

#[test]
fn without_a_converter_the_hint_says_what_to_do() {
    for (brand, word) in [(b"heic", "HEIC"), (b"mif1", "HEIC"), (b"avif", "AVIF")] {
        let trouble = clean_with(&heic(brand, 64, 48), false, None).unwrap_err();
        assert!(trouble.text.contains(word), "{trouble}");
        assert!(!trouble.hint.is_empty());
    }
}

/// The real converter of macOS, on a HEIC that it makes itself.
#[cfg(target_os = "macos")]
#[test]
fn a_heic_from_macos_becomes_a_clean_jpeg() {
    assert!(takes_heic());
    let dir = TempDir::new().unwrap();
    let shown = quarters(640, 480);
    let dirty = with_segments(
        &encode_jpeg(&as_stored(&shown, 6), None),
        &[(0xE1, exif(6))],
    );
    fs::write(dir.path().join("in.jpg"), dirty).unwrap();
    let made = std::process::Command::new("/usr/bin/sips")
        .args(["-s", "format", "heic", "in.jpg", "--out", "out.heic"])
        .current_dir(dir.path())
        .output()
        .unwrap();
    let Ok(heic) = fs::read(dir.path().join("out.heic")) else {
        eprintln!("skipped: sips can't make a HEIC here: {made:?}");
        return;
    };
    let cleaned = clean(&heic, false).unwrap();
    assert!(cleaned.converted);
    assert_eq!(cleaned.kind, Kind::Jpeg);
    assert_eq!(cleaned.after, (640, 480));
    same_picture(&cleaned.bytes, &shown, 6);
    no_secrets(&cleaned.bytes);
    eprintln!("taken out of the real one: {:?}", cleaned.removed);
    let site = TempDir::new().unwrap();
    let placed = place(site.path(), "IMG_0001.HEIC", &cleaned.bytes).unwrap();
    assert_eq!(placed.file, "assets/img_0001.jpg");
}

#[test]
fn heic_files_in_assets_are_listed_and_not_converted_in_place() {
    let site = TempDir::new().unwrap();
    let mut picture = heic(b"heic", 4032, 3024);
    picture.extend(exif(1));
    for folder in ["assets", "content"] {
        fs::create_dir(site.path().join(folder)).unwrap();
        fs::write(site.path().join(folder).join("a.heic"), &picture).unwrap();
    }
    let found = look(site.path()).unwrap();
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].file, "assets/a.heic");
    assert!(found[0].not_shown);
    assert_eq!(found[0].dimensions, (4032, 3024));
    assert!(found[0].holds.contains(&"place"));
    let kept = TempDir::new().unwrap();
    let done = clean_in_place(site.path(), &["assets/a.heic".to_owned()], kept.path()).unwrap();
    let trouble = done[0].cleaned.as_ref().unwrap_err();
    assert!(trouble.text.contains("link"), "{trouble}");
    assert_eq!(
        fs::read(site.path().join(Path::new("assets/a.heic"))).unwrap(),
        picture
    );
}
