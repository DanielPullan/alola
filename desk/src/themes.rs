//! The themes to choose from: those of the site and those of Alola's list, with a picture
//! and a line about each.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use alola::fetch::Curl;
use alola::site::{Instead, PageRequest, Site};
use alola::themes::{self, Theme, folders, install};
use alola::{is_plain_name, shown_path};
use serde_json::{Map, Value, json};

use crate::embedded::THEME_PICTURES;
use crate::files::NEW;
use crate::offers::{self, Store};
use crate::pages::Content;
use crate::plugins::templates;
use crate::sites::Open;
use crate::trouble::Trouble;

/// Has a line about each of our own.
const ABOUT: &str = include_str!("../../docs/themes.md");

/// The most that a theme of the person's own can have.
const MOST_FILES: usize = 5000;
const MOST_BYTES: u64 = 200 * 1024 * 1024;
const MOST_DEPTH: usize = 16;

/// Whether readers see a date that doesn't follow `date_format`. The text has no spaces. A
/// tag that has both follows the setting once it is set. A year alone, a number made of a
/// date, and a date for programs in an attribute don't count.
fn writes_own_dates(templates: &str) -> bool {
    let ends = templates.match_indices("}}").map(|(at, _)| at);
    let mut from = 0;
    ends.into_iter().any(|end| {
        let start = templates[from..end].rfind("{{").map(|at| from + at);
        from = end + 2;
        let Some(start) = start else { return false };
        let tag = &templates[start..end];
        let is_attribute = templates[..start].ends_with(['"', '\'']);
        !is_attribute
            && !tag.contains("date_formatted")
            && tag
                .match_indices("|date(")
                .any(|(at, start)| is_date(&tag[at + start.len()..]))
    })
}

/// Whether this is what comes after `|date(` for a day and a month that somebody reads.
fn is_date(rest: &str) -> bool {
    let Some(quote) = rest.chars().next().filter(|c| ['"', '\''].contains(c)) else {
        return false;
    };
    let Some((format, after)) = rest[1..].split_once(quote) else {
        return false;
    };
    let has_name = format.contains(['F', 'M']);
    let is_apart = format.contains(['.', '/', '-', ',']);
    format.contains(['d', 'j'])
        && (has_name || format.contains(['m', 'n']) && is_apart)
        // Else it is only a step of a sum.
        && !after.trim_start_matches(')').starts_with("|date")
}

fn listed(name: &str) -> Option<Theme> {
    themes::all().into_iter().find(|theme| theme.name == name)
}

/// `small-improvements` is "Small improvements". Themes of others keep the name that
/// their authors gave them.
pub fn title(name: &str) -> String {
    let is_ours = listed(name).is_some_and(|theme| theme.is_made_for_alola);
    if !is_ours && name != "slipway" {
        return name.to_owned();
    }
    let mut chars = name.chars();
    let first = chars.next().map(|first| first.to_ascii_uppercase());
    let rest = chars.as_str().replace('-', " ");
    first.into_iter().chain(rest.chars()).collect()
}

/// What docs/themes.md says of one of ours.
fn about(name: &str) -> Option<&'static str> {
    let (_, after) = ABOUT.split_once(&format!("alt=\"The theme {name}\""))?;
    let (own, _) = after.split_once("</td>")?;
    let (_, line) = own.split_once("<i>")?;
    Some(line.split_once("</i>")?.0)
}

fn line(theme: &Theme) -> String {
    match about(theme.name).filter(|_| theme.is_made_for_alola) {
        Some(line) => line.to_owned(),
        None => match theme.licence {
            Some(licence) => format!("By {}. {licence}.", theme.author),
            None => format!("By {}. No licence is stated.", theme.author),
        },
    }
}

pub fn picture(name: &str) -> Option<&'static [u8]> {
    let file = format!("{name}.jpg");
    let found = THEME_PICTURES.iter().find(|(own, _)| **own == file)?;
    Some(found.1)
}

pub fn list(site: &Open) -> Result<Value, Trouble> {
    let current = Content::of(site)?.config.theme;
    let place = site.root.join("themes");
    let own = folders(&place);
    let tried = site.themes.clone();
    let kept = folders(&tried);
    let known = themes::all();
    let of = |name: &str, theme: Option<&Theme>| {
        let is_own = own.iter().any(|own| own == name);
        let is_here = is_own || kept.iter().any(|kept| kept == name);
        let folder = if is_own { &place } else { &tried }.join(name);
        // Only what is here can be looked at.
        let text = if is_here {
            templates(&folder)
        } else {
            String::new()
        };
        let has_picture = theme.is_some() && picture(name).is_some();
        json!({
            "name": name,
            "title": title(name),
            "line": theme.map(line).unwrap_or_default(),
            "picture": has_picture.then(|| {
                let name = percent_encoding::utf8_percent_encode(name, percent_encoding::NON_ALPHANUMERIC);
                format!("/api/theme/picture?name={name}")
            }),
            "pico": theme.is_some_and(|theme| !theme.is_made_for_alola),
            "here": is_here,
            "own_dates": writes_own_dates(&text),
            "page": theme.map(Theme::page),
            "in_use": name == current,
        })
    };
    let others = own
        .iter()
        .filter(|name| !known.iter().any(|theme| theme.name == **name));
    let mut all: Vec<Value> = others.map(|name| of(name, None)).collect();
    all.extend(known.iter().map(|theme| of(theme.name, Some(theme))));
    Ok(json!({ "themes": all }))
}

