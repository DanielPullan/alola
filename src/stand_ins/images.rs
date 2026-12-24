//! What the plugin PicoPagesImages does: it lists the pictures in the folder that
//! belongs to a page.

use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read};
use std::path::Path;

use serde_json::{Value, json};

use crate::config::{leads_out, read_yaml_map};
use crate::content::without_index;
use crate::php;
use crate::yaml::Count;

/// The setting with the folder that has those of all pages.
pub(crate) const FOLDER: &str = "images_path";

/// In the warning about what isn't read.
pub(crate) const LEADS_OUT: &str = "not read, as it is a link to outside the site";

/// In the order in which the plugin looks for them.
const KINDS: [&str; 4] = ["jpg", "jpeg", "png", "gif"];

/// The pictures of the page with this id, for its template. The folders are read
/// each time, as Pico does. `skipped` gets what is a link to outside the site: a
/// picture's name and its `.meta.yml` would show visitors what is there.
pub(crate) fn of_page(
    root: &Path,
    settings: &Value,
    id: &str,
    base_url: &str,
    skipped: &mut Vec<String>,
) -> Result<Value, String> {
    let above = php::to_text(&settings[FOLDER]).filter(|above| !above.is_empty());
    let above = above.unwrap_or_else(|| "images".into());
    let folder = |id: &str| -> String {
        let names = above.split('/').chain(id.split('/'));
        let names = names.filter(|name| !name.is_empty());
        names.map(|name| format!("{name}/")).collect()
    };
    let mut path = folder(without_index(id));
    if path.split('/').any(|name| name == "..") {
        return Ok(json!([]));
    }
    if !root.join(&path).is_dir() {
        // The plugin cuts all these letters from the end, so `garden` has `gar`.
        path = folder(id.trim_end_matches(|c| "index.md".contains(c)));
    }
    let mut may_read = |name: &str| match leads_out(&root.join(name), root) {
        Ok(false) => true,
        Ok(true) => {
            skipped.push(name.to_owned());
            false
        }
        // There is nothing.
        Err(_) => false,
    };
    if !may_read(&path) {
        return Ok(json!([]));
    }
    let mut found = Vec::new();
    for entry in fs::read_dir(root.join(&path))
        .into_iter()
        .flatten()
        .flatten()
    {
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        let Some((stem, ending)) = name.rsplit_once('.').filter(|_| !name.starts_with('.')) else {
            continue;
        };
        let is_it = |kind: &&str| ending.eq_ignore_ascii_case(kind);
        // Opening a named pipe would never end.
        if let Some(kind) = KINDS.iter().position(is_it)
            && entry.path().is_file()
            && (!entry.path().is_symlink() || may_read(&format!("{path}{name}")))
        {
            found.push((kind, name.clone(), stem.to_owned(), ending.to_owned()));
        }
    }
    found.sort_unstable();
    let list = found.into_iter().map(|(_, file, name, ending)| {
        let place = root.join(&path).join(&file);
        let name_about = format!("{file}.meta.yml");
        let about = place.with_file_name(&name_about);
        let has_about =
            about.is_file() && (!about.is_symlink() || may_read(&format!("{path}{name_about}")));
        let meta = match has_about {
            true => read_yaml_map(&about, &mut Count::default(), &mut Vec::new())
                .map_err(|e| format!("{e:#}").replace(&format!("{}/", root.display()), ""))?
                .into(),
            false => json!([]),
        };
        let (width, height, size) = match size(&place) {
            Some((width, height)) => (
                json!(width),
                json!(height),
                format!("width=\"{width}\" height=\"{height}\""),
            ),
            None => (json!(""), json!(""), String::new()),
        };
        Ok(json!({
            "url": format!("{base_url}{path}{file}"),
            "path": path,
            "name": name,
            "ext": ending,
            "width": width,
            "height": height,
            "size": size,
            "meta": meta,
        }))
    });
    list.collect()
}

/// How wide and high a picture is, from the start of its file.
fn size(file: &Path) -> Option<(u32, u32)> {
    let mut file = BufReader::new(File::open(file).ok()?);
    let start = file.fill_buf().ok()?;
    let four = |at: usize| Some(u32::from_be_bytes(start.get(at..at + 4)?.try_into().ok()?));
    if start.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some((four(16)?, four(20)?));
    }
    if start.starts_with(b"GIF8") {
        let two = |at: usize| Some(u16::from_le_bytes(start.get(at..at + 2)?.try_into().ok()?));
        return Some((two(6)?.into(), two(8)?.into()));
    }
    if !start.starts_with(b"\xff\xd8") {
        return None;
    }
    file.consume(2);
    // A JPEG is a row of parts, and one of them has the size.
    loop {
        let mut head = [0; 4];
        file.read_exact(&mut head).ok()?;
        let [0xff, kind, high, low] = head else {
            return None;
        };
        if matches!(kind, 0xc0..=0xcf) && ![0xc4, 0xc8, 0xcc].contains(&kind) {
            let mut size = [0; 5];
            file.read_exact(&mut size).ok()?;
            let two = |at: usize| u32::from(u16::from_be_bytes([size[at], size[at + 1]]));
            return Some((two(3), two(1)));
        }
        // The picture itself starts here.
        if kind == 0xda {
            return None;
        }
        let length = i64::from(u16::from_be_bytes([high, low])).checked_sub(2)?;
        file.seek_relative(length).ok()?;
    }
}
