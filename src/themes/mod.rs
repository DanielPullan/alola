//! `alola theme`: gets a theme from the list and puts it on a site.
//!
//! Nothing of a theme is run. Its files are compared with the list before one of them
//! is in the site, and the settings only change once the site works with it.

mod list;
mod setting;

use std::ffi::OsStr;
use std::fs::{self, File};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

pub use list::{Theme, ThemeFile, all, read};
pub use setting::{keep_rights, settings};

use crate::config::{Config, config_files};
use crate::fetch::{Fetch, Private, Wanted, check_stopped, sha256};
use crate::left_out::listed;
use crate::owner;
use crate::real_path::{real_path, shown};
use crate::site::{PageRequest, Site};
use crate::windows;

/// What `set` has done.
pub struct Changed<'a> {
    /// The name of its folder.
    pub name: String,
    /// The theme that the site had.
    pub before: String,
    /// The one of the list, if the files are those.
    pub theme: Option<&'a Theme>,
    /// Whether `set` can go back to `before`.
    pub can_go_back: bool,
    /// The templates that pages ask for and the theme lacks.
    pub lacks: Vec<String>,
}

/// The themes to choose from, a line for each.
pub fn overview(root: &Path, themes: &[Theme]) -> String {
    let current = Config::load(root).ok().map(|(config, _)| config.theme);
    let own = folders(&root.join("themes"));
    let mark = |name: &str| match current.as_deref() == Some(name) && own.iter().any(|n| n == name)
    {
        true => "   (in use)",
        false => "",
    };
    let width = |of: fn(&Theme) -> &str| {
        let widths = themes.iter().map(|theme| of(theme).chars().count());
        widths.max().unwrap_or(0)
    };
    let (names, authors) = (width(|theme| theme.name), width(|theme| theme.author));
    let line = |theme: &Theme| {
        let licence = theme.licence.unwrap_or("no licence stated");
        let (name, author) = (theme.name, theme.author);
        format!("{name:names$}  {author:authors$}  {licence}{}", mark(name))
    };
    let (ours, others): (Vec<&Theme>, Vec<&Theme>) =
        themes.iter().partition(|theme| theme.is_made_for_alola);
    let lines = |themes: Vec<&Theme>| themes.into_iter().map(line).collect::<Vec<_>>();
    let is_own = |name: &&String| !themes.iter().any(|theme| theme.name == **name);
    let own = own.iter().filter(is_own);
    let groups = [
        ("Made for Alola: these work with any blog", lines(ours)),
        (
            "Pico themes: many want settings of their own, see their README",
            lines(others),
        ),
        (
            "Other themes that this site has",
            own.map(|name| format!("{name}{}", mark(name))).collect(),
        ),
    ];
    let groups = groups.iter().filter(|(_, lines)| !lines.is_empty());
    let groups = groups.map(|(title, lines)| format!("{title}\n{}\n", lines.join("\n")));
    groups.collect::<Vec<_>>().join("\n")
}

