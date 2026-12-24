//! The pages of a site: reading, saving, naming, and what happens to them.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};

use alola::config::Config;
use alola::content::{ContentTree, MetaOptions, Page, PageFile, is_ignored, parse_page, split};
use alola::post::{already_there, file_name, front_matter, one_line, same_template};
use alola::site::{Instead, Site};
use alola::{Because, is_odd_here, is_plain_name, real_path, shown_path};
use serde_json::{Map, Value, json};

use crate::files::{self, hash, with_line_ends};
use crate::headers::{self, Stuck, fields, set};
use crate::offers::{self, Offers};
use crate::publish::Sources;
use crate::readers::{Readers, public_name};
use crate::sites::Open;
use crate::state::{Binned, Safety, is_same, seconds};
use crate::trouble::{Trouble, odd_request};

/// As much as Alola reads of a page.
pub const LARGEST: u64 = 4 * 1024 * 1024;

const SCHEDULED: &str = "ScheduledPosts";

/// The folder with the pages, and what is needed to look at them.
pub struct Content<'a> {
    site: &'a Open,
    /// Its real place, which is in the site's folder.
    pub folder: PathBuf,
    pub config: Config,
    is_scheduling: bool,
    readers: Readers,
    offers: Offers,
}

/// How a page stands.
pub struct Standing {
    pub state: &'static str,
    /// Whether readers have it, maybe with another text.
    pub online: bool,
    /// Whether publishing would change something about it.
    pub waits: bool,
    pub problem: Option<String>,
}

