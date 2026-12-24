//! The sites that are open, and the folders to find one in.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::{fs, io};

use alola::config::Config;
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
    pages: Mutex<()>,
    settings: Mutex<()>,
    pub publishing: Mutex<Publishing>,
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
    pub fn open(state: &State, folder: &str) -> Result<Open, Trouble> {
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
            id,
            pages: Mutex::default(),
            settings: Mutex::default(),
            publishing: Mutex::default(),
            root: root.clone(),
        };
        crate::pages::Content::of(&open)?;
        state.add_recent(name)?;
        Ok(open)
    }

    /// Makes a new blog in a folder, which has to be new or empty, and opens it.
    pub fn make(state: &State, folder: &str, title: &str) -> Result<Open, Trouble> {
        let path = absolute(folder)?;
        alola::starter::make(&path)?;
        let open = Open::open(state, folder)?;
        if !title.trim().is_empty() {
            crate::settings::set_title(&open, title.trim())?;
        }
        Ok(open)
    }

    pub fn to_json(&self) -> Value {
        let title = Config::load(&self.root).map(|(config, _)| config.site_title);
        // A site that can't be shown can still be written in.
        let problem = Site::load_with(&self.root, &Instead::default()).err();
        json!({
            "id": self.id,
            "folder": alola::shown_path(&self.root),
            "title": title.unwrap_or_default(),
            "problem": problem.map(|e| Trouble::from(e).to_json()),
        })
    }
}

fn absolute(folder: &str) -> Result<PathBuf, Trouble> {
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
        json!({ "name": name, "path": place.to_str(), "is_site": is_site })
    });
    Ok(json!({
        "path": path.to_str(),
        "parent": path.parent().and_then(Path::to_str),
        "is_site": is_site(&path),
        "folders": folders.collect::<Vec<_>>(),
        "drives": drives(&path),
    }))
}

/// On Windows, what there is above `C:\`.
fn drives(path: &Path) -> Vec<String> {
    if !cfg!(windows) || path.parent().is_some() {
        return Vec::new();
    }
    let all = ('A'..='Z').map(|letter| format!("{letter}:\\"));
    all.filter(|drive| Path::new(drive).is_dir()).collect()
}
