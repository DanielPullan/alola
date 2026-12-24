//! The pictures of a site: putting one into `assets/`, finding those that are there
//! already and cleaning them.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use unicode_normalization::UnicodeNormalization;

use super::heif::{self, Family};
use super::meta::{self, Holds, Private, words};
use super::{
    Cleaned, Kind, LARGEST, Parsed, Trouble, clean, gif, jpeg, kind_of, png, shown, too_much, webp,
};

/// A long side from which a picture is far too large.
const FAR_TOO_LARGE: u32 = 2500;

/// Where the pictures of a site are looked for.
const FOLDERS: [&str; 2] = ["assets", "content"];

/// So that looking ends, whatever is in the folders.
const MOST_FILES: usize = 100_000;
const MOST_DEPTH: usize = 16;

/// The most of one part that looking reads.
const MOST_PART: usize = 4_000_000;

const LONGEST_NAME: usize = 60;

/// Where a picture went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Placed {
    /// Below the site, as in `assets/photo.jpg`.
    pub file: String,
    /// The same picture was there already, so nothing was written.
    pub was_there: bool,
}

/// A picture that is worth cleaning.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// Below the site, with `/`.
    pub file: String,
    pub size: u64,
    /// Width and height, as shown.
    pub dimensions: (u32, u32),
    /// The words of [`Cleaned::removed`].
    pub holds: Vec<&'static str>,
    pub too_large: bool,
    /// A HEIC, which most browsers don't show. [`clean_in_place`] leaves it, as pages
    /// link to it by its name.
    pub not_shown: bool,
}

/// What came of one of the chosen pictures.
#[derive(Debug)]
pub struct Done {
    pub file: String,
    pub cleaned: Result<Cleaned, Trouble>,
}

fn not_written(error: io::Error) -> Trouble {
    Trouble::new(
        format!("The picture couldn't be written: {error}."),
        "See that the disk has room and that you may write in the folder.",
    )
}

fn a_link(what: &str) -> Trouble {
    Trouble::new(
        format!("{what} is a link or not what it should be."),
        "Put a real folder or file in its place.",
    )
}

/// A name that every system takes, without the ending.
fn plain_name(name: &str) -> String {
    let name = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let stem = match name.rsplit_once('.') {
        Some((stem, _)) => stem,
        None => name,
    };
    let mut plain = String::new();
    for letter in stem.nfkd().flat_map(char::to_lowercase) {
        match letter {
            'a'..='z' | '0'..='9' | '_' => plain.push(letter),
            'æ' => plain.push_str("ae"),
            'ø' => plain.push('o'),
            'œ' => plain.push_str("oe"),
            'ß' => plain.push_str("ss"),
            // Accents, which stand on their own after `nfkd`.
            '\u{300}'..='\u{36f}' => {}
            _ if !plain.is_empty() && !plain.ends_with('-') => plain.push('-'),
            _ => {}
        }
    }
    plain.truncate(LONGEST_NAME);
    let plain = plain.trim_matches(['-', '_']);
    if plain.is_empty() {
        return "picture".to_owned();
    }
    // Windows keeps these for itself, also with an ending.
    let first = plain.split('-').next().unwrap_or_default();
    let is_device = matches!(first, "con" | "prn" | "aux" | "nul")
        || (first.len() == 4
            && (first.starts_with("com") || first.starts_with("lpt"))
            && first.ends_with(|c: char| c.is_ascii_digit()));
    match is_device && (first == plain || stem.to_lowercase().starts_with(&format!("{first}."))) {
        true => format!("{first}-picture{}", &plain[first.len()..]),
        false => plain.to_owned(),
    }
}

/// Writes a new file beside where it shall be, and syncs it.
fn beside(folder: &Path, bytes: &[u8], rights: Option<fs::Permissions>) -> io::Result<PathBuf> {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let count = COUNT.fetch_add(1, Ordering::Relaxed);
    let path = folder.join(format!(".alola-admin-{}-{count}.new", std::process::id()));
    let write = || {
        let mut file = File::create_new(&path)?;
        file.write_all(bytes)?;
        if let Some(rights) = rights {
            file.set_permissions(rights)?;
        }
        file.sync_all()
    };
    write().inspect_err(|_| {
        let _ = fs::remove_file(&path);
    })?;
    Ok(path)
}

