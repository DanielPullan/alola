//! What this app put on a target, so that it never touches anything else there.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use super::{Sources, Trouble, hex, write_whole};

/// A file as it was published.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Published {
    pub sha256: String,
    pub size: u64,
    /// The target's time, as it says it. Empty if that isn't known.
    pub time: String,
    /// Whether it was there before the app, and the same. The app never removes it unasked.
    pub is_adopted: bool,
}

/// A file that is on its way.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Sending {
    pub(super) sha256: String,
    pub(super) size: u64,
    /// Whether all of it is there, beside its real name.
    pub(super) is_up: bool,
    /// What it is called until then.
    pub(super) beside: String,
}

/// All that was put on one target.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct List {
    /// By their paths on the target. Empty for Git, which knows this itself.
    pub files: BTreeMap<String, Published>,
    /// The pages that the last whole run was made from.
    pub sources: Sources,
    /// When the last whole run was over, in seconds since 1970.
    pub when: Option<u64>,
    /// The folders that the app made there.
    pub(super) folders: BTreeSet<String>,
    /// What a run that broke may have left.
    pub(super) sending: BTreeMap<String, Sending>,
    place: PathBuf,
    target: String,
}

impl List {
    /// Also says whether there is one that can't be read. That one is kept beside, and an
    /// empty list is safe: what is on the target then counts as somebody else's.
    pub(super) fn load(own: &Path, target: &str) -> (List, bool) {
        let name = &hex(Sha256::digest(target))[..16];
        let place = own.join(format!("list-{name}.json"));
        let empty = List {
            place: place.clone(),
            target: target.to_owned(),
            ..List::default()
        };
        let text = match fs::read(&place) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return (empty, false),
            text => text.unwrap_or_default(),
        };
        let read = serde_json::from_slice(&text)
            .ok()
            .and_then(|value| empty.clone().read(&value));
        match read {
            Some(list) => (list, false),
            None => {
                let _ = fs::copy(&place, place.with_extension("broken"));
                (empty, true)
            }
        }
    }

    fn read(mut self, value: &Value) -> Option<List> {
        if value["version"] != 1 || value["target"] != *self.target {
            return None;
        }
        for (path, file) in value["files"].as_object()? {
            let file = Published {
                sha256: file["sha256"].as_str()?.to_owned(),
                size: file["size"].as_u64()?,
                time: file["time"].as_str()?.to_owned(),
                is_adopted: file["adopted"] == true,
            };
            self.files.insert(path.clone(), file);
        }
        for (path, file) in value["sending"].as_object()? {
            let file = Sending {
                sha256: file["sha256"].as_str()?.to_owned(),
                size: file["size"].as_u64()?,
                is_up: file["up"].as_bool()?,
                beside: file["beside"].as_str()?.to_owned(),
            };
            self.sending.insert(path.clone(), file);
        }
        for folder in value["folders"].as_array()? {
            self.folders.insert(folder.as_str()?.to_owned());
        }
        for (path, sum) in value["sources"].as_object()? {
            self.sources.insert(path.clone(), sum.as_str()?.to_owned());
        }
        self.when = value["when"].as_u64();
        Some(self)
    }

    pub(super) fn save(&self) -> Result<(), Trouble> {
        let files = self.files.iter().map(|(path, file)| {
            let value = json!({
                "sha256": file.sha256,
                "size": file.size,
                "time": file.time,
                "adopted": file.is_adopted,
            });
            (path.clone(), value)
        });
        let sending = self.sending.iter().map(|(path, file)| {
            let value = json!({
                "sha256": file.sha256,
                "size": file.size,
                "up": file.is_up,
                "beside": file.beside,
            });
            (path.clone(), value)
        });
        let value = json!({
            "version": 1,
            "target": self.target,
            "when": self.when,
            "files": files.collect::<Map<_, _>>(),
            "folders": self.folders,
            "sending": sending.collect::<Map<_, _>>(),
            "sources": self.sources,
        });
        write_whole(&self.place, value.to_string().as_bytes())
            .map_err(|e| Trouble::of_file("keep the list of what was published", &e))
    }

    /// A folder on the target has another name now.
    pub(super) fn move_folder(&mut self, from: &str, to: &str) {
        move_paths(&mut self.files, from, to);
        move_paths(&mut self.sending, from, to);
        for file in self.sending.values_mut() {
            file.beside = moved(&file.beside, from, to);
        }
        let folders = std::mem::take(&mut self.folders);
        self.folders = folders.iter().map(|path| moved(path, from, to)).collect();
    }

    /// A whole run is over.
    pub(super) fn finish(&mut self, sources: &Sources) -> Result<(), Trouble> {
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        self.when = now.ok().map(|time| time.as_secs());
        self.sources = sources.clone();
        self.save()
    }
}

/// The path after the folder `from`, or one that it is in, was renamed.
fn moved(path: &str, from: &str, to: &str) -> String {
    match path.strip_prefix(from) {
        Some(rest) if rest.is_empty() || rest.starts_with('/') => format!("{to}{rest}"),
        _ => path.to_owned(),
    }
}

pub(super) fn move_paths<T>(all: &mut BTreeMap<String, T>, from: &str, to: &str) {
    let old = std::mem::take(all);
    *all = old
        .into_iter()
        .map(|(path, it)| (moved(&path, from, to), it))
        .collect();
}
