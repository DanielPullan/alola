//! `alola post`: makes the file for a new post.

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result, bail};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde_json::Value;
use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

use crate::content::{Page, is_ignored, page_url};
use crate::date;
use crate::left_out::listed;
use crate::private_names::folded;
use crate::real_path::{real_path, shown};
use crate::site::Site;
use crate::stand_ins::toc::plain_letters;
use crate::windows;
use crate::yaml::{self, Count};

/// The longest name, in bytes. Systems take 255, but nobody wants such an address.
const LONGEST: usize = 100;

/// Names that Pico keeps for other pages. `0` is the front page to it.
const TAKEN: [&str; 3] = ["index", "404", "0"];

/// Where new posts go if the site has it.
const BLOG: &str = "blog";

/// A file that was made.
pub struct Made {
    pub file: String,
    /// `None` if nobody can see the page, as its folder is one for drafts.
    pub address: Option<String>,
}

/// Makes a post in `folder`, which is a path in the site's `content/`.
pub fn make(root: &Path, folder: Option<&Path>, title: &str) -> Result<Made> {
    let title = one_line(title);
    let Some(name) = file_name(&title) else {
        bail!(
            "the title \"{title}\" has no letter or digit, so there is no name for the file (hint: \
             take another title. You can change it in the file afterwards)"
        );
    };
    let site = Site::load(root)?;
    let content = &site.cfg.content_dir;
    let folder = match folder {
        Some(folder) => inside(content, folder)?,
        None => usual_folder(&site)?,
    };
    let place = content.join(&folder);
    let name = format!("{name}{}", site.cfg.content_ext);
    if let Some(other) = already_there(&place, &name, &site.cfg.content_ext)? {
        bail!(
            "there is already {} (hint: take another title, or go on in that file)",
            for_reader(&other)
        );
    }

    let zone = date::time_zone(&site.cfg.timezone).unwrap_or(TimeZone::UTC);
    let today = zone.to_datetime(Timestamp::now()).date();
    let mut text = format!("---\nTitle: {}\nDate: {today}\n", yaml_text(&title));
    if let Some(template) = same_template(&site, &folder) {
        text += &format!("Template: {}\n", yaml_text(template));
    }
    text += "---\n\nWrite here.\n";
    let path = place.join(&name);
    let cannot = || format!("cannot write {}", for_reader(&path));
    // This never opens a file that is there.
    let mut file = fs::File::create_new(&path).with_context(cannot)?;
    file.write_all(text.as_bytes()).with_context(cannot)?;

    Ok(Made {
        file: for_reader(&path),
        address: address(root, &path),
    })
}

/// A plugin can give pages other addresses, so this asks the site as it is now.
fn address(root: &Path, path: &Path) -> Option<String> {
    let site = Site::load(root).ok()?;
    let file = site.tree.files.iter().find(|file| file.path == path)?;
    let page = site.pages.iter().find(|page| page.id == file.id)?;
    let base_url = site.cfg.base_url.as_deref().unwrap_or("/");
    let rewrites = site.cfg.rewrite_url.unwrap_or(true);
    (!page.is_draft()).then(|| page_url(&page.address, base_url, rewrites))
}

fn for_reader(path: &Path) -> String {
    let path = shown(path);
    path.strip_prefix("./").unwrap_or(&path).to_owned()
}

