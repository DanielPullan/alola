//! The sites that are open, and the folders to find one in.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::{fs, io};

use alola::config::Config;
use alola::content::Page;
use alola::site::{Instead, Site};
use alola::{is_odd_here, real_path};
use serde_json::{Value, json};

use crate::publishing::Publishing;
use crate::state::{SiteState, State, site_id};
use crate::trouble::Trouble;

/// A site that the person has opened.
#[derive(Debug)]
pub struct Open {
    pub id: String,
    /// Its real place.
    pub root: PathBuf,
    pub state: SiteState,
    /// The app's own folder for themes that are only tried.
    pub themes: PathBuf,
    pages: Mutex<()>,
    settings: Mutex<()>,
    pub publishing: Publishing,
}

impl Open {
    /// Held while something in `content/` changes, so that nothing comes between the look
    /// at a file and the change.
    pub fn changes_pages(&self) -> MutexGuard<'_, ()> {
        self.pages.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The same for the settings and the theme. Always taken first if both are.
    pub fn changes_settings(&self) -> MutexGuard<'_, ()> {
        self.settings.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Opens the site in a folder and remembers it.
    pub fn at(state: &State, folder: &str) -> Result<Open, Trouble> {
        let path = absolute(folder)?;
        let cannot = |e: io::Error| Trouble::io("open", &path, &e);
        let root = real_path(&path).map_err(cannot)?;
        if !root.is_dir() {
            let error = format!("{folder} isn't a folder.");
            return Err(Trouble::new(
                422,
                error,
                "Choose the folder that has the site.",
            ));
        }
        if is_site(&root) != Some(true) {
            let error = format!("There is no site in {folder}.");
            let hint = "The folder of a site has the folders content and themes. You can also \
                        make a new blog.";
            return Err(Trouble::new(422, error, hint));
        }
        let name = root.to_str().ok_or_else(|| {
            let error = "The name of this folder has letters that can't be read.";
            Trouble::new(422, error, "Rename the folder, and those above it.")
        })?;
        let id = site_id(name);
        let open = Open {
            state: state.of_site(&id),
            themes: state.themes()?,
            id,
            pages: Mutex::default(),
            settings: Mutex::default(),
            publishing: Publishing::default(),
            root: root.clone(),
        };
        let content = crate::pages::Content::of(&open)?;
        crate::leftovers::clear(&open, &content);
        state.add_recent(&alola::shown_path(&root), &content.config.site_title)?;
        Ok(open)
    }

    /// Makes a new blog in a folder, which has to be new or empty, and opens it.
    pub fn make(state: &State, folder: &str, title: &str) -> Result<Open, Trouble> {
        let path = absolute(folder)?;
        alola::starter::make(&path)?;
        let open = Open::at(state, folder)?;
        if !title.trim().is_empty() {
            crate::settings::set_title(&open, title.trim())?;
            state.add_recent(&alola::shown_path(&open.root), title.trim())?;
        }
        Ok(open)
    }

    pub fn to_json(&self) -> Value {
        let config = Config::load(&self.root).map(|(config, _)| config).ok();
        let config = config.as_ref();
        // A site that can't be shown can still be written in.
        let problem = Site::load_with(&self.root, &Instead::default()).err();
        json!({
            "id": self.id,
            "folder": alola::shown_path(&self.root),
            "title": config.map(|config| &config.site_title),
            "address": config.and_then(|config| config.raw["base_url"].as_str()),
            "theme": config.map(|config| &config.theme),
            "problem": problem.map(|e| Trouble::from(e).to_json()),
        })
    }
}

/// How many remarks about a site are shown before it is opened.
const REMARKS: usize = 8;

/// What is in a site, for a look before it is opened.
fn about(root: &Path) -> Value {
    let (title, theme) = match Config::load(root) {
        Ok((config, _)) => (config.site_title, config.theme),
        Err(_) => Default::default(),
    };
    let mut all = json!({
        "title": title, "theme": theme, "theme_title": crate::themes::title(&theme),
    });
    let top = format!("{}/", alola::shown_path(root));
    let plain = |text: &str| text.replace(&top, "");
    let remarks: Vec<String> = match Site::load(root) {
        Ok(site) => {
            let is_post =
                |page: &&Page| page.time.is_some() && !page.id.ends_with("index") && !page.hidden;
            let posts = site.pages.iter().filter(is_post).count();
            let shown = site.pages.iter().filter(|page| !page.hidden).count();
            all["posts"] = posts.into();
            all["pages"] = (shown - posts).into();
            site.warnings.iter().map(|text| plain(text)).collect()
        }
        Err(e) => {
            let trouble = Trouble::from(e);
            vec![plain(format!("{} {}", trouble.error, trouble.hint).trim())]
        }
    };
    all["warnings"] = remarks.into_iter().take(REMARKS).collect();
    all
}