impl<'a> Content<'a> {
    pub fn of(site: &'a Open) -> Result<Content<'a>, Trouble> {
        let (config, _) = Config::load(&site.root)?;
        let folder = real_path(&config.content_dir)
            .map_err(|e| Trouble::io("read", &config.content_dir, &e))?;
        if !folder.starts_with(&site.root) {
            let error = "The pages of this site are outside its own folder.";
            let hint = format!(
                "The app only writes in the folder of the site. Its pages are in {}.",
                shown_path(&folder)
            );
            return Err(Trouble::new(422, error, hint));
        }
        let plugins = alola::plugins(&site.root, &config);
        let is_scheduling =
            |(name, on): &(&str, Option<Because>)| *name == SCHEDULED && on.is_some();
        Ok(Content {
            is_scheduling: plugins.iter().any(is_scheduling),
            readers: Readers::of(site),
            offers: offers::offers(&config.theme, &site.root.join("themes").join(&config.theme)),
            site,
            folder,
            config,
        })
    }

    pub fn offers(&self) -> &Offers {
        &self.offers
    }

    /// Whether themes read this file for the whole site. It is no page and no draft.
    pub fn is_part(&self, file: &str) -> bool {
        file.starts_with('_')
            && (offers::parts().any(|part| part == file)
                || self
                    .offers
                    .options
                    .iter()
                    .any(|offer| offer.part().as_deref() == Some(file)))
    }

    /// Whether this can be the name of a page, also of one that isn't there.
    pub fn check_name(&self, file: &str) -> Result<(), Trouble> {
        self.names(file).map(|_| ())
    }

    fn ext(&self) -> &str {
        &self.config.content_ext
    }

    /// The names in a path below `content/`, if each can only mean one thing.
    fn names<'f>(&self, file: &'f str) -> Result<Vec<&'f str>, Trouble> {
        let names: Vec<&str> = file.split('/').collect();
        let is_right = |name: &&str| {
            !name.is_empty()
                && !name.contains(['\\', '\0'])
                && !is_ignored(name.as_bytes())
                && !is_odd_here(name)
        };
        let is_page = names.last().is_some_and(|name| name.ends_with(self.ext()));
        match is_page && names.iter().all(is_right) {
            true => Ok(names),
            false => Err(not_a_page(file)),
        }
    }

    /// The place of a page that is there. Nothing on the way may be a link, and each name
    /// has to be the one on the disk, letter by letter.
    pub fn existing(&self, file: &str) -> Result<PathBuf, Trouble> {
        let names = self.names(file)?;
        let path = names
            .iter()
            .fold(self.folder.clone(), |path, name| path.join(name));
        let real = match real_path(&path) {
            Ok(real) => real,
            Err(e) if [ErrorKind::NotFound, ErrorKind::NotADirectory].contains(&e.kind()) => {
                return Err(Trouble::new(
                    404,
                    format!("{file} isn't there any more."),
                    "It may have been renamed, moved or deleted by another program.",
                ));
            }
            Err(e) => return Err(Trouble::io("open", &path, &e)),
        };
        match real == path && path.is_file() {
            true => Ok(path),
            false => Err(not_a_page(file)),
        }
    }

    /// The place for a page that isn't there. Its folder has to be, unless `may_make` says
    /// that it can be made.
    fn free(&self, file: &str, may_make: bool) -> Result<PathBuf, Trouble> {
        let names = self.names(file)?;
        let (name, folders) = names.split_last().ok_or_else(|| not_a_page(file))?;
        if !names.iter().all(|name| is_plain_name(name)) {
            return Err(not_a_page(file));
        }
        let mut folder = self.folder.clone();
        for name in folders {
            folder.push(name);
            if may_make
                && let Err(e) = fs::create_dir(&folder)
                && e.kind() != ErrorKind::AlreadyExists
            {
                return Err(Trouble::io("make", &folder, &e));
            }
            if real_path(&folder).ok().as_ref() != Some(&folder) || !folder.is_dir() {
                return Err(no_folder(&folders.join("/")));
            }
        }
        Ok(folder.join(name))
    }

    fn options(&self) -> MetaOptions {
        MetaOptions {
            date_format: self.config.date_format.clone(),
            timezone: self.config.timezone.clone(),
            ..MetaOptions::default()
        }
    }

    fn page(&self, file: &str, path: &Path) -> Page {
        let id = file.strip_suffix(self.ext()).unwrap_or(file);
        let file = PageFile::new(id.to_owned(), path.to_owned());
        Page::read(&file, String::new(), &self.options())
    }

    /// What a date looks like in this site: the morning of 24 December 2026.
    pub fn date_example(&self) -> Option<String> {
        let page = "---\nDate: 2026-12-24 09:00:00\n---\n";
        let page = parse_page(page, Path::new("date"), &self.options()).ok()?;
        Some(page.meta.get("date_formatted")?.as_str()?.to_owned())
    }

    /// All files of the site's pages, also those that visitors don't get.
    pub fn all(&self) -> Result<Vec<(String, PathBuf, Page)>, Trouble> {
        let tree = ContentTree::scan(&self.folder, self.ext())?;
        let files = tree.files.iter().map(|found| {
            let file = format!("{}{}", found.id, self.ext());
            let page = self.page(&file, &found.path);
            (file, found.path.clone(), page)
        });
        Ok(files.collect())
    }

    pub fn standing(&self, file: &str, page: &Page) -> Standing {
        let now = files::hash(page.raw_content.as_bytes());
        let had = self.readers.hash(file);
        let online = had.is_some();
        let is_changed = had.is_some_and(|had| *had != now);
        let is_draft = is_draft(file);
        let to_come = match self.is_scheduling && page.error.is_none() {
            true => page.is_to_come(&self.config.timezone),
            false => Ok(false),
        };
        let mut problem = page.error.as_ref().map(ToString::to_string);
        if let Err(why) = &to_come {
            problem = Some(format!("Nobody sees this page yet, as {why}."));
        }
        let state = if self.is_part(file) {
            "part"
        } else if is_draft {
            "draft"
        } else if to_come != Ok(false) {
            "scheduled"
        } else if page.hidden {
            "archived"
        } else if is_changed {
            "changed"
        } else if online {
            "online"
        } else {
            "not_online"
        };
        let waits = match state {
            "part" => false,
            // Publishing would take it away.
            "draft" | "scheduled" => online,
            _ => !online || is_changed,
        };
        Standing {
            state,
            online,
            waits,
            problem,
        }
    }

    /// The bytes and text of a page. It has to be text to be written in.
    fn read(&self, file: &str, path: &Path) -> Result<String, Trouble> {
        let mut bytes = Vec::new();
        let read = fs::File::open(path);
        let read = read.and_then(|open| open.take(LARGEST + 1).read_to_end(&mut bytes));
        read.map_err(|e| Trouble::io("read", path, &e))?;
        if bytes.len() as u64 > LARGEST {
            let error = format!("{file} is too large to open here.");
            return Err(Trouble::new(422, error, "Open it in a text editor."));
        }
        String::from_utf8(bytes).map_err(|_| {
            let error = format!("{file} isn't saved as UTF-8, so it can't be opened here.");
            let hint = "Open it in a text editor and save it as UTF-8.";
            Trouble::new(422, error, hint)
        })
    }

    /// The text of a page if it is still the one that the person has seen.
    fn read_seen(&self, file: &str, seen: Option<&str>) -> Result<(PathBuf, String), Trouble> {
        let path = self.existing(file)?;
        let text = self.read(file, &path)?;
        let hash = hash(text.as_bytes());
        match seen == Some(&*hash) {
            true => Ok((path, text)),
            false => Err(changed(file, &text, modified(&path))),
        }
    }

    /// Writes the new text of a page that was `old` a moment ago.
    fn write(&self, file: &str, path: &Path, old: &str, new: &str) -> Result<(), Trouble> {
        if new == old {
            return Ok(());
        }
        fits(new)?;
        let is_still_it = || {
            let now = self.read(file, path)?;
            match now == old {
                true => Ok(()),
                false => Err(changed(file, &now, modified(path))),
            }
        };
        files::replace(path, new.as_bytes(), || {
            is_still_it().map_err(Stopped::Trouble)
        })
        .map_err(|e| e.into_trouble("save", path))
    }

    /// What the page of the app gets after a change.
    fn done(&self, file: &str, path: &Path) -> Value {
        let page = self.page(file, path);
        let standing = self.standing(file, &page);
        json!({
            "file": file,
            "seen": hash(page.raw_content.as_bytes()),
            "state": standing.state,
            "online": standing.online,
            "waits": standing.waits,
            "problem": standing.problem,
            "modified": modified(path),
        })
    }
}

