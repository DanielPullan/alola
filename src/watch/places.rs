//! Where a site's files are, and which changes there matter.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use notify::event::{AccessKind, AccessMode, MetadataKind, ModifyKind};
use notify::{Event, EventKind};

use crate::config::Config;
use crate::content::is_ignored;
use crate::real_path::{real_path, shown};
use crate::static_files::{Identity, identity};

/// Where a site's files should be.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Wanted {
    pub(super) root: PathBuf,
    /// Settings files which are links. They can lead to a place which isn't
    /// watched, such as `..data/config.yml`.
    pub(super) links: Vec<PathBuf>,
    pub(super) contents: Vec<PathBuf>,
    pub(super) content_ext: String,
    pub(super) assets: PathBuf,
}

impl Wanted {
    pub(super) fn new(root: &Path, cfg: &Config) -> Wanted {
        let mut contents = vec![cfg.content_dir.clone()];
        // Pico takes this one only as long as the usual one has no index.
        if cfg.content_dir == root.join("content-sample") {
            contents.push(root.join("content"));
        }
        Wanted {
            root: root.to_owned(),
            links: settings_links(&root.join("config")),
            contents,
            content_ext: cfg.content_ext.clone(),
            assets: cfg.raw["assets_dir"].as_str().unwrap_or("assets").into(),
        }
    }

    /// The same places, for settings which can't be read.
    pub(super) fn renew(&self) -> Wanted {
        Wanted {
            links: settings_links(&self.root.join("config")),
            ..self.clone()
        }
    }

    /// Those which are there now.
    pub(super) fn find(&self) -> Places {
        let root = real_path(&self.root).unwrap_or(self.root.clone());
        let folder = |kind, path: &Path| {
            let real = real_path(path).ok()?;
            let meta = fs::metadata(&real).ok().filter(fs::Metadata::is_dir)?;
            let is_deep = match kind {
                Kind::Config => false,
                Kind::Themes => true,
                // The site may hold `.git` and other large folders.
                Kind::Content => !root.starts_with(&real),
            };
            // A link to elsewhere is refused when the site is read.
            let is_allowed = kind != Kind::Config || real.starts_with(&root);
            is_allowed.then(|| Folder {
                kind,
                id: identity(&meta),
                real,
                is_deep,
            })
        };
        let own = [(Kind::Config, "config"), (Kind::Themes, "themes")];
        let own = own.map(|(kind, name)| (kind, self.root.join(name)));
        let contents = self.contents.iter().map(|dir| (Kind::Content, dir.clone()));
        Places {
            folders: own
                .into_iter()
                .chain(contents)
                .filter_map(|(kind, path)| folder(kind, &path))
                .collect(),
            linked: self.links.iter().map(|link| Linked::find(link)).collect(),
            assets: real_path(&self.assets).ok().filter(|dir| dir.is_dir()),
            wanted: self.clone(),
        }
    }
}

/// The links among the files that a site reads its settings from.
fn settings_links(config: &Path) -> Vec<PathBuf> {
    let entries = fs::read_dir(config).into_iter().flatten().flatten();
    let is_wanted = |entry: &fs::DirEntry| {
        let name = entry.file_name();
        let name = name.as_encoded_bytes();
        let is_link = entry.file_type().is_ok_and(|kind| kind.is_symlink());
        is_link && is_settings(name) && !is_ignored(name)
    };
    let mut links: Vec<PathBuf> = entries.filter(is_wanted).map(|e| e.path()).collect();
    links.sort();
    links
}

fn is_settings(name: &[u8]) -> bool {
    name.ends_with(b".yml")
}

/// What a link leads to. It differs once that file is replaced or changed.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Linked {
    real: PathBuf,
    id: Identity,
    length: u64,
    modified: Option<SystemTime>,
}

impl Linked {
    fn find(link: &Path) -> Option<Linked> {
        let real = real_path(link).ok()?;
        let meta = fs::metadata(&real).ok()?;
        Some(Linked {
            id: identity(&meta),
            length: meta.len(),
            modified: meta.modified().ok(),
            real,
        })
    }
}

