//! Reads the site again and puts it in place of the old one.

use std::collections::HashSet;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use arc_swap::ArcSwap;
use jiff::Timestamp;
use notify::{Event, EventKind};

use super::places::{Change, Places, Stamps, Wanted};
use super::timing::{Retry, Shared, Work};
use super::{Armed, CHECK, End, FileWatcher, arm};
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
    /// The files in them as they were just before the site was read.
    pub(super) stamps: Stamps,
    /// When to compare them again.
    pub(super) next_check: Instant,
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
            Work::Reload { has_folders } => self.attempt(has_folders, None, false),
        }
        self.retired.retain(|site| Arc::strong_count(site) > 1);
    }

    fn look(&mut self) {
        let found = self.places.wanted.find();
        if found != self.seen {
            self.seen = found;
            self.shared.add(Change::Folders);
        }
        if self.next_check <= Instant::now() {
            self.check();
        }
        // Another try reads the dates again too.
        let is_due = match self.retry {
            Some(retry) => retry.at <= Instant::now(),
            None => {
                let next = self.site.load().reread_at;
                next.is_some_and(|next| next <= Timestamp::now())
            }
        };
        if is_due {
            self.attempt(false, self.retry, true);
        }
    }

    /// Finds changes that the system hasn't told of. It may still do so, and
    /// then the site is read once more.
    fn check(&mut self) {
        let start = Instant::now();
        let stamps = self.places.stamps();
        let old = std::mem::replace(&mut self.stamps, stamps);
        let gone = old.keys().filter(|path| !self.stamps.contains_key(*path));
        let other = self
            .stamps
            .iter()
            .filter(|(path, is)| old.get(*path) != Some(*is));
        for path in gone.chain(other.map(|(path, _)| path)) {
            let event = Event::new(EventKind::Any).add_path(path.clone());
            self.shared.notice(Ok(event));
        }
        // At most a fiftieth of the time, however many files there are.
        self.next_check = Instant::now() + CHECK.max(start.elapsed() * 50);
    }

    /// Reads the site, and plans another try if it is needed. `retry` is what
    /// led to this one. `is_quiet` says that no file has changed.
    fn attempt(&mut self, has_folders: bool, retry: Option<Retry>, is_quiet: bool) {
        let reload = AssertUnwindSafe(|| self.reload(has_folders, is_quiet));
        let result = catch_unwind(reload);
        let failure = result
            .unwrap_or_else(|_| Err("it stopped with a panic".into()))
            .err();
        if let Some(reason) = &failure
            && self.failure != failure
        {
            let msg = format!(
                "failed, so the site stays as it was, and its old rules still decide which files \
                 are private. It is tried again: {reason}"
            );
            self.log.line("reload", &msg);
        }
        let is_whole = failure.is_none() && !self.site.load().needs_retry();
        self.failure = failure;
        let is_fine = is_whole && self.problems.is_empty();
        self.retry = (!is_fine).then(|| Retry::after(retry, Instant::now()));
    }

    fn reload(&mut self, has_folders: bool, is_quiet: bool) -> Result<(), String> {
        let start = Instant::now();
        // First watch, then read. So no change can fall in between.
        self.watch_again(has_folders);
        self.stamps = self.places.stamps();
        let running = self.site.load_full();
        let site = running.reload().map_err(|e| format!("{e:#}"))?;
        let mut known = running.said();
        drop(running);
        known.extend_from_slice(&self.warnings);
        if Wanted::new(&self.root, &site.cfg) != self.places.wanted {
            // The settings changed after the places were found.
            self.shared.add(Change::Folders);
        }
        // One which finds what the last one did is no news.
        let is_news = !is_quiet || self.failure.is_some() || self.warnings != site.warnings;
        self.log
            .lines("warning", &new_lines(&known, &site.warnings));
        self.warnings.clone_from(&site.warnings);
        let (time, pages) = (start.elapsed().as_millis(), site.pages.len());
        let mut msg = format!("done in {time} ms, pages: {pages}");
        if site.keeps_theme() {
            msg += ", with the theme from before";
        }
        self.shared.use_theme_files(site.theme_files().clone());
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

    /// A request has logged it before the site is read again.
    #[test]
    fn an_htaccess_that_cannot_be_read_is_logged_once() {
        let root = folder("");
        write(root.path(), "assets/a.css", "a");
        let site = Arc::new(ArcSwap::from_pointee(Site::load(root.path()).unwrap()));
        let kept = Kept::default();
        let log = Log::new(kept.clone(), 100);
        let prepared = Prepared::new(root.path().to_owned(), log.clone()).unwrap();
        let mut reloader = prepared.reloader(site.clone());
        std::fs::create_dir(root.path().join("assets/.htaccess")).unwrap();
        assert!(!site.load().sends("/assets/a.css"));
        assert_eq!(site.load().news().len(), 1);
        for _ in 0..2 {
            reloader.work(Work::Reload { has_folders: false });
            assert!(site.load().warnings.join("").contains("assets/.htaccess"));
            assert!(site.load().news().is_empty());
        }
        log.finish(LIMIT);
        assert!(!kept.text().contains("warning"), "{}", kept.text());
    }

    /// The date of the page is counted from today, and nothing tells that a new
    /// day began but the clock.
    #[test]
    fn dates_that_move_are_read_again_when_it_is_time() {
        let root = folder("");
        write(
            root.path(),
            "content/a.md",
            "---\nDate: 7 July, 2016\n---\n",
        );
        let mut old = Site::load(root.path()).unwrap();
        assert!(old.reread_at.is_some_and(|next| next > Timestamp::now()));
        old.reread_at = Some(Timestamp::now() + Duration::from_secs(3600));
        let site = Arc::new(ArcSwap::from_pointee(old));
        let kept = Kept::default();
        let log = Log::new(kept.clone(), 100);
        let prepared = Prepared::new(root.path().to_owned(), log.clone()).unwrap();
        let mut reloader = prepared.reloader(site.clone());
        let before = site.load_full();
        reloader.work(Work::Look);
        assert!(Arc::ptr_eq(&before, &site.load()));

        let mut old = Site::load(root.path()).unwrap();
        old.reread_at = Some(Timestamp::now());
        site.store(Arc::new(old));
        let before = site.load_full();
        reloader.work(Work::Look);
        assert!(!Arc::ptr_eq(&before, &site.load()));
        assert!(
            site.load()
                .reread_at
                .is_some_and(|next| next > Timestamp::now())
        );
        log.finish(LIMIT);
        // Nobody wants to read of it each time.
        assert_eq!(kept.text(), "");
    }

    /// The system can tell of a change much later, or never.
    #[test]
    fn a_change_that_nothing_tells_of_is_found() {
        let root = folder("");
        write(root.path(), "content/sub/a.md", "a");
        write(root.path(), "themes/default/a.css", "a");
        let site = Site::load(root.path()).unwrap();
        let site = Arc::new(ArcSwap::from_pointee(site));
        let log = Log::new(Kept::default(), 100);
        let prepared = Prepared::new(root.path().to_owned(), log).unwrap();
        let mut reloader = prepared.reloader(site.clone());
        // Nothing tells of any change from here on.
        reloader.watcher.take().unwrap().end();
        std::mem::take(&mut reloader.shared.lock().pending);
        let look = |reloader: &mut Reloader| {
            reloader.next_check = Instant::now();
            reloader.work(Work::Look);
            let pending = std::mem::take(&mut reloader.shared.lock().pending);
            pending.times.map(|_| pending.has_folders)
        };
        assert_eq!(look(&mut reloader), None);
        let path = |name: &str| root.path().join(name);
        write(root.path(), "content/index.md", "Edited");
        assert_eq!(look(&mut reloader), Some(false));
        assert_eq!(look(&mut reloader), None);
        write(
            root.path(),
            "themes/default/index.twig",
            "new {{ content }}",
        );
        assert_eq!(look(&mut reloader), Some(false));
        write(root.path(), "config/b.yml", "a: 1");
        assert_eq!(look(&mut reloader), Some(false));
        std::fs::remove_file(path("content/sub/a.md")).unwrap();
        assert_eq!(look(&mut reloader), Some(false));
        write(root.path(), "content/new/b.md", "b");
        assert_eq!(look(&mut reloader), Some(true));
        // The site doesn't use these.
        write(root.path(), "themes/default/a.css", "other");
        write(root.path(), "content/a.png", "other");
        write(root.path(), "content/.a.md", "other");
        assert_eq!(look(&mut reloader), None);
        // Not each time, and what a reload has read is no news.
        write(root.path(), "content/index.md", "Edited again");
        reloader.work(Work::Look);
        assert!(reloader.shared.lock().pending.times.is_none());
        reloader.work(Work::Reload { has_folders: false });
        reloader.watcher.take();
        std::mem::take(&mut reloader.shared.lock().pending);
        assert_eq!(look(&mut reloader), None);
    }

    /// Looks again and again, as the thread does, but without the changes that
    /// the watcher notices. So only another try can help.
    #[cfg(unix)]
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

    /// Nothing tells that the file was mended, as it is behind a link to a
    /// hidden folder or from another name.
    #[cfg(unix)]
    #[test]
    fn a_mended_file_which_is_not_watched_is_read_after_a_while() {
        use std::os::unix::fs::symlink;
        for (link, target, file) in [
            (
                "themes/default/pico-theme.yml",
                "real.yml",
                "themes/default/real.yml",
            ),
            ("themes/default", ".rel/v1", "themes/.rel/v1/pico-theme.yml"),
        ] {
            let root = folder("");
            let link = root.path().join(link);
            let moved = link.parent().unwrap().join(target);
            std::fs::create_dir_all(moved.parent().unwrap()).unwrap();
            std::fs::rename(&link, moved).unwrap();
            symlink(target, &link).unwrap();
            let site = Site::load(root.path()).unwrap();
            let site = Arc::new(ArcSwap::from_pointee(site));
            let kept = Kept::default();
            let log = Log::new(kept.clone(), 100);
            let prepared = Prepared::new(root.path().to_owned(), log.clone()).unwrap();
            let mut reloader = prepared.reloader(site.clone());
            let look_soon = |reloader: &mut Reloader| {
                if let Some(retry) = &mut reloader.retry {
                    retry.at = Instant::now();
                }
                reloader.work(Work::Look);
            };

            write(root.path(), file, "a: [");
            write(root.path(), "content/index.md", "Edited");
            reloader.work(Work::Reload { has_folders: false });
            look_soon(&mut reloader);
            log.finish(LIMIT);
            let text = kept.text();
            assert_eq!(text.matches("reload: failed").count(), 1, "{text}");
            write(root.path(), file, "api_version: 3");
            look_soon(&mut reloader);
            assert_eq!(site.load().pages[0].raw_content, "Edited", "{file}");
            assert!(reloader.retry.is_none(), "{file}");
        }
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
