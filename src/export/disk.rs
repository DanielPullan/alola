//! Names as they are on the disk. Some systems find `cv` as `CV` too, and most web
//! servers don't.

use std::cell::RefCell;
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::rc::Rc;

use unicode_normalization::UnicodeNormalization;

use crate::private_names::folded;

/// The names in a folder, by how they are if case doesn't count.
type Names = HashMap<String, Vec<String>>;

/// The site's folder. Each folder in it is read once.
pub(super) struct Disk {
    root: PathBuf,
    known: RefCell<HashMap<String, Rc<Names>>>,
}

impl Disk {
    pub(super) fn new(root: PathBuf) -> Disk {
        Disk {
            root,
            known: RefCell::default(),
        }
    }

    fn names(&self, folder: &str) -> Rc<Names> {
        if let Some(names) = self.known.borrow().get(folder) {
            return names.clone();
        }
        let mut names = Names::new();
        let entries = fs::read_dir(self.root.join(folder)).into_iter().flatten();
        for entry in entries.flatten() {
            if let Ok(name) = entry.file_name().into_string() {
                names.entry(folded(&name)).or_default().push(name);
            }
        }
        for alike in names.values_mut() {
            alike.sort_unstable();
        }
        let names = Rc::new(names);
        let mut known = self.known.borrow_mut();
        known.insert(folder.to_owned(), names.clone());
        names
    }

    /// The path of what is at `path`, or of what only differs from it by capitals or
    /// accents. `None` if there is neither.
    pub(super) fn find(&self, path: &str) -> Option<String> {
        let mut found = String::new();
        for name in path.split('/') {
            if ["", ".", ".."].contains(&name) {
                return None;
            }
            let names = self.names(&found);
            let alike = names.get(&folded(name))?;
            let is_same = |other: &&String| other.nfc().eq(name.nfc());
            let real = alike.iter().find(is_same).or(alike.first())?;
            if !found.is_empty() {
                found.push('/');
            }
            found += real;
        }
        Some(found)
    }

    /// Whether this is there, with the same letters.
    pub(super) fn has(&self, path: &str) -> bool {
        self.find(path)
            .is_some_and(|found| found.nfc().eq(path.nfc()))
    }

    /// The path of what is there with other capitals.
    pub(super) fn other_case(&self, path: &str) -> Option<String> {
        self.find(path).filter(|found| !found.nfc().eq(path.nfc()))
    }
}