/// Where a site's files are, without links.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Places {
    pub(super) wanted: Wanted,
    pub(super) folders: Vec<Folder>,
    /// For each of `wanted.links`.
    pub(super) linked: Vec<Option<Linked>>,
    /// Its files are served live, so only its place matters.
    pub(super) assets: Option<PathBuf>,
}

/// By the path: which file it is, and for files the length and the time.
pub(super) type Stamps = HashMap<PathBuf, (Identity, Option<(u64, Option<SystemTime>)>)>;

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Folder {
    pub(super) kind: Kind,
    pub(super) real: PathBuf,
    /// Tells it from another one which takes its place.
    pub(super) id: Identity,
    /// Whether the folders inside are watched too.
    pub(super) is_deep: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Kind {
    Config,
    Themes,
    Content,
}

/// What a change means. The later ones include those before.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Change {
    Nothing,
    /// A theme's file, which only matters if a template or a page names it.
    ThemeFile,
    /// The site must be read again.
    Files,
    /// The folders must be watched anew as well. The watcher adds new folders
    /// by itself, but can miss some if others vanish at the same time.
    Folders,
}

impl Places {
    pub(super) fn change(&self, event: &Event, known: &HashSet<PathBuf>) -> Change {
        if !can_matter(&event.kind) {
            return Change::Nothing;
        }
        let change = |path: &PathBuf| {
            if is_only_from_inside(&event.kind) && path.is_dir() {
                return None;
            }
            self.folders
                .iter()
                .map(|folder| folder.change(path, &self.wanted.content_ext, known))
                .max()
        };
        let changes = event.paths.iter().filter_map(change);
        changes.max().unwrap_or(Change::Nothing)
    }

    /// What the owner should know about these places.
    pub(super) fn note(&self) -> Option<String> {
        let is_whole = |folder: &&Folder| folder.kind == Kind::Content && !folder.is_deep;
        let folder = self.folders.iter().find(is_whole)?;
        Some(format!(
            "the content folder {} holds the whole site, so changes in the folders inside it \
             need a restart",
            shown(&folder.real)
        ))
    }

    /// Everything which may hold pages or templates, and why that may not be
    /// all.
    pub(super) fn known_folders(&self) -> (HashSet<PathBuf>, Option<io::Error>) {
        let mut known = HashSet::new();
        let error = self.walk(|folder, entry, is_file| {
            if !is_file && folder.kind != Kind::Config {
                known.insert(entry.path());
            }
        });
        (known, error)
    }

    /// What tells whether something changed, for all that can matter.
    pub(super) fn stamps(&self) -> Stamps {
        let mut stamps = Stamps::new();
        self.walk(|folder, entry, is_file| {
            let name = entry.file_name();
            let is_wanted = folder.kind == Kind::Themes
                || folder.is_wanted(name.as_encoded_bytes(), &self.wanted.content_ext);
            if (!is_file || is_wanted)
                && let Ok(meta) = entry.metadata()
            {
                // The time of a folder changes with every file in it.
                let times = is_file.then(|| (meta.len(), meta.modified().ok()));
                stamps.insert(entry.path(), (identity(&meta), times));
            }
        });
        stamps
    }

    /// Everything in the folders that isn't hidden, and whether it is a file.
    fn walk(&self, mut visit: impl FnMut(&Folder, &fs::DirEntry, bool)) -> Option<io::Error> {
        let mut error = None;
        for folder in &self.folders {
            let mut left = vec![folder.real.clone()];
            while let Some(dir) = left.pop() {
                let entries = match fs::read_dir(dir) {
                    Ok(entries) => entries,
                    // It has just gone away.
                    Err(e) if e.kind() == ErrorKind::NotFound => continue,
                    Err(e) => {
                        error = Some(e);
                        continue;
                    }
                };
                for entry in entries.flatten() {
                    if is_ignored(entry.file_name().as_encoded_bytes()) {
                        continue;
                    }
                    let kind = entry.file_type();
                    if folder.is_deep && kind.as_ref().is_ok_and(|kind| kind.is_dir()) {
                        left.push(entry.path());
                    }
                    visit(folder, &entry, kind.is_ok_and(|kind| kind.is_file()));
                }
            }
        }
        error
    }
}

