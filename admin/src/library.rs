//! The pictures in `assets/`, as pages name them.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use alola::{is_odd_here, real_path};
use serde_json::{Value, json};

use crate::files::{private_folder, replace, write_private};
use crate::pictures::{self, Cleaned};
use crate::sites::Open;
use crate::state::seconds;
use crate::trouble::Trouble;

const KINDS: [(&str, &str); 8] = [
    ("jpg", "image/jpeg"),
    ("jpeg", "image/jpeg"),
    ("png", "image/png"),
    ("gif", "image/gif"),
    ("webp", "image/webp"),
    ("avif", "image/avif"),
    ("heic", "image/heic"),
    ("svg", "image/svg+xml"),
];

/// The most pictures that are listed, and the largest that is shown.
const MOST: usize = 20_000;
const LARGEST: u64 = 100 * 1024 * 1024;
const MOST_DEPTH: usize = 16;

fn kind(name: &str) -> Option<&'static str> {
    let ending = name.rsplit_once('.')?.1.to_ascii_lowercase();
    let found = KINDS.iter().find(|(own, _)| *own == ending)?;
    Some(found.1)
}

/// Each picture by its path below `assets/`. Links aren't followed.
fn files(site: &Open) -> Vec<(String, PathBuf)> {
    let mut found = Vec::new();
    let mut folders = vec![(site.root.join("assets"), String::new(), 0)];
    let is_folder = |path: &Path| fs::symlink_metadata(path).is_ok_and(|about| about.is_dir());
    folders.retain(|(path, ..)| is_folder(path));
    while let Some((path, below, depth)) = folders.pop() {
        for entry in fs::read_dir(path).into_iter().flatten().flatten() {
            let (Ok(kind_of_file), Ok(name)) = (entry.file_type(), entry.file_name().into_string())
            else {
                continue;
            };
            if name.starts_with('.') || found.len() >= MOST {
                continue;
            }
            let below = format!("{below}{name}");
            if kind_of_file.is_dir() && depth < MOST_DEPTH {
                folders.push((entry.path(), below + "/", depth + 1));
            } else if kind_of_file.is_file() && kind(&name).is_some() {
                found.push((below, entry.path()));
            }
        }
    }
    found
}

/// The names of all pictures.
pub fn names(site: &Open) -> Vec<String> {
    files(site).into_iter().map(|(name, _)| name).collect()
}

/// All pictures, the newest first.
pub fn list(site: &Open) -> Result<Value, Trouble> {
    let looked = pictures::look(&site.root)?.into_iter();
    let looked: HashMap<String, pictures::Found> = looked
        .filter_map(|found| Some((found.file.strip_prefix("assets/")?.to_owned(), found)))
        .collect();
    let mut all = Vec::new();
    for (name, path) in files(site) {
        let Ok(about) = path.metadata() else { continue };
        let found = looked.get(&name);
        let size = match found {
            Some(found) => Some(found.dimensions).filter(|size| size.0 > 0),
            None => image::ImageReader::open(&path)
                .ok()
                .and_then(|reader| reader.with_guessed_format().ok())
                .and_then(|reader| reader.into_dimensions().ok()),
        };
        let holds = found.map_or(&[][..], |found| &found.holds);
        let has_place = holds.contains(&"place");
        let picture = json!({
            "name": name,
            "width": size.map(|size| size.0),
            "height": size.map(|size| size.1),
            "bytes": about.len(),
            "place": has_place,
            "details": !holds.is_empty() && !has_place,
            "too_large": found.is_some_and(|found| found.too_large),
            "not_shown": found.is_some_and(|found| found.not_shown),
        });
        all.push((about.modified().map_or(0, seconds), name, picture));
    }
    all.sort_by(|a, b| (b.0, &a.1).cmp(&(a.0, &b.1)));
    let all: Vec<Value> = all.into_iter().map(|(_, _, picture)| picture).collect();
    Ok(json!({ "pictures": all }))
}