/// What is saved here can be opened here again.
fn fits(text: &str) -> Result<(), Trouble> {
    match text.len() as u64 > LARGEST {
        true => {
            let error = format!("This text is larger than {} MB.", LARGEST / 1024 / 1024);
            Err(Trouble::new(413, error, "Split it into two pages."))
        }
        false => Ok(()),
    }
}

fn modified(path: &Path) -> Option<u64> {
    let modified = path.metadata().and_then(|about| about.modified());
    modified.map(seconds).ok()
}

/// Why a file wasn't replaced.
enum Stopped {
    Io(std::io::Error),
    Trouble(Trouble),
}

impl From<std::io::Error> for Stopped {
    fn from(error: std::io::Error) -> Stopped {
        Stopped::Io(error)
    }
}

impl Stopped {
    fn into_trouble(self, doing: &str, path: &Path) -> Trouble {
        match self {
            Stopped::Io(e) => Trouble::io(doing, path, &e),
            Stopped::Trouble(trouble) => trouble,
        }
    }
}

fn not_a_page(file: &str) -> Trouble {
    let error = format!("\"{file}\" isn't a page of this site.");
    Trouble::new(422, error, "A page is a file in the site's folder content.")
}

fn no_folder(folder: &str) -> Trouble {
    let error = format!("The site has no folder \"{folder}\" for pages.");
    Trouble::new(422, error, "Choose one of the folders in content.")
}

/// The file isn't what the person has seen, and `now` is its text.
fn changed(file: &str, now: &str, modified: Option<u64>) -> Trouble {
    let error = format!("{file} has changed since you opened it.");
    let hint = "Another program has written to it. Look at both texts and choose.";
    Trouble::new(409, error, hint)
        .with("text", now)
        .with("seen", hash(now.as_bytes()))
        .with("modified", modified)
}

fn taken(path: &Path) -> Trouble {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let error = format!("There is a page or folder {name} already.");
    Trouble::new(409, error, "Choose another name.")
}

/// A part of the site that themes read is where they look for it.
fn is_needed(file: &str) -> Trouble {
    let error = format!("{file} belongs to the theme and has to stay as it is named.");
    Trouble::new(422, error, "It has settings for the whole site.")
}

fn cannot_change(line: usize) -> Trouble {
    let error = format!("Line {line} is written in a way that can't be changed safely here.");
    Trouble::new(422, error, "Change it in the text itself.").with("line", line)
}

/// Whether its name or that of a folder says so.
fn is_draft(file: &str) -> bool {
    file.split('/').any(|name| name.starts_with('_'))
}

fn folder_of(file: &str) -> &str {
    file.rsplit_once('/').map_or("", |(folder, _)| folder)
}

fn in_folder(folder: &str, name: &str) -> String {
    match folder {
        "" => name.to_owned(),
        folder => format!("{folder}/{name}"),
    }
}

pub fn list(site: &Open) -> Result<Value, Trouble> {
    let content = Content::of(site)?;
    let readers = &content.readers;
    let mut here = HashSet::new();
    let mut pages = Vec::new();
    for (file, path, page) in content.all()? {
        let standing = content.standing(&file, &page);
        here.insert(public_name(&file));
        if standing.state == "part" {
            continue;
        }
        let fields = fields(&page.raw_content);
        let is_here_only = !standing.online && standing.state == "not_online";
        pages.push(json!({
            "file": file,
            "folder": folder_of(&file),
            "title": fields.title,
            "date": fields.date,
            "tags": fields.tags,
            "description": fields.description,
            "state": standing.state,
            "online": standing.online,
            "waits": standing.waits,
            "fills_itself": fills_itself(&file, &page),
            "problem": standing.problem,
            "address": readers.address(&file),
            "safety": content.unsaved(&file, &page.raw_content).map(|safety| safety.time),
            // Its date is over, and nobody has published since.
            "missed": is_here_only && readers.waited(&file),
            "has_before": readers.text(&file).is_some(),
            "modified": modified(&path),
        }));
    }
    let gone = readers.pages().filter(|(file, _)| !here.contains(*file));
    let gone = gone.map(|(file, title)| json!({ "file": file, "title": title }));
    Ok(json!({
        "pages": pages,
        "site_waits": readers.site_waits(site, &content),
        "gone": gone.collect::<Vec<_>>(),
        "published_on": readers.when,
        "in_bin": site.state.thrown().len() + content.lost().len(),
    }))
}

