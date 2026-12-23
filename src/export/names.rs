//! The files of an export, and which of their names get in each other's way.

use std::collections::HashMap;

use crate::private_names::folded;
use crate::windows;

/// The names in use. A name is a path in the export with `/` in it.
#[derive(Default)]
pub(super) struct Names {
    /// By the name as a system sees it for which `A` and `a` are the same.
    used: HashMap<String, Use>,
}

struct Use {
    name: String,
    is_folder: bool,
}

/// What came of using a name.
#[derive(Debug, PartialEq)]
pub(super) enum Claim {
    Free,
    /// Something is there which differs only by capitals or accents.
    Alike(String),
    /// Something is there.
    Taken(String),
}

impl Names {
    /// Takes the name of a file, unless something has it.
    pub(super) fn claim(&mut self, file: &str) -> Claim {
        let folders = file.match_indices('/').map(|(at, _)| (&file[..at], true));
        let parts: Vec<(&str, bool)> = folders.chain([(file, false)]).collect();
        let mut alike = None;
        for &(name, is_folder) in &parts {
            let Some(other) = self.used.get(&folded(name)) else {
                continue;
            };
            let is_same = other.name == name;
            if is_same && !(is_folder && other.is_folder) {
                return Claim::Taken(other.name.clone());
            }
            if !is_same && alike.is_none() {
                alike = Some(other.name.clone());
            }
        }
        for (name, is_folder) in parts {
            self.used.entry(folded(name)).or_insert_with(|| Use {
                name: name.to_owned(),
                is_folder,
            });
        }
        alike.map_or(Claim::Free, Claim::Alike)
    }
}

/// Whether Windows can have a file with this name, which is a path with `/` in it.
pub(super) fn fits_windows(file: &str) -> bool {
    file.split('/').all(windows::fits)
}
