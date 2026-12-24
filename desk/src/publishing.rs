//! Publishing, from the settings to the end of a run: makes the site where that is
//! needed, and lets one thing happen at a time. How it gets there is up to `publish`.

use std::collections::BTreeSet;
use std::fs::{self, File, TryLockError};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, MutexGuard, PoisonError};

use serde_json::{Map, Value, json};

use crate::files::private_folder;
use crate::pages::sources;
use crate::publish::{
    BY_HAND, CHANGED_SERVER, Hand, NEW_SERVER, OLD_PLAN, Plan, Progress, Publisher, Sources, Way,
    add_pages_file,
};
use crate::sites::Open;
use crate::trouble::{Trouble, odd_request};

const SETTINGS: &str = "publish.json";

/// The names of the folders with a site that was made.
const MADE: &str = "made-";

/// What is going on for one site.
#[derive(Default)]
pub struct Publishing {
    is_busy: bool,
    plan: Option<Ready>,
    /// What the page of the app gets to see.
    progress: Map<String, Value>,
}

impl std::fmt::Debug for Publishing {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let mut all = f.debug_struct("Publishing");
        all.field("is_busy", &self.is_busy).finish_non_exhaustive()
    }
}

/// A plan that the person has seen, with all that it needs.
struct Ready {
    publisher: Publisher,
    plan: Plan,
    /// Stays as long as the plan does.
    _made: Option<Made>,
}

/// A folder with the finished site. It is gone when this is dropped, or, if the program
/// ended before that, when the next one is made.
struct Made {
    folder: PathBuf,
    lock: Option<File>,
}

fn lock_of(folder: &Path) -> PathBuf {
    folder.with_extension("lock")
}

impl Made {
    fn new(own: &Path) -> Result<Made, Trouble> {
        static NUMBER: AtomicUsize = AtomicUsize::new(0);
        let cannot = |e: std::io::Error| Trouble::io("use", own, &e);
        private_folder(own).map_err(cannot)?;
        remove_old(own);
        loop {
            let number = NUMBER.fetch_add(1, Ordering::Relaxed);
            let folder = own.join(format!("{MADE}{}-{number}", std::process::id()));
            let lock = match File::create_new(lock_of(&folder)) {
                Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
                lock => lock.map_err(cannot)?,
            };
            lock.lock().map_err(cannot)?;
            let lock = Some(lock);
            // First the lock, so that nobody takes the folder for an old one.
            let made = Made { folder, lock };
            private_folder(&made.folder).map_err(cannot)?;
            return Ok(made);
        }
    }
}

impl Drop for Made {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
        // Windows can't remove a file that is open.
        if let Some(lock) = self.lock.take() {
            let _ = lock.unlock();
        }
        let _ = fs::remove_file(lock_of(&self.folder));
    }
}

/// Removes what a program left that ended too early. One that still runs has the lock.
fn remove_old(own: &Path) {
    for entry in fs::read_dir(own).into_iter().flatten().flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let is_lock = path.extension().is_some_and(|ending| ending == "lock");
        if !is_lock || !name.to_string_lossy().starts_with(MADE) {
            continue;
        }
        let Ok(lock) = File::open(&path) else {
            continue;
        };
        if let Err(TryLockError::WouldBlock) = lock.try_lock() {
            continue;
        }
        let folder = path.with_extension("");
        drop(Made {
            folder,
            lock: Some(lock),
        });
    }
}

/// The settings for publishing, which are the app's own.
fn settings(site: &Open) -> Value {
    site.state.read(SETTINGS).unwrap_or_default()
}

fn publisher(site: &Open) -> Result<Publisher, Trouble> {
    let way = Way::from_json(&settings(site))?;
    Ok(Publisher::new(way, &site.root, &site.state.publish())?)
}

/// The pages of the last run, each with the hash of its file.
pub fn published(site: &Open) -> Sources {
    publisher(site).map_or_else(|_| Sources::new(), |publisher| publisher.last().sources)
}

/// What stays busy until this is dropped, however the work ends.
struct Busy {
    site: Arc<Open>,
}

fn state(site: &Open) -> MutexGuard<'_, Publishing> {
    let state = site.publishing.lock();
    state.unwrap_or_else(PoisonError::into_inner)
}

impl Busy {
    fn new(site: &Arc<Open>, step: &str) -> Result<Busy, Trouble> {
        let mut now = state(site);
        if now.is_busy {
            let error = "The app is busy with publishing this site.";
            let trouble = Trouble::new(409, error, "Wait until that is over.");
            return Err(trouble.with("code", "busy"));
        }
        now.is_busy = true;
        now.progress = Map::from_iter([("step".to_owned(), step.into())]);
        Ok(Busy { site: site.clone() })
    }

