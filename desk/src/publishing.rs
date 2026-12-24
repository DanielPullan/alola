//! Publishing, from the settings to the end of a run: makes the site where that is
//! needed, and lets one thing happen at a time. How it gets there is up to `publish`.

use std::collections::BTreeSet;
use std::fs::{self, File, TryLockError};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};

use serde_json::{Map, Value, json};

use crate::files::private_folder;
use crate::pages::{Content, hashes, to_publish};
use crate::public_key::public_key;
use crate::publish::{
    BY_HAND, CHANGED_SERVER, Hand, List, NEW_SERVER, OLD_PLAN, Plan, Progress, Publisher, STOPPED,
    Way, add_pages_file,
};
use crate::readers::Now;
use crate::sites::Open;
use crate::trouble::{Trouble, odd_request};

const SETTINGS: &str = "publish.json";

/// The names of the folders with a site that was made.
const MADE: &str = "made-";

/// Steps after which readers get something new, so that there is no way back.
const TOO_LATE: [&str; 3] = ["swapping", "removing", "pushing"];

/// What the app is doing with the place where a site goes.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Doing {
    Nothing,
    /// It changes nothing there, and nobody may be waiting for it any more.
    Looking,
    Publishing,
}

/// What is going on for one site.
#[derive(Debug)]
pub struct Publishing {
    now: Mutex<State>,
    /// Told when `doing` changes.
    over: Condvar,
}

impl Default for Publishing {
    fn default() -> Publishing {
        Publishing {
            now: Mutex::new(State {
                doing: Doing::Nothing,
                asked: 0,
                plan: None,
                progress: idle(),
                stop: Arc::default(),
            }),
            over: Condvar::new(),
        }
    }
}

struct State {
    doing: Doing,
    /// How many have asked to do something. Only the last one still has somebody waiting.
    asked: usize,
    plan: Option<Ready>,
    /// What the page of the app gets to see.
    progress: Map<String, Value>,
    /// Ends what is going on. Each time has one of its own, so that none meets an old one.
    stop: Arc<AtomicBool>,
}

impl std::fmt::Debug for State {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let mut all = f.debug_struct("State");
        all.field("doing", &self.doing).finish_non_exhaustive()
    }
}

fn idle() -> Map<String, Value> {
    let all = json!({
        "state": "idle", "step": "", "done": 0, "of": 0, "file": "",
        "address": null, "trouble": null, "result": null,
    });
    all.as_object().cloned().unwrap_or_default()
}

/// A plan that the person has seen, with all that it needs.
struct Ready {
    publisher: Publisher,
    plan: Plan,
    /// The site as it was when the plan was made.
    now: Now,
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

/// One that ends once `State::stop` is set.
fn stoppable(site: &Open) -> Result<Publisher, Trouble> {
    let mut publisher = publisher(site)?;
    publisher.stop_with(state(site).stop.clone());
    Ok(publisher)
}

/// The way that is chosen, if it can work.
pub fn way(site: &Open) -> Option<Way> {
    Way::from_json(&settings(site)).ok()
}

/// The way that is chosen, as `Readers` compares it, and what was published by it.
pub fn last(site: &Open) -> Option<(Value, List)> {
    Some((way(site)?.to_json(), publisher(site).ok()?.last()))
}

fn state(site: &Open) -> MutexGuard<'_, State> {
    let state = site.publishing.now.lock();
    state.unwrap_or_else(PoisonError::into_inner)
}

/// What stays busy until this is dropped, however the work ends.
struct Busy {
    site: Arc<Open>,
    is_over: bool,
}

fn busy() -> Trouble {
    let error = "The app is busy with publishing this site.";
    Trouble::new(409, error, "Wait until that is over.").with("code", "busy")
}

