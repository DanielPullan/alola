//! The app's own folder: recent sites, texts that aren't saved, the bin, and what was
//! published. Nothing of it is in the folder of a site.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};
use std::{fs, io};

use serde_json::{Map, Value, json};

use crate::NAME;
use crate::files::{self, hash, private_folder, write_private};
use crate::trouble::Trouble;

/// Names another folder, for tests.
pub const FOLDER: &str = "ALOLA_ADMIN_STATE";

/// How many recent sites are kept.
const RECENT: usize = 12;

const RECENT_FILE: &str = "recent.json";

/// What the person chose for the app itself.
const APP_FILE: &str = "app.json";

/// Beside a page in the bin: what wasn't saved of it.
const UNSAVED: &str = "unsaved.json";

#[derive(Debug, Clone)]
pub struct State {
    folder: PathBuf,
}

fn usual_folder() -> Option<PathBuf> {
    let given = |name: &str| {
        let folder = std::env::var_os(name).map(PathBuf::from);
        folder.filter(|folder| folder.is_absolute())
    };
    if let Some(folder) = given(FOLDER) {
        return Some(folder);
    }
    if cfg!(windows) {
        return Some(given("LOCALAPPDATA")?.join(NAME));
    }
    let home = std::env::home_dir().filter(|home| home.is_absolute())?;
    if cfg!(target_os = "macos") {
        return Some(home.join("Library/Application Support").join(NAME));
    }
    let state = given("XDG_STATE_HOME").unwrap_or_else(|| home.join(".local/state"));
    Some(state.join("alola-admin"))
}

pub fn now() -> u64 {
    seconds(SystemTime::now())
}

pub fn seconds(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.as_secs())
}