    fn step(&self, step: &str) {
        state(&self.site)
            .progress
            .insert("step".into(), step.into());
    }
}

impl Drop for Busy {
    fn drop(&mut self) {
        let mut now = state(&self.site);
        now.is_busy = false;
        if std::thread::panicking() {
            let error = "Something went wrong in the app itself.";
            let trouble = Trouble::new(500, error, "Look at the changes again, then publish.");
            now.progress.insert("trouble".into(), trouble.to_json());
        }
    }
}

pub fn get(site: &Open) -> Result<Value, Trouble> {
    let settings = settings(site);
    let chosen = Way::from_json(&settings);
    // What was put in can be wrong by now, but it is still what the person has to see.
    let problem = match (&chosen, settings["way"].is_string()) {
        (Err(trouble), true) => Some(Trouble::from(trouble.clone()).to_json()),
        _ => None,
    };
    let when = publisher(site)
        .ok()
        .and_then(|publisher| publisher.last().when);
    Ok(json!({
        "settings": chosen.map(|way| way.to_json()).ok(),
        "address": settings["address"],
        "last": when,
        "problem": problem,
    }))
}

/// An address for the finished site, such as `https://example.com/blog/`.
fn address(value: &Value) -> Result<Option<String>, Trouble> {
    let text = match value {
        Value::Null => return Ok(None),
        Value::String(text) => text.trim(),
        _ => return Err(odd_request("address has to be text")),
    };
    if text.is_empty() {
        return Ok(None);
    }
    let rest = ["https://", "http://"]
        .iter()
        .find_map(|start| text.strip_prefix(start));
    let is_right = rest.is_some_and(|rest| {
        !rest.is_empty() && !rest.starts_with('/') && !rest.contains(['?', '#', '@', '"', '<', '>'])
    });
    match is_right && !text.contains(|c: char| c.is_whitespace() || c.is_control()) {
        true => Ok(Some(text.to_owned())),
        false => Err(Trouble::new(
            422,
            format!("\"{text}\" isn't the address of a site."),
            "Write it like https://example.com/ or https://example.com/blog/.",
        )),
    }
}

pub fn put(site: &Arc<Open>, wanted: &Value) -> Result<Value, Trouble> {
    let _busy = Busy::new(site, "settings")?;
    let way = Way::from_json(wanted)?;
    let mut all = way.to_json();
    all["address"] = json!(address(&wanted["address"])?);
    // It says what is wrong with a folder.
    if let Way::Folder { folder } = &way
        && !folder.is_absolute()
    {
        let error = "The folder has to be given as a whole path.";
        return Err(Trouble::new(
            422,
            error,
            "Choose it from the list of folders.",
        ));
    }
    site.state.write(SETTINGS, &all)?;
    // It was for other settings.
    state(site).plan = None;
    get(site)
}

pub fn test(site: &Arc<Open>) -> Result<Value, Trouble> {
    let _busy = Busy::new(site, "testing")?;
    Ok(publisher(site)?.test()?.to_json())
}

/// Accepts the server with this fingerprint. One that has another than before could be
/// somebody else's, so that has to be said with `is_change`.
pub fn accept(site: &Arc<Open>, fingerprint: &str, is_change: bool) -> Result<Value, Trouble> {
    let _busy = Busy::new(site, "testing")?;
    let publisher = publisher(site)?;
    match publisher.test() {
        Err(trouble) if trouble.code == CHANGED_SERVER && !is_change => Err(trouble.into()),
        Err(trouble) if [CHANGED_SERVER, NEW_SERVER].contains(&trouble.code) => {
            publisher.accept(fingerprint)?;
            Ok(json!({}))
        }
        // It was accepted before, and something else is wrong.
        Err(trouble) => Err(trouble.into()),
        Ok(_) => Ok(json!({})),
    }
}

/// Puts the file for GitHub Pages into the site's repository.
pub fn pages_file(site: &Arc<Open>, daily: bool) -> Result<Value, Trouble> {
    let _busy = Busy::new(site, "settings")?;
    let place = add_pages_file(&publisher(site)?, daily)?;
    let place = place.strip_prefix(&site.root).unwrap_or(&place);
    Ok(json!({ "file": alola::shown_path(place) }))
}