impl Busy {
    /// Ends a look that is still going on, as the page may have gone away from it. A run is
    /// never waited for.
    fn new(site: &Arc<Open>, doing: Doing) -> Result<Busy, Trouble> {
        let mut now = state(site);
        now.asked += 1;
        let own = now.asked;
        while now.doing == Doing::Looking {
            now.stop.store(true, Ordering::SeqCst);
            let over = site.publishing.over.wait(now);
            now = over.unwrap_or_else(PoisonError::into_inner);
            if now.asked != own {
                return Err(busy());
            }
        }
        if now.doing != Doing::Nothing {
            return Err(busy());
        }
        now.doing = doing;
        now.stop = Arc::default();
        Ok(Busy {
            site: site.clone(),
            is_over: false,
        })
    }
}

impl Drop for Busy {
    fn drop(&mut self) {
        if self.is_over {
            return;
        }
        let mut now = state(&self.site);
        if now.doing == Doing::Publishing && now.progress["state"] == "running" {
            // Only if the program itself broke off.
            let error = "Something went wrong in the app itself.";
            let trouble = Trouble::new(500, error, "Look at the changes again, then publish.");
            now.progress.insert("state".into(), "failed".into());
            now.progress.insert("trouble".into(), trouble.to_json());
        }
        now.doing = Doing::Nothing;
        self.site.publishing.over.notify_all();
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
    let mut all = json!({ "way": null });
    if let Ok(way) = &chosen {
        all = way.to_json();
        all["public_key"] = json!(public_key(way));
    }
    all["address"] = settings["address"].clone();
    all["problem"] = json!(problem);
    Ok(all)
}

/// An address for the finished site, such as `https://example.com/blog/`.
pub fn address(value: &Value) -> Result<Option<String>, Trouble> {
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
    let _busy = Busy::new(site, Doing::Looking)?;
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
    let _busy = Busy::new(site, Doing::Looking)?;
    Ok(stoppable(site)?.test()?.to_json())
}

/// Accepts the server with this fingerprint. One that has another than before could be
/// somebody else's, so that has to be said with `is_change`.
pub fn accept(site: &Arc<Open>, fingerprint: &str, is_change: bool) -> Result<Value, Trouble> {
    let _busy = Busy::new(site, Doing::Looking)?;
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
    let _busy = Busy::new(site, Doing::Looking)?;
    let place = add_pages_file(&publisher(site)?, daily)?;
    let place = place.strip_prefix(&site.root).unwrap_or(&place);
    Ok(json!({ "file": alola::shown_path(place) }))
}

/// Makes the site if need be, and says what publishing it would do.
pub fn plan(site: &Arc<Open>) -> Result<Value, Trouble> {
    let _busy = Busy::new(site, Doing::Looking)?;
    // The folder of the last one goes first, as it can be large.
    state(site).plan = None;
    let publisher = stoppable(site)?;
    let shows_in_time = settings(site)["what"] == "site";
    let content = Content::of(site)?;
    let pages = to_publish(&content, shows_in_time)?;
    let address = settings(site)["address"].as_str().map(str::to_owned);
    let address = address.or_else(|| content.config.base_url.clone());
    let mut now = Now::of(site, &content, pages, address.as_deref());
    let mut remarks: Vec<Value> = Vec::new();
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
                    now.pages
                        .remove(file.strip_prefix("content/").unwrap_or(file));
                }
                let is_to_come = page
                    .file
                    .as_ref()
                    .is_some_and(|file| now.waits(file.strip_prefix("content/").unwrap_or(file)));
                // The page of the app has a list of those itself.
                if !is_to_come {
                    remarks.push(page.text.clone().into());
                }
            }
            // The hints are for the terminal.
            let words = |text: &str| text.replace("give it with --address", "put it into Settings");
            remarks.extend(report.notes.iter().map(|note| match &note.file {
                Some(file) => format!("{file}: {}", words(&note.text)).into(),
                None => words(&note.text).into(),
            }));
            Some(made)
        }
    };
    let mut plan = publisher.plan(made.as_ref().map(|made| &*made.folder))?;
    plan.sources = hashes(&now.pages);
    let mut all = plan.to_json();
    if let Value::Array(problems) = &mut all["problems"] {
        problems.extend(remarks);
    }
    if plan.is_empty() {
        // Readers have just this already, such as after a change that shows nowhere.
        now.keep(site, &way(site).map_or(Value::Null, |way| way.to_json()))?;
    }
    state(site).plan = Some(Ready {
        publisher,
        plan,
        now,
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
    let busy = Busy::new(site, Doing::Publishing)?;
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
        ready.now.pages.retain(|file, _| is_sent(file));
    }
    let address = settings(site)["address"].clone();
    {
        let mut now = state(site);
        ready.publisher.stop_with(now.stop.clone());
        now.progress = idle();
        now.progress.insert("state".into(), "running".into());
        now.progress.insert("address".into(), address);
    }
    let mut busy = busy;
    let run = move || {
        let mut step = |progress: &Progress| {
            if let Value::Object(progress) = progress.to_json() {
                state(&busy.site).progress.extend(progress);
            }
        };
        let done = ready.publisher.go(&ready.plan, hand, &mut step);
        let kept = match &done {
            Ok(_) => ready.now.keep(
                &busy.site,
                &way(&busy.site).map_or(Value::Null, |way| way.to_json()),
            ),
            Err(_) => Ok(()),
        };
        let (word, name, value) = match &done {
            Ok(done) => {
                let mut done = done.to_json();
                if let Err(trouble) = kept {
                    // It is all online, but the list of pages may not show that.
                    done["note"] = trouble.error.into();
                }
                ("done", "result", done)
            }
            // The page says itself that nothing changed for readers, if that is so.
            Err(trouble) if trouble.code == STOPPED && !is_too_late(&busy.site) => {
                ("stopped", "trouble", Value::Null)
            }
            Err(trouble) => (
                if trouble.code == STOPPED {
                    "stopped"
                } else {
                    "failed"
                },
                "trouble",
                Trouble::from(trouble.clone()).to_json(),
            ),
        };
        // Nothing was sent then, and the person can still say what to do. Else the folder
        // of the plan goes before anybody hears of the end.
        let waits = matches!(&done, Err(trouble) if trouble.code == BY_HAND);
        let ready = Some(ready).filter(|_| waits);
        let mut now = state(&busy.site);
        now.plan = ready;
        now.progress.insert("state".into(), word.into());
        now.progress.insert(name.into(), value);
        // At once, so that whoever hears of the end can go on.
        now.doing = Doing::Nothing;
        busy.site.publishing.over.notify_all();
        drop(now);
        busy.is_over = true;
    };
    let started = std::thread::Builder::new().spawn(run);
    started
        .map_err(|e| Trouble::new(500, format!("Can't start to publish: {e}"), "Try it again."))?;
    Ok(json!({}))
}

