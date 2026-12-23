//! The files of an export, and which of their names get in each other's way.

use std::collections::{HashMap, HashSet};

use crate::private_names::folded;

/// Names that Windows keeps for devices, also with an ending.
const DEVICES: [&str; 4] = ["aux", "con", "nul", "prn"];

/// The names in use. A name is a path in the export with `/` in it.
#[derive(Default)]
pub(super) struct Names {
    /// By the name as a system sees it for which `A` and `a` are the same.
    used: HashMap<String, Use>,
    /// The files that visitors see in the place of a page. They count as linked.
    pub(super) before_pages: HashSet<String>,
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

/// Whether Windows can have a file with this name.
pub(super) fn fits_windows(file: &str) -> bool {
    file.split('/').all(|name| {
        let stem = name
            .split('.')
            .next()
            .unwrap_or("")
            .trim_end()
            .to_lowercase();
        let is_port = ["com", "lpt"].iter().any(|port| {
            stem.strip_prefix(port)
                .is_some_and(|number| number.len() == 1 && ("1"..="9").contains(&number))
        });
        !name.contains(['<', '>', ':', '"', '\\', '|', '?', '*'])
            && !name.contains(char::is_control)
            && !name.ends_with(['.', ' '])
            && !DEVICES.contains(&&*stem)
            && !is_port
    })
}
