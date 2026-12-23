//! Smaller versions of large pictures, for the pages that show them. This is Alola's
//! own, and no plugin of Pico.

use std::cell::RefCell;
use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, BufReader, Seek};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow, bail};
use image::codecs::jpeg::{JpegDecoder, JpegEncoder};
use image::codecs::png::{PngDecoder, PngEncoder};
use image::imageops::FilterType;
use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageEncoder, Limits};
use serde_json::Value;

use super::folder::{OutFolder, UNFIT, Written};
use super::names::{Claim, Names};
use super::plan::Files;
use super::report::Report;
use crate::left_out::listed;
use crate::php;
use crate::static_files::open_own;

/// How wide they are if nothing is set, in pixels.
const WIDTH: u32 = 1600;

const BROKEN: &str = "its file is broken";

/// How many pixels a picture can have. The largest phones make half of this.
const MOST_PIXELS: u64 = 100_000_000;

/// What a picture can take in memory: its own bytes, and the pixels of the step in
/// between, which has the new height and still the old width, with 16 bytes for each.
const MOST_BYTES: u64 = 400_000_000;
const MOST_BETWEEN: u64 = 20_000_000;

/// From 1 to 100. Nobody sees the difference to the original at this size.
const QUALITY: u8 = 82;

pub(super) struct Pictures<'a> {
    files: &'a Files,
    width: u32,
    /// How long it may take in all.
    time: Option<Duration>,
    trying: Option<&'static str>,
    /// Those that ended the program before, each with a zero byte.
    broken: String,
    state: RefCell<State>,
}

struct State {
    names: Names,
    /// What pages show in place of each picture that they have.
    known: HashMap<String, Option<String>>,
    /// Those that aren't written yet.
    made: Vec<(String, Vec<u8>)>,
    notes: Vec<String>,
    /// Those that would hardly get smaller.
    close: Vec<String>,
    work: Duration,
    is_late: bool,
    count: usize,
    /// The bytes of the originals and of the new ones.
    bytes: (u64, u64),
}

impl<'a> Pictures<'a> {
    pub(super) fn new(
        settings: &Value,
        files: &'a Files,
        names: Names,
        limits: &super::Limits,
    ) -> Pictures<'a> {
        let width = php::to_text(&settings["width"]).and_then(|width| width.trim().parse().ok());
        Pictures {
            files,
            width: width.filter(|width| *width > 0).unwrap_or(WIDTH),
            time: limits.pictures,
            trying: limits.trying,
            broken: limits
                .trying
                .and_then(|file| fs::read_to_string(file).ok())
                .unwrap_or_default(),
            state: RefCell::new(State {
                names,
                known: HashMap::new(),
                made: Vec::new(),
                notes: Vec::new(),
                close: Vec::new(),
                work: Duration::ZERO,
                is_late: false,
                count: 0,
                bytes: (0, 0),
            }),
        }
    }

    /// The name of the file to show in place of this one, if there is a smaller one.
    pub(super) fn smaller(&self, name: &str) -> Option<String> {
        let mut state = self.state.borrow_mut();
        if let Some(known) = state.known.get(name) {
            return known.clone();
        }
        let smaller = self.make(name, &mut state).unwrap_or_else(|e| {
            state.notes.push(format!(
                "{name}: this picture has no smaller version, as it can't be read: {e}"
            ));
            None
        });
        state.known.insert(name.to_owned(), smaller.clone());
        smaller
    }

    fn make(&self, name: &str, state: &mut State) -> Result<Option<String>> {
        let Some((stem, ending)) = name.rsplit_once('.') else {
            return Ok(None);
        };
        let is_png = ending.eq_ignore_ascii_case("png");
        if !is_png
            && !["jpg", "jpeg"]
                .iter()
                .any(|e| ending.eq_ignore_ascii_case(e))
        {
            return Ok(None);
        }
        if self.time.is_some_and(|time| state.work > time) {
            state.is_late = true;
            return Ok(None);
        }
        let Some(wanted) = self.files.get(name) else {
            return Ok(None);
        };
        let Some(found) = open_own(wanted)? else {
            return Ok(None);
        };
        if self.broken.split('\0').any(|broken| broken == name) {
            bail!(BROKEN);
        }
        self.note_trying(&format!("{name}\0"));
        let start = Instant::now();
        let before = found.file.metadata()?.len();
        let file = BufReader::new(found.file);
        let shrink = || match is_png {
            true => shrink_png(file, self.width),
            false => shrink_jpeg(file, self.width),
        };
        // Whatever is in a file, the export goes on.
        let made = catch_unwind(AssertUnwindSafe(shrink));
        let made = made.unwrap_or_else(|_| Err(anyhow!(BROKEN)));
        self.note_trying("");
        state.work += start.elapsed();
        let made = match made? {
            Shrunk::No => return Ok(None),
            Shrunk::Close => {
                state.close.push(name.to_owned());
                return Ok(None);
            }
            Shrunk::TooLong => {
                state.notes.push(format!(
                    "{name}: this picture has no smaller version, as it is too long to be made smaller: \
                     that would take too much memory"
                ));
                return Ok(None);
            }
            // Pages can only win by it.
            Shrunk::To(made) if made.len() as u64 >= before => return Ok(None),
            Shrunk::To(made) => made,
        };
        let new = format!("{stem}-{}.{ending}", self.width);
        if let Claim::Taken(_) = state.names.claim(&new) {
            return Ok(None);
        }
        state.count += 1;
        state.bytes.0 += before;
        state.bytes.1 += made.len() as u64;
        state.made.push((new.clone(), made));
        Ok(Some(new))
    }

    /// If it can't be written, a crash ends the export as before.
    fn note_trying(&self, name: &str) {
        if let Some(file) = self.trying {
            let _ = fs::write(file, format!("{}{name}", self.broken));
        }
    }

    /// Writes those that are new.
    pub(super) fn write(&self, folder: &mut OutFolder, report: &mut Report) -> Result<()> {
        for (name, bytes) in self.state.borrow_mut().made.drain(..) {
            match folder.write(&name, &mut &*bytes)? {
                Written::Yes => {}
                Written::Taken => bail!("{name} is there already"),
                Written::Unfit => bail!("{name} can't be written, as {UNFIT}"),
            }
            report.assets += 1;
            report.made.push(name);
        }
        Ok(())
    }

    pub(super) fn report(&self, report: &mut Report) {
        let state = self.state.borrow();
        for note in &state.notes {
            report.note_at("other", note);
        }
        if !state.close.is_empty() {
            report.note(
                "other",
                format!(
                    "these pictures are only a little wider than {} pixels, so they stay as they are: {}",
                    self.width,
                    listed(&state.close)
                ),
            );
        }
        let (these, have) = match state.count {
            0 => (String::new(), ""),
            1 => ("1 picture".to_owned(), "has"),
            count => (format!("{count} pictures"), "have"),
        };
        if state.count > 0 {
            let size = |bytes: u64| format!("{:.1} MB", bytes as f64 / 1e6);
            report.note(
                "other",
                format!(
                    "{these} {have} a smaller version, which pages show: {} in place of {}. The \
                     originals are there too",
                    size(state.bytes.1),
                    size(state.bytes.0)
                ),
            );
        }
        if state.is_late {
            report.note(
                "other",
                "not all large pictures have a smaller version, as making them takes too long here \
                 (hint: `alola build` on a computer of your own has no limit)",
            );
        }
    }
}