/// Whether the template makes the whole page, such as a feed: it has a template of its own,
/// and no text or the name of such a page.
fn fills_itself(file: &str, page: &Page) -> bool {
    let template = |key: &String| key.eq_ignore_ascii_case("template");
    let mut meta = page.meta.iter().filter(|(key, _)| template(key));
    let template = meta.find_map(|(_, name)| name.as_str().filter(|name| !name.is_empty()));
    let is_own = template.is_some_and(|name| !["index", "post", "page"].contains(&name));
    let name = file.rsplit('/').next().unwrap_or(file);
    let name = name.split('.').next().unwrap_or(name);
    let is_for_programs = ["feed", "rss", "atom", "sitemap", "robots"].contains(&name);
    let has_text = page.error.is_some() || !page.body().trim().is_empty();
    is_own && (is_for_programs || !has_text)
}

impl Content<'_> {
    /// The safety copy of a page, if it says something else than the file.
    fn unsaved(&self, file: &str, text: &str) -> Option<Safety> {
        let safety = self.site.state.safety(file)?;
        (!is_same(&safety.text, text)).then_some(safety)
    }

    /// Texts that aren't saved, and whose file another program has renamed or deleted. They
    /// stand in the bin.
    fn lost(&self) -> Vec<(Binned, Safety)> {
        let all = self.site.state.all_unsaved().into_iter();
        let all = all.filter(|(file, _)| self.names(file).is_ok() && self.existing(file).is_err());
        let all = all.map(|(file, safety)| {
            let binned = Binned {
                id: format!("{LOST}{}", hash(file.as_bytes())),
                title: fields(&safety.text).title,
                time: safety.time,
                is_text: true,
                file,
            };
            (binned, safety)
        });
        all.collect()
    }
}

/// How the name of such a text starts, in the list of the bin.
const LOST: &str = "unsaved-";

/// How much of a text is shown around what was found, in letters.
const BEFORE: usize = 40;
const AFTER: usize = 80;

/// The pages that have these words in their text.
pub fn find(site: &Open, words: &str) -> Result<Value, Trouble> {
    let content = Content::of(site)?;
    let wanted: Vec<char> = words.trim().to_lowercase().chars().collect();
    let mut found = Vec::new();
    if wanted.is_empty() {
        return Ok(json!({ "found": found }));
    }
    for (file, _, page) in content.all()? {
        if content.is_part(&file) {
            continue;
        }
        let text: Vec<char> = split(&page.raw_content).1.chars().collect();
        // With the place of each, as some letters are two in small.
        let small = text.iter().enumerate();
        let (small, places): (Vec<char>, Vec<usize>) = small
            .flat_map(|(at, c)| c.to_lowercase().map(move |c| (c, at)))
            .unzip();
        let Some(at) = small.windows(wanted.len()).position(|part| part == wanted) else {
            continue;
        };
        let (first, last) = (places[at], places[at + wanted.len() - 1]);
        let start = first.saturating_sub(BEFORE);
        let end = (last + 1 + AFTER).min(text.len());
        let part: String = text[start..end].iter().collect();
        let part = part.split_whitespace().collect::<Vec<_>>().join(" ");
        let (before, after) = (
            if start > 0 { "…" } else { "" },
            if end < text.len() { "…" } else { "" },
        );
        found.push(json!({ "file": file, "excerpt": format!("{before}{part}{after}") }));
    }
    Ok(json!({ "found": found }))
}

/// The text of a page as it was published last.
pub fn before(site: &Open, file: &str) -> Result<Value, Trouble> {
    let content = Content::of(site)?;
    content.check_name(file)?;
    let text = content
        .readers
        .text(file)
        .and_then(|path| fs::read_to_string(path).ok());
    let text = text.ok_or_else(|| {
        let error = "The text that is online isn't kept here.";
        Trouble::new(404, error, "It will be after the next publishing.")
    })?;
    Ok(json!({ "text": text }))
}

/// The address that the page has or would have. `None` if the site can't be shown.
fn address(content: &Content, file: &str) -> Option<String> {
    if content.is_part(file) {
        return None;
    }
    let instead = Instead {
        shown: vec![file.to_owned()],
        address: Some("/".into()),
        ..Instead::default()
    };
    let site = Site::load_with(&content.site.root, &instead).ok()?;
    address_in(&site, file)
}

/// The address of a file in a site that was read with it as one of those to show.
pub fn address_in(site: &Site, file: &str) -> Option<String> {
    let id = file.strip_suffix(&site.cfg.content_ext)?;
    let names = id.split('/').map(|name| name.trim_start_matches('_'));
    let id = names.collect::<Vec<_>>().join("/");
    let page = site.pages.iter().find(|page| page.id == id)?;
    Some(page.url.clone())
}

pub fn get(site: &Open, file: &str) -> Result<Value, Trouble> {
    let content = Content::of(site)?;
    let path = content.existing(file)?;
    let text = content.read(file, &path)?;
    let mut all = content.done(file, &path);
    let safety = content.unsaved(file, &text);
    let more = json!({
        "seen": hash(text.as_bytes()),
        "address": content.readers.address(file),
        "path": address(&content, file),
        "safety": safety.map(|safety| json!({
            "text": safety.text,
            "seen": safety.seen,
            "at": safety.time,
        })),
    });
    merge(&mut all, more);
    merge(&mut all, parts(&text));
    Ok(all)
}