/// Gets the theme if the site doesn't have it, and changes the setting.
pub fn use_theme(site: &Open, name: &str) -> Result<Value, Trouble> {
    let _changes = site.changes_settings();
    let known = themes::all();
    let done = themes::set(&site.root, name, &known, &Curl)?;
    Ok(json!({
        "name": done.name,
        "before": done.before,
        "can_go_back": done.can_go_back,
        "lacks": done.lacks,
    }))
}

/// The folder in which a theme is that the site may not have yet: `None` for the site's own.
/// One of the list is fetched into the app's folder, so that a look changes no site.
pub fn place_for_a_look(site: &Open, name: &str) -> Result<Option<PathBuf>, Trouble> {
    if folders(&site.root.join("themes"))
        .iter()
        .any(|own| own == name)
    {
        return Ok(None);
    }
    let theme = listed(name).ok_or_else(|| unknown(name))?;
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
    if !folders(&site.themes).iter().any(|kept| kept == name) {
        crate::files::private_folder(&site.themes)
            .map_err(|e| Trouble::io("write", &site.themes, &e))?;
        install(&site.themes, &theme, &Curl)?;
    }
    Ok(Some(site.themes.clone()))
}

fn unknown(name: &str) -> Trouble {
    Trouble::new(
        404,
        format!("There is no theme \"{name}\"."),
        "Load the list again.",
    )
}

pub fn offers(site: &Open, name: &str) -> Result<Value, Trouble> {
    let place = site.root.join("themes");
    let is_there = folders(&place).iter().any(|own| own == name);
    if !is_there && offers::listed(name).is_none() {
        return Err(unknown(name));
    }
    Ok(offers::to_json(&offers::offers(name, &place.join(name))))
}

/// Which listed themes read a line at the top of a page, by its name.
pub fn headers() -> Value {
    let mut all: Map<String, Value> = Map::new();
    for theme in themes::all() {
        let options = offers::listed(theme.name).unwrap_or_default().options;
        for offer in options.iter().filter(|offer| offer.store == Store::Header) {
            let name = offer.also.first().unwrap_or(&offer.field.name);
            let named = all.entry(name.clone()).or_insert_with(|| json!([]));
            if let Value::Array(named) = named
                && !named.iter().any(|other| other == theme.name)
            {
                named.push(theme.name.into());
            }
        }
    }
    all.into()
}

/// Copies files and folders. What is hidden or a link stays out.
fn copy(from: &Path, to: &Path) -> Result<(), Trouble> {
    let mut left = (MOST_FILES, MOST_BYTES);
    let mut folders = vec![(from.to_owned(), to.to_owned(), 0)];
    while let Some((from, to, depth)) = folders.pop() {
        fs::create_dir(&to).map_err(|e| Trouble::io("make", &to, &e))?;
        let cannot = |e: std::io::Error| Trouble::io("read", &from, &e);
        for entry in fs::read_dir(&from).map_err(cannot)? {
            let entry = entry.map_err(cannot)?;
            let (path, kind) = (entry.path(), entry.file_type().map_err(cannot)?);
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            if name.starts_with('.') || !is_plain_name(&name) {
                continue;
            }
            let size = entry.metadata().map_err(cannot)?.len();
            if kind.is_dir() && depth < MOST_DEPTH {
                folders.push((path, to.join(name), depth + 1));
            } else if kind.is_file() {
                if left.0 == 0 || left.1 < size {
                    let error = "There is far more in this folder than a theme has.";
                    return Err(Trouble::new(
                        422,
                        error,
                        "Choose the folder of the theme itself.",
                    ));
                }
                left = (left.0 - 1, left.1 - size);
                let to = to.join(name);
                fs::copy(&path, &to).map_err(|e| Trouble::io("copy", &path, &e))?;
            }
        }
    }
    Ok(())
}

/// A folder that is gone in the end, whatever happens.
struct Gone(PathBuf);