pub fn absolute(folder: &str) -> Result<PathBuf, Trouble> {
    let path = PathBuf::from(folder);
    match path.is_absolute() && !folder.contains('\0') {
        true => Ok(path),
        false => Err(Trouble::new(
            422,
            "This isn't the whole path of a folder.",
            "Choose a folder from the list.",
        )),
    }
}

/// Whether the folder has a site. `None` if nobody may look.
fn is_site(folder: &Path) -> Option<bool> {
    let has = |name: &str| folder.join(name).is_dir();
    Some((has("content") || has("content-sample")) && has("themes"))
}

/// Folders of the person for which macOS asks before a program looks into them. A list of
/// the home folder mustn't make it ask about each.
const ASKED: [&str; 7] = [
    "Desktop",
    "Documents",
    "Downloads",
    "Library",
    "Movies",
    "Music",
    "Pictures",
];

/// The folders in one, to choose from. Without a name, those in the home folder.
pub fn folders(inside: &str) -> Result<Value, Trouble> {
    let home = std::env::home_dir().filter(|home| home.is_absolute());
    let path = match inside {
        "" => home
            .clone()
            .ok_or_else(|| Trouble::new(500, "The home folder can't be found.", ""))?,
        inside => absolute(inside)?,
    };
    let cannot = |e: io::Error| Trouble::io("look into", &path, &e);
    let path = real_path(&path).map_err(cannot)?;
    let is_home = home.and_then(|home| real_path(&home).ok()) == Some(path.clone());
    let mut found = Vec::new();
    for entry in fs::read_dir(&path).map_err(cannot)?.flatten() {
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        let may_look = !(cfg!(target_os = "macos") && is_home && ASKED.contains(&&*name));
        // A link to a folder is one too, but looking where it leads is looking into it.
        let is_folder = entry
            .file_type()
            .is_ok_and(|kind| kind.is_dir() || kind.is_symlink() && entry.path().is_dir());
        if name.starts_with('.') || is_odd_here(&name) || !is_folder {
            continue;
        }
        let place = entry.path();
        let is_site = if may_look { is_site(&place) } else { None };
        found.push((name.to_lowercase(), name, place, is_site));
    }
    found.sort();
    let folders = found.into_iter().map(|(_, name, place, is_site)| {
        json!({ "name": name, "folder": place.to_str(), "site": is_site == Some(true) })
    });
    let drives = drives(&path).into_iter();
    let drives = drives.map(|drive| json!({ "name": drive, "folder": drive, "site": false }));
    Ok(json!({
        "folder": path.to_str(),
        "parent": path.parent().and_then(Path::to_str),
        "site": (is_site(&path) == Some(true)).then(|| about(&path)),
        "folders": folders.chain(drives).collect::<Vec<_>>(),
    }))
}

/// On Windows, what else there is beside `C:\`, as nothing is above it.
fn drives(path: &Path) -> Vec<String> {
    if !cfg!(windows) || path.parent().is_some() {
        return Vec::new();
    }
    let all = ('A'..='Z').map(|letter| format!("{letter}:\\"));
    all.filter(|drive| Path::new(drive) != path && Path::new(drive).is_dir())
        .collect()
}

/// The home folder, and the one that a new blog goes into.
pub fn usual_folders() -> (Option<String>, Option<String>) {
    let home = std::env::home_dir().filter(|home| home.is_absolute());
    let home = home.and_then(|home| real_path(&home).ok());
    let documents = home.as_ref().map(|home| home.join("Documents"));
    let new_in = documents.filter(|place| place.is_dir()).or(home.clone());
    let text = |place: Option<PathBuf>| place?.to_str().map(str::to_owned);
    (text(home), text(new_in))
}