/// The place of a picture that is there. Nothing on the way may be a link.
fn existing(site: &Open, name: &str) -> Result<PathBuf, Trouble> {
    let gone = || Trouble::new(404, "This picture isn't there.", "Load the list again.");
    let is_right = |part: &str| {
        !part.is_empty()
            && !part.starts_with('.')
            && !part.contains(['\\', '\0'])
            && !is_odd_here(part)
    };
    if kind(name).is_none() || !name.split('/').all(is_right) {
        return Err(gone());
    }
    let start = site.root.join("assets");
    let path = name.split('/').fold(start, |path, part| path.join(part));
    match real_path(&path) {
        Ok(real) if real == path && path.is_file() => Ok(path),
        _ => Err(gone()),
    }
}

/// The bytes of a picture, with its kind.
pub fn read(site: &Open, name: &str) -> Result<(&'static str, Vec<u8>), Trouble> {
    let path = existing(site, name)?;
    let cannot = |e: std::io::Error| Trouble::io("read", &path, &e);
    if path.metadata().map_err(cannot)?.len() > LARGEST {
        let error = "This picture is too large to show here.";
        return Err(Trouble::new(422, error, "Make it smaller."));
    }
    let bytes = fs::read(&path).map_err(cannot)?;
    Ok((kind(name).unwrap_or("application/octet-stream"), bytes))
}

fn put_instead(site: &Open, name: &str, cleaned: &Cleaned) -> Result<(), Trouble> {
    let path = existing(site, name)?;
    let ending = cleaned.kind.ending();
    let own = name.rsplit('.').next().unwrap_or_default();
    let is_same =
        own.eq_ignore_ascii_case(ending) || ending == "jpg" && own.eq_ignore_ascii_case("jpeg");
    if !is_same {
        let error = format!("{name} has to stay the same kind of picture.");
        let hint = "Pages link to it by its name. Add the other as a new picture.";
        return Err(Trouble::new(422, error, hint));
    }
    let old = fs::read(&path).map_err(|e| Trouble::io("read", &path, &e))?;
    // The one from before stays in the app's own folder.
    let kept = site.state.originals().join("replaced");
    let copy = kept.join(format!("{}.{ending}", crate::files::hash(&old)));
    let keep = || {
        private_folder(&kept)?;
        write_private(&copy, &old)
    };
    keep().map_err(|e| Trouble::io("keep a copy in", &kept, &e))?;
    replace(&path, &cleaned.bytes, || match fs::read(&path)? == old {
        true => Ok(()),
        false => Err(std::io::Error::other("it has just changed")),
    })
    .map_err(|e: std::io::Error| Trouble::io("save", &path, &e))
}

/// Cleans a picture and puts it into `assets/`, or in the place of one that is there.
pub fn add(
    site: &Open,
    name: &str,
    bytes: &[u8],
    keep_size: bool,
    instead: Option<&str>,
) -> Result<Value, Trouble> {
    let cleaned = pictures::clean(bytes, keep_size)?;
    let (name, was_there) = match instead {
        Some(instead) => {
            put_instead(site, instead, &cleaned)?;
            (instead.to_owned(), true)
        }
        None => {
            let placed = pictures::place(&site.root, name, &cleaned.bytes)?;
            let name = placed.file.strip_prefix("assets/").unwrap_or(&placed.file);
            (name.to_owned(), placed.was_there)
        }
    };
    let size = |(width, height): (u32, u32), bytes: u64| json!({ "width": width, "height": height, "bytes": bytes });
    Ok(json!({
        "name": name,
        "was_there": was_there,
        "before": size(cleaned.before, cleaned.size_before),
        "after": size(cleaned.after, cleaned.size_after),
        "removed": cleaned.removed,
        "note": cleaned.note,
        "converted": cleaned.converted,
    }))
}

/// Cleans those that are there. One that can't be cleaned doesn't stop the others.
pub fn clean(site: &Open, names: &[String]) -> Result<Value, Trouble> {
    let files: Vec<String> = names.iter().map(|name| format!("assets/{name}")).collect();
    let done = pictures::clean_in_place(&site.root, &files, &site.state.originals())?;
    let (mut cleaned, mut failed) = (Vec::new(), Vec::new());
    for (name, done) in names.iter().zip(done) {
        match done.cleaned {
            Ok(_) => cleaned.push(name),
            Err(trouble) => {
                failed.push(json!({ "name": name, "error": trouble.text, "hint": trouble.hint }))
            }
        }
    }
    Ok(json!({ "cleaned": cleaned, "failed": failed }))
}