/// Makes `wanted` the theme of the site, and gets it if it isn't there. `themes` are
/// those that can be had.
pub fn set<'a>(
    root: &Path,
    wanted: &str,
    themes: &'a [Theme],
    fetch: &dyn Fetch,
) -> Result<Changed<'a>> {
    if !is_plain(wanted) {
        bail!("\"{wanted}\" can't be the name of a theme (hint: `alola theme` lists them)");
    }
    // Root goes by the real place, so that no link on the way can change after the check.
    let root = &match owner::is_root() {
        true => real_path(root).with_context(|| format!("cannot read {}", shown(root)))?,
        false => root.to_owned(),
    };
    let place = root.join("themes");
    let settings = config_files(root)?;
    let config = root.join("config");
    let mut changed: Vec<&Path> = vec![root, &config, &place];
    changed.extend(settings.iter().map(PathBuf::as_path));
    owner::check(&changed, owner::GROUP | owner::ALL)?;
    let before = Site::load(root)
        .context("the site has to work before it gets another theme")?
        .cfg
        .theme;
    let own = folders(&place);
    // The same letters come first, as Linux can have `Story` and `story`.
    let there = own.iter().find(|name| *name == wanted);
    let there = there.or_else(|| own.iter().find(|name| name.eq_ignore_ascii_case(wanted)));
    if let Some(there) = there {
        owner::check(&[&place.join(there)], owner::GROUP | owner::ALL)?;
    }
    let name = match (there, named(themes, wanted)) {
        (Some(there), Some(theme)) => {
            // Whatever is in it is the owner's, so nothing is put in its place.
            if let Some(difference) = difference(&place.join(there), theme) {
                bail!(
                    "{} is there, and isn't the theme {} as Alola knows it: {difference}. Nothing \
                     has changed (hint: rename that folder, and use its new name to keep what is \
                     in it)",
                    shown(place.join(there)),
                    theme.name
                );
            }
            there.clone()
        }
        (Some(there), None) => there.clone(),
        (None, Some(theme)) => {
            install(&place, theme, fetch).with_context(|| {
                format!(
                    "can't get the theme {}, and nothing has changed (hint: by hand, put the \
                     files of {} into {})",
                    theme.name,
                    theme.page(),
                    shown(place.join(theme.name))
                )
            })?;
            theme.name.to_owned()
        }
        (None, None) => bail!("{}", unknown(wanted, themes, &own)),
    };
    let lacks = works(root, &name)
        .with_context(|| {
            format!("the site doesn't work with the theme {name}, so it keeps {before}")
        })
        .and_then(|lacks| check_stopped(fetch).map(|()| lacks))
        .inspect_err(|_| {
            if there.is_none() {
                // It has only been there for a moment.
                let _ = fs::remove_dir_all(place.join(&name));
            }
        })?;
    if name != before {
        setting::set(root, &name).with_context(|| {
            format!(
                "the theme is in {}, but the settings are as before. Change the setting by hand \
                 to `theme: {name}`",
                shown(place.join(&name))
            )
        })?;
    }
    let can_go_back = named(themes, &before)
        .is_none_or(|theme| difference(&place.join(&before), theme).is_none());
    Ok(Changed {
        theme: named(themes, &name),
        name,
        before,
        can_go_back,
        lacks,
    })
}

/// The one with this name. Capitals don't matter.
fn named<'a>(themes: &'a [Theme], name: &str) -> Option<&'a Theme> {
    let mut themes = themes.iter();
    themes.find(|theme| theme.name.eq_ignore_ascii_case(name))
}

/// Whether this is the name of one folder, on each system.
fn is_plain(name: &str) -> bool {
    !name.starts_with('.') && !name.trim().is_empty() && windows::is_plain_name(name)
}

/// The themes that the site has. `place` is its folder `themes`.
pub fn folders(place: &Path) -> Vec<String> {
    let entries = fs::read_dir(place).into_iter().flatten().flatten();
    let entries = entries.filter(|entry| entry.path().is_dir());
    let names = entries.filter_map(|entry| entry.file_name().into_string().ok());
    let mut names: Vec<String> = names.filter(|name| is_plain(name)).collect();
    names.sort_unstable();
    names
}

/// For a name that nothing has. It never picks one.
fn unknown(wanted: &str, themes: &[Theme], own: &[String]) -> String {
    let small = |name: &str| -> String {
        let name = name.to_lowercase();
        name.chars().filter(|c| c.is_alphanumeric()).collect()
    };
    let names = themes.iter().map(|theme| theme.name);
    let start: String = small(wanted).chars().take(4).collect();
    let is_near = |name: &&str| {
        let (name, wanted) = (small(name), small(wanted));
        !start.is_empty() && (name.contains(&start) || name.len() > 2 && wanted.contains(&name))
    };
    let near = names.chain(own.iter().map(String::as_str)).filter(is_near);
    let near: Vec<String> = near.map(str::to_owned).collect();
    let near = match near.is_empty() {
        true => String::new(),
        false => format!(" Near it are: {}.", listed(&near)),
    };
    format!("there is no theme \"{wanted}\".{near} (hint: `alola theme` lists them all)")
}