fn read_json(path: &Path) -> Option<Value> {
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

fn write_json(path: &Path, value: &Value) -> Result<(), Trouble> {
    let write = || -> io::Result<()> {
        private_folder(path.parent().unwrap_or(path))?;
        write_private(path, value.to_string().as_bytes())
    };
    write().map_err(|e| Trouble::io("write", path, &e))
}

impl State {
    pub fn usual() -> Result<State, Trouble> {
        let folder = usual_folder().ok_or_else(|| {
            let error = "There is no place for what the app has to keep.";
            Trouble::new(500, error, "Set HOME to your own folder.")
        })?;
        State::at(folder)
    }

    pub fn at(folder: PathBuf) -> Result<State, Trouble> {
        private_folder(&folder).map_err(|e| Trouble::io("write", &folder, &e))?;
        Ok(State { folder })
    }

    /// The last sites, the newest first, each with its folder and title. The titles are
    /// from then, as a look into each folder could make the system ask for each.
    pub fn recent(&self) -> Vec<Value> {
        let all = read_json(&self.folder.join(RECENT_FILE)).unwrap_or_default();
        let all = all.as_array().into_iter().flatten();
        all.filter(|site| site["folder"].is_string())
            .cloned()
            .collect()
    }

    pub fn add_recent(&self, folder: &str, title: &str) -> Result<(), Trouble> {
        let mut all = self.recent();
        all.retain(|other| other["folder"] != folder);
        all.insert(0, json!({ "folder": folder, "title": title }));
        all.truncate(RECENT);
        write_json(&self.folder.join(RECENT_FILE), &json!(all))
    }

    /// `light`, `dark`, or empty for what the system has.
    pub fn mode(&self) -> String {
        self.app()["mode"].as_str().unwrap_or_default().to_owned()
    }

    /// Whether to look for new versions. It does unless the person has said no.
    pub fn looks(&self) -> bool {
        self.app()["looks"].as_bool().unwrap_or(true)
    }

    /// What there is about the app itself.
    pub fn app(&self) -> Value {
        read_json(&self.folder.join(APP_FILE)).unwrap_or_default()
    }

    /// Changes one of these.
    pub fn set_app(&self, name: &str, value: impl Into<Value>) -> Result<(), Trouble> {
        static ONE: Mutex<()> = Mutex::new(());
        let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
        let mut all = match self.app() {
            Value::Object(all) => all,
            _ => Map::new(),
        };
        all.insert(name.to_owned(), value.into());
        write_json(&self.folder.join(APP_FILE), &all.into())
    }

    /// What an older version leaves for the one that takes its place. See `updating`.
    pub fn taking_over(&self) -> PathBuf {
        self.folder.join("taking-over.json")
    }

    /// Says where the program that is running can be found. See `running`.
    pub fn running(&self) -> PathBuf {
        self.folder.join("running.json")
    }

    /// Themes that were only tried, so that they needn't go into a site for it.
    pub fn themes(&self) -> Result<PathBuf, Trouble> {
        let folder = self.folder.join("themes");
        private_folder(&folder).map_err(|e| Trouble::io("write", &folder, &e))?;
        Ok(folder)
    }

    /// What belongs to the site in this folder.
    pub fn of_site(&self, id: &str) -> SiteState {
        SiteState {
            folder: self.folder.join("sites").join(id),
        }
    }
}

/// The name of a site for the app, from the real place of its folder.
pub fn site_id(root: &str) -> String {
    hash(root.as_bytes())[..32].to_owned()
}

#[derive(Debug, Clone)]
pub struct SiteState {
    folder: PathBuf,
}

/// A text that isn't saved.
#[derive(Debug, Clone, PartialEq)]
pub struct Safety {
    pub text: String,
    /// The hash of the file that it began with.
    pub seen: Option<String>,
    pub time: u64,
    /// The window that wrote it, as two can have the same page.
    pub by: Option<String>,
}

impl Safety {
    fn read(value: &Value) -> Option<Safety> {
        let maybe = |name: &str| value[name].as_str().map(str::to_owned);
        Some(Safety {
            text: maybe("text")?,
            seen: maybe("seen"),
            time: value["time"].as_u64().unwrap_or(0),
            by: maybe("by"),
        })
    }

    fn to_json(&self, file: &str) -> Value {
        json!({
            "file": file, "text": self.text, "seen": self.seen, "time": self.time, "by": self.by,
        })
    }

    fn is_from(&self, window: Option<&str>) -> bool {
        window.is_some() && self.by.as_deref() == window
    }
}

/// Whether two texts are the same, apart from their line ends.
pub fn is_same(one: &str, other: &str) -> bool {
    let plain = |text: &str| text.replace("\r\n", "\n").replace('\r', "\n");
    one == other || plain(one) == plain(other)
}

/// Something in the bin.
#[derive(Debug, Clone, PartialEq)]
pub struct Binned {
    pub id: String,
    /// Where it came from, below `content/`.
    pub file: String,
    pub title: String,
    pub time: u64,
    /// It never was a file, but a text that the person didn't choose.
    pub is_text: bool,
}

impl SiteState {
    /// A file of the publishing or another part. `name` is a plain name.
    pub fn read(&self, name: &str) -> Option<Value> {
        read_json(&self.folder.join(name))
    }

    pub fn write(&self, name: &str, value: &Value) -> Result<(), Trouble> {
        write_json(&self.folder.join(name), value)
    }

    /// The folder with the texts that aren't saved.
    pub fn unsaved(&self) -> PathBuf {
        self.folder.join("unsaved")
    }

    fn safety_file(&self, file: &str) -> PathBuf {
        self.unsaved()
            .join(format!("{}.json", hash(file.as_bytes())))
    }

    pub fn safety(&self, file: &str) -> Option<Safety> {
        Safety::read(&read_json(&self.safety_file(file))?)
    }

    /// Keeps a text that isn't saved. `window` is the one that has it. What another window
    /// has kept goes into the bin first.
    pub fn keep_safety(
        &self,
        file: &str,
        text: &str,
        seen: Option<&str>,
        window: Option<&str>,
    ) -> Result<(), Trouble> {
        let new = Safety {
            text: text.to_owned(),
            seen: seen.map(str::to_owned),
            time: now(),
            by: window.map(str::to_owned),
        };
        self.put_safety(file, &new)
    }

    /// The same for one that comes from another place.
    pub fn put_safety(&self, file: &str, new: &Safety) -> Result<(), Trouble> {
        if let Some(old) = self.safety(file)
            && !is_same(&old.text, &new.text)
            && !old.is_from(new.by.as_deref())
        {
            self.keep(file, &old.text)?;
        }
        write_json(&self.safety_file(file), &new.to_json(file))
    }

    /// For a page whose file has the text `saved` now. A copy with another text goes into the
    /// bin, unless it is an older one of the same window.
    pub fn drop_safety(
        &self,
        file: &str,
        saved: &str,
        window: Option<&str>,
    ) -> Result<(), Trouble> {
        if let Some(old) = self.safety(file)
            && !is_same(&old.text, saved)
            && !old.is_from(window)
        {
            self.keep(file, &old.text)?;
        }
        self.remove_safety(file)
    }

    /// For one that is safe in another place.
    pub fn remove_safety(&self, file: &str) -> Result<(), Trouble> {
        let path = self.safety_file(file);
        match fs::remove_file(&path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => {
                Err(Trouble::io("put aside", &path, &e))
            }
            _ => Ok(()),
        }
    }

    /// For a page that has another name now.
    pub fn move_safety(&self, from: &str, to: &str) -> Result<(), Trouble> {
        let Some(safety) = self.safety(from) else {
            return Ok(());
        };
        self.put_safety(to, &safety)?;
        self.remove_safety(from)
    }

    /// All of them, each with the file that it is for.
    pub fn all_unsaved(&self) -> Vec<(String, Safety)> {
        let entries = fs::read_dir(self.unsaved()).into_iter().flatten().flatten();
        let all = entries.filter_map(|entry| {
            let value = read_json(&entry.path())?;
            let file = value["file"].as_str()?.to_owned();
            // Not one that is still being written.
            (self.safety_file(&file) == entry.path()).then_some(())?;
            Some((file, Safety::read(&value)?))
        });
        all.collect()
    }

    /// Puts what a file of the app that was never finished holds into the bin, if it is
    /// nowhere else.
    pub fn rescue_safety(&self, path: &Path) -> Result<(), Trouble> {
        let value = read_json(path).unwrap_or_default();
        match (value["file"].as_str(), Safety::read(&value)) {
            (Some(file), Some(safety)) if !self.has_text(&safety.text) => {
                self.keep(file, &safety.text).map(|_| ())
            }
            _ => Ok(()),
        }
    }

    /// Whether a text is in the bin, or one of those that aren't saved.
    pub fn has_text(&self, text: &str) -> bool {
        let is_it = |bytes: Vec<u8>| is_same(&String::from_utf8_lossy(&bytes), text);
        let mut unsaved = self.all_unsaved().into_iter();
        let mut thrown = self.thrown().into_iter();
        unsaved.any(|(_, safety)| is_same(&safety.text, text))
            || thrown.any(|old| fs::read(self.bin().join(old.id).join("page")).is_ok_and(is_it))
    }

    /// Where pictures go as they were before they were cleaned.
    pub fn originals(&self) -> PathBuf {
        self.folder.join("originals")
    }

    /// For the lists of what was published, and the site while it is made.
    pub fn publish(&self) -> PathBuf {
        self.folder.join("publish")
    }

    /// The texts of the pages that readers have, each named by its hash.
    pub fn texts(&self) -> PathBuf {
        self.folder.join("published")
    }

    /// Where things are until the person takes them back.
    pub fn bin(&self) -> PathBuf {
        self.folder.join("bin")
    }

    /// Makes a place in the bin with what is known of it.
    fn new_in_bin(
        &self,
        file: &str,
        title: &str,
        is_text: bool,
    ) -> Result<(Binned, PathBuf), Trouble> {
        let bin = self.bin();
        let trouble = |e: io::Error| Trouble::io("use the bin", &bin, &e);
        private_folder(&bin).map_err(trouble)?;
        let time = now();
        let mut number = 0;
        let (id, folder) = loop {
            let id = format!("{time}-{number}");
            let folder = bin.join(&id);
            match fs::create_dir(&folder) {
                Ok(()) => break (id, folder),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => number += 1,
                Err(e) => return Err(trouble(e)),
            }
        };
        // First where it came from, so that nothing is in there that nobody can place.
        let about = json!({ "file": file, "title": title, "time": time, "text": is_text });
        write_json(&folder.join("about.json"), &about)?;
        let binned = Binned {
            id,
            file: file.to_owned(),
            title: title.to_owned(),
            time,
            is_text,
        };
        Ok((binned, folder))
    }

    /// Moves a file into the bin, with what wasn't saved of it.
    pub fn throw(
        &self,
        path: &Path,
        file: &str,
        title: &str,
        unsaved: Option<&Safety>,
    ) -> Result<Binned, Trouble> {
        let (binned, folder) = self.new_in_bin(file, title, false)?;
        if let Some(unsaved) = unsaved {
            write_json(&folder.join(UNSAVED), &unsaved.to_json(file)).inspect_err(|_| {
                let _ = fs::remove_dir_all(&folder);
            })?;
        }
        if let Err(e) = files::move_away(path, &folder.join("page")) {
            if path.exists() {
                let _ = fs::remove_dir_all(&folder);
            }
            return Err(Trouble::io("put into the bin", path, &e));
        }
        Ok(binned)
    }

    /// Puts a text into the bin that is in no file. One that is in there already for this
    /// file isn't put there twice.
    pub fn keep(&self, file: &str, text: &str) -> Result<Binned, Trouble> {
        let title = &crate::headers::fields(text).title;
        let mut same = self.thrown().into_iter().filter(|old| old.file == file);
        let is_it = |old: &Binned| {
            fs::read(self.bin().join(&old.id).join("page")).is_ok_and(|old| old == text.as_bytes())
        };
        if let Some(old) = same.find(is_it) {
            return Ok(old);
        }
        let (binned, folder) = self.new_in_bin(file, title, true)?;
        let path = folder.join("page");
        write_private(&path, text.as_bytes()).map_err(|e| {
            let _ = fs::remove_dir_all(&folder);
            Trouble::io("put into the bin", &path, &e)
        })?;
        Ok(binned)
    }

    fn binned(&self, id: &str) -> Option<Binned> {
        if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit() || b == b'-') {
            return None;
        }
        let folder = self.bin().join(id);
        let about = read_json(&folder.join("about.json"))?;
        folder.join("page").is_file().then_some(())?;
        Some(Binned {
            id: id.to_owned(),
            file: about["file"].as_str()?.to_owned(),
            title: about["title"].as_str().unwrap_or("").to_owned(),
            time: about["time"].as_u64().unwrap_or(0),
            is_text: about["text"] == true,
        })
    }

    /// The newest first.
    pub fn thrown(&self) -> Vec<Binned> {
        let entries = fs::read_dir(self.bin()).into_iter().flatten().flatten();
        let names = entries.filter_map(|entry| entry.file_name().into_string().ok());
        let mut all: Vec<Binned> = names.filter_map(|id| self.binned(&id)).collect();
        all.sort_by(|a, b| (b.time, &b.id).cmp(&(a.time, &a.id)));
        all
    }

    /// Something in the bin, with the place of its file.
    pub fn find_thrown(&self, id: &str) -> Option<(Binned, PathBuf)> {
        Some((self.binned(id)?, self.bin().join(id).join("page")))
    }

    /// What wasn't saved of something in the bin.
    pub fn unsaved_of(&self, id: &str) -> Option<Safety> {
        self.binned(id)?;
        Safety::read(&read_json(&self.bin().join(id).join(UNSAVED))?)
    }

    /// For what is back in its place.
    pub fn forget_thrown(&self, id: &str) {
        if self.binned(id).is_some() {
            let _ = fs::remove_dir_all(self.bin().join(id));
        }
    }
}
