//! Reads the site again and puts it in place of the old one.

use std::collections::HashSet;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use anyhow::Result;
use arc_swap::ArcSwap;

use super::places::{Change, Places, Wanted};
use super::timing::{Retry, Shared, Work};
use super::{Armed, End, FileWatcher, arm};
use crate::config::Config;
use crate::log::Log;
use crate::site::{Site, is_unread};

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
    pub(super) watcher: Option<FileWatcher>,
    /// What is wrong with the watching, and with the site. Both are in the log
    /// already.
    pub(super) problems: Vec<String>,
    pub(super) warnings: Vec<String>,
    /// Why the last reload failed, if it did.
    pub(super) failure: Option<String>,
    /// When to read the site again, although nothing changed.
    pub(super) retry: Option<Retry>,
    /// Old sites which a request may still use. Freeing a large one takes a
    /// while, so no request should be the last to have it.
    pub(super) retired: Vec<Arc<Site>>,
}

impl Reloader {
    pub(super) fn work(&mut self, work: Work) {
        match work {
            Work::Look => self.look(),
            Work::Reload { has_folders } => self.attempt(has_folders, None),
        }
        self.retired.retain(|site| Arc::strong_count(site) > 1);
    }

    fn look(&mut self) {
        let found = self.places.wanted.find();
        if found != self.seen {
            self.seen = found;
            self.shared.add(Change::Folders);
        }
        if self.retry.is_some_and(|retry| retry.at <= Instant::now()) {
            self.attempt(false, self.retry);
        }
    }

    /// Reads the site, and plans another try if it is needed. `retry` is what
    /// led to this one.
    fn attempt(&mut self, has_folders: bool, retry: Option<Retry>) {
        let is_retry = retry.is_some();
        let reload = AssertUnwindSafe(|| self.reload(has_folders, is_retry));
        let result = catch_unwind(reload);
        let (failure, may_pass) = match result {
            Ok(Ok(())) => (None, self.site.load().needs_retry()),
            Ok(Err(e)) => (Some(format!("{e:#}")), is_unread(&e)),
            Err(_) => (Some("it stopped with a panic".into()), false),
        };
        let needs_retry = may_pass || !self.problems.is_empty();
        self.retry = needs_retry.then(|| Retry::after(retry, Instant::now()));
        if let Some(reason) = &failure
            && self.failure != failure
        {
            let next = if needs_retry {
                "It is tried again"
            } else {
                "The next change is read again"
            };
            let msg = format!(
                "failed, so the site stays as it was, and its old rules still decide which files \
                 are private. {next}: {reason}"
            );
            self.log.line("reload", &msg);
        }
        self.failure = failure;
    }

    fn reload(&mut self, has_folders: bool, is_retry: bool) -> Result<()> {
        let start = Instant::now();
        // First watch, then read. So no change can fall in between.
        self.watch_again(has_folders);
        let running = self.site.load_full();
        let site = running.reload()?;
        drop(running);
        if Wanted::new(&self.root, &site.cfg) != self.places.wanted {
            // The settings changed after the places were found.
            self.shared.add(Change::Folders);
        }
        // Another try which finds what the last one did is no news.
        let is_news = !is_retry || self.failure.is_some() || self.warnings != site.warnings;
        self.log
            .lines("warning", &new_lines(&self.warnings, &site.warnings));
        self.warnings.clone_from(&site.warnings);
        let (time, pages) = (start.elapsed().as_millis(), site.pages.len());
        let mut msg = format!("done in {time} ms, pages: {pages}");
        if site.keeps_theme() {
            msg += ", with the theme from before";
        }
        self.retired.push(self.site.swap(Arc::new(site)));
        if is_news {
            self.log.line("reload", &msg);
        }
        Ok(())
    }

    /// Watches the places in the current settings, if there is a need to.
    fn watch_again(&mut self, has_folders: bool) {
        // With broken settings, those from before still say where to look.
        let wanted = match Config::load(&self.root) {
            Ok((cfg, _)) => Wanted::new(&self.root, &cfg),
            Err(_) => self.places.wanted.renew(),
        };
        let places = wanted.find();
        self.seen = places.clone();
        let is_fine = places == self.places && self.problems.is_empty();
        if is_fine && !has_folders {
            return;
        }
        let problems = replace(&mut self.watcher, &self.problems, || {
            arm(&self.shared, &places)
        });
        let note = places
            .note()
            .filter(|_| places.note() != self.places.note());
        let mut lines = new_lines(&self.problems, &problems);
        lines.extend(note);
        self.log.lines("watch", &lines);
        self.places = places;
        self.problems = problems;
    }
}