/// Puts a theme into `place`, as a whole or not at all.
pub fn install(place: &Path, theme: &Theme, fetch: &dyn Fetch) -> Result<()> {
    let private =
        Private::inside(place).with_context(|| format!("cannot write {}", shown(place)))?;
    let (got, whole) = (private.path().join("got"), private.path().join("theme"));
    fs::create_dir(&got)?;
    fs::create_dir(&whole)?;
    let files = theme.files.iter().map(|file| Wanted {
        url: theme.url(file),
        most: file.size,
    });
    if let Err(error) = fetch.get(&files.collect::<Vec<_>>(), &got) {
        check_stopped(fetch)?;
        let error = format!("{error:#}");
        let hint = match error.contains("(404)") {
            true => {
                " (hint: it may have moved. A newer Alola may know where to, or take another theme)"
            }
            false => "",
        };
        bail!("the theme {} couldn't be got: {error}{hint}", theme.name);
    }
    for (at, file) in theme.files.iter().enumerate() {
        let from = got.join(at.to_string());
        if !is_same(&from, file) {
            bail!("{} isn't the file that was tried with Alola", file.path);
        }
        let to = whole.join(file.path);
        fs::create_dir_all(to.parent().unwrap_or(&whole))?;
        fs::rename(&from, &to).with_context(|| format!("cannot write {}", file.path))?;
    }
    check_stopped(fetch)?;
    let to = place.join(theme.name);
    // A rename could take the place of an empty folder.
    if to.symlink_metadata().is_ok() {
        bail!("{} is there already", shown(&to));
    }
    fs::rename(&whole, &to).with_context(|| format!("cannot write {}", shown(&to)))
}

fn is_same(path: &Path, file: &ThemeFile) -> bool {
    let is_file = path
        .symlink_metadata()
        .is_ok_and(|about| about.is_file() && about.len() == file.size);
    is_file
        && File::open(path)
            .and_then(|mut open| sha256(&mut open))
            .is_ok_and(|hash| hash == file.sha256)
}

/// The first thing in which a folder isn't the theme of the list.
fn difference(folder: &Path, theme: &Theme) -> Option<String> {
    let changed = theme
        .files
        .iter()
        .find(|file| !is_same(&folder.join(file.path), file));
    if let Some(file) = changed {
        return Some(format!("{} is missing or changed", file.path));
    }
    let mut folders = vec![folder.to_owned()];
    while let Some(next) = folders.pop() {
        for entry in fs::read_dir(&next).into_iter().flatten().flatten() {
            let path = entry.path();
            let name = shown(path.strip_prefix(folder).unwrap_or(&path));
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                folders.push(path);
            } else if !is_of_the_desktop(&entry.file_name())
                && !theme.files.iter().any(|file| file.path == name)
            {
                return Some(format!("{name} isn't a part of it"));
            }
        }
    }
    None
}

/// Files that macOS and Windows put into any folder that somebody looks at.
fn is_of_the_desktop(name: &OsStr) -> bool {
    [".DS_Store", "Thumbs.db", "desktop.ini"]
        .iter()
        .any(|other| name == *other)
}

/// Tries the theme in memory. Returns what pages lack with it.
fn works(root: &Path, name: &str) -> Result<Vec<String>> {
    let site = Site::load_with_theme(root, name)?;
    if !site.has_index() {
        bail!("the theme has no index.twig");
    }
    let front = site.handle(&PageRequest {
        path: "/".into(),
        host: "localhost".into(),
        ..PageRequest::default()
    });
    match front.error {
        Some(error) => bail!("the front page can't be shown: {error}"),
        None => Ok(site.lacked_templates().into_keys().collect()),
    }
}
