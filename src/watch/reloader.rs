//! Reads the site again and puts it in place of the old one.

use std::collections::HashSet;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use arc_swap::ArcSwap;
use notify::RecommendedWatcher;

use super::arm;
use super::places::{Change, Places, Wanted};
use super::timing::{Shared, Work};
use crate::config::Config;
use crate::log::Log;
use crate::site::Site;

/// Reads the site, on a thread of its own.
pub(super) struct Reloader {
    pub(super) root: PathBuf,
    pub(super) site: Arc<ArcSwap<Site>>,
    pub(super) log: Log,
    pub(super) shared: Arc<Shared>,
    /// Those which are watched.
    pub(super) places: Places,
    /// Those which were there at the last look.
    pub(super) seen: Places,
    pub(super) watcher: RecommendedWatcher,
    /// What is wrong with the watching, and with the site. Both are in the log
    /// already.
    pub(super) problems: Vec<String>,
    pub(super) warnings: Vec<String>,
    /// Old sites which a request may still use. Freeing a large one takes a
    /// while, so no request should be the last to have it.
    pub(super) retired: Vec<Arc<Site>>,
}

impl Reloader {
    pub(super) fn work(&mut self, work: Work) {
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

    pub(super) fn look(&mut self) {
        let found = self.places.wanted.find();
        if found != self.seen {
            self.seen = found;
            self.shared.add(Change::Folders);
        }
    }

    pub(super) fn reload(&mut self, has_folders: bool) {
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

    pub(super) fn failed(&self, reason: &str) {
        let msg = format!(
            "failed, so the site stays as it was, and its old rules still decide which files are \
             private: {reason}"
        );
        self.log.line("reload", &msg);
    }

    /// Watches the places in the current settings, if there is a need to.
    pub(super) fn watch_again(&mut self, has_folders: bool) {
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
pub(super) fn new_lines(old: &[String], lines: &[String]) -> Vec<String> {
    let old: HashSet<&String> = old.iter().collect();
    let new = lines.iter().filter(|line| !old.contains(line));
    new.cloned().collect()
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::super::Prepared;
    use super::super::testing::{folder, write};
    use super::*;
    use crate::log::tests::Kept;

    const LIMIT: Duration = Duration::from_secs(20);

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
