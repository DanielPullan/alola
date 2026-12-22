//! Hot reload: reads a site again when its files change.
//!
//! The system tells which files change. It can't tell of a folder which isn't
//! there yet, or of a link on the way to one. So the few places themselves are
//! also looked at once a second.

use std::collections::HashSet;
use std::fs;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use arc_swap::ArcSwap;
use notify::event::{AccessKind, AccessMode, MetadataKind, ModifyKind};
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};

use crate::config::Config;
use crate::log::Log;
use crate::site::Site;
use crate::static_files::{Identity, identity};

/// How long nothing may change before the site is read.
const QUIET: Duration = Duration::from_millis(200);

/// How long changes that don't end can put it off.
const LATEST: Duration = Duration::from_secs(2);

/// How often to look for places which are new or were replaced.
const LOOK: Duration = Duration::from_secs(1);

/// As much as the main thread has, which reads the site at the start.
const STACK: usize = 8 * 1024 * 1024;

/// How often to try to watch a folder. One inside it may just be going away.
const TRIES: usize = 3;

/// Keeps `site` up to date with the files in the folder `root`, until the
/// result is dropped. Changes before the call may go unnoticed.
pub fn watch(root: PathBuf, site: Arc<ArcSwap<Site>>) -> Result<Watching> {
    Prepared::new(root, Log::to_stderr())?.start(site)
}

/// Ends the watching when it is dropped. It doesn't wait for a reload which is
/// still running.
pub struct Watching(Arc<Shared>);

impl Drop for Watching {
    fn drop(&mut self) {
        self.0.lock().closed = true;
        self.0.wake.notify_all();
    }
}

/// Notices changes, but doesn't do anything about them yet. So none is lost
/// while the site is read for the first time.
pub(crate) struct Prepared {
    root: PathBuf,
    log: Log,
    shared: Arc<Shared>,
    places: Places,
    watcher: RecommendedWatcher,
    problems: Vec<String>,
}

impl Prepared {
    pub(crate) fn new(root: PathBuf, log: Log) -> Result<Prepared> {
        let (cfg, _) = Config::load(&root)?;
        let places = Wanted::new(&root, &cfg).find();
        let shared = Arc::new(Shared::new(places.clone(), log.clone()));
        let (watcher, problems) = arm(&shared, &places)?;
        log.lines("watch", &problems);
        Ok(Prepared {
            root,
            log,
            shared,
            places,
            watcher,
            problems,
        })
    }

    pub(crate) fn start(self, site: Arc<ArcSwap<Site>>) -> Result<Watching> {
        let shared = self.shared.clone();
        let mut reloader = self.reloader(site);
        std::thread::Builder::new()
            .name("reload".into())
            .stack_size(STACK)
            .spawn({
                let shared = shared.clone();
                move || shared.run(|work| reloader.work(work))
            })
            .context("cannot start a thread")?;
        Ok(Watching(shared))
    }

    fn reloader(self, site: Arc<ArcSwap<Site>>) -> Reloader {
        Reloader {
            warnings: site.load().warnings.clone(),
            site,
            root: self.root,
            log: self.log,
            shared: self.shared,
            seen: self.places.clone(),
            places: self.places,
            watcher: self.watcher,
            problems: self.problems,
            retired: Vec::new(),
        }
    }
}

/// Watches these places, and lists what is wrong with that.
fn arm(shared: &Arc<Shared>, places: &Places) -> notify::Result<(RecommendedWatcher, Vec<String>)> {
    shared.lock().places = Arc::new(places.clone());
    let mut problems = Vec::new();
    // Links in the content or a theme can lead anywhere.
    let settings = notify::Config::default().with_follow_symlinks(false);
    let handler = shared.clone();
    let mut watcher = RecommendedWatcher::new(move |event| handler.notice(event), settings)?;
    for folder in &places.folders {
        let mode = if folder.is_deep {
            RecursiveMode::Recursive
        } else {
            RecursiveMode::NonRecursive
        };
        if folder.kind == Kind::Content && !folder.is_deep {
            problems.push(format!(
                "the content folder {} holds the whole site, so changes in the folders inside it \
                 need a restart",
                folder.real.display()
            ));
        }
        let mut result = watcher.watch(&folder.real, mode);
        for _ in 1..TRIES {
            if result.is_err() {
                result = watcher.watch(&folder.real, mode);
            }
        }
        if let Err(e) = result {
            problems.push(format!(
                "some changes in {} may need a restart, as it can't be watched: {e}",
                folder.real.display()
            ));
        }
    }
    // Only now, so that a folder which comes later is noticed as a change.
    let known = places.known_folders();
    shared.lock().known = Arc::new(known);
    Ok((watcher, problems))
}