fn merge(all: &mut Value, more: Value) {
    if let (Value::Object(all), Value::Object(more)) = (all, more) {
        all.extend(more);
    }
}

/// A text with its fields.
fn parts(text: &str) -> Value {
    let fields = fields(text);
    json!({
        "text": text,
        "fields": {
            "title": fields.title,
            "date": fields.date,
            "tags": fields.tags,
            "description": fields.description,
            "image": fields.image,
        },
        "headers": headers::front_matter(text),
        "other": headers::others(text),
    })
}

/// Saves a text. `seen` is the hash of the file as the person knows it, and `None` if there
/// was none.
/// `window` is the one that asks.
pub fn save(
    site: &Open,
    file: &str,
    text: &str,
    seen: Option<&str>,
    window: Option<&str>,
) -> Result<Value, Trouble> {
    let _changes = site.changes_pages();
    let content = Content::of(site)?;
    let saved = save_now(&content, file, text, seen);
    match &saved {
        Ok(_) => {
            // The text is safe by now, so this is no reason to say that it isn't.
            let _ = site.state.drop_safety(file, text, window);
        }
        Err(_) if content.names(file).is_ok() && fits(text).is_ok() => {
            let _ = site.state.keep_safety(file, text, seen, window);
        }
        Err(_) => {}
    }
    saved
}

fn save_now(
    content: &Content,
    file: &str,
    text: &str,
    seen: Option<&str>,
) -> Result<Value, Trouble> {
    match content.read_seen(file, seen) {
        Ok((path, old)) => {
            let new = with_line_ends(&old, text);
            content.write(file, &path, &old, &new)?;
            Ok(content.done(file, &path))
        }
        Err(trouble) if trouble.status == 404 && seen.is_none() => {
            fits(text)?;
            let path = content.free(file, false)?;
            files::place_new(&path, text.as_bytes(), None).map_err(|e| match e.kind() {
                ErrorKind::AlreadyExists => taken(&path),
                _ => Trouble::io("save", &path, &e),
            })?;
            Ok(content.done(file, &path))
        }
        Err(trouble) => Err(trouble),
    }
}

/// Other names of a header, as the theme has them.
pub fn also(offers: &Offers, name: &str) -> Vec<String> {
    let mut options = offers.options.iter();
    let found =
        options.find(|offer| offer.field.name == name || offer.also.iter().any(|a| a == name));
    found.map_or(Vec::new(), |offer| offer.also.clone())
}

/// The text with other values in its front matter. `null` takes one out.
pub fn with_fields(
    offers: &Offers,
    text: &str,
    values: &Map<String, Value>,
) -> Result<String, Stuck> {
    values
        .iter()
        .try_fold(text.to_owned(), |text, (name, value)| {
            let value = Some(value).filter(|value| !value.is_null());
            // A name of the theme's list, whichever of them is asked for.
            let same = offers
                .options
                .iter()
                .find(|offer| offer.also.contains(name));
            let name = same.map_or(name, |offer| &offer.field.name);
            set(&text, name, &also(offers, name), value)
        })
}

/// Writes nothing. `other` takes the place of the lines that aren't in `fields`.
pub fn change_fields(
    site: &Open,
    text: &str,
    values: &Map<String, Value>,
    other: Option<&str>,
) -> Result<Value, Trouble> {
    let content = Content::of(site)?;
    let text = match other {
        Some(other) => headers::set_others(text, other).ok_or_else(|| {
            let error = "These lines can't be read.";
            let hint = "Each needs a name, a colon and a value, as in Colour: blue. The title, \
                        the date, the tags, the description and the picture have fields of their \
                        own.";
            Trouble::new(400, error, hint)
        })?,
        None => text.to_owned(),
    };
    let new = with_fields(&content.offers, &text, values);
    Ok(parts(&new.map_err(|stuck| cannot_change(stuck.line))?))
}

/// The name of a page without a title.
const UNTITLED: &str = "untitled";

