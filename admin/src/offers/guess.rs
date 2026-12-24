//! For a theme that isn't listed: the headers and settings that its templates ask for.
//! The files are somebody else's, so they are only read as text, and only so much.

use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use super::{Field, Kind, Offer, Offers, Place, Store};

const DEPTH: usize = 4;
/// Entries of folders that are looked at, templates that are read, and names offered.
const ENTRIES: usize = 2000;
const FILES: usize = 100;
const NAMES: usize = 100;
const FILE_BYTES: u64 = 256 * 1024;
const ALL_BYTES: u64 = 2 * 1024 * 1024;
const NAME_LENGTH: usize = 64;

const HELP: &str = "Found in the theme's templates, so it may not do anything.";

/// What Pico itself reads or sets, in small letters.
const PICO: [&str; 16] = [
    "title",
    "description",
    "author",
    "date",
    "robots",
    "template",
    "hidden",
    "tags",
    "date_formatted",
    "time",
    "yaml_parseerror",
    "content",
    "raw_content",
    "url",
    "id",
    "meta",
];

/// The guesses for the theme in the folder `theme`. A folder that can't be read has none.
/// Links inside it aren't followed.
pub fn read(theme: &Path) -> Offers {
    let mut offers = Offers {
        options: Vec::new(),
        guessed: true,
    };
    for text in texts(theme) {
        scan(&text, &mut offers.options);
    }
    offers
}

/// The templates of a theme.
fn texts(theme: &Path) -> Vec<String> {
    let mut texts = Vec::new();
    let mut left = ALL_BYTES;
    for path in templates(theme) {
        let mut bytes = Vec::new();
        let limit = FILE_BYTES.min(left);
        let read = File::open(path).and_then(|file| file.take(limit + 1).read_to_end(&mut bytes));
        // A template that is too large is left out as a whole.
        if read.is_err() || bytes.len() as u64 > limit {
            continue;
        }
        left -= bytes.len() as u64;
        texts.push(String::from_utf8_lossy(&bytes).into_owned());
    }
    texts
}

/// Takes out what the templates of this theme don't ask for. It may be a version of its own,
/// and only have the name of a listed one. Without a template that can be read, all stays.
pub(super) fn keep_read(options: &mut Vec<Offer>, theme: &Path) {
    let texts = texts(theme);
    if texts.is_empty() {
        return;
    }
    let tags: Vec<&str> = texts.iter().flat_map(|text| tags(text)).collect();
    let is_read = |name: &str| {
        name.split('.')
            .all(|part| tags.iter().any(|tag| has(tag, part)))
    };
    options
        .retain(|offer| is_read(&offer.field.name) || offer.also.iter().any(|name| is_read(name)));
}

/// Whether `.name` or `['name']` is in a tag.
fn has(tag: &str, name: &str) -> bool {
    tag.match_indices(name).any(|(at, _)| {
        let (before, after) = (&tag[..at], &tag[at + name.len()..]);
        before.ends_with('.') && !after.bytes().next().is_some_and(is_word)
            || before.ends_with("['") && after.starts_with("']")
            || before.ends_with("[\"") && after.starts_with("\"]")
    })
}

fn templates(theme: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut folders = vec![(theme.to_path_buf(), 0)];
    let mut entries = 0;
    while let Some((folder, depth)) = folders.pop() {
        let Ok(list) = fs::read_dir(folder) else {
            continue;
        };
        let mut list: Vec<_> = list.take(ENTRIES - entries).flatten().collect();
        entries += list.len();
        list.sort_by_key(|entry| entry.file_name());
        for entry in list {
            // It says what a link is, and doesn't follow it.
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let path = entry.path();
            let name = entry.file_name();
            if name.to_string_lossy().starts_with('.') {
                continue;
            }
            let is_template = path.extension().is_some_and(|end| {
                end.eq_ignore_ascii_case("twig") || end.eq_ignore_ascii_case("html")
            });
            if kind.is_dir() && depth < DEPTH {
                folders.push((path, depth + 1));
            } else if kind.is_file() && is_template {
                found.push(path);
            }
        }
    }
    found.sort();
    found.truncate(FILES);
    found
}

/// The insides of `{{ }}` and `{% %}`, without comments.
fn tags(text: &str) -> Vec<&str> {
    let mut tags = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find('{') {
        rest = &rest[at + 1..];
        let end = match rest.as_bytes().first() {
            Some(b'{') => "}}",
            Some(b'%') => "%}",
            Some(b'#') => "#}",
            _ => continue,
        };
        let inside = &rest[1..];
        let Some(length) = end_of(inside, end) else {
            break;
        };
        if end != "#}" {
            tags.push(&inside[..length]);
        }
        rest = &inside[length + 2..];
    }
    tags
}