/// Without line ends and other control characters, which could start a new header.
fn one_line(title: &str) -> String {
    let title = title.replace(char::is_control, " ");
    title.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The name for a file, without its ending. `None` if nothing of the title is left.
fn file_name(title: &str) -> Option<String> {
    let mut name = String::new();
    for c in title.to_lowercase().nfc() {
        if let Some(letters) = plain_letters(c) {
            name += letters;
        } else if is_combining_mark(c) {
            // Some scripts can't do without them. There is no `a` with this one.
            if name.ends_with(|last: char| !last.is_ascii()) {
                name.push(c);
            }
        } else if c.is_alphanumeric() {
            let parts = c.nfkd().filter(|part| !is_combining_mark(*part));
            let plain: String = parts.filter(char::is_ascii_alphanumeric).collect();
            match plain.is_empty() {
                true => name.push(c),
                false => name += &plain,
            }
        } else if !name.is_empty() && !name.ends_with('-') && !"'\u{2019}".contains(c) {
            // Not for an apostrophe: `it's` is `its`.
            name.push('-');
        }
    }
    if name.len() > LONGEST {
        let end = (0..=LONGEST).rev().find(|end| name.is_char_boundary(*end));
        let is_between = name[end?..].starts_with('-');
        name.truncate(end?);
        // Not in the middle of a word, if it has several.
        if let Some(at) = name.rfind('-').filter(|_| !is_between) {
            name.truncate(at);
        }
    }
    let name = name.trim_end_matches('-');
    if name.is_empty() {
        return None;
    }
    let is_free = !TAKEN.contains(&name) && windows::is_plain_name(name);
    Some(if is_free {
        name.to_owned()
    } else {
        format!("{name}-post")
    })
}

/// A text as a value in YAML, in quotes if it needs them.
fn yaml_text(text: &str) -> String {
    let is_plain = text.starts_with(char::is_alphanumeric)
        && !text.contains([':', '#', '"', '\\'])
        // This finds what would be a number, a date or the like.
        && yaml::parse(&format!("a: {text}"), usize::MAX, &mut Count::default())
            .is_ok_and(|loaded| loaded.value["a"] == text);
    match is_plain {
        true => text.to_owned(),
        false => format!("\"{}\"", text.replace('\\', r"\\").replace('"', "\\\"")),
    }
}

/// The folder that `--in` names, as a path in `content/`, spelt as on the disk.
fn inside(content: &Path, folder: &Path) -> Result<PathBuf> {
    let given = shown(folder);
    let is_plain = |part| matches!(part, Component::Normal(_) | Component::CurDir);
    if !folder.components().all(is_plain) {
        bail!(
            "--in {given}: a post has to be in the site's content/ (hint: name a folder in there, \
             such as --in {BLOG})"
        );
    }
    let path = content.join(folder);
    if !path.is_dir() {
        bail!(
            "--in {given}: there is no folder {} (hint: the name starts from content/, as in --in \
             {BLOG}. A new folder has to be made first)",
            for_reader(&path)
        );
    }
    let cannot = || format!("cannot read {}", for_reader(&path));
    let real = real_path(&path).with_context(cannot)?;
    let top = real_path(content).with_context(cannot)?;
    // Links on the disk aren't followed when the site is read.
    let Ok(way) = real.strip_prefix(&top) else {
        bail!("--in {given}: this is a link to outside content/ (hint: name a folder in there)");
    };
    if way.iter().any(|name| is_ignored(name.as_encoded_bytes())) {
        bail!("--in {given}: pages in a hidden folder are never shown (hint: name another one)");
    }
    Ok(way.to_owned())
}

/// The folder of a page, as a path in `content/`.
fn folder_of(page: &Page) -> &str {
    page.id.rsplit_once('/').map_or("", |(folder, _)| folder)
}

/// Whether this is a post by the looks of it. The page of a folder is none.
fn is_post(page: &Page) -> bool {
    page.time.is_some() && !page.is_draft() && page.id.rsplit('/').next() != Some("index")
}

/// Where a post goes if nobody says so. It is never a guess.
fn usual_folder(site: &Site) -> Result<PathBuf> {
    let content = &site.cfg.content_dir;
    if content.join(BLOG).is_dir() {
        return inside(content, Path::new(BLOG));
    }
    // Each folder, and whether it has posts.
    let mut folders: BTreeMap<&str, bool> = BTreeMap::new();
    let pages = site.pages.iter().filter(|page| !page.is_draft());
    for page in pages.filter(|page| !folder_of(page).is_empty()) {
        *folders.entry(folder_of(page)).or_default() |= is_post(page);
    }
    let named = |has_posts: Option<bool>| -> Vec<String> {
        let all = folders.iter();
        let all = all.filter(|(_, has)| has_posts.is_none_or(|wanted| **has == wanted));
        all.map(|(name, _)| (*name).to_owned()).collect()
    };
    match &*named(Some(true)) {
        [one] => Ok(one.into()),
        [] => {
            let all = named(None);
            let there = match all.is_empty() {
                true => "no other folder either".to_owned(),
                false => format!("these folders: {}", listed(&all)),
            };
            bail!(
                "the site has no {}, and no folder with dated pages in it. It has {there} (hint: \
                 name one with --in FOLDER, or --in . for content/ itself)",
                for_reader(&content.join(BLOG))
            )
        }
        several => bail!(
            "several folders have dated pages in them: {} (hint: name one with --in, such as --in \
             {})",
            listed(several),
            several[0]
        ),
    }
}

/// What is there already with this name, also if only capitals differ, as some systems
/// take them for the same. A folder can have the address too.
fn already_there(folder: &Path, name: &str, ext: &str) -> Result<Option<PathBuf>> {
    let cannot = || format!("cannot read {}", for_reader(folder));
    let (file, id) = (folded(name), folded(name.strip_suffix(ext).unwrap_or(name)));
    for entry in fs::read_dir(folder).with_context(cannot)? {
        let path = entry.with_context(cannot)?.path();
        let known = folded(&path.file_name().unwrap_or_default().to_string_lossy());
        if known == file {
            return Ok(Some(path));
        }
        let index = path.join(format!("index{ext}"));
        if known == id && index.is_file() {
            return Ok(Some(index));
        }
    }
    Ok(None)
}

/// The template that all posts of the folder have.
fn same_template<'a>(site: &'a Site, folder: &Path) -> Option<&'a str> {
    let folder = shown(folder);
    let posts = site.pages.iter();
    let posts = posts.filter(|page| is_post(page) && folder_of(page) == folder);
    let mut templates = posts.map(|page| page.meta.get("template").and_then(Value::as_str));
    let first = templates.next()??;
    (!first.is_empty() && templates.all(|other| other == Some(first))).then_some(first)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Windows can't have these as arguments of a test, so they are here.
    #[test]
    fn names_of_files() {
        for (title, wanted) in [
            ("½ cup, 2² ﬁsh", Some("12-cup-22-fish")),
            ("It's Dan\u{2019}s 'new' post", Some("its-dans-new-post")),
            ("हिन्दी", Some("हिन्दी")),
            ("が", Some("が")),
            ("\u{301}", None),
            ("🚤\u{fe0f}", None),
            ("LPT9", Some("lpt9-post")),
            ("conin$", Some("conin")),
        ] {
            assert_eq!(file_name(title).as_deref(), wanted, "{title}");
        }
    }

    #[test]
    fn values_come_back_as_they_were() {
        for text in [
            "a",
            "a: b",
            "a #b",
            "a#b",
            "\"",
            "\\n",
            "~",
            "null",
            "1e3",
            "0x1f",
            "on",
            "é",
            "it's",
            "'a'",
            "a, b",
            "a: ",
            "2026-01-01",
            "- a",
            "%a%",
            "=",
            "a:b",
            ".5",
            "1_000",
        ] {
            let line = format!("Title: {}", yaml_text(text));
            let loaded = yaml::parse(&line, usize::MAX, &mut Count::default());
            assert_eq!(loaded.unwrap().value["Title"], text, "{line}");
        }
    }
}