/// So that the new name is on the disk too. Windows has no way to ask for it.
fn sync_folder(folder: &Path) {
    #[cfg(unix)]
    let _ = File::open(folder).and_then(|folder| folder.sync_all());
    #[cfg(not(unix))]
    let _ = folder;
}

/// Writes a file that isn't there yet. `false` if it is.
fn write_new(path: &Path, bytes: &[u8]) -> io::Result<bool> {
    let folder = path.parent().unwrap_or(Path::new("."));
    let new = beside(folder, bytes, None)?;
    // A link fails where a rename would go over what is there.
    let linked = match fs::hard_link(&new, path) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Ok(false),
        // Some disks have no such links.
        Err(_) if fs::symlink_metadata(path).is_ok() => Ok(false),
        Err(_) => fs::rename(&new, path).map(|()| true),
    };
    let _ = fs::remove_file(&new);
    sync_folder(folder);
    linked
}

fn is_the_file(path: &Path, bytes: &[u8]) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && m.len() == bytes.len() as u64)
        && fs::read(path).is_ok_and(|found| found == bytes)
}

/// Writes a cleaned picture into `assets/`, under a plain name. Never over another file.
pub fn place(root: &Path, name: &str, bytes: &[u8]) -> Result<Placed, Trouble> {
    let ending = kind_of(bytes)?.ending();
    let assets = root.join("assets");
    match fs::create_dir(&assets) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(not_written(e)),
    }
    if !fs::symlink_metadata(&assets).map_err(not_written)?.is_dir() {
        return Err(a_link("assets/"));
    }
    // By their names in small letters, as some systems see no difference.
    let mut there = HashMap::new();
    for entry in fs::read_dir(&assets).map_err(not_written)? {
        let name = entry.map_err(not_written)?.file_name();
        there.insert(name.to_string_lossy().to_lowercase(), name);
    }
    let stem = plain_name(name);
    for number in 1..10_000 {
        let name = match number {
            1 => format!("{stem}.{ending}"),
            _ => format!("{stem}-{number}.{ending}"),
        };
        let (name, was_there) = match there.get(&name) {
            Some(found) if is_the_file(&assets.join(found), bytes) => {
                (found.to_string_lossy().into_owned(), true)
            }
            Some(_) => continue,
            None if write_new(&assets.join(&name), bytes).map_err(not_written)? => (name, false),
            None => continue,
        };
        return Ok(Placed {
            file: format!("assets/{name}"),
            was_there,
        });
    }
    Err(Trouble::new(
        "There are too many pictures with this name.",
        "Give the picture another name.",
    ))
}

/// The pictures in `assets/` and `content/` that hold private details or are far too
/// large. Links aren't followed.
pub fn look(root: &Path) -> Result<Vec<Found>, Trouble> {
    let mut found = Vec::new();
    let mut folders: Vec<(PathBuf, String, usize)> = FOLDERS
        .iter()
        .map(|name| (root.join(name), (*name).to_owned(), 0))
        .filter(|(path, ..)| fs::symlink_metadata(path).is_ok_and(|m| m.is_dir()))
        .collect();
    let mut files = 0;
    while let Some((path, below, depth)) = folders.pop() {
        // What can't be read is passed over.
        let Ok(entries) = fs::read_dir(path) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            let below = format!("{below}/{name}");
            files += 1;
            if files > MOST_FILES {
                return Err(Trouble::new(
                    "There are too many files to look through.",
                    "Move what the site doesn't need elsewhere.",
                ));
            }
            if kind.is_dir() && depth < MOST_DEPTH {
                folders.push((entry.path(), below, depth + 1));
            } else if kind.is_file() {
                let in_assets = below.starts_with("assets/");
                found.extend(peek(&entry.path(), below, in_assets));
            }
        }
    }
    found.sort_by(|a, b| a.file.cmp(&b.file));
    Ok(found)
}