/// Where a tag ends. Quotes and the braces of a map don't end it.
fn end_of(inside: &str, end: &str) -> Option<usize> {
    let (mut quote, mut depth, mut is_escaped) = (None, 0, false);
    for (at, byte) in inside.bytes().enumerate() {
        match (quote, byte) {
            _ if end == "#}" => break,
            (Some(_), _) if is_escaped => is_escaped = false,
            (Some(_), b'\\') => is_escaped = true,
            (Some(open), _) if open == byte => quote = None,
            (Some(_), _) => {}
            (None, b'\'' | b'"') => quote = Some(byte),
            (None, _) if depth == 0 && inside.as_bytes()[at..].starts_with(end.as_bytes()) => {
                return Some(at);
            }
            (None, b'{') => depth += 1,
            (None, b'}') if depth > 0 => depth -= 1,
            _ => {}
        }
    }
    inside.find(end)
}

fn is_word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

/// The names in `.name` or `['name']` at the start of `after`.
fn key(after: &str) -> Option<&str> {
    let (name, hyphens) = if let Some(name) = after.strip_prefix('.') {
        (name, false)
    } else {
        let inside = after.strip_prefix('[')?.trim_start();
        let quote = inside.chars().next().filter(|c| matches!(c, '\'' | '"'))?;
        (&inside[1..][..inside[1..].find(quote)?], true)
    };
    let fits = |b: u8| is_word(b) || (hyphens && (b == b'-' || b == b' '));
    let length = name.bytes().take_while(|b| fits(*b)).count();
    if hyphens && length != name.len() {
        return None;
    }
    // A call is not a header.
    if !hyphens && name[length..].starts_with('(') {
        return None;
    }
    let name = &name[..length];
    let starts_well = name.bytes().next().is_some_and(|b| !b.is_ascii_digit());
    (starts_well && name.len() <= NAME_LENGTH).then_some(name)
}

/// The file of `pages["_meta"].` or `pages.index.`, if `before` ends so.
fn other_page(before: &str) -> Option<&str> {
    let before = before.strip_suffix('.')?;
    let file = if let Some(inside) = before.strip_suffix(']') {
        let inside = inside.strip_suffix(['\'', '"'])?;
        let (start, file) = inside.rsplit_once(['\'', '"'])?;
        start.ends_with("pages[").then_some(file)?
    } else {
        let (start, file) = before.rsplit_once('.')?;
        start.ends_with("pages").then_some(file)?
    };
    let plain = |b: u8| is_word(b) || b == b'-' || b == b'/';
    (!file.is_empty() && !file.starts_with('/') && file.bytes().all(plain)).then_some(file)
}

/// Names that a template gives to all of `theme_config`, as in
/// `{% set theme = config.theme_config %}`.
fn other_names<'a>(tags: &[&'a str]) -> Vec<&'a str> {
    let named = tags.iter().filter_map(|tag| {
        let tag = tag.trim_start_matches(['-', '~']).trim_start();
        let (name, value) = tag.strip_prefix("set ")?.split_once('=')?;
        let after = value.trim_start().strip_prefix("config.theme_config")?;
        let whole = !after.starts_with(['.', '[']) && !after.bytes().next().is_some_and(is_word);
        let name = name.trim();
        (whole && !name.is_empty() && name.bytes().all(is_word)).then_some(name)
    });
    named.take(8).collect()
}

fn scan(text: &str, options: &mut Vec<Offer>) {
    let tags = tags(text);
    let mut roots = vec!["meta", "theme_config"];
    roots.extend(other_names(&tags));
    for tag in &tags {
        for root in &roots {
            for (at, _) in tag.match_indices(root) {
                let before = &tag[..at];
                let after = &tag[at + root.len()..];
                if before.bytes().next_back().is_some_and(is_word) {
                    continue;
                }
                let Some(name) = key(after) else {
                    continue;
                };
                if *root == "meta" {
                    if PICO.contains(&name.to_lowercase().as_str()) {
                        continue;
                    }
                    match other_page(before) {
                        Some(file) => add(options, name, Store::HeaderOf(file.to_owned())),
                        None => add(options, name, Store::Header),
                    }
                } else if *root == "theme_config" || !before.ends_with('.') {
                    add(options, name, Store::ThemeConfig);
                }
            }
        }
    }
}

fn add(options: &mut Vec<Offer>, name: &str, store: Store) {
    let known = options
        .iter()
        .any(|offer| offer.field.name == name && offer.store == store);
    if known || options.len() >= NAMES {
        return;
    }
    let places = match store {
        Store::Header => vec![Place::Page, Place::Post],
        _ => vec![Place::Site],
    };
    options.push(Offer {
        field: Field {
            name: name.to_owned(),
            label: name.to_owned(),
            help: HELP.to_owned(),
            kind: Kind::Text,
        },
        also: Vec::new(),
        store,
        places,
        templates: Vec::new(),
        on_by_default: false,
    });
}
