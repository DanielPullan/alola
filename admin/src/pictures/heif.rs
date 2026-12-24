//! HEIC and AVIF, as phones make them. A converter that the computer has already makes
//! a JPEG of them, which is then cleaned like any other.

use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use super::{MOST_PIXELS, Trouble, jpeg, too_many_pixels};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Family {
    Heic,
    Avif,
}

/// Which of the two these bytes are, by the kinds that the file says it is.
pub(super) fn family(bytes: &[u8]) -> Option<Family> {
    if bytes.get(4..8) != Some(b"ftyp") {
        return None;
    }
    let size = u32::from_be_bytes(bytes[..4].try_into().ok()?) as usize;
    let main = bytes.get(8..12)?;
    let others = bytes
        .get(16..size.clamp(16, 256).min(bytes.len()))
        .unwrap_or_default();
    let is_avif = |kind: &[u8]| matches!(kind, b"avif" | b"avis");
    let is_heic = matches!(
        main,
        b"heic" | b"heix" | b"hevc" | b"hevx" | b"heim" | b"heis" | b"mif1" | b"msf1"
    );
    // `mif1` says only how the file is built, so the others tell what is in it.
    if is_avif(main) || (is_heic && others.chunks(4).any(is_avif)) {
        return Some(Family::Avif);
    }
    is_heic.then_some(Family::Heic)
}

/// The boxes in these bytes, up to the first that doesn't fit.
fn boxes(mut bytes: &[u8]) -> impl Iterator<Item = (&[u8], &[u8])> {
    std::iter::from_fn(move || {
        let head = bytes.get(..8)?;
        let (size, start) = match u32::from_be_bytes(head[..4].try_into().ok()?) {
            0 => (bytes.len(), 8),
            1 => {
                let large = u64::from_be_bytes(bytes.get(8..16)?.try_into().ok()?);
                (usize::try_from(large).ok()?, 16)
            }
            size => (size as usize, 8),
        };
        let data = bytes.get(start..size)?;
        bytes = &bytes[size..];
        Some((&head[4..], data))
    })
}

fn inside<'a>(bytes: &'a [u8], wanted: &'a [u8]) -> impl Iterator<Item = &'a [u8]> {
    boxes(bytes)
        .filter(move |(name, _)| *name == wanted)
        .map(|(_, data)| data)
}

/// The largest width and height that the file says it has. A file holds several
/// pictures, such as a small one and the tiles of the large one.
pub(super) fn size(bytes: &[u8]) -> Option<(u32, u32)> {
    // Four bytes of the box `meta` come before those inside it.
    let meta = inside(bytes, b"meta").next()?.get(4..)?;
    inside(meta, b"iprp")
        .flat_map(|properties| inside(properties, b"ipco"))
        .flat_map(|properties| inside(properties, b"ispe"))
        .filter_map(|size| {
            let width = u32::from_be_bytes(size.get(4..8)?.try_into().ok()?);
            let height = u32::from_be_bytes(size.get(8..12)?.try_into().ok()?);
            Some((width, height))
        })
        .max_by_key(|(width, height)| u64::from(*width) * u64::from(*height))
}

/// The trouble when there is no converter, or it can't do it.
pub(super) fn refused(family: Family) -> Trouble {
    match family {
        Family::Avif => Trouble::new(
            "This is an AVIF picture, which some browsers don't show.",
            "Save it as JPEG or PNG in a picture program, then add that.",
        ),
        Family::Heic => Trouble::new(
            "This is a HEIC picture from a phone, which most browsers don't show.",
            "On an iPhone, choose Settings, Camera, Formats, Most Compatible for new \
             photos. For this one, open it in Photos on a computer and export it as JPEG.",
        ),
    }
}

/// Which options the program takes.
// Each system makes only one of them, and Windows none.
#[allow(dead_code)]
#[derive(Debug, Clone, Copy)]
pub(super) enum Tool {
    /// Of macOS.
    Sips,
    /// `heif-convert` or `heif-dec` of libheif.
    Heif,
}

pub(super) struct Converter {
    pub(super) program: PathBuf,
    /// Arguments before all others.
    pub(super) first: Vec<OsString>,
    pub(super) tool: Tool,
    /// Where its temporary folder goes.
    pub(super) temp: PathBuf,
    /// How long it may take.
    pub(super) time: Duration,
    /// The most bytes that it may write.
    pub(super) most: u64,
}

impl Converter {
    #[allow(dead_code)]
    fn new(program: PathBuf, tool: Tool) -> Converter {
        Converter {
            program,
            first: Vec::new(),
            tool,
            temp: std::env::temp_dir(),
            time: Duration::from_secs(30),
            // Its JPEG can be larger than what it was made from.
            most: 100_000_000,
        }
    }

    #[allow(dead_code)]
    pub(super) fn heif(program: PathBuf) -> Converter {
        Converter::new(program, Tool::Heif)
    }

