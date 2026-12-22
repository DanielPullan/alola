//! Hot reload: reads a site again when its files change.
//!
//! The system tells which files change. It can't tell of a folder which isn't
//! there yet, or of a link on the way to one. So the few places themselves are
//! also looked at once a second.

mod places;
mod reloader;
mod timing;

use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{Context, Result};
use arc_swap::ArcSwap;
use notify::{RecommendedWatcher, RecursiveMode, Watcher};

use self::places::{Kind, Places, Wanted};
use self::reloader::Reloader;
use self::timing::Shared;
use crate::config::Config;
use crate::log::Log;
use crate::site::Site;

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