/// Whether this only tells of a folder that something in it changed. Windows does so
/// beside each change inside, also for a file that doesn't matter. A folder that is
/// new, moved or gone has an event of another kind.
fn is_only_from_inside(kind: &EventKind) -> bool {
    cfg!(windows) && *kind == EventKind::Modify(ModifyKind::Any)
}

/// Reading files must not count, as reading the site would then never end.
pub(super) fn can_matter(kind: &EventKind) -> bool {
    match kind {
        EventKind::Access(AccessKind::Close(AccessMode::Write)) => true,
        EventKind::Access(_) => false,
        // Systems keep notes there, such as when a file was last opened.
        EventKind::Modify(ModifyKind::Metadata(MetadataKind::Extended)) => false,
        _ => true,
    }
}

impl Folder {
    /// Whether a file with this name always matters.
    fn is_wanted(&self, name: &[u8], content_ext: &str) -> bool {
        match self.kind {
            Kind::Config => is_settings(name),
            Kind::Themes => name.ends_with(b".twig") || name == b"pico-theme.yml",
            Kind::Content => name.ends_with(content_ext.as_bytes()),
        }
    }

    pub(super) fn change(
        &self,
        path: &Path,
        content_ext: &str,
        known: &HashSet<PathBuf>,
    ) -> Change {
        let Ok(inside) = path.strip_prefix(&self.real) else {
            return Change::Nothing;
        };
        let Some(name) = inside.file_name() else {
            return Change::Folders;
        };
        let name = name.as_encoded_bytes();
        if inside.iter().any(|n| is_ignored(n.as_encoded_bytes())) {
            return Change::Nothing;
        }
        let is_wanted = self.is_wanted(name, content_ext)
            && (self.kind != Kind::Config || inside.components().count() == 1);
        if self.kind != Kind::Config {
            match fs::symlink_metadata(path) {
                // A theme's folder can be a link.
                Ok(meta) if !meta.is_file() => return Change::Folders,
                Err(_) if known.contains(path) => return Change::Files,
                _ => {}
            }
        }
        match self.kind {
            _ if is_wanted => Change::Files,
            Kind::Themes => Change::ThemeFile,
            _ => Change::Nothing,
        }
    }
}

#[cfg(test)]
mod tests {
    use notify::event::{DataChange, RemoveKind, RenameMode};
    use std::sync::Arc;

    use super::super::arm;
    use super::super::testing::{folder, places, write};
    use super::super::timing::Shared;
    use super::*;
    use crate::log::Log;