    /// The one of this computer.
    pub(super) fn find() -> Option<Converter> {
        #[cfg(target_os = "macos")]
        {
            let sips = Path::new("/usr/bin/sips");
            sips.is_file()
                .then(|| Converter::new(sips.into(), Tool::Sips))
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            use std::os::unix::fs::PermissionsExt;
            let path = std::env::var_os("PATH")?;
            // Only full paths, so that nothing in the current folder is run.
            let folders: Vec<_> = std::env::split_paths(&path)
                .filter(|f| f.is_absolute())
                .collect();
            ["heif-convert", "heif-dec"]
                .iter()
                .flat_map(|name| folders.iter().map(move |folder| folder.join(name)))
                .find(|p| {
                    fs::metadata(p)
                        .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
                })
                .map(Converter::heif)
        }
        #[cfg(not(unix))]
        None
    }

    /// Whether it turns the pixels itself. libheif always does, and in Debian 12 its
    /// JPEG still says that it has to be turned.
    pub(super) fn turns(&self) -> bool {
        matches!(self.tool, Tool::Heif)
    }

    /// A JPEG of the picture. Nothing of it stays on the disk.
    pub(super) fn convert(&self, bytes: &[u8], family: Family) -> Result<Vec<u8>, Trouble> {
        match size(bytes) {
            None => return Err(refused(family)),
            Some((width, height)) if u64::from(width) * u64::from(height) > MOST_PIXELS => {
                return Err(too_many_pixels());
            }
            Some(_) => {}
        }
        self.run(bytes, family).map_err(|_| refused(family))
    }

    fn run(&self, bytes: &[u8], family: Family) -> io::Result<Vec<u8>> {
        let folder = Folder::new(&self.temp)?;
        let name = match family {
            Family::Heic => "in.heic",
            Family::Avif => "in.avif",
        };
        let input = folder.0.join(name);
        let output = folder.0.join("out.jpg");
        let mut file = File::create_new(&input)?;
        file.write_all(bytes)?;
        drop(file);

        let mut command = Command::new(&self.program);
        command.args(&self.first);
        match self.tool {
            Tool::Sips => {
                command.args(["-s", "format", "jpeg", "-s", "formatOptions", "90"]);
                command.arg(&input).arg("--out").arg(&output);
            }
            Tool::Heif => {
                command.args(["-q", "90"]).arg(&input).arg(&output);
            }
        }
        command.current_dir(&folder.0);
        command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let mut child = command.spawn()?;
        let start = Instant::now();
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break Ok(status),
                Ok(None) if start.elapsed() > self.time => {
                    break Err(io::Error::other("it took too long"));
                }
                Ok(None) if folder.written(name) > self.most => {
                    break Err(io::Error::other("it wrote too much"));
                }
                Ok(None) => thread::sleep(Duration::from_millis(20)),
                Err(e) => break Err(e),
            }
        };
        if status.is_err() {
            let _ = child.kill();
            let _ = child.wait();
        }
        if !status?.success() || folder.written(name) > self.most {
            return Err(io::Error::other("it failed"));
        }
        // libheif numbers them when a file holds more than one; the first is the main one.
        let made = [output, folder.0.join("out-1.jpg")]
            .into_iter()
            .find(|path| fs::symlink_metadata(path).is_ok_and(|m| m.is_file()))
            .ok_or_else(|| io::Error::other("it made nothing"))?;
        let mut jpeg = Vec::new();
        File::open(made)?.take(self.most).read_to_end(&mut jpeg)?;
        match jpeg.starts_with(jpeg::START) {
            true => Ok(jpeg),
            false => Err(io::Error::other("it made something else")),
        }
    }
}

/// Whether HEIC pictures from phones can be added on this computer.
pub fn takes_heic() -> bool {
    Converter::find().is_some()
}

/// A folder of our own for one picture, which is removed however it ends, as what is in
/// it still says where it was taken.
struct Folder(PathBuf);

impl Folder {
    fn new(temp: &Path) -> io::Result<Folder> {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        for _ in 0..100 {
            let count = COUNT.fetch_add(1, Ordering::Relaxed);
            let time = std::time::UNIX_EPOCH
                .elapsed()
                .unwrap_or_default()
                .subsec_nanos();
            let name = format!("alola-admin-{}-{count}-{time}", std::process::id());
            let path = temp.join(name);
            #[cfg_attr(not(unix), allow(unused_mut))]
            let mut builder = fs::DirBuilder::new();
            #[cfg(unix)]
            std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
            match builder.create(&path) {
                Ok(()) => return Ok(Folder(path)),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e),
            }
        }
        Err(io::Error::other("no temporary folder"))
    }

    /// How many bytes are in it besides what was put there.
    fn written(&self, input: &str) -> u64 {
        fs::read_dir(&self.0)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|entry| entry.file_name() != input)
            .filter_map(|entry| entry.metadata().ok())
            .map(|found| found.len())
            .sum()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