/// Where a site's files should be.
#[derive(Debug, Clone, PartialEq)]
struct Wanted {
    root: PathBuf,
    contents: Vec<PathBuf>,
    content_ext: String,
    assets: PathBuf,
}

impl Wanted {
    fn new(root: &Path, cfg: &Config) -> Wanted {
        let mut contents = vec![cfg.content_dir.clone()];
        // Pico takes this one only as long as the usual one has no index.
        if cfg.content_dir == root.join("content-sample") {
            contents.push(root.join("content"));
        }
        Wanted {
            root: root.to_owned(),
            contents,
            content_ext: cfg.content_ext.clone(),
            assets: cfg.raw["assets_dir"].as_str().unwrap_or("assets").into(),
        }
    }

    /// Those which are there now.
    fn find(&self) -> Places {
        let root = self.root.canonicalize().unwrap_or(self.root.clone());
        let folder = |kind, path: &Path| {
            let real = path.canonicalize().ok()?;
            let meta = fs::metadata(&real).ok().filter(fs::Metadata::is_dir)?;
            let is_deep = match kind {
                Kind::Config => false,
                Kind::Themes => true,
                // The site may hold `.git` and other large folders.
                Kind::Content => !root.starts_with(&real),
            };
            // A link to elsewhere is refused when the site is read.
            let is_allowed = kind != Kind::Config || real.starts_with(&root);
            is_allowed.then(|| Folder {
                kind,
                id: identity(&meta),
                real,
                is_deep,
            })
        };
        let own = [(Kind::Config, "config"), (Kind::Themes, "themes")];
        let own = own.map(|(kind, name)| (kind, self.root.join(name)));
        let contents = self.contents.iter().map(|dir| (Kind::Content, dir.clone()));
        Places {
            folders: own
                .into_iter()
                .chain(contents)
                .filter_map(|(kind, path)| folder(kind, &path))
                .collect(),
            assets: self.assets.canonicalize().ok().filter(|dir| dir.is_dir()),
            wanted: self.clone(),
        }
    }
}

/// Where a site's files are, without links.
#[derive(Debug, Clone, PartialEq)]
struct Places {
    wanted: Wanted,
    folders: Vec<Folder>,
    /// Its files are served live, so only its place matters.
    assets: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq)]
struct Folder {
    kind: Kind,
    real: PathBuf,
    /// Tells it from another one which takes its place.
    id: Identity,
    /// Whether the folders inside are watched too.
    is_deep: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    Config,
    Themes,
    Content,
}

/// What a change means. The later ones include those before.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Change {
    Nothing,
    /// The site must be read again.
    Files,
    /// The folders must be watched anew as well. The watcher adds new folders
    /// by itself, but can miss some if others vanish at the same time.
    Folders,
}

impl Places {
    fn change(&self, event: &Event, known: &HashSet<PathBuf>) -> Change {
        if !can_matter(&event.kind) {
            return Change::Nothing;
        }
        let change = |path: &PathBuf| {
            self.folders
                .iter()
                .map(|folder| folder.change(path, &self.wanted.content_ext, known))
                .max()
        };
        let changes = event.paths.iter().filter_map(change);
        changes.max().unwrap_or(Change::Nothing)
    }