/// More than can be cleaned, as a picture that is too large for that may still say where
/// it was taken.
const MOST_LOOKED_AT: u64 = 100_000_000;

/// Reads of a picture only what says what is in it.
fn peek(path: &Path, file: String, in_assets: bool) -> Option<Found> {
    let mut reader = BufReader::new(File::open(path).ok()?);
    let size = reader.get_ref().metadata().ok()?.len();
    if size > MOST_LOOKED_AT {
        return None;
    }
    let mut start = Vec::new();
    (&mut reader).take(12).read_to_end(&mut start).ok()?;
    if in_assets && start.get(4..8) == Some(b"ftyp") {
        reader.rewind().ok()?;
        return peek_heic(&mut reader, file, size);
    }
    // Other files have other first bytes.
    let is_picture = start.starts_with(jpeg::START)
        || start.starts_with(png::START)
        || gif::is_start(&start)
        || webp::is_start(&start);
    if !is_picture {
        return None;
    }
    let kind = kind_of(&start).ok()?;
    reader.rewind().ok()?;
    let parsed = match kind {
        Kind::Jpeg => peek_jpeg(&mut reader, size),
        Kind::Png => peek_png(&mut reader, size),
        Kind::Webp => peek_webp(&mut reader, size),
        // Its parts can only be found one after another.
        Kind::Gif => {
            let mut bytes = Vec::new();
            reader.read_to_end(&mut bytes).ok()?;
            gif::parse(&bytes).ok()
        }
    }?;
    let long = parsed.width.max(parsed.height);
    let too_large = !parsed.moves && long > FAR_TOO_LARGE;
    (too_large || !parsed.holds.is_empty()).then(|| Found {
        file,
        size,
        dimensions: shown(parsed.width, parsed.height, parsed.turn),
        holds: words(&parsed.holds),
        too_large,
        not_shown: false,
    })
}

/// A HEIC in `assets/`. It is read whole, as where it was taken can be anywhere in it.
fn peek_heic(reader: &mut impl Read, file: String, size: u64) -> Option<Found> {
    let mut bytes = Vec::new();
    reader.read_to_end(&mut bytes).ok()?;
    if heif::family(&bytes)? != Family::Heic {
        return None;
    }
    let mut holds = Holds::new();
    let mut turn = 1;
    if let Some(at) = memchr::memmem::find(&bytes, b"Exif\0\0") {
        turn = meta::exif(&bytes[at + 6..], &mut holds);
    }
    let (width, height) = heif::size(&bytes).unwrap_or_default();
    Some(Found {
        file,
        size,
        dimensions: shown(width, height, turn),
        holds: words(&holds),
        too_large: false,
        not_shown: true,
    })
}

fn take<const N: usize>(reader: &mut impl Read) -> Option<[u8; N]> {
    let mut bytes = [0; N];
    reader.read_exact(&mut bytes).ok()?;
    Some(bytes)
}

fn read(reader: &mut impl Read, length: usize) -> Option<Vec<u8>> {
    let mut bytes = vec![0; length.min(MOST_PART)];
    reader.read_exact(&mut bytes).ok()?;
    Some(bytes)
}

fn peek_jpeg(reader: &mut BufReader<File>, size: u64) -> Option<Parsed> {
    let mut parsed = Parsed::new();
    reader.seek_relative(2).ok()?;
    loop {
        let [mut marker] = take(reader)?;
        if marker != 0xFF {
            return None;
        }
        while marker == 0xFF {
            [marker] = take(reader)?;
        }
        // Where the pixels start, or the end.
        if matches!(marker, 0xDA | 0xD9) {
            break;
        }
        let length = usize::from(u16::from_be_bytes(take(reader)?)).saturating_sub(2);
        if matches!(marker, 0xC0..=0xCF | 0xE0..=0xEF | 0xFE) {
            let data = read(reader, length)?;
            if let Some((width, height, _)) = jpeg::frame(marker, &data) {
                (parsed.width, parsed.height) = (width, height);
            }
            jpeg::keep(marker, &data, &mut parsed.holds, &mut parsed.turn);
        } else {
            reader.seek_relative(length as i64).ok()?;
        }
    }
    // Something after the end shows in the last bytes.
    reader
        .seek(SeekFrom::Start(size.saturating_sub(4096)))
        .ok()?;
    let mut tail = Vec::new();
    reader.read_to_end(&mut tail).ok()?;
    // Some programs leave a lot of zeros there.
    let used = tail.iter().rposition(|byte| !matches!(byte, 0 | 0xFF));
    if used.is_some_and(|used| !tail[..=used].ends_with(&[0xFF, 0xD9])) {
        parsed.holds.insert(Private::Extra);
    }
    Some(parsed)
}

