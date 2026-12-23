//! When to read the site: once the changes pause, and one time after another.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use notify::Event;

use super::places::{Change, Places, can_matter};
use crate::log::Log;

/// How long nothing may change before the site is read.
const QUIET: Duration = Duration::from_millis(200);

/// How long changes that don't end can put it off.
const LATEST: Duration = Duration::from_secs(2);

/// How often to look for places which are new or were replaced.
const LOOK: Duration = Duration::from_secs(1);

/// The longest time between two tries after something failed.
const LONGEST: Duration = Duration::from_secs(30);

/// How many files that the site doesn't use to keep in mind.
const OTHERS: usize = 1000;

/// Changes since the site was last read.
#[derive(Debug, Default)]
pub(super) struct Pending {
    /// When the first and the last came.
    pub(super) times: Option<(Instant, Instant)>,
    pub(super) has_folders: bool,
}

impl Pending {
    pub(super) fn add(&mut self, change: Change, now: Instant) {
        if change != Change::Nothing {
            let first = self.times.map_or(now, |(first, _)| first);
            self.times = Some((first, now));
            self.has_folders |= change == Change::Folders;
        }
    }

    /// When to read the site.
    pub(super) fn due(&self) -> Option<Instant> {
        let (first, last) = self.times?;
        Some((last + QUIET).min(first + LATEST))
    }
}

/// When to try again after something failed that may be over soon.
#[derive(Debug, Clone, Copy)]
pub(super) struct Retry {
    pub(super) at: Instant,
    delay: Duration,
}

impl Retry {
    /// Waits twice as long as `before`, the last one in a row.
    pub(super) fn after(before: Option<Retry>, now: Instant) -> Retry {
        let delay = before.map_or(LOOK, |before| (before.delay * 2).min(LONGEST));
        Retry {
            at: now + delay,
            delay,
        }
    }
}

/// What the watcher's thread and the one which reads the site share.
pub(super) struct Shared {
    pub(super) state: Mutex<State>,
    pub(super) wake: Condvar,
    pub(super) log: Log,
}

pub(super) struct State {
    pub(super) pending: Pending,
    pub(super) places: Arc<Places>,
    /// The folders and links that were in these places. Once something is
    /// gone, nothing else tells whether it was a folder.
    pub(super) known: Arc<HashSet<PathBuf>>,
    /// The theme's files which the site uses, besides those which always count.
    theme_files: HashSet<PathBuf>,
    /// Other files of themes which changed since the site was last read. It may
    /// have just begun to use one.
    other_files: HashSet<PathBuf>,
    pub(super) closed: bool,
}

/// What the thread has to do.
#[derive(Debug, PartialEq)]
pub(super) enum Work {
    Reload {
        has_folders: bool,
    },
    /// See whether the places are still the same.
    Look,
}

impl Shared {
    pub(super) fn new(places: Places, log: Log) -> Shared {
        Shared {
            state: Mutex::new(State {
                pending: Pending::default(),
                places: Arc::new(places),
                known: Arc::default(),
                theme_files: HashSet::new(),
                other_files: HashSet::new(),
                closed: false,
            }),
            wake: Condvar::new(),
            log,
        }
    }

    pub(super) fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) fn add(&self, change: Change) {
        if change != Change::Nothing {
            self.lock().pending.add(change, Instant::now());
            self.wake.notify_all();
        }
    }

    /// What a change to these files of a theme means.
    fn theme_change(&self, paths: Vec<PathBuf>) -> Change {
        let mut state = self.lock();
        if paths.iter().any(|path| state.theme_files.contains(path)) {
            return Change::Files;
        }
        state.other_files.extend(paths);
        if state.other_files.len() > OTHERS {
            // One which the site begins to use may be among them.
            state.other_files.clear();
            return Change::Files;
        }
        Change::Nothing
    }

    /// Notes which files a site uses that was just read. One which changed
    /// meanwhile may have been read before that.
    pub(super) fn use_theme_files(&self, files: HashSet<PathBuf>) {
        let mut state = self.lock();
        let others = std::mem::take(&mut state.other_files);
        let has_changed = !others.is_disjoint(&files);
        state.theme_files = files;
        drop(state);
        if has_changed {
            self.add(Change::Files);
        }
    }

    /// Takes what the watcher says.
    pub(super) fn notice(&self, event: notify::Result<Event>) {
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
                match places.change(&event, &known) {
                    Change::ThemeFile => self.theme_change(event.paths),
                    change => change,
                }
            }
        };
        self.add(change);
    }

    /// Does the work when it is time, one after the other, until `closed`.
    pub(super) fn run(&self, mut work: impl FnMut(Work)) {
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

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;

    use notify::EventKind;
    use notify::event::{AccessKind, AccessMode, CreateKind, Flag};

    use super::super::Watching;
    use super::super::testing::{folder, places};
    use super::*;
    use crate::log::tests::Kept;
    use crate::real_path::real_path;

    const LIMIT: Duration = Duration::from_secs(20);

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

    /// A site which begins to use a file may have read it just before it changed.
    #[test]
    fn a_theme_file_counts_once_the_site_uses_it() {
        let root = folder("");
        let shared = Shared::new(places(root.path()), Log::to_stderr());
        let theme = real_path(root.path()).unwrap().join("themes/default");
        let change = |name: &str| {
            let event = Event::new(EventKind::Any).add_path(theme.join(name));
            shared.notice(Ok(event));
            std::mem::take(&mut shared.lock().pending).times.is_some()
        };
        let reads = |names: &[&str]| {
            shared.use_theme_files(names.iter().map(|name| theme.join(name)).collect());
            std::mem::take(&mut shared.lock().pending).times.is_some()
        };
        assert!(!change("a.html") && !change("a.css"));
        assert!(reads(&["a.html"]));
        assert!(!reads(&["a.html"]));
        assert!(change("a.html") && !change("a.css") && !change("b.html"));
        assert!(!reads(&[]));
        assert!(!change("a.html"));
    }

    /// A program may write files with ever new names into a theme.
    #[test]
    fn many_other_files_lead_to_one_reload_and_are_forgotten() {
        let root = folder("");
        let shared = Shared::new(places(root.path()), Log::to_stderr());
        let theme = real_path(root.path()).unwrap().join("themes/default");
        let mut reloads = 0;
        for i in 0..OTHERS * 2 {
            let event = Event::new(EventKind::Any).add_path(theme.join(format!("{i}.css")));
            shared.notice(Ok(event));
            let pending = std::mem::take(&mut shared.lock().pending);
            reloads += usize::from(pending.times.is_some());
            assert!(shared.lock().other_files.len() <= OTHERS);
        }
        assert_eq!(reloads, 1);
    }

    #[test]
    fn tries_get_rarer() {
        let now = Instant::now();
        let mut retry = None;
        let delays = [1, 2, 4, 8, 16, 30, 30].map(|_| {
            let next = Retry::after(retry, now);
            retry = Some(next);
            (next.at - now).as_secs()
        });
        assert_eq!(delays, [1, 2, 4, 8, 16, 30, 30]);
        assert_eq!(Retry::after(None, now).at - now, LOOK);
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
        let content = real_path(root.path()).unwrap().join("content/index.md");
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
}