/// Puts a new watcher in the place of the old one, and gives its problems. If
/// there is none, the old one stays.
fn replace<W: End>(
    watcher: &mut Option<W>,
    old_problems: &[String],
    mut arm: impl FnMut() -> Armed<W>,
) -> Vec<String> {
    let mut armed = arm();
    if !new_lines(old_problems, &armed.problems).is_empty()
        && let Some(old) = watcher.take()
    {
        // The system may not have enough for both at once.
        if let Some(new) = armed.watcher {
            new.end();
        }
        old.end();
        armed = arm();
    }
    if armed.watcher.is_some() {
        *watcher = armed.watcher;
    }
    armed.problems
}

/// Those of `lines` which aren't in `old`.
fn new_lines(old: &[String], lines: &[String]) -> Vec<String> {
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

    /// Looks again and again, as the thread does, but without the changes that
    /// the watcher notices. So only another try can help.
    fn look_until(reloader: &mut Reloader, limit: Duration, is_done: impl Fn() -> bool) -> bool {
        let start = Instant::now();
        while !is_done() && start.elapsed() < limit {
            reloader.work(Work::Look);
            std::thread::sleep(Duration::from_millis(20));
        }
        is_done()
    }

    #[cfg(unix)]
    #[test]
    fn a_failed_reload_is_tried_again_and_logged_once() {
        let root = folder("");
        let site = Site::load(root.path()).unwrap();
        let site = Arc::new(ArcSwap::from_pointee(site));
        let kept = Kept::default();
        let log = Log::new(kept.clone(), 100);
        let prepared = Prepared::new(root.path().to_owned(), log.clone()).unwrap();
        let mut reloader = prepared.reloader(site.clone());

        // It leads nowhere yet.
        let link = root.path().join("config/a.yml");
        std::os::unix::fs::symlink("../later.yml", &link).unwrap();
        let has_folders = false;
        reloader.work(Work::Reload { has_folders });
        look_until(&mut reloader, Duration::from_millis(3500), || false);
        log.finish(LIMIT);
        let text = kept.text();
        assert_eq!(text.matches("reload: failed").count(), 1, "{text}");
        assert!(text.contains("It is tried again"), "{text}");

        std::fs::remove_file(&link).unwrap();
        write(root.path(), "config/a.yml", "site_title: Later");
        let is_done = || site.load().cfg.site_title == "Later";
        assert!(look_until(&mut reloader, LIMIT, is_done));
        log.finish(LIMIT);
        assert!(kept.text().contains("reload: done"), "{}", kept.text());
    }

    /// Only an edit can help, and that is noticed.
    #[test]
    fn what_is_wrong_in_a_file_is_not_tried_again() {
        for (name, text) in [
            ("config/config.yml", &b"a: ["[..]),
            ("config/config.yml", b"a: \xff"),
            ("themes/default/pico-theme.yml", b"a: ["),
        ] {
            let root = folder("");
            let site = Site::load(root.path()).unwrap();
            let site = Arc::new(ArcSwap::from_pointee(site));
            let kept = Kept::default();
            let log = Log::new(kept.clone(), 100);
            let prepared = Prepared::new(root.path().to_owned(), log.clone()).unwrap();
            let mut reloader = prepared.reloader(site);
            std::fs::write(root.path().join(name), text).unwrap();
            reloader.work(Work::Reload { has_folders: false });
            log.finish(LIMIT);
            let log = kept.text();
            assert!(log.contains("reload: failed"), "{name}: {log}");
            assert!(!log.contains("tried again"), "{name}: {log}");
            assert!(reloader.retry.is_none(), "{name}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_theme_folder_which_can_not_be_read_is_tried_again() {
        use std::os::unix::fs::PermissionsExt;
        let root = folder("");
        let site = Site::load(root.path()).unwrap();
        let site = Arc::new(ArcSwap::from_pointee(site));
        let log = Log::new(Kept::default(), 100);
        let prepared = Prepared::new(root.path().to_owned(), log).unwrap();
        let mut reloader = prepared.reloader(site);
        let parts = root.path().join("themes/default/parts");
        std::fs::create_dir(&parts).unwrap();
        let set_mode = |mode| {
            let mode = std::fs::Permissions::from_mode(mode);
            std::fs::set_permissions(&parts, mode).unwrap();
        };
        set_mode(0);
        if std::fs::read_dir(&parts).is_ok() {
            // The administrator can read everything.
            return;
        }
        reloader.work(Work::Reload { has_folders: false });
        set_mode(0o755);
        assert!(reloader.problems.is_empty(), "{:?}", reloader.problems);
        assert!(reloader.failure.is_some());
        assert!(reloader.retry.is_some());
    }

    #[cfg(unix)]
    #[test]
    fn a_file_which_can_not_be_read_is_tried_again() {
        use std::os::unix::fs::PermissionsExt;
        for name in ["content/a.md", "themes/default/a.twig"] {
            let root = folder("");
            write(root.path(), name, "a");
            write(root.path(), "content/b.md", "---\na: [\n---\n");
            let set_mode = |mode| {
                let mode = std::fs::Permissions::from_mode(mode);
                std::fs::set_permissions(root.path().join(name), mode).unwrap();
            };
            set_mode(0);
            if std::fs::read(root.path().join(name)).is_ok() {
                // The administrator can read everything.
                return;
            }
            // Also if it is so from the start.
            let site = Site::load(root.path()).unwrap();
            let site = Arc::new(ArcSwap::from_pointee(site));
            let kept = Kept::default();
            let log = Log::new(kept.clone(), 100);
            let prepared = Prepared::new(root.path().to_owned(), log.clone()).unwrap();
            let mut reloader = prepared.reloader(site.clone());
            look_until(&mut reloader, Duration::from_millis(1500), || false);
            log.finish(LIMIT);
            assert_eq!(kept.text(), "", "{name}");

            set_mode(0o644);
            let warns = |part| site.load().warnings.iter().any(|w| w.contains(part));
            let is_done = || !warns("cannot read");
            assert!(look_until(&mut reloader, LIMIT, is_done), "{name}");
            // What is wrong with the other page won't pass by itself.
            assert!(warns("b.md"));
            let before = site.load_full();
            look_until(&mut reloader, Duration::from_millis(1500), || false);
            assert!(Arc::ptr_eq(&before, &site.load()), "{name}");
        }
    }

    #[test]
    fn a_site_with_broken_settings_stays_as_it_was() {
        let root = folder("site_title: Old");
        let site = Site::load(root.path()).unwrap();
        let site = Arc::new(ArcSwap::from_pointee(site));
        let kept = Kept::default();
        let log = Log::new(kept.clone(), 100);
        let prepared = Prepared::new(root.path().to_owned(), log).unwrap();
        let _watching = prepared.start(site.clone()).unwrap();
        let wait_for = |is_done: &dyn Fn() -> bool| {
            let start = Instant::now();
            while !is_done() {
                assert!(start.elapsed() < LIMIT, "{}", kept.text());
                std::thread::sleep(Duration::from_millis(10));
            }
        };
        write(root.path(), "config/config.yml", "a: [");
        write(root.path(), "content/new.md", "New");
        wait_for(&|| kept.text().contains("config.yml:1"));
        assert!(kept.text().contains("reload: failed"));
        assert_eq!(site.load().cfg.site_title, "Old");
        assert!(kept.text().contains("which files are private"));
        write(root.path(), "config/config.yml", "site_title: New");
        wait_for(&|| site.load().cfg.site_title == "New" && site.load().pages.len() == 2);
    }

    /// Counts what is in use, as the system does.
    struct Fake(std::rc::Rc<std::cell::Cell<usize>>);

    impl End for Fake {
        fn end(self) {
            self.0.set(self.0.get() - 1);
        }
    }

    #[test]
    fn a_new_watcher_gets_what_the_old_one_held() {
        let used = std::rc::Rc::new(std::cell::Cell::new(1));
        for (limit, old_problems, wanted, tries) in [
            (2, vec![], "", 1),
            // Only one fits, so the old one has to go first.
            (1, vec![], "", 2),
            // It is known that there isn't enough.
            (0, vec!["full".to_owned()], "full", 1),
            (0, vec![], "full", 2),
        ] {
            used.set(1);
            let mut watcher = Some(Fake(used.clone()));
            let mut count = 0;
            let problems = replace(&mut watcher, &old_problems, || {
                count += 1;
                used.set(used.get() + 1);
                let is_full = used.get() > limit;
                Armed {
                    watcher: Some(Fake(used.clone())),
                    problems: if is_full { vec!["full".into()] } else { vec![] },
                }
            });
            assert_eq!(
                (problems.join(""), count),
                (wanted.into(), tries),
                "{limit}"
            );
            assert!(watcher.is_some());
        }
    }
}