/// Makes a draft with a name that nothing else has. A post has the date of today, and the
/// template of the others.
pub fn make(site: &Open, folder: &str, title: &str, is_post: bool) -> Result<Value, Trouble> {
    let _changes = site.changes_pages();
    let content = Content::of(site)?;
    let title = one_line(title);
    let name = file_name(&title).unwrap_or_else(|| UNTITLED.to_owned());
    // The usual folder for posts may not be there yet. No other is made.
    let may_make = is_post && folder == BLOG;
    content.free(
        &in_folder(folder, &format!("_{name}{}", content.ext())),
        may_make,
    )?;
    let text = match is_post {
        true => {
            let all = Site::load(&site.root).ok();
            let template = all.as_ref().and_then(|all| {
                let theme = site.root.join("themes").join(&content.config.theme);
                let has_posts = all.pages.iter().any(|page| {
                    !is_draft(&page.id) && page.time.is_some() && folder_of(&page.id) == folder
                });
                let usual = || {
                    let is_there = !has_posts && theme.join(format!("{POST}.twig")).is_file();
                    is_there.then_some(POST)
                };
                same_template(all, Path::new(folder)).or_else(usual)
            });
            front_matter(&title, template, &content.config.timezone)
        }
        false if title.is_empty() => String::new(),
        false => format!("---\nTitle: {}\n---\n\n", alola::yaml_text(&title)),
    };
    for number in 1..10_000 {
        let name = match number {
            1 => name.clone(),
            number => format!("{name}-{number}"),
        };
        // It gets the other name one day.
        let ready = format!("{name}{}", content.ext());
        let draft = format!("_{ready}");
        let path = match content
            .not_taken(folder, &ready)
            .and_then(|_| content.not_taken(folder, &draft))
        {
            Ok(path) => path,
            Err(trouble) if trouble.status == 409 => continue,
            Err(trouble) => return Err(trouble),
        };
        match files::place_new(&path, text.as_bytes(), None) {
            Ok(()) => return Ok(content.done(&in_folder(folder, &draft), &path)),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            Err(e) => return Err(Trouble::io("make", &path, &e)),
        }
    }
    Err(taken(&content.folder.join(folder).join(name)))
}

/// Where posts are in a blog from `alola new`.
const BLOG: &str = "blog";

/// The template for posts in all of our themes.
const POST: &str = "post";

/// A date that everybody reads in the same way.
fn is_clear(date: &str) -> bool {
    let shape: String = date
        .chars()
        .map(|c| if c.is_ascii_digit() { '0' } else { c })
        .collect();
    let is_shape = ["0000-00-00", "0000-00-00 00:00", "0000-00-00 00:00:00"].contains(&&*shape);
    let page = format!("---\nDate: \"{date}\"\n---\n");
    let read = parse_page(&page, Path::new("x"), &MetaOptions::default());
    is_shape && read.is_ok_and(|page| page.warnings.is_empty() && page.meta["time"].is_number())
}

/// Makes a page a draft, ready for readers, or archived, and gives it a date.
pub fn change_state(
    site: &Open,
    file: &str,
    seen: Option<&str>,
    to: &str,
    date: Option<&str>,
) -> Result<Value, Trouble> {
    let _changes = site.changes_pages();
    let content = Content::of(site)?;
    if content.is_part(file) {
        return Err(is_needed(file));
    }
    let (path, old) = content.read_seen(file, seen)?;
    let (folder, name) = (folder_of(file), file.rsplit('/').next().unwrap_or(file));
    let bare = name.trim_start_matches('_');
    let mut values = Map::new();
    if let Some(date) = date {
        if !is_clear(date) {
            let error = format!("\"{date}\" isn't a date that can be used.");
            let hint = "Write it like 2027-01-05 or 2027-01-05 09:00.";
            return Err(Trouble::new(422, error, hint));
        }
        values.insert("Date".into(), date.into());
    }
    let new_name = match to {
        "draft" if name.starts_with('_') => name.to_owned(),
        "draft" => format!("_{name}"),
        "ready" => {
            let hidden = content.page(file, &path).meta["hidden"].clone();
            let is_shown = [json!(""), json!(false), json!(0), json!("0"), Value::Null];
            if !is_shown.contains(&hidden) {
                values.insert("Hidden".into(), Value::Null);
            }
            bare.to_owned()
        }
        "archived" => {
            values.insert("Hidden".into(), true.into());
            bare.to_owned()
        }
        other => return Err(odd_request(format!("there is no state \"{other}\""))),
    };
    if to != "draft" && folder.split('/').any(|name| name.starts_with('_')) {
        let error = format!("Everything in the folder {folder} is a draft.");
        let hint = "Its name starts with _. Move the file to another folder first.";
        return Err(Trouble::new(422, error, hint));
    }
    let new_file = in_folder(folder, &new_name);
    let new_path = match new_name == name {
        true => path.clone(),
        false => content.not_taken(folder, &new_name)?,
    };
    let new = with_fields(&content.offers, &old, &values);
    let new = new.map_err(|stuck| cannot_change(stuck.line))?;
    content.write(file, &path, &old, &new)?;
    if let Err(trouble) = content.rename(file, &path, &new_file, &new_path) {
        // Neither the one nor the other, if nobody has written there since.
        if path.exists() {
            let _ = content.write(file, &path, &new, &old);
        }
        return Err(trouble);
    }
    let mut done = content.done(&new_file, &new_path);
    let page = content.page(&new_file, &new_path);
    let is_to_come = page.is_to_come(&content.config.timezone) == Ok(true);
    if to != "draft" && is_to_come && !content.is_scheduling {
        done["note"] = format!(
            "The date is still to come, but the page shows at once, as the plugin {SCHEDULED} is off."
        )
        .into();
    }
    done["address"] = json!(address(&content, &new_file));
    Ok(done)
}