/// Notes down if there is more than zeros from here to the end.
fn peek_rest(reader: &mut impl Read, parsed: &mut Parsed) -> Option<()> {
    let mut rest = Vec::new();
    reader.take(4096).read_to_end(&mut rest).ok()?;
    if rest.iter().any(|byte| *byte != 0) {
        parsed.holds.insert(Private::Extra);
    }
    Some(())
}

fn peek_png(reader: &mut BufReader<File>, size: u64) -> Option<Parsed> {
    let mut parsed = Parsed::new();
    let mut at = png::START.len() as u64;
    reader.seek_relative(at as i64).ok()?;
    loop {
        let head: [u8; 8] = take(reader)?;
        let length = u32::from_be_bytes([head[0], head[1], head[2], head[3]]);
        let name = &head[4..];
        at += 12 + u64::from(length);
        if at > size {
            return None;
        }
        let data = match name {
            b"IHDR" | b"eXIf" | b"iTXt" => read(reader, length as usize)?,
            _ => Vec::new(),
        };
        if name == b"IHDR" {
            let data = data.get(..8)?;
            parsed.width = u32::from_be_bytes(data[..4].try_into().ok()?);
            parsed.height = u32::from_be_bytes(data[4..].try_into().ok()?);
        }
        png::keep(name, &data, &mut parsed).ok()?;
        reader.seek(SeekFrom::Start(at)).ok()?;
        if name == b"IEND" {
            break;
        }
    }
    peek_rest(reader, &mut parsed)?;
    Some(parsed)
}

fn peek_webp(reader: &mut BufReader<File>, size: u64) -> Option<Parsed> {
    let mut parsed = Parsed::new();
    let head: [u8; 12] = take(reader)?;
    let end = 8 + u64::from(u32::from_le_bytes([head[4], head[5], head[6], head[7]]));
    if end > size {
        return None;
    }
    let mut at = 12;
    while at + 8 <= end {
        let head: [u8; 8] = take(reader)?;
        let length = u32::from_le_bytes([head[4], head[5], head[6], head[7]]);
        let name = &head[..4];
        at += 8 + u64::from(length) + u64::from(length % 2);
        match name {
            b"VP8X" => {
                let data = read(reader, length as usize)?;
                (parsed.width, parsed.height) = webp::canvas(&data)?;
                parsed.moves = data[0] & 0x02 != 0;
            }
            b"VP8 " | b"VP8L" if parsed.width == 0 => {
                let data = read(reader, length.min(10) as usize)?;
                (parsed.width, parsed.height) = webp::pixels(name, &data)?;
            }
            b"ICCP" | b"ANIM" | b"ANMF" | b"ALPH" | b"VP8 " | b"VP8L" => {}
            _ => {
                let data = read(reader, length as usize)?;
                webp::note(name, &data, &mut parsed);
            }
        }
        reader.seek(SeekFrom::Start(at.min(end))).ok()?;
    }
    peek_rest(reader, &mut parsed)?;
    Some(parsed)
}

/// The real path of a folder that may not be there yet.
fn real(path: &Path) -> io::Result<PathBuf> {
    match fs::canonicalize(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            let name = path.file_name().ok_or(e)?;
            let parent = path.parent().filter(|p| !p.as_os_str().is_empty());
            Ok(real(parent.unwrap_or(Path::new(".")))?.join(name))
        }
        found => found,
    }
}