    #[test]
    fn only_some_changes_matter() {
        let root = folder("");
        let real = real_path(root.path()).unwrap();
        for name in [
            "content/sub.d/a.md",
            "content/a.jpg",
            "content/.git/a.md",
            "themes/default/a.css",
            "themes/default/img/a.png",
        ] {
            write(&real, name, "");
        }
        let places = places(root.path());
        let known = places.known_folders().0;
        fs::rename(real.join("content/sub.d"), real.join("away")).unwrap();
        fs::create_dir(real.join("content/new")).unwrap();

        let any = EventKind::Any;
        let read = EventKind::Access(AccessKind::Open(AccessMode::Any));
        let closed = EventKind::Access(AccessKind::Close(AccessMode::Write));
        let written = EventKind::Modify(ModifyKind::Data(DataChange::Any));
        let noted = EventKind::Modify(ModifyKind::Metadata(MetadataKind::Extended));
        let renamed = EventKind::Modify(ModifyKind::Name(RenameMode::From));
        let removed = EventKind::Remove(RemoveKind::File);
        let inside = EventKind::Modify(ModifyKind::Any);
        let from_inside = match cfg!(windows) {
            true => Change::Nothing,
            false => Change::Folders,
        };
        for (kind, name, wanted) in [
            (written, "content/index.md", Change::Files),
            (closed, "content/index.md", Change::Files),
            (read, "content/index.md", Change::Nothing),
            (read, "content", Change::Nothing),
            (noted, "content/index.md", Change::Nothing),
            (removed, "content/gone.md", Change::Files),
            (renamed, "content/gone.md", Change::Files),
            (renamed, "content/gone.tmp", Change::Nothing),
            (renamed, "content/4913", Change::Nothing),
            (written, "content/a.jpg", Change::Nothing),
            (any, "content/.index.md.swp", Change::Nothing),
            (any, "content/.hidden.md", Change::Nothing),
            (any, "content/.git/a.md", Change::Nothing),
            (any, "content/index.md~", Change::Nothing),
            (any, "content/#index.md#", Change::Nothing),
            (any, "content/.DS_Store", Change::Nothing),
            // A folder which was there, and one which is.
            (renamed, "content/sub.d", Change::Files),
            (any, "content/new", Change::Folders),
            (inside, "content/new", from_inside),
            (inside, "content/index.md", Change::Files),
            (renamed, "content", Change::Folders),
            (written, "themes/default/index.twig", Change::Files),
            (removed, "themes/default/gone.twig", Change::Files),
            (written, "themes/default/pico-theme.yml", Change::Files),
            (written, "themes/default/a.css", Change::ThemeFile),
            (removed, "themes/default/img/gone.html", Change::ThemeFile),
            (written, "themes/default/.a.html", Change::Nothing),
            (any, "themes/default/img", Change::Folders),
            (any, "themes", Change::Folders),
            (written, "config/config.yml", Change::Files),
            (any, "config/gone.yml", Change::Files),
            (any, "config/sub/a.yml", Change::Nothing),
            (any, "config/notes.txt", Change::Nothing),
            (any, "config/.config.yml", Change::Nothing),
            (any, "config", Change::Folders),
            (any, "assets/a.md", Change::Nothing),
            (any, "index.md", Change::Nothing),
            (any, "contents/index.md", Change::Nothing),
        ] {
            let event = Event::new(kind).add_path(real.join(name));
            let got = places.change(&event, &known);
            assert_eq!(got, wanted, "{kind:?} {name}");
        }
        // The most important of several.
        let event = Event::new(renamed)
            .add_path(real.join("content/a.tmp"))
            .add_path(real.join("content/index.md"));
        assert_eq!(places.change(&event, &known), Change::Files);
    }

    #[test]
    fn a_content_folder_which_holds_the_site_is_not_watched_deeply() {
        let root = folder("content_dir: .");
        write(root.path(), "index.md", "Root");
        for name in ["", "/content"] {
            let settings = format!("content_dir: .{name}");
            write(root.path(), "config/config.yml", &settings);
            let places = places(root.path());
            let content = places.folders.iter().find(|f| f.kind == Kind::Content);
            assert_eq!(content.unwrap().is_deep, !name.is_empty(), "{settings}");
            let shared = Shared::new(places.clone(), Log::to_stderr());
            let armed = arm(&Arc::new(shared), &places);
            assert_eq!(armed.problems, [""; 0]);
            assert_eq!(places.note().is_none(), !name.is_empty(), "{settings}");
        }
    }

    #[test]
    fn the_usual_content_folder_is_noticed_while_the_sample_is_in_use() {
        let root = folder("");
        fs::rename(
            root.path().join("content"),
            root.path().join("content-sample"),
        )
        .unwrap();
        let before = places(root.path());
        write(root.path(), "content/index.md", "Own");
        let now = before.wanted.find();
        assert_eq!(now.folders.len(), before.folders.len() + 1);
    }

    #[test]
    fn places_differ_once_a_folder_is_replaced_or_made() {
        let root = folder("");
        let root = root.path();
        let mut before = places(root);
        assert_eq!(before.wanted.find(), before);
        fs::create_dir(root.join("next")).unwrap();
        for (from, to) in [("content", "old"), ("next", "content"), ("themes", "gone")] {
            fs::rename(root.join(from), root.join(to)).unwrap();
            let now = before.wanted.find();
            assert_ne!(now, before, "{from}");
            before = now;
        }
        write(root, "assets/a.txt", "a");
        let now = before.wanted.find();
        assert_ne!(now, before);
        write(root, "assets/b.txt", "b");
        assert_eq!(now.wanted.find(), now);
    }
}