impl Content<'_> {
    /// A place in a folder of which neither a page nor another folder has the name.
    fn not_taken(&self, folder: &str, name: &str) -> Result<PathBuf, Trouble> {
        let path = self.free(&in_folder(folder, name), false)?;
        let place = path.parent().unwrap_or(&self.folder);
        match already_there(place, name, self.ext())? {
            Some(other) => Err(taken(&other)),
            None => Ok(path),
        }
    }

    fn rename(&self, from: &str, path: &Path, to: &str, new: &Path) -> Result<(), Trouble> {
        if from == to {
            return Ok(());
        }
        files::respell(path, new).map_err(|e| match e.kind() {
            ErrorKind::AlreadyExists => taken(new),
            _ => Trouble::io("rename", path, &e),
        })?;
        // If it stays behind, it stands in the bin.
        let _ = self.site.state.move_safety(from, to);
        Ok(())
    }
}

/// Gives a page another name, which is also that in its address.
pub fn rename(site: &Open, file: &str, seen: Option<&str>, name: &str) -> Result<Value, Trouble> {
    let _changes = site.changes_pages();
    let content = Content::of(site)?;
    if content.is_part(file) {
        return Err(is_needed(file));
    }
    let (path, _) = content.read_seen(file, seen)?;
    let (folder, old) = (folder_of(file), file.rsplit('/').next().unwrap_or(file));
    let bare = old.trim_start_matches('_');
    let id = bare.strip_suffix(content.ext()).unwrap_or(bare);
    if ["index", "404"].contains(&id) {
        let error = format!("{file} has a name with a meaning, so it has to keep it.");
        let hint = "index is the page of its folder, and 404 the one for what isn't there.";
        return Err(Trouble::new(422, error, hint));
    }
    let name = name.strip_suffix(content.ext()).unwrap_or(name);
    let new = file_name(name.trim()).ok_or_else(|| {
        let error = "This name has no letter or digit.";
        Trouble::new(422, error, "Choose another name.")
    })?;
    let mark = &old[..old.len() - bare.len()];
    let new = format!("{mark}{new}{}", content.ext());
    let new_file = in_folder(folder, &new);
    let new_path = match new.to_lowercase() == old.to_lowercase() {
        // There may still be another one on systems that tell capitals apart.
        true => content.free(&new_file, false)?,
        false => content.not_taken(folder, &new)?,
    };
    let before = address(&content, file);
    content.rename(file, &path, &new_file, &new_path)?;
    let mut done = content.done(&new_file, &new_path);
    done["address"] = json!(address(&content, &new_file));
    done["address_before"] = json!(before);
    Ok(done)
}

fn binned_json(content: &Content, binned: &Binned) -> Value {
    let is_there = content.existing(&binned.file).is_ok();
    json!({
        "id": binned.id,
        "file": binned.file,
        "title": binned.title,
        "when": binned.time,
        // It isn't thrown away: its file has gone.
        "unsaved": binned.id.starts_with(LOST),
        "online": !is_there && content.readers.hash(&binned.file).is_some(),
    })
}

pub fn throw(site: &Open, file: &str, seen: Option<&str>) -> Result<Value, Trouble> {
    let _changes = site.changes_pages();
    let content = Content::of(site)?;
    if content.is_part(file) {
        return Err(is_needed(file));
    }
    let (path, text) = content.read_seen(file, seen)?;
    let title = fields(&text).title;
    let unsaved = content.unsaved(file, &text);
    let binned = site.state.throw(&path, file, &title, unsaved.as_ref())?;
    let _ = site.state.remove_safety(file);
    Ok(json!({ "id": binned.id }))
}

/// Puts a text into the bin that is in no file, such as the one of two versions that the
/// person didn't choose.
pub fn keep_in_bin(site: &Open, file: &str, text: &str) -> Result<Value, Trouble> {
    Content::of(site)?.check_name(file)?;
    let binned = site.state.keep(file, text)?;
    Ok(json!({ "id": binned.id }))
}

pub fn thrown(site: &Open) -> Result<Value, Trouble> {
    let content = Content::of(site)?;
    let lost = content.lost();
    let thrown = site.state.thrown();
    let mut all: Vec<&Binned> = lost.iter().map(|(lost, _)| lost).chain(&thrown).collect();
    all.sort_by_key(|binned| std::cmp::Reverse(binned.time));
    let all = all.into_iter().map(|binned| binned_json(&content, binned));
    Ok(json!({
        "folder": shown_path(site.state.bin()),
        "files": all.collect::<Vec<_>>(),
    }))
}