/// Makes the site if need be, and says what publishing it would do.
pub fn plan(site: &Arc<Open>) -> Result<Value, Trouble> {
    let busy = Busy::new(site, "making")?;
    // The folder of the last one goes first, as it can be large.
    state(site).plan = None;
    let publisher = publisher(site)?;
    let shows_in_time = settings(site)["what"] == "site";
    let mut pages = sources(site, shows_in_time)?;
    let mut skipped = Vec::new();
    let mut notes = Vec::new();
    let made = match publisher.needs_build() {
        false => None,
        true => {
            let made = Made::new(&site.state.publish())?;
            let settings = settings(site);
            let address = settings["address"].as_str();
            let report = alola::export::build(&site.root, &made.folder, address);
            if let Some(error) = &report.error {
                return Err(Trouble::of_alola(error));
            }
            for page in &report.skipped {
                // Such a page doesn't get online, so it mustn't count as if it did.
                if let Some(file) = &page.file {
                    pages.remove(file.strip_prefix("content/").unwrap_or(file));
                }
                skipped.push(json!({
                    "what": page.what, "why": page.why, "text": page.text, "file": page.file,
                }));
            }
            let all = report.notes.iter();
            notes.extend(all.map(|note| json!({ "text": note.text, "file": note.file })));
            Some(made)
        }
    };
    busy.step("comparing");
    let mut plan = publisher.plan(made.as_ref().map(|made| &*made.folder))?;
    plan.sources = pages;
    let mut all = plan.to_json();
    all["skipped"] = skipped.into();
    all["notes"] = notes.into();
    all["nothing"] = plan.is_empty().into();
    state(site).plan = Some(Ready {
        publisher,
        plan,
        _made: made,
    });
    Ok(all)
}

/// The files that a page can be in, once the site is made.
fn made_from(file: &str) -> [String; 2] {
    let id = file.rsplit_once('.').map_or(file, |(id, _)| id);
    let folder = match id.strip_suffix("index") {
        Some(folder) if folder.is_empty() || folder.ends_with('/') => folder.to_owned(),
        _ => format!("{id}/"),
    };
    [format!("{folder}index.html"), format!("{id}.html")]
}

/// Starts to do what the plan says. `progress` tells how it goes.
pub fn go(site: &Arc<Open>, id: &str, hand: &str) -> Result<Value, Trouble> {
    let hand = match hand {
        "stop" => Hand::Stop,
        "replace" => Hand::Replace,
        "keep" => Hand::Keep,
        _ => return Err(odd_request("hand is stop, replace or keep")),
    };
    let busy = Busy::new(site, "starting")?;
    let ready = {
        let mut now = state(site);
        now.plan.take_if(|ready| ready.plan.id == id)
    };
    let mut ready = ready.ok_or_else(|| {
        let error = "These changes aren't the last ones that were looked at.";
        let hint = "Look at the changes once more, then publish.";
        Trouble::new(409, error, hint).with("code", OLD_PLAN)
    })?;
    if hand == Hand::Keep {
        // Readers go on getting what was put there by hand, and not these pages.
        let kept: BTreeSet<&String> = ready.plan.by_hand.iter().map(|file| &file.file).collect();
        let is_sent = |file: &str| !made_from(file).iter().any(|made| kept.contains(made));
        ready.plan.sources.retain(|file, _| is_sent(file));
    }
    let run = move || {
        let mut step = |progress: &Progress| {
            if let Value::Object(progress) = progress.to_json() {
                state(&busy.site).progress = progress;
            }
        };
        let done = ready.publisher.go(&ready.plan, hand, &mut step);
        let address = settings(&busy.site)["address"].clone();
        let mut now = state(&busy.site);
        match done {
            Ok(done) => {
                now.progress = Map::from_iter([
                    ("step".to_owned(), "done".into()),
                    ("result".to_owned(), done.to_json()),
                    ("address".to_owned(), address),
                ]);
            }
            Err(trouble) => {
                // Nothing was sent, and the person can still say what to do.
                if trouble.code == BY_HAND {
                    now.plan = Some(ready);
                }
                now.progress
                    .insert("trouble".into(), Trouble::from(trouble).to_json());
            }
        }
        drop(now);
        drop(busy);
    };
    let started = std::thread::Builder::new().spawn(run);
    started
        .map_err(|e| Trouble::new(500, format!("Can't start to publish: {e}"), "Try it again."))?;
    Ok(json!({}))
}

pub fn progress(site: &Open) -> Value {
    let now = state(site);
    let mut all = now.progress.clone();
    all.insert("busy".into(), now.is_busy.into());
    all.into()
}