    /// Everything which may hold pages or templates.
    fn known_folders(&self) -> HashSet<PathBuf> {
        let mut known = HashSet::new();
        for folder in self.folders.iter().filter(|f| f.kind != Kind::Config) {
            let mut left = vec![folder.real.clone()];
            while let Some(dir) = left.pop() {
                // One which has just gone away has nothing to know.
                for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
                    let is_file = entry.file_type().is_ok_and(|kind| kind.is_file());
                    if is_file || is_ignored(entry.file_name().as_encoded_bytes()) {
                        continue;
                    }
                    if folder.is_deep && entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                        left.push(entry.path());
                    }
                    known.insert(entry.path());
                }
            }
        }
        known
    }
}

/// Reading files must not count, as reading the site would then never end.
fn can_matter(kind: &EventKind) -> bool {
    match kind {
        EventKind::Access(AccessKind::Close(AccessMode::Write)) => true,
        EventKind::Access(_) => false,
        // Systems keep notes there, such as when a file was last opened.
        EventKind::Modify(ModifyKind::Metadata(MetadataKind::Extended)) => false,
        _ => true,
    }
}

/// Hidden files, and those that editors keep for themselves.
fn is_ignored(name: &[u8]) -> bool {
    name.starts_with(b".") || name.ends_with(b"~") || name.ends_with(b"#")
}

impl Folder {
    fn change(&self, path: &Path, content_ext: &str, known: &HashSet<PathBuf>) -> Change {
        let Ok(inside) = path.strip_prefix(&self.real) else {
            return Change::Nothing;
        };
        let Some(name) = inside.file_name() else {
            return Change::Folders;
        };
        let name = name.as_encoded_bytes();
        if inside.iter().any(|n| is_ignored(n.as_encoded_bytes())) {
            return Change::Nothing;
        }
        let is_wanted = match self.kind {
            Kind::Config => inside.components().count() == 1 && name.ends_with(b".yml"),
            Kind::Themes => name.ends_with(b".twig") || name == b"pico-theme.yml",
            Kind::Content => name.ends_with(content_ext.as_bytes()),
        };
        if self.kind != Kind::Config {
            match fs::symlink_metadata(path) {
                // A theme's folder can be a link.
                Ok(meta) if !meta.is_file() => return Change::Folders,
                Err(_) if known.contains(path) => return Change::Files,
                _ => {}
            }
        }
        if is_wanted {
            Change::Files
        } else {
            Change::Nothing
        }
    }
}

/// Changes since the site was last read.
#[derive(Debug, Default)]
struct Pending {
    /// When the first and the last came.
    times: Option<(Instant, Instant)>,
    has_folders: bool,
}

impl Pending {
    fn add(&mut self, change: Change, now: Instant) {
        if change != Change::Nothing {
            let first = self.times.map_or(now, |(first, _)| first);
            self.times = Some((first, now));
            self.has_folders |= change == Change::Folders;
        }
    }

    /// When to read the site.
    fn due(&self) -> Option<Instant> {
        let (first, last) = self.times?;
        Some((last + QUIET).min(first + LATEST))
    }
}

/// What the watcher's thread and the one which reads the site share.
struct Shared {
    state: Mutex<State>,
    wake: Condvar,
    log: Log,
}

struct State {
    pending: Pending,
    places: Arc<Places>,
    /// The folders and links that were in these places. Once something is
    /// gone, nothing else tells whether it was a folder.
    known: Arc<HashSet<PathBuf>>,
    closed: bool,
}

/// What the thread has to do.
#[derive(Debug, PartialEq)]
enum Work {
    Reload {
        has_folders: bool,
    },
    /// See whether the places are still the same.
    Look,
}