pub fn progress(site: &Open) -> Value {
    state(site).progress.clone().into()
}

/// Whether readers may have got something new already.
fn is_too_late(site: &Open) -> bool {
    let now = state(site);
    TOO_LATE.iter().any(|step| now.progress["step"] == *step)
}

/// Asks the run to stop, and answers when it has. Once readers may have got something new
/// it goes on to its end, and that is said, as the page promises that nothing changed.
pub fn stop(site: &Open) -> Result<Value, Trouble> {
    let too_late = || {
        let error = "It is too late to stop.";
        Trouble::new(
            409,
            error,
            "The new files are on their way to your readers.",
        )
        .with("code", "too_late")
    };
    let mut now = state(site);
    if now.doing != Doing::Publishing {
        return match now.progress["state"] == "done" {
            true => Err(too_late()),
            false => Ok(json!({})),
        };
    }
    if TOO_LATE.iter().any(|step| now.progress["step"] == *step) {
        return Err(too_late());
    }
    now.stop.store(true, Ordering::SeqCst);
    while now.doing == Doing::Publishing {
        let over = site.publishing.over.wait(now);
        now = over.unwrap_or_else(PoisonError::into_inner);
    }
    let text = |name: &str| now.progress["trouble"][name].as_str().unwrap_or("");
    match now.progress["state"].as_str() {
        Some("done") => Err(too_late()),
        // It says what readers have now.
        Some("stopped") if now.progress["trouble"].is_object() => {
            let trouble = Trouble::new(409, text("error"), text("hint"));
            Err(trouble.with("code", "too_late"))
        }
        _ => Ok(json!({})),
    }
}
