//! Hot reload: reads a site again when its files change.
//!
//! The system tells which files change. It can't tell of a folder which isn't
//! there yet, or of a link on the way to one. So the few places themselves are
//! also looked at once a second, and so are settings files which are links.
//!
//! The system can also tell late. A busy Mac takes seconds at times, and has taken
//! more than a minute. So every few seconds the files themselves are compared with
//! what they were before.
//!
//! A site which can't be read is tried again after a while, whatever the reason.
//! The server may only have too many files open, or the mended file is one whose
//! changes aren't noticed. The same goes for a page or template which can't be
//! read, but not for a mistake in one.
//!
//! Limits:
//! - On a network or shared disk, the system only tells of changes made on this
//!   machine. An edit on another one shows once the files are compared.
//! - Inside `themes`, changes behind a link to a hidden folder, or to a
//!   `pico-theme.yml` that is a link to a file with another name, are only seen
//!   with the next reload.
//! - While a broken theme is on the disk, its templates from before stay in use,
//!   but its CSS, scripts and images are sent from the disk. So changes to those
//!   are live at once, beside the old templates.

mod places;
mod reloader;
mod timing;

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow};
use arc_swap::ArcSwap;
use notify::{RecommendedWatcher, RecursiveMode, Watcher};

use self::places::{Places, Stamps, Wanted};
use self::reloader::Reloader;
use self::timing::{Retry, Shared};
use crate::config::Config;
use crate::log::Log;
use crate::real_path::shown;
use crate::site::Site;

/// As much as the main thread has, which reads the site at the start.
const STACK: usize = 8 * 1024 * 1024;

/// How often to try to watch a folder. One inside it may just be going away.
const TRIES: usize = 3;

/// How often to compare the files with what they were.
const CHECK: Duration = Duration::from_secs(3);

/// How long to wait for an old watcher to end.
const END: Duration = Duration::from_secs(1);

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
    stamps: Stamps,
    watcher: FileWatcher,
    problems: Vec<String>,
}

impl Prepared {
    pub(crate) fn new(root: PathBuf, log: Log) -> Result<Prepared> {
        let (cfg, _) = Config::load(&root)?;
        let places = Wanted::new(&root, &cfg).find();
        let shared = Arc::new(Shared::new(places.clone(), log.clone()));
        let Armed { watcher, problems } = arm(&shared, &places);
        let watcher = watcher.ok_or_else(|| anyhow!("{}", problems.join("\n")))?;
        log.lines("watch", &problems);
        log.lines("watch", places.note().as_slice());
        Ok(Prepared {
            root,
            log,
            shared,
            stamps: places.stamps(),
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
        let files = site.load().theme_files().clone();
        self.shared.use_theme_files(files);
        let is_fine = self.problems.is_empty() && !site.load().needs_retry();
        Reloader {
            warnings: site.load().warnings.clone(),
            site,
            root: self.root,
            log: self.log,
            shared: self.shared,
            seen: self.places.clone(),
            places: self.places,
            stamps: self.stamps,
            next_check: Instant::now() + CHECK,
            watcher: Some(self.watcher),
            failure: None,
            retry: (!is_fine).then(|| Retry::after(None, Instant::now())),
            problems: self.problems,
            retired: Vec::new(),
        }
    }
}

/// A watcher, and what tells that it is gone.
struct FileWatcher {
    watcher: RecommendedWatcher,
    /// Closed once the watcher has let go of everything.
    is_gone: Receiver<()>,
}

/// Something which takes a moment to let go of what it holds.
trait End {
    /// Waits for that.
    fn end(self);
}

impl End for FileWatcher {
    fn end(self) {
        drop(self.watcher);
        let _ = self.is_gone.recv_timeout(END);
    }
}

/// What came of watching the places. Without a watcher there is a problem.
struct Armed<W = FileWatcher> {
    watcher: Option<W>,
    problems: Vec<String>,
}

/// Watches these places.
fn arm(shared: &Arc<Shared>, places: &Places) -> Armed {
    shared.lock().places = Arc::new(places.clone());
    // Links in the content or a theme can lead anywhere.
    let settings = notify::Config::default().with_follow_symlinks(false);
    let handler = shared.clone();
    let (held, is_gone) = channel::<()>();
    let handler = move |event| {
        // The watcher drops this last.
        let _held = &held;
        handler.notice(event);
    };
    let mut watcher = match RecommendedWatcher::new(handler, settings) {
        Ok(watcher) => watcher,
        Err(e) => {
            return Armed {
                watcher: None,
                problems: vec![format!("nothing new can be watched: {e}")],
            };
        }
    };
    let mut problems = Vec::new();
    for folder in &places.folders {
        let mode = if folder.is_deep {
            RecursiveMode::Recursive
        } else {
            RecursiveMode::NonRecursive
        };
        let mut result = watcher.watch(&folder.real, mode);
        for _ in 1..TRIES {
            if result.is_err() {
                result = watcher.watch(&folder.real, mode);
            }
        }
        if let Err(e) = result {
            problems.push(format!(
                "some changes in {} may need a restart, as it can't be watched: {e}",
                shown(&folder.real)
            ));
        }
    }
    // Only now, so that a folder which comes later is noticed as a change.
    let (known, error) = places.known_folders();
    problems.extend(error.map(|e| format!("some changes may go unnoticed: {e}")));
    shared.lock().known = Arc::new(known);
    Armed {
        watcher: Some(FileWatcher { watcher, is_gone }),
        problems,
    }
}

/// What the tests of this folder share.
#[cfg(test)]
mod testing {
    use std::fs;
    use std::path::Path;

    use super::places::{Places, Wanted};
    use crate::config::Config;

    pub(super) fn write(root: &Path, name: &str, text: &str) {
        let path = root.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    pub(super) fn folder(settings: &str) -> tempfile::TempDir {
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

    pub(super) fn places(root: &Path) -> Places {
        let (cfg, _) = Config::load(root).unwrap();
        Wanted::new(root, &cfg).find()
    }
}