/// Puts something back where it was, with another name if that is taken by now.
pub fn put_back(site: &Open, id: &str) -> Result<Value, Trouble> {
    let _changes = site.changes_pages();
    let content = Content::of(site)?;
    let gone = || {
        let error = "This isn't in the bin any more.";
        Trouble::new(404, error, "Load the list again.")
    };
    let is_lost = id.starts_with(LOST);
    let (binned, from, bytes, rights) = if is_lost {
        let lost = content.lost().into_iter().find(|(lost, _)| lost.id == id);
        let (binned, safety) = lost.ok_or_else(gone)?;
        let from = PathBuf::from(&binned.file);
        (binned, from, safety.text.into_bytes(), None)
    } else {
        let (binned, from) = site.state.find_thrown(id).ok_or_else(gone)?;
        let cannot = |e: std::io::Error| Trouble::io("take out of the bin", &from, &e);
        let bytes = fs::read(&from).map_err(cannot)?;
        // A text that never was a file has only those of the app's own folder.
        let rights = match binned.is_text {
            true => None,
            false => Some(from.metadata().map_err(cannot)?.permissions()),
        };
        (binned, from, bytes, rights)
    };
    let cannot = |e: std::io::Error| Trouble::io("take out of the bin", &from, &e);
    let folder = folder_of(&binned.file);
    let bare = binned.file.strip_suffix(content.ext());
    let bare = bare.ok_or_else(|| not_a_page(&binned.file))?;
    for number in 1..100 {
        let file = match number {
            1 => binned.file.clone(),
            number => format!("{bare}-{number}{}", content.ext()),
        };
        content.free(&file, true)?;
        let name = file.rsplit('/').next().unwrap_or(&file);
        let path = match content.not_taken(folder, name) {
            Ok(path) => path,
            Err(trouble) if trouble.status == 409 => continue,
            Err(trouble) => return Err(trouble),
        };
        match files::place_new(&path, &bytes, rights.clone()) {
            Ok(()) => {
                if is_lost {
                    let _ = site.state.remove_safety(&binned.file);
                } else {
                    let unsaved = site.state.unsaved_of(id);
                    let back = unsaved.map_or(Ok(()), |old| site.state.put_safety(&file, &old));
                    // What isn't safe elsewhere stays in the bin.
                    if back.is_ok() {
                        site.state.forget_thrown(id);
                    }
                }
                return Ok(content.done(&file, &path));
            }
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            Err(e) => return Err(cannot(e)),
        }
    }
    Err(taken(Path::new(&binned.file)))
}

/// Keeps a text that isn't saved. `window` is the one that has it.
pub fn keep_safety(
    site: &Open,
    file: &str,
    text: &str,
    seen: Option<&str>,
    window: Option<&str>,
) -> Result<Value, Trouble> {
    let _changes = site.changes_pages();
    Content::of(site)?.check_name(file)?;
    fits(text)?;
    site.state.keep_safety(file, text, seen, window)?;
    Ok(json!({}))
}

pub fn drop_safety(site: &Open, file: &str, window: Option<&str>) -> Result<Value, Trouble> {
    let _changes = site.changes_pages();
    let content = Content::of(site)?;
    let text = content
        .existing(file)
        .and_then(|path| content.read(file, &path));
    let text = text.unwrap_or_default();
    site.state.drop_safety(file, &text, window)?;
    Ok(json!({}))
}

/// What there is to publish.
pub struct ToPublish {
    /// The pages that readers get, each with its text.
    pub pages: BTreeMap<String, String>,
    /// Those that wait for their date.
    pub waiting: Vec<String>,
}

/// To be asked before the site is made for it: a page that changes in between then counts
/// as changed. `with_scheduled` is for a server that shows those by itself in time.
pub fn to_publish(content: &Content, with_scheduled: bool) -> Result<ToPublish, Trouble> {
    let mut all = ToPublish {
        pages: BTreeMap::new(),
        waiting: Vec::new(),
    };
    for (file, _, page) in content.all()? {
        match content.standing(&file, &page).state {
            "draft" | "part" => {}
            "scheduled" if !with_scheduled => all.waiting.push(file),
            _ => {
                all.pages.insert(file, page.raw_content);
            }
        }
    }
    Ok(all)
}

/// The same as `List::sources` has them.
pub fn hashes(pages: &BTreeMap<String, String>) -> Sources {
    let all = pages.iter();
    all.map(|(file, text)| (file.clone(), hash(text.as_bytes())))
        .collect()
}

/// A file whose front matter counts for the whole site, such as `_meta.md`, or `None` if it
/// isn't there.
pub fn part(content: &Content, file: &str) -> Result<Option<String>, Trouble> {
    match content.existing(file) {
        Ok(path) => content.read(file, &path).map(Some),
        Err(trouble) if trouble.status == 404 => Ok(None),
        Err(trouble) => Err(trouble),
    }
}

/// Writes such a file, whose text was `old`.
pub fn write_part(
    content: &Content,
    file: &str,
    old: Option<&str>,
    new: &str,
) -> Result<(), Trouble> {
    match old {
        Some(old) => content.write(file, &content.existing(file)?, old, new),
        None => {
            let path = content.free(file, false)?;
            let placed = files::place_new(&path, new.as_bytes(), None);
            placed.map_err(|e| Trouble::io("save", &path, &e))
        }
    }
}

/// What the front matter of such a file says.
pub fn part_values(text: &str) -> Map<String, Value> {
    headers::front_matter(text)
}