/// A file below `assets/` or `content/`, with no link on the way.
fn own_file(root: &Path, file: &str) -> Result<PathBuf, Trouble> {
    let parts: Vec<&str> = file.split('/').collect();
    let is_plain = |part: &&str| !matches!(*part, "" | "." | "..") && !part.contains(['\\', ':']);
    if parts.len() < 2 || !FOLDERS.contains(&parts[0]) || !parts.iter().all(is_plain) {
        return Err(Trouble::new(
            "This isn't a picture of the site.",
            "Choose one in assets/ or content/.",
        ));
    }
    let mut path = root.to_owned();
    for (number, part) in parts.iter().enumerate() {
        path.push(part);
        let found = fs::symlink_metadata(&path)
            .map_err(|_| Trouble::new("This picture isn't there.", "Look again."))?;
        let fits = match number + 1 == parts.len() {
            true => found.is_file(),
            false => found.is_dir(),
        };
        if !fits {
            return Err(a_link(file));
        }
    }
    Ok(path)
}

/// Copies an original, never over an earlier copy. Only the person may read it.
fn keep(keep_in: &Path, file: &str, bytes: &[u8]) -> io::Result<()> {
    let target = keep_in.join(file);
    let folder = target.parent().unwrap_or(keep_in);
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(folder)?;
    let name = target.file_name().unwrap_or_default().to_string_lossy();
    let (stem, ending) = match name.rsplit_once('.') {
        Some((stem, ending)) => (stem, format!(".{ending}")),
        None => (&*name, String::new()),
    };
    for number in 1..10_000 {
        let copy = match number {
            1 => target.clone(),
            _ => folder.join(format!("{stem}-{number}{ending}")),
        };
        if is_the_file(&copy, bytes) {
            return Ok(());
        }
        if fs::symlink_metadata(&copy).is_err() && write_new(&copy, bytes)? {
            #[cfg(unix)]
            fs::set_permissions(&copy, std::os::unix::fs::PermissionsExt::from_mode(0o600))?;
            return Ok(());
        }
    }
    Err(io::Error::other("there are too many copies of it"))
}

fn clean_one(root: &Path, file: &str, keep_in: &Path) -> Result<Cleaned, Trouble> {
    let path = own_file(root, file)?;
    let found = fs::metadata(&path).map_err(not_written)?;
    if found.len() > LARGEST as u64 {
        return Err(too_much());
    }
    let original = fs::read(&path).map_err(not_written)?;
    if heif::family(&original).is_some() {
        return Err(Trouble::new(
            "This picture stays as it is, as pages link to it by its name.",
            "Add it again as a new picture, which makes a JPEG, then change the link.",
        ));
    }
    let cleaned = clean(&original, false)?;
    if cleaned.bytes == original {
        return Ok(cleaned);
    }
    keep(keep_in, file, &original).map_err(not_written)?;
    let folder = path.parent().unwrap_or(root);
    let new = beside(folder, &cleaned.bytes, Some(found.permissions())).map_err(not_written)?;
    let replaced = match is_the_file(&path, &original) {
        true => fs::rename(&new, &path).map_err(not_written),
        false => Err(Trouble::new(
            "This picture changed while it was cleaned.",
            "Try again.",
        )),
    };
    if replaced.is_err() {
        let _ = fs::remove_file(&new);
    }
    sync_folder(folder);
    replaced.map(|()| cleaned)
}

/// Cleans the chosen pictures. A copy of each original goes to `keep_in` first, which
/// has to be outside the site.
pub fn clean_in_place(root: &Path, files: &[String], keep_in: &Path) -> Result<Vec<Done>, Trouble> {
    let site = fs::canonicalize(root).map_err(not_written)?;
    if real(keep_in).map_err(not_written)?.starts_with(&site) {
        return Err(Trouble::new(
            "The copies of the originals would be inside the site.",
            "Choose a folder outside it.",
        ));
    }
    Ok(files
        .iter()
        .map(|file| Done {
            file: file.clone(),
            cleaned: clean_one(root, file, keep_in),
        })
        .collect())
}