impl Shared {
    fn new(places: Places, log: Log) -> Shared {
        Shared {
            state: Mutex::new(State {
                pending: Pending::default(),
                places: Arc::new(places),
                known: Arc::default(),
                closed: false,
            }),
            wake: Condvar::new(),
            log,
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn add(&self, change: Change) {
        if change != Change::Nothing {
            self.lock().pending.add(change, Instant::now());
            self.wake.notify_all();
        }
    }

    /// Takes what the watcher says.
    fn notice(&self, event: notify::Result<Event>) {
        let change = match event {
            Err(e) => {
                let msg = format!("some changes may need a restart: {e}");
                self.log.line("watch", &msg);
                Change::Folders
            }
            Ok(event) if event.need_rescan() => {
                let msg = "too many changes at once, so some were lost; the whole site is read";
                self.log.line("watch", msg);
                Change::Folders
            }
            // Most are about reading, so don't even take the lock.
            Ok(event) if !can_matter(&event.kind) => Change::Nothing,
            Ok(event) => {
                let state = self.lock();
                let (places, known) = (state.places.clone(), state.known.clone());
                drop(state);
                places.change(&event, &known)
            }
        };
        self.add(change);
    }

    /// Does the work when it is time, one after the other, until `closed`.
    fn run(&self, mut work: impl FnMut(Work)) {
        let mut next_look = Instant::now() + LOOK;
        let mut state = self.lock();
        while !state.closed {
            let now = Instant::now();
            let due = state.pending.due();
            let todo = if due.is_some_and(|due| due <= now) {
                let has_folders = std::mem::take(&mut state.pending).has_folders;
                Work::Reload { has_folders }
            } else if next_look <= now {
                next_look = now + LOOK;
                Work::Look
            } else {
                let next = due.map_or(next_look, |due| due.min(next_look));
                let waited = self.wake.wait_timeout(state, next - now);
                state = waited.unwrap_or_else(PoisonError::into_inner).0;
                continue;
            };
            drop(state);
            work(todo);
            state = self.lock();
        }
    }
}

/// Reads the site, on a thread of its own.
struct Reloader {
    root: PathBuf,
    site: Arc<ArcSwap<Site>>,
    log: Log,
    shared: Arc<Shared>,
    /// Those which are watched.
    places: Places,
    /// Those which were there at the last look.
    seen: Places,
    watcher: RecommendedWatcher,
    /// What is wrong with the watching, and with the site. Both are in the log
    /// already.
    problems: Vec<String>,
    warnings: Vec<String>,
    /// Old sites which a request may still use. Freeing a large one takes a
    /// while, so no request should be the last to have it.
    retired: Vec<Arc<Site>>,
}

impl Reloader {
    fn work(&mut self, work: Work) {
        match work {
            Work::Look => self.look(),
            Work::Reload { has_folders } => {
                let reload = AssertUnwindSafe(|| self.reload(has_folders));
                if catch_unwind(reload).is_err() {
                    self.failed("it stopped with a panic");
                }
            }
        }
        self.retired.retain(|site| Arc::strong_count(site) > 1);
    }

    fn look(&mut self) {
        let found = self.places.wanted.find();
        if found != self.seen {
            self.seen = found;
            self.shared.add(Change::Folders);
        }
    }

    fn reload(&mut self, has_folders: bool) {
        let start = Instant::now();
        // First watch, then read. So no change can fall in between.
        self.watch_again(has_folders);
        let running = self.site.load_full();
        let site = match running.reload() {
            Ok(site) => site,
            Err(e) => return self.failed(&format!("{e:#}")),
        };
        drop(running);
        self.log
            .lines("warning", &new_lines(&self.warnings, &site.warnings));
        self.warnings.clone_from(&site.warnings);
        let (time, pages) = (start.elapsed().as_millis(), site.pages.len());
        let mut msg = format!("done in {time} ms, pages: {pages}");
        if site.keeps_theme() {
            msg += ", with the last working theme";
        }
        self.retired.push(self.site.swap(Arc::new(site)));
        self.log.line("reload", &msg);
    }

    fn failed(&self, reason: &str) {
        let msg = format!(
            "failed, so the site stays as it was, and its old rules still decide which files are \
             private: {reason}"
        );
        self.log.line("reload", &msg);
    }

    /// Watches the places in the current settings, if there is a need to.
    fn watch_again(&mut self, has_folders: bool) {
        // With broken settings, those from before still say where to look.
        let places = match Config::load(&self.root) {
            Ok((cfg, _)) => Wanted::new(&self.root, &cfg).find(),
            Err(_) => self.places.wanted.find(),
        };
        self.seen = places.clone();
        let is_fine = places == self.places && self.problems.is_empty();
        if is_fine && !has_folders {
            return;
        }
        let problems = match arm(&self.shared, &places) {
            Ok((watcher, problems)) => {
                self.watcher = watcher;
                problems
            }
            Err(e) => vec![format!("some changes may need a restart: {e}")],
        };
        self.places = places;
        self.log
            .lines("watch", &new_lines(&self.problems, &problems));
        self.problems = problems;
    }
}

/// Those of `lines` which aren't in `old`.
fn new_lines(old: &[String], lines: &[String]) -> Vec<String> {
    let old: HashSet<&String> = old.iter().collect();
    let new = lines.iter().filter(|line| !old.contains(line));
    new.cloned().collect()
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;

    use notify::event::{CreateKind, DataChange, Flag, RemoveKind, RenameMode};

    use super::*;
    use crate::log::tests::Kept;

    const LIMIT: Duration = Duration::from_secs(20);

    fn write(root: &Path, name: &str, text: &str) {
        let path = root.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn folder(settings: &str) -> tempfile::TempDir {
        let root = tempfile::tempdir().unwrap();
        for (name, text) in [
            ("themes/default/index.twig", "{{ content }}"),
            ("themes/default/pico-theme.yml", "api_version: 3"),
            ("content/index.md", "Home"),
            ("config/config.yml", settings),
        ] {
            write(root.path(), name, text);
        }
        root
    }

    fn places(root: &Path) -> Places {
        let (cfg, _) = Config::load(root).unwrap();
        Wanted::new(root, &cfg).find()
    }

    #[test]
    fn a_reload_waits_for_quiet_but_not_for_ever() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut pending = Pending::default();
        pending.add(Change::Nothing, start);
        assert_eq!(pending.due(), None);
        pending.add(Change::Files, start);
        assert_eq!(pending.due(), Some(at(200)));
        pending.add(Change::Folders, at(150));
        pending.add(Change::Files, at(160));
        assert_eq!(pending.due(), Some(at(360)));
        assert!(pending.has_folders);
        for ms in (200..=5000).step_by(100) {
            pending.add(Change::Files, at(ms));
        }
        assert_eq!(pending.due(), Some(at(2000)));
    }

    #[test]
    fn only_some_changes_matter() {
        let root = folder("");
        let real = root.path().canonicalize().unwrap();
        for name in [
            "content/sub.d/a.md",
            "content/a.jpg",
            "content/.git/a.md",
            "themes/default/a.css",
            "themes/default/img/a.png",
        ] {
            write(&real, name, "");
        }
        let places = places(root.path());
        let known = places.known_folders();
        fs::rename(real.join("content/sub.d"), real.join("away")).unwrap();
        fs::create_dir(real.join("content/new")).unwrap();

        let any = EventKind::Any;
        let read = EventKind::Access(AccessKind::Open(AccessMode::Any));
        let closed = EventKind::Access(AccessKind::Close(AccessMode::Write));
        let written = EventKind::Modify(ModifyKind::Data(DataChange::Any));
        let noted = EventKind::Modify(ModifyKind::Metadata(MetadataKind::Extended));
        let renamed = EventKind::Modify(ModifyKind::Name(RenameMode::From));
        let removed = EventKind::Remove(RemoveKind::File);
        for (kind, name, wanted) in [
            (written, "content/index.md", Change::Files),
            (closed, "content/index.md", Change::Files),
            (read, "content/index.md", Change::Nothing),
            (read, "content", Change::Nothing),
            (noted, "content/index.md", Change::Nothing),
            (removed, "content/gone.md", Change::Files),
            (renamed, "content/gone.md", Change::Files),
            (renamed, "content/gone.tmp", Change::Nothing),
            (renamed, "content/4913", Change::Nothing),
            (written, "content/a.jpg", Change::Nothing),
            (any, "content/.index.md.swp", Change::Nothing),
            (any, "content/.hidden.md", Change::Nothing),
            (any, "content/.git/a.md", Change::Nothing),
            (any, "content/index.md~", Change::Nothing),
            (any, "content/#index.md#", Change::Nothing),
            (any, "content/.DS_Store", Change::Nothing),
            // A folder which was there, and one which is.
            (renamed, "content/sub.d", Change::Files),
            (any, "content/new", Change::Folders),
            (renamed, "content", Change::Folders),
            (written, "themes/default/index.twig", Change::Files),
            (removed, "themes/default/gone.twig", Change::Files),
            (written, "themes/default/pico-theme.yml", Change::Files),
            (written, "themes/default/a.css", Change::Nothing),
            (written, "themes/default/img/a.png", Change::Nothing),
            (any, "themes/default/img", Change::Folders),
            (any, "themes", Change::Folders),
            (written, "config/config.yml", Change::Files),
            (any, "config/gone.yml", Change::Files),
            (any, "config/sub/a.yml", Change::Nothing),
            (any, "config/notes.txt", Change::Nothing),
            (any, "config/.config.yml", Change::Nothing),
            (any, "config", Change::Folders),
            (any, "assets/a.md", Change::Nothing),
            (any, "index.md", Change::Nothing),
            (any, "contents/index.md", Change::Nothing),
        ] {
            let event = Event::new(kind).add_path(real.join(name));
            let got = places.change(&event, &known);
            assert_eq!(got, wanted, "{kind:?} {name}");
        }
        // The most important of several.
        let event = Event::new(renamed)
            .add_path(real.join("content/a.tmp"))
            .add_path(real.join("content/index.md"));
        assert_eq!(places.change(&event, &known), Change::Files);
    }

    #[test]
    fn a_content_folder_which_holds_the_site_is_not_watched_deeply() {
        let root = folder("content_dir: .");
        write(root.path(), "index.md", "Root");
        for name in ["", "/content"] {
            let settings = format!("content_dir: .{name}");
            write(root.path(), "config/config.yml", &settings);
            let places = places(root.path());
            let content = places.folders.iter().find(|f| f.kind == Kind::Content);
            assert_eq!(content.unwrap().is_deep, !name.is_empty(), "{settings}");
            let shared = Shared::new(places.clone(), Log::to_stderr());
            let (_watcher, problems) = arm(&Arc::new(shared), &places).unwrap();
            assert_eq!(problems.is_empty(), !name.is_empty(), "{problems:?}");
        }
    }

    #[test]
    fn the_usual_content_folder_is_noticed_while_the_sample_is_in_use() {
        let root = folder("");
        fs::rename(
            root.path().join("content"),
            root.path().join("content-sample"),
        )
        .unwrap();
        let before = places(root.path());
        write(root.path(), "content/index.md", "Own");
        let now = before.wanted.find();
        assert_eq!(now.folders.len(), before.folders.len() + 1);
    }

    #[test]
    fn places_differ_once_a_folder_is_replaced_or_made() {
        let root = folder("");
        let root = root.path();
        let mut before = places(root);
        assert_eq!(before.wanted.find(), before);
        fs::create_dir(root.join("next")).unwrap();
        for (from, to) in [("content", "old"), ("next", "content"), ("themes", "gone")] {
            fs::rename(root.join(from), root.join(to)).unwrap();
            let now = before.wanted.find();
            assert_ne!(now, before, "{from}");
            before = now;
        }
        write(root, "assets/a.txt", "a");
        let now = before.wanted.find();
        assert_ne!(now, before);
        write(root, "assets/b.txt", "b");
        assert_eq!(now.wanted.find(), now);
    }

    #[test]
    fn changes_during_a_reload_cause_exactly_one_more() {
        let root = folder("");
        let shared = Arc::new(Shared::new(places(root.path()), Log::to_stderr()));
        let watching = Watching(shared.clone());
        let (begun, has_begun) = channel();
        let (end, may_end) = channel::<()>();
        let thread = std::thread::spawn({
            let shared = shared.clone();
            move || {
                shared.run(|work| {
                    if work != Work::Look {
                        let _ = begun.send(work);
                        let _ = may_end.recv();
                    }
                });
            }
        });
        shared.add(Change::Files);
        shared.add(Change::Files);
        let has_folders = false;
        let first = has_begun.recv_timeout(LIMIT);
        assert_eq!(first, Ok(Work::Reload { has_folders }));
        for change in [Change::Files, Change::Folders, Change::Files] {
            shared.add(change);
            std::thread::sleep(QUIET);
        }
        assert!(has_begun.try_recv().is_err());
        end.send(()).unwrap();
        let has_folders = true;
        let second = has_begun.recv_timeout(LIMIT);
        assert_eq!(second, Ok(Work::Reload { has_folders }));
        end.send(()).unwrap();
        assert!(has_begun.recv_timeout(QUIET * 4).is_err());
        drop(watching);
        thread.join().unwrap();
    }

    #[test]
    fn errors_and_lost_changes_are_logged_and_read_everything() {
        let root = folder("");
        let kept = Kept::default();
        let shared = Shared::new(places(root.path()), Log::new(kept.clone(), 100));
        let content = root.path().canonicalize().unwrap().join("content/index.md");
        let read = EventKind::Access(AccessKind::Open(AccessMode::Any));
        let made = EventKind::Create(CreateKind::File);
        for (event, is_due, has_folders, logged) in [
            (
                Ok(Event::new(read).add_path(content.clone())),
                false,
                false,
                "",
            ),
            (Ok(Event::new(made).add_path(content)), true, false, ""),
            (
                Ok(Event::new(EventKind::Other).set_flag(Flag::Rescan)),
                true,
                true,
                "some were lost",
            ),
            (
                Err(notify::Error::new(notify::ErrorKind::MaxFilesWatch)),
                true,
                true,
                "limit",
            ),
        ] {
            let before = kept.text().len();
            shared.notice(event);
            shared.log.finish(LIMIT);
            let text = kept.text().split_off(before);
            assert_eq!(text.is_empty(), logged.is_empty(), "{text}");
            assert!(text.contains(logged), "no {logged} in {text}");
            let pending = std::mem::take(&mut shared.lock().pending);
            assert_eq!(pending.due().is_some(), is_due, "{logged}");
            assert_eq!(pending.has_folders, has_folders, "{logged}");
        }
    }

    #[test]
    fn a_reload_logs_what_is_new_and_frees_old_sites_itself() {
        let root = folder("odd: 1");
        let site = Site::load(root.path()).unwrap();
        let site = Arc::new(ArcSwap::from_pointee(site));
        let kept = Kept::default();
        let log = Log::new(kept.clone(), 100);
        let prepared = Prepared::new(root.path().to_owned(), log.clone()).unwrap();
        let mut reloader = prepared.reloader(site.clone());
        let mut reload = || {
            let before = kept.text().len();
            let has_folders = false;
            reloader.work(Work::Reload { has_folders });
            log.finish(LIMIT);
            (kept.text().split_off(before), reloader.retired.len())
        };

        // Someone still reads a page of the first site.
        let first = site.load_full();
        let (text, retired) = reload();
        assert!(text.starts_with("reload: done in "), "{text}");
        assert!(text.ends_with(" ms, pages: 1\n"), "{text}");
        assert_eq!((text.lines().count(), retired), (1, 1));
        drop(first);
        assert_eq!(reload().1, 0);

        write(root.path(), "content/bad.md", "---\na: [\n---\n");
        let text = reload().0;
        assert!(text.starts_with("warning: "), "{text}");
        assert!(text.contains("bad.md:2") && !text.contains("odd"), "{text}");
        assert_eq!(text.lines().count(), 2);
        assert_eq!(reload().0.lines().count(), 1);

        write(root.path(), "config/config.yml", "a: [");
        let before = site.load_full();
        let text = reload().0;
        assert!(
            text.starts_with("reload: failed, so the site stays"),
            "{text}"
        );
        assert!(text.contains("config.yml:1"), "{text}");
        assert!(Arc::ptr_eq(&before, &site.load()));
    }
}