impl Drop for Gone {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Copies a theme from a folder of this computer into the site, which has to work with it.
/// The site keeps the one that it has.
pub fn add(site: &Open, folder: &str) -> Result<Value, Trouble> {
    let refused = |status: u16, error: String, hint: &str| Err(Trouble::new(status, error, hint));
    let _changes = site.changes_settings();
    let from = crate::sites::absolute(folder)?;
    let from = alola::real_path(&from).map_err(|e| Trouble::io("open", &from, &e))?;
    let has = |name: &str| from.join(name).is_file();
    if !has("index.twig") && !has("index.html") {
        let error = format!("There is no theme in {}.", shown_path(&from));
        return refused(
            422,
            error,
            "A theme's folder has a file called index.twig in it.",
        );
    }
    let name = from.file_name().and_then(|name| name.to_str());
    let name = name.filter(|name| is_plain_name(name) && !name.starts_with('.'));
    let Some(name) = name else {
        let error = "The name of this folder can't be that of a theme.".to_owned();
        return refused(422, error, "Give it a name with letters and digits.");
    };
    let place = site.root.join("themes");
    let to = place.join(name);
    let is_taken = folders(&place)
        .iter()
        .any(|own| own.to_lowercase() == name.to_lowercase());
    if is_taken || to.symlink_metadata().is_ok() {
        let error = format!("The site has a theme {name} already.");
        return refused(409, error, "Give the folder another name first.");
    }
    if site.root.starts_with(&from) {
        let error = "The site is in this folder itself.".to_owned();
        return refused(422, error, "Choose the folder of the theme.");
    }
    fs::create_dir_all(&place).map_err(|e| Trouble::io("make", &place, &e))?;
    // With a dot, so that nobody takes it for a theme until all of it is there.
    let new = place.join(format!("{NEW}{}", std::process::id()));
    let _ = fs::remove_dir_all(&new);
    fs::create_dir(&new).map_err(|e| Trouble::io("make", &new, &e))?;
    let new = Gone(new);
    copy(&from, &new.0.join(name))?;
    let instead = Instead {
        settings: Map::from_iter([("theme".to_owned(), name.into())]),
        themes: Some(new.0.clone()),
        ..Instead::default()
    };
    // Bad templates show only with a page. What is wrong with the site itself isn't the
    // theme's fault.
    let front = |site: &Site| {
        let request = PageRequest {
            path: "/".to_owned(),
            ..PageRequest::default()
        };
        site.handle(&request).error
    };
    if let Ok(now) = Site::load(&site.root) {
        let with_it = Site::load_with(&site.root, &instead)?;
        if let Some(error) = front(&with_it).filter(|_| front(&now).is_none()) {
            let error = error.replace(&format!("{}/", shown_path(&new.0)), "");
            return Err(Trouble::of_alola(&error));
        }
    }
    fs::rename(new.0.join(name), &to).map_err(|e| Trouble::io("make", &to, &e))?;
    Ok(json!({ "name": name }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Those of the blog and the examples, and the others in the repository.
    #[test]
    fn dates_of_our_themes_follow_the_setting() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let mut seen = 0;
        for place in [
            "",
            "starter",
            "examples/journal",
            "examples/portfolio",
            "examples/techblog",
        ] {
            for entry in fs::read_dir(root.join(place).join("themes"))
                .unwrap()
                .flatten()
            {
                let text = templates(&entry.path());
                if !text.is_empty() {
                    assert!(!writes_own_dates(&text), "{:?}", entry.path());
                    seen += 1;
                }
            }
        }
        assert_eq!(seen, 13);
    }

    #[test]
    fn a_date_of_the_theme_itself_is_seen() {
        for (template, wanted) in [
            ("{{page.time|date('jFY')}}", true),
            ("{{page.date_formatted}}{{page.time|date(\"d.m.Y\")}}", true),
            ("{{dated?page.date_formatted:page.time|date('jFY')}}", false),
            (
                "<timedatetime=\"{{page.time|date('Y-m-d')}}\">{{page.date_formatted}}",
                false,
            ),
            ("{{'now'|date('Y')}}{{page.time|date('ymd')}}", false),
            ("{{(time|date('Y-m-d')|date('U'))/86400}}", false),
            ("}}{{page.time|date(", false),
        ] {
            assert_eq!(writes_own_dates(template), wanted, "{template}");
        }
    }

    #[test]
    fn each_theme_has_a_line_and_a_picture() {
        for theme in themes::all() {
            let line = line(&theme);
            assert!(!line.is_empty() && !line.contains('<'), "{}", theme.name);
            assert_eq!(line.starts_with("By "), !theme.is_made_for_alola, "{line}");
            assert!(picture(theme.name).is_some(), "{}", theme.name);
        }
        assert_eq!(title("small-improvements"), "Small improvements");
        assert_eq!(title("Pico-Theme-NOS"), "Pico-Theme-NOS");
    }

    #[test]
    fn lines_of_pages_say_whose_they_are() {
        let all = headers();
        assert!(all.as_object().unwrap().len() > 10);
        for (name, themes) in all.as_object().unwrap() {
            assert!(!themes.as_array().unwrap().is_empty(), "{name}");
        }
    }
}