/// What came of a picture.
enum Shrunk<T> {
    /// It isn't wider than it should be, or it can't be kept as it is.
    No,
    /// It is only a little wider.
    Close,
    TooLong,
    To(T),
}

impl<T> Shrunk<T> {
    fn encoded(self, encode: impl FnOnce(T) -> Result<Vec<u8>>) -> Result<Shrunk<Vec<u8>>> {
        Ok(match self {
            Shrunk::No => Shrunk::No,
            Shrunk::Close => Shrunk::Close,
            Shrunk::TooLong => Shrunk::TooLong,
            Shrunk::To(picture) => Shrunk::To(encode(picture)?),
        })
    }
}

/// `No` too for a picture that moves.
fn shrink_png(file: impl BufRead + Seek, width: u32) -> Result<Shrunk<Vec<u8>>> {
    let decoder = PngDecoder::with_limits(file, Limits::default())?;
    if decoder.is_apng()? {
        return Ok(Shrunk::No);
    }
    shrink(decoder, width)?.encoded(|(picture, colors)| {
        let mut out = Vec::new();
        encode(PngEncoder::new(&mut out), &picture, colors)?;
        Ok(out)
    })
}

/// The same for a JPEG.
fn shrink_jpeg(file: impl BufRead + Seek, width: u32) -> Result<Shrunk<Vec<u8>>> {
    shrink(JpegDecoder::new(file)?, width)?.encoded(|(picture, colors)| {
        let mut out = Vec::new();
        let encoder = JpegEncoder::new_with_quality(&mut out, QUALITY);
        encode(encoder, &picture, colors)?;
        Ok(out)
    })
}

/// The smaller picture the right way up, and what its colours mean.
fn shrink(
    mut decoder: impl ImageDecoder,
    width: u32,
) -> Result<Shrunk<(DynamicImage, Option<Vec<u8>>)>> {
    use Orientation::{Rotate90, Rotate90FlipH, Rotate270, Rotate270FlipH};
    let turn = decoder.orientation()?;
    let is_on_side = matches!(turn, Rotate90 | Rotate270 | Rotate90FlipH | Rotate270FlipH);
    let (across, down) = decoder.dimensions();
    let (shown, other) = if is_on_side {
        (down, across)
    } else {
        (across, down)
    };
    if shown <= width {
        return Ok(Shrunk::No);
    }
    if u64::from(shown) * 4 < u64::from(width) * 5 {
        return Ok(Shrunk::Close);
    }
    // Before anything is unpacked.
    if u64::from(across) * u64::from(down) > MOST_PIXELS {
        bail!(
            "it has more than {} million pixels",
            MOST_PIXELS / 1_000_000
        );
    }
    let colors = decoder.icc_profile()?;
    // These are for printing, and can't be kept for the colours of a screen.
    if colors
        .as_ref()
        .is_some_and(|colors| colors.get(16..20) == Some(b"CMYK"))
    {
        return Ok(Shrunk::No);
    }
    let height = (u64::from(other) * u64::from(width)).div_ceil(u64::from(shown)) as u32;
    let (to_across, to_down) = if is_on_side {
        (height, width)
    } else {
        (width, height)
    };
    let between = u64::from(across) * u64::from(to_down);
    if between > MOST_BETWEEN || decoder.total_bytes() > MOST_BYTES {
        return Ok(Shrunk::TooLong);
    }
    let picture = DynamicImage::from_decoder(decoder)?;
    let mut picture = picture.resize_exact(to_across, to_down, FilterType::CatmullRom);
    picture.apply_orientation(turn);
    Ok(Shrunk::To((picture, colors)))
}

fn encode(
    mut encoder: impl ImageEncoder,
    picture: &DynamicImage,
    colors: Option<Vec<u8>>,
) -> Result<()> {
    if let Some(colors) = colors {
        encoder.set_icc_profile(colors)?;
    }
    picture.write_with_encoder(encoder)?;
    Ok(())
}
