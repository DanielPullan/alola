//! A folder on this computer.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use super::plan::{Going, Kind, Made, Place, Seen, There};
use super::run::Stop;
use super::{Tested, Trouble, sum_of};

pub(super) struct Folder {
    folder: PathBuf,
    stop: Stop,
}

impl Folder {
    pub(super) fn new(folder: &Path, site: &Path, stop: &Stop) -> Result<Folder, Trouble> {
        if !folder.is_absolute() {
            return Err(Trouble::new(
                "settings",
                "The folder has to be given as a whole path.",
                "Choose it from the list of folders.",
            ));
        }
        let real = match fs::canonicalize(folder) {
            Err(e) if e.kind() == ErrorKind::NotFound => {
                return Err(Trouble::new(
                    "no_folder",
                    format!("The folder {} isn't there.", folder.display()),
                    "Make it first, or connect the drive that it is on.",
                ));
            }
            real => real.map_err(|e| Trouble::of_file("use the folder", &e))?,
        };
        if !real.is_dir() {
            return Err(Trouble::new(
                "no_folder",
                format!("{} is a file, not a folder.", folder.display()),
                "Choose a folder.",
            ));
        }
        let site = fs::canonicalize(site).unwrap_or(site.to_owned());
        if real.starts_with(&site) || site.starts_with(&real) {
            return Err(Trouble::new(
                "settings",
                "The finished site can't go into the folder of the site itself, or around it.",
                "Choose a folder beside it.",
            ));
        }
        Ok(Folder {
            folder: real,
            stop: stop.clone(),
        })
    }

    fn at(&self, path: &str) -> PathBuf {
        // Name by name, as Windows doesn't take `/` in all paths.
        path.split('/')
            .filter(|name| !name.is_empty())
            .fold(self.folder.clone(), |place, name| place.join(name))
    }

    pub(super) fn test(&self) -> Result<Tested, Trouble> {
        let trouble = |e| Trouble::of_file("write into the folder", &e);
        let mut notes = Vec::new();
        if fs::read_dir(&self.folder)
            .map_err(trouble)?
            .next()
            .is_some()
        {
            notes.push(super::NOT_EMPTY.to_owned());
        }
        let name = self.at(&format!(".alola-admin-test-{}", super::random()));
        File::create_new(&name).map_err(trouble)?;
        fs::remove_file(&name).map_err(trouble)?;
        Ok(Tested {
            text: "The app can write into this folder.".into(),
            notes,
        })
    }

    fn send_one(&self, made: &Made, going: &Going) -> Result<(), Trouble> {
        let path = &going.path;
        let trouble = |e| Trouble::of_file(&format!("write {path}"), &e);
        let beside = self.at(&going.beside);
        let mut file = File::create_new(&beside).map_err(trouble)?;
        made.copy(path, &mut file)?;
        file.sync_all().map_err(trouble)
    }
}

/// Does something with each file, and says after each how many are done.
fn each<T>(
    files: &[T],
    stop: &Stop,
    done: &mut dyn FnMut(usize),
    mut work: impl FnMut(&T) -> Result<(), Trouble>,
) -> Result<(), Trouble> {
    for (at, path) in files.iter().enumerate() {
        stop.check()?;
        work(path)?;
        done(at + 1);
    }
    Ok(())
}

impl Place for Folder {
    fn look(&self, folders: &BTreeSet<String>) -> Result<Seen, Trouble> {
        let mut seen = Seen::new();
        for folder in folders {
            self.stop.check()?;
            let place = self.at(folder);
            let trouble = |e| Trouble::of_file(&format!("read {}", place.display()), &e);
            // Not through a link. `in_the_way` finds it in the folder above.
            let is_folder = fs::symlink_metadata(&place).is_ok_and(|about| about.is_dir());
            if !is_folder && !folder.is_empty() {
                continue;
            }
            for entry in fs::read_dir(&place).map_err(trouble)? {
                let entry = entry.map_err(trouble)?;
                let about = entry.metadata().map_err(trouble)?;
                let name = entry.file_name().to_string_lossy().into_owned();
                let path = match &**folder {
                    "" => name,
                    folder => format!("{folder}/{name}"),
                };
                let time = about.modified().ok();
                let time = time.and_then(|time| time.duration_since(UNIX_EPOCH).ok());
                let there = There {
                    kind: match () {
                        _ if about.is_file() => Kind::File,
                        _ if about.is_dir() => Kind::Folder,
                        _ => Kind::Other,
                    },
                    size: about.len(),
                    time: time.map_or(String::new(), |time| time.as_nanos().to_string()),
                };
                seen.insert(path, there);
            }
        }
        Ok(seen)
    }

    fn sums(&self, files: &[String], _: &Seen) -> Result<BTreeMap<String, String>, Trouble> {
        let sum = |path: &String| {
            self.stop.check()?;
            let sum = sum_of(&self.at(path));
            let (sum, _) = sum.map_err(|e| Trouble::of_file(&format!("read {path}"), &e))?;
            Ok((path.clone(), sum))
        };
        files.iter().map(sum).collect()
    }

    fn are_there(&self, paths: &[String]) -> Result<BTreeSet<String>, Trouble> {
        let is_there = |path: &&String| fs::symlink_metadata(self.at(path)).is_ok();
        Ok(paths.iter().filter(is_there).cloned().collect())
    }

    fn make_folders(&self, folders: &[String]) -> Result<(), Trouble> {
        each(folders, &self.stop, &mut |_| {}, |path| {
            let result = fs::create_dir(self.at(path));
            result.map_err(|e| Trouble::of_file(&format!("make the folder {path}"), &e))
        })
    }

    fn send(
        &self,
        made: &Made,
        files: &[Going],
        done: &mut dyn FnMut(usize),
    ) -> Result<(), Trouble> {
        each(files, &self.stop, done, |going| self.send_one(made, going))
    }

    fn swap(&self, files: &[Going], done: &mut dyn FnMut(usize)) -> Result<(), Trouble> {
        each(files, &Stop::default(), done, |going| {
            let result = fs::rename(self.at(&going.beside), self.at(&going.path));
            result.map_err(|e| Trouble::of_file(&format!("write {}", going.path), &e))
        })
    }

    fn rename_folder(&self, from: &str, to: &str) -> Result<(), Trouble> {
        let result = fs::rename(self.at(from), self.at(to));
        result.map_err(|e| Trouble::of_file(&format!("rename the folder {from}"), &e))
    }

    fn remove(
        &self,
        files: &[String],
        stop: &Stop,
        done: &mut dyn FnMut(usize),
    ) -> Result<(), Trouble> {
        each(files, stop, done, |path| {
            let result = fs::remove_file(self.at(path));
            result.map_err(|e| Trouble::of_file(&format!("remove {path}"), &e))
        })
    }

    fn remove_folders(&self, folders: &[String]) -> Result<(), Trouble> {
        for path in folders {
            // It stays if somebody else has something in it.
            let _ = fs::remove_dir(self.at(path));
        }
        Ok(())
    }
}
