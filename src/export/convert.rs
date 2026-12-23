//! `alola convert`: a copy of a site that needs neither Pico nor PHP.
//!
//! Everything in the site's folder goes along, but for what belongs to Pico's
//! program, PHP, and version control. What is left out is named. In the end each
//! page is made from both folders, and has to be the same.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::ffi::OsStr;
use std::fs::{self, File, FileType};
use std::io::{BufRead, BufReader, Read};
use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result, bail};
use jiff::Timestamp;

use super::folder::{self, OutFolder, Written};
use super::links::{Links, Place};
use super::names::Names;
use super::notes::AllSeen;
use super::own_files::{entries, is_litter};
use super::plan::Files;
use super::report::Report;
use super::{address, html, look_in_files, plan, without_root};
use crate::config::{Config, config_files};
use crate::left_out::{self, OLD_PLUGIN, listed};
use crate::private_names::{FolderKind, folded, folder_kind, is_private_file};
use crate::real_path::real_path;
use crate::site::{Site, check_folder};
use crate::stand_ins::{self, StandIns};
use crate::static_files::{identity, open_file};

/// What came of it.
#[derive(Debug)]
pub struct Converted {
    pub pages: usize,
    /// Those that aren't pages.
    pub files: usize,
    /// How many of the pages can be made neither from the site nor from the copy.
    pub failed: usize,
    /// How many of them couldn't be compared, as they are never twice the same.
    pub unsteady: usize,
    /// What the owner should know, the most important first.
    pub notes: Vec<String>,
}

/// What some plugins do, by the names of their classes, as their authors say.
const KNOWN: [(&str, &str); 10] = [
    (
        "PicoAuth",
        "it asks visitors to sign in. Without it, everybody can read the pages that it protects",
    ),
    ("PicoContentEditor", "it changes pages in the browser"),
    (
        "PicoDeprecated",
        "older plugins need it. Older themes work without it in Alola",
    ),
    ("PicoExcerpt", "it makes excerpts of pages"),
    (
        "PicoFilePrefixes",
        "it takes the prefix of a file's name, such as a date, out of the page's address",
    ),
    (
        "PicoHttpParams",
        "it gives templates what follows a `?` in the address, and what forms send",
    ),
    (
        "PicoOutput",
        "it shows pages as plain HTML, JSON or XML too",
    ),
    ("PicoPagesImages", "it finds the pictures of a page"),
    ("PicoPagesList", "it makes lists of pages"),
    (
        "PicoParsePagesContent",
        "it gives templates the finished text of all pages",
    ),
];

/// What belongs to Pico and Composer in the site's own folder.
const PROGRAM: [&str; 11] = [
    ".build",
    ".phpcs.xml",
    ".phpdoc.xml",
    ".travis.yml",
    "auth.json",
    "composer.json",
    "composer.lock",
    "composer.phar",
    "index.php",
    "index.php.dist",
    "plugins",
];

/// Pico's own texts, and how they start. The site can have others with these
/// names.
const TEXTS: [(&str, &str); 4] = [
    ("CHANGELOG.md", "Pico Changelog\n"),
    ("CONTRIBUTING.md", "Contributing to Pico\n"),
    ("LICENSE.md", "Copyright (c) 2012 Dev7studios Ltd\n"),
    ("README.md", "Pico\n===="),
];

const VERSION_CONTROL: [&str; 9] = [
    ".bzr",
    ".git",
    ".gitattributes",
    ".github",
    ".gitignore",
    ".gitmodules",
    ".hg",
    ".hgignore",
    ".svn",
];

/// What people and programs add to the name of a file for a copy.
const BACKUP: [&str; 14] = [
    "backup", "bak", "bkp", "copy", "disabled", "dist", "new", "old", "orig", "original", "sav",
    "save", "swp", "tmp",
];

/// Files that can have PHP code in them only to show it, by their endings.
const NO_CODE: [&str; 9] = [
    "js", "json", "map", "md", "mjs", "pdf", "twig", "yaml", "yml",
];

const ABOUT_OLD_PLUGIN: &str = "\
This site had a plugin in the folder plugins/, and `alola convert` left it out.

Keep this file. The settings have `autoescape: html`, and the theme is for an
older version of Pico. Such a theme only escapes text if there is a plugin that
may be for an older version too. For Alola, this file stands for that plugin.
";

/// What notes call the page that isn't a file of the site.
const NOWHERE: &str = "the page for what isn't there";

/// How often a page is made again that isn't the same, as it may show something
/// random or the time.
const TRIES: usize = 20;

/// Copies the site in `root` into the folder `out`, which must be empty or not
/// there yet. After an error, nothing of the copy is left.
pub fn convert(root: &Path, out: &Path) -> Result<Converted> {
    check_folder(root)?;
    let root = &real_path(root)?;
    folder::check(root, out)?;
    let now = Timestamp::now();
    let site = load(root, now)?;
    let places = Places::of(&site)?;
    if places.content.is_outside {
        folder::check(&places.content.path, out)?;
    }
    let mut copier = Copier::new(&site, places, OutFolder::new(out, None)?);
    let made = copier.copy_and_check(now);
    if made.is_err() {
        copier.out.undo();
    }
    made
}

fn load(root: &Path, now: Timestamp) -> Result<Site> {
    Site::load_at(root, &address::base(address::HOSTS[0]), now)
}

/// A folder that the settings name.
struct Named {
    /// Without links.
    path: PathBuf,
    /// Its path in the copy. Empty for the whole site.
    name: String,
    is_outside: bool,
}

struct Places {
    content: Named,
    /// If the site has it, and in its own folder.
    assets: Option<Named>,
}

impl Places {
    fn of(site: &Site) -> Result<Places> {
        let root = &site.root;
        let inside = |path: PathBuf| {
            let name = path.strip_prefix(root).ok()?.to_str()?.to_owned();
            Some(Named {
                path,
                name,
                is_outside: false,
            })
        };
        let link_out = |name: &str| {
            format!(
                "{name} is a link to outside the site, and links aren't followed there (hint: put \
                 the folder itself in its place)"
            )
        };
        let themes = real_path(&root.join("themes"))?;
        if !themes.starts_with(root) {
            bail!(link_out("themes"));
        }
        let content = real_path(&site.cfg.content_dir)?;
        let content = match inside(content.clone()) {
            Some(content) => content,
            None if content.starts_with(root) => {
                bail!("{}: this name isn't valid UTF-8", content.display())
            }
            None => {
                let given = site.cfg.content_dir.strip_prefix(root);
                let is_plain = |part| matches!(part, Component::Normal(_) | Component::CurDir);
                if let Ok(given) = given
                    && given.components().all(is_plain)
                {
                    bail!(link_out(&given.display().to_string()));
                }
                if root.starts_with(&content) {
                    bail!(
                        "setting \"content_dir\": {} has the whole site in it, so Alola can't copy \
                         it (hint: put the pages in a folder of their own)",
                        content.display()
                    );
                }
                let names = (1..).map(|n| match n {
                    1 => "content".to_owned(),
                    n => format!("content-{n}"),
                });
                let mut free = names.filter(|name| root.join(name).symlink_metadata().is_err());
                Named {
                    path: content,
                    name: free.next().context("no name is left for the content")?,
                    is_outside: true,
                }
            }
        };
        let assets = site.cfg.raw["assets_dir"].as_str().unwrap_or("assets");
        Ok(Places {
            content,
            assets: real_path(Path::new(assets)).ok().and_then(inside),
        })
    }

    /// Whether the settings name this folder, so that none of the rules for
    /// Pico's own folders is for it.
    fn has(&self, path: &Path) -> bool {
        let assets = self.assets.as_ref().map(|assets| &*assets.path);
        path == self.content.path || Some(path) == assets
    }
}

/// The real place of each page.
fn page_files(site: &Site, places: &Places) -> HashSet<PathBuf> {
    let files = site.tree.files.iter();
    let place = |id: &str| {
        places
            .content
            .path
            .join(format!("{id}{}", site.cfg.content_ext))
    };
    files.map(|file| place(&file.id)).collect()
}

/// Whose something is that stays behind.
enum Owner {
    /// Pico's, or that of a program that goes with it.
    Program,
    /// It may be the site's.
    Maybe,
}

/// A folder to copy.
struct Folder {
    path: PathBuf,
    /// Its path in the copy. Empty for the site itself.
    name: String,
    /// Whether only pages and the folders of the settings go along from it.
    is_left: bool,
    /// The outermost folder on the way with a private name.
    private: Option<String>,
}

/// A list for the end of a note. A long one has a line for each name.
fn listing(names: &[String]) -> String {
    match names.len() {
        0..=5 => format!(" {}", names.join(", ")),
        _ => names.iter().map(|name| format!("\n    {name}")).collect(),
    }
}

/// Without the column in `file:line:column: text`, which only some messages have.
fn without_column(message: &str) -> String {
    let Some((place, text)) = message.split_once(": ") else {
        return message.to_owned();
    };
    let is_number = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    let place = match place.rsplit_once(':') {
        Some((line, column))
            if is_number(column)
                && line
                    .rsplit_once(':')
                    .is_some_and(|(_, line)| is_number(line)) =>
        {
            line
        }
        _ => place,
    };
    format!("{place}: {text}")
}

/// Names of files and folders, each with what follows it in a note. Those of
/// folders end with `/`.
#[derive(Default)]
struct List(BTreeMap<String, &'static str>);

impl List {
    fn add(&mut self, name: &str) {
        self.0.insert(name.to_owned(), "");
    }

    /// Whether this names the file, or a folder that it is in.
    fn has(&self, file: &str) -> bool {
        let mut names = self.0.keys();
        names.any(|name| name == file || name.ends_with('/') && file.starts_with(&**name))
    }

    /// All names, as the owner has no other list of them.
    fn note(&self, about: &str) -> Option<String> {
        let names: Vec<String> = self
            .0
            .iter()
            .map(|(name, why)| format!("{name}{why}"))
            .collect();
        (!names.is_empty()).then(|| format!("{about}:{}", listing(&names)))
    }
}

struct Copier<'a> {
    site: &'a Site,
    places: Places,
    pages: HashSet<PathBuf>,
    /// The folders on the way to what goes along in any case.
    needed: HashSet<PathBuf>,
    out: OutFolder,
    /// Each with its path in the copy.
    links: Vec<(String, PathBuf)>,
    /// The rights of each folder, by its path in the copy.
    #[cfg(unix)]
    modes: Vec<(String, u32)>,
    /// What goes along although it looks private.
    private: List,
    /// What goes along with PHP code in it.
    code: List,
    php: List,
    /// Links and other things that can't be copied.
    odd: List,
    program: List,
    /// What is left out and can be the owner's.
    unused: List,
    files: usize,
}

impl<'a> Copier<'a> {
    fn new(
        site: &'a Site,
        places: Places,
        #[cfg_attr(not(unix), allow(unused_mut))] mut out: OutFolder,
    ) -> Copier<'a> {
        #[cfg(unix)]
        {
            out.is_closed = true;
        }
        let pages = page_files(site, &places);
        let assets = places.assets.iter().map(|assets| &assets.path);
        let kept = pages.iter().chain([&places.content.path]).chain(assets);
        let above = kept.flat_map(|path| path.ancestors().skip(1));
        Copier {
            needed: above.map(Path::to_owned).collect(),
            pages,
            site,
            places,
            out,
            links: Vec::new(),
            #[cfg(unix)]
            modes: Vec::new(),
            private: List::default(),
            code: List::default(),
            php: List::default(),
            odd: List::default(),
            program: List::default(),
            unused: List::default(),
            files: 0,
        }
    }

    fn copy_and_check(&mut self, now: Timestamp) -> Result<Converted> {
        self.copy()?;
        let mut changed = Vec::new();
        for (setting, place) in [
            ("content_dir", Some(&self.places.content)),
            ("assets_dir", self.places.assets.as_ref()),
        ] {
            if let Some(place) = place
                && let Some(note) = set_folder(self.out.place(), setting, place)?
            {
                changed.push(note);
            }
        }
        if self.site.escapes_for_plugin() {
            self.write_new(OLD_PLUGIN, ABOUT_OLD_PLUGIN)?;
            changed.push(format!(
                "keep the new file {OLD_PLUGIN}. The theme escapes text because the site had \
                 plugins, and this file stands for them"
            ));
        }
        changed.extend(self.keep_made_files()?);
        let copy = load(self.out.place(), now).context("the copy can't be used")?;
        let compared = compare(self.site, &copy)?;
        #[cfg(unix)]
        self.set_modes()?;
        let notes = self.notes(changed, &compared);
        Ok(Converted {
            pages: self.pages.len(),
            files: self.files,
            failed: {
                let failed = compared.failed.iter();
                failed.filter(|(name, _)| name != NOWHERE).count()
            },
            unsteady: {
                let unsteady = compared.unsteady.iter();
                unsteady.filter(|name| *name != NOWHERE).count()
            },
            notes,
        })
    }

    fn notes(&self, changed: Vec<String>, compared: &Compared) -> Vec<String> {
        let mut notes = plugin_notes(self.site);
        // Before the lists that can be long.
        notes.extend(self.private.note(
            "these look private, and are in the copy too. The copy is for you, and not for a web \
             host",
        ));
        notes.extend(self.code.note(
            "these files are in the copy, and have PHP code in them. Alola doesn't run it, so \
             visitors would see the code itself",
        ));
        notes.extend(
            self.php
                .note("PHP files aren't in the copy, and what they do is lost"),
        );
        let mut failed: BTreeMap<&str, Vec<String>> = BTreeMap::new();
        for (page, reason) in &compared.failed {
            failed.entry(reason).or_default().push(page.clone());
        }
        for (reason, pages) in &failed {
            let these = match pages.len() {
                1 => "this page".to_owned(),
                count => format!("these {count} pages"),
            };
            notes.push(format!(
                "{reason}, so {these} can't be made, neither from the site nor from the copy:{}",
                listing(pages)
            ));
        }
        notes.extend(self.linked(compared));
        notes.extend(self.odd.note("these can't be copied"));
        if !compared.unsteady.is_empty() {
            notes.push(format!(
                "these pages show something else each time, so they couldn't be compared:{}",
                listing(&compared.unsteady)
            ));
        }
        notes.extend(changed);
        if let Some(reason) = &compared.no_files {
            notes.push(format!(
                "`alola build` can't use the site, and the copy neither: {reason}"
            ));
        }
        for warning in self.site.warnings.iter().chain(&compared.warnings) {
            let warning = without_root(warning, &self.site.root);
            let plain = without_column(&warning);
            let is_said = failed.keys().any(|reason| plain.contains(reason))
                || self
                    .odd
                    .0
                    .keys()
                    .any(|name| warning.starts_with(&format!("{name}: ")));
            if !is_said && !notes.contains(&warning) {
                notes.push(warning);
            }
        }
        notes.extend(
            self.unused
                .note("left out, as Alola doesn't use it, but it may be yours"),
        );
        notes.extend(
            self.program
                .note("left out, as it belongs to Pico, its plugins, Composer or Git"),
        );
        notes
    }

    /// What is left out although pages link to it.
    fn linked(&self, compared: &Compared) -> Option<String> {
        let all = [&self.php, &self.odd, &self.program, &self.unused];
        let is_left = |name: &String| {
            all.iter().any(|list| list.has(name))
                && self.site.root.join(name).symlink_metadata().is_ok()
        };
        let mut linked: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for (link, pages) in &compared.links {
            let name = link.trim_end_matches('/');
            // On its server, the link to a folder led to this program.
            let names = [name.to_owned(), format!("{name}/index.php")];
            if let Some(name) = names.into_iter().find(is_left) {
                linked.entry(name).or_default().extend(pages.clone());
            }
        }
        let linked: Vec<String> = linked
            .into_iter()
            .map(|(name, pages)| (name, Vec::from_iter(pages)))
            .map(|(name, pages)| format!("{name} (linked from {})", listed(&pages)))
            .collect();
        (!linked.is_empty()).then(|| {
            format!(
                "pages link to these, but they aren't in the copy (hint: if visitors need a file, \
                 put it in assets/, and change the link):{}",
                listing(&linked)
            )
        })
    }

    /// Gives the folders the rights that they have in the site. Until now, only
    /// the owner could look into them.
    #[cfg(unix)]
    fn set_modes(&self) -> Result<()> {
        use std::os::unix::fs::PermissionsExt;
        for (name, mode) in &self.modes {
            let path = self.out.place().join(name);
            let Ok(meta) = path.symlink_metadata() else {
                continue;
            };
            let mode = match &**name {
                // It may have been there before, closed to others.
                "" => mode & meta.permissions().mode(),
                _ => *mode,
            };
            let mode = fs::Permissions::from_mode(mode & 0o777 | 0o700);
            fs::set_permissions(&path, mode)
                .with_context(|| format!("cannot write {}", path.display()))?;
        }
        Ok(())
    }

    /// Writes a file that the site doesn't have. Whoever may look into the site's
    /// folder may read it, as the server can be somebody else.
    fn write_new(&mut self, name: &str, text: &str) -> Result<()> {
        self.out.write(name, &mut text.as_bytes())?;
        self.files += 1;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = self.site.root.metadata()?.permissions().mode();
            let rights = fs::Permissions::from_mode(mode & 0o666 | 0o600);
            fs::set_permissions(self.out.place().join(name), rights)
                .with_context(|| format!("cannot write {name}"))?;
            if let Some((folder, _)) = name.rsplit_once('/')
                && !self.modes.iter().any(|(known, _)| known == folder)
            {
                self.modes.push((folder.to_owned(), mode));
            }
        }
        Ok(())
    }

    /// Without its plugins, a site only keeps its sitemap and feed if a setting asks
    /// for them. Returns what to tell the owner.
    fn keep_made_files(&mut self) -> Result<Option<String>> {
        let wanted = &self.site.stand_ins;
        let cfg = Config::load(self.out.place())?.0;
        if StandIns::of(self.out.place(), &cfg, &mut Vec::new()) == *wanted {
            return Ok(None);
        }
        let names = wanted.names().join(", ");
        let setting = stand_ins::SETTING;
        if !cfg.alola_plugins.is_null() {
            bail!(
                "setting \"{setting}\": the site has more plugins whose work Alola does, and the copy \
                 would lose them (hint: change the setting to `{setting}: [{names}]`)"
            );
        }
        let name = (1..).map(|n| match n {
            1 => "config/alola.yml".to_owned(),
            n => format!("config/alola-{n}.yml"),
        });
        let mut free = name.filter(|name| !self.out.place().join(name).exists());
        let name = free
            .next()
            .context("no name is left for the new settings")?;
        let text = format!(
            "# Alola does what these plugins of Pico did. It makes: {}\n{setting}: [{names}]\n",
            wanted.file_names()
        );
        self.write_new(&name, &text)?;
        Ok(Some(format!(
            "keep the new file {name}. With it, Alola makes these files itself, and the site needs no \
             plugin for them: {}",
            wanted.file_names()
        )))
    }

    fn copy(&mut self) -> Result<()> {
        let mut folders = vec![Folder {
            path: self.site.root.clone(),
            name: String::new(),
            is_left: false,
            private: None,
        }];
        let content = &self.places.content;
        if content.is_outside {
            folders.push(Folder {
                path: content.path.clone(),
                name: content.name.clone(),
                is_left: false,
                private: None,
            });
        }
        while let Some(folder) = folders.pop() {
            self.copy_folder(&folder, &mut folders)?;
        }
        // They may have had nothing to copy, but the settings need them.
        for place in [Some(&self.places.content), self.places.assets.as_ref()] {
            if let Some(place) = place
                && !place.name.is_empty()
            {
                self.out.make_folder(&place.name)?;
            }
        }
        for (name, path) in std::mem::take(&mut self.links) {
            self.copy_link(&name, &path)?;
        }
        Ok(())
    }

    fn copy_folder(&mut self, folder: &Folder, folders: &mut Vec<Folder>) -> Result<()> {
        let cannot_read = || format!("cannot read {}", folder.path.display());
        check_place(&folder.path)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let meta = folder.path.metadata().with_context(cannot_read)?;
            self.modes
                .push((folder.name.clone(), meta.permissions().mode()));
        }
        let entries = entries(&folder.path).with_context(cannot_read)?;
        // It could have become a link in the meantime.
        check_place(&folder.path)?;
        let mut is_empty = true;
        for entry in entries {
            let name = entry.file_name();
            let kind = entry.file_type().with_context(cannot_read)?;
            let text = name.to_string_lossy();
            is_empty &= is_litter(&text) || VERSION_CONTROL.contains(&&*text);
            self.copy_entry(folder, &name, kind, folders)?;
        }
        if is_empty && !folder.is_left && !folder.name.is_empty() {
            self.out.make_folder(&folder.name)?;
        }
        Ok(())
    }

    fn copy_entry(
        &mut self,
        folder: &Folder,
        name: &OsStr,
        kind: FileType,
        folders: &mut Vec<Folder>,
    ) -> Result<()> {
        let path = folder.path.join(name);
        let is_plain = name.to_str().is_some();
        let name = name.to_string_lossy().into_owned();
        let is_page = self.pages.contains(&path);
        if is_litter(&name) && !is_page {
            return Ok(());
        }
        let full = match &*folder.name {
            "" => name.clone(),
            above => format!("{above}/{name}"),
        };
        let shown = match kind.is_dir() {
            true => format!("{full}/"),
            false => full.clone(),
        };
        let mut is_left = false;
        if !is_page && !self.places.has(&path) {
            let owner = match VERSION_CONTROL.contains(&&*name) {
                true => Some(Owner::Program),
                false => self.owner(&path, &full),
            };
            is_left = folder.is_left || owner.is_some();
            // What is in a folder that is left out has been named with it.
            match owner.filter(|_| !folder.is_left) {
                Some(Owner::Program) => self.program.add(&shown),
                Some(Owner::Maybe) => self.unused.add(&shown),
                None => {}
            }
            if is_left && full == "vendor" {
                self.look_in_vendor(&path);
            }
        }
        if is_left && !(kind.is_dir() && self.needed.contains(&path)) {
            return Ok(());
        }
        if !is_plain {
            self.odd.0.insert(shown, ", whose name isn't valid UTF-8");
        } else if kind.is_dir() {
            let is_private = self.is_beside_pages(&path)
                && full != "config"
                && folder_kind(&name) == FolderKind::Private;
            let private = folder.private.clone();
            folders.push(Folder {
                path,
                name: full,
                is_left,
                private: private.or(is_private.then_some(shown)),
            });
        } else if !is_page && is_php(&name) {
            self.php.add(&full);
        } else if kind.is_symlink() {
            self.links.push((full, path));
        } else if kind.is_file() {
            let has_code = self.copy_file(&full, &path)?;
            if !is_page {
                self.files += 1;
                let ending = name.rsplit_once('.').map(|(_, ending)| ending);
                let ending = ending.unwrap_or("").to_lowercase();
                if has_code && !NO_CODE.contains(&&*ending) {
                    self.code.add(&full);
                }
                if let Some(private) = &folder.private {
                    self.private.add(private);
                } else if self.looks_private(&full, &name) {
                    self.private.add(&full);
                }
            }
        } else {
            self.odd.0.insert(full, ", which is no ordinary file");
        }
        Ok(())
    }

    /// Names what isn't Composer's in `vendor/`.
    fn look_in_vendor(&mut self, vendor: &Path) {
        let packages = fs::read(vendor.join("composer/installed.json")).unwrap_or_default();
        let packages = String::from_utf8_lossy(&packages).replace("\\/", "/");
        for entry in entries(vendor).unwrap_or_default() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            let is_composers = match path.is_dir() {
                true => {
                    ["bin", "composer"].contains(&&*name)
                        || packages.contains(&format!("\"{name}/"))
                        || self.needed.contains(&path)
                        || self.places.has(&path)
                }
                false => is_php(&name) || self.pages.contains(&path),
            };
            if !is_composers && !is_litter(&name) && !VERSION_CONTROL.contains(&&*name) {
                let end = if path.is_dir() { "/" } else { "" };
                self.unused.add(&format!("vendor/{name}{end}"));
            }
        }
    }

    /// Whose this is, if it stays behind. `name` is its path in the site.
    fn owner(&self, path: &Path, name: &str) -> Option<Owner> {
        if let Some(name) = name.strip_prefix("config/") {
            // Alola reads no other files there.
            let is_left = !name.contains('/')
                && name != ".htaccess"
                && (!name.ends_with(".yml") || name.starts_with('.') || path.is_dir());
            return is_left.then_some(match name {
                "config.yml.template" => Owner::Program,
                _ => Owner::Maybe,
            });
        }
        if name == "config.php" {
            return Some(Owner::Maybe);
        }
        // Only the file's own start counts, and a link could lead anywhere.
        let starts_with = |start: &str| {
            let mut text = Vec::new();
            let read = open_file(path).map(|file| file.take(200).read_to_end(&mut text));
            let text = String::from_utf8_lossy(&text).replace('\r', "");
            read.is_ok() && text.trim_start().starts_with(start)
        };
        let is_program = PROGRAM.contains(&name)
            || name == "vendor"
            || name == "lib" && path.join("Pico.php").is_file()
            || name == "content-sample" && self.site.root.join("content").exists()
            || TEXTS
                .iter()
                .any(|(own, start)| name == *own && starts_with(start));
        is_program.then_some(Owner::Program)
    }

    /// Whether a folder is not one of those with the pages or the themes, where
    /// private names are nothing special.
    fn is_beside_pages(&self, path: &Path) -> bool {
        !path.starts_with(&self.places.content.path)
            && !path.starts_with(self.site.root.join("themes"))
    }

    fn looks_private(&self, full: &str, name: &str) -> bool {
        let is_known = name == ".htaccess"
            || full.starts_with("config/")
            || full.starts_with("themes/") && [".twig", ".yml"].iter().any(|e| name.ends_with(e));
        let name = folded(name);
        !is_known && is_private_file(name.strip_suffix(".md").unwrap_or(&name))
    }

    /// Copies a file, and tells whether there is PHP code in it.
    fn copy_file(&mut self, name: &str, path: &Path) -> Result<bool> {
        let cannot_read = || format!("cannot read {}", path.display());
        let cannot_write = || format!("cannot write {name}");
        let file = open_file(path).with_context(cannot_read)?;
        let meta = file.metadata().with_context(cannot_read)?;
        // Now that it is open, it has to be the one that is in this place.
        check_place(path)?;
        let there = path.symlink_metadata().with_context(cannot_read)?;
        if !meta.is_file() || identity(&there) != identity(&meta) {
            bail!(has_changed(path));
        }
        let mut file = Watched {
            from: file,
            last: Vec::new(),
            is_text: true,
            has_code: false,
        };
        if let Written::Taken = self.out.write(name, &mut file)? {
            bail!(
                "{name} can't be copied, as this system takes its name for that of another file \
                 (hint: rename one of them)"
            );
        }
        let made = self.out.place().join(name);
        if let Ok(time) = meta.modified() {
            let made = File::options().write(true).open(&made);
            made.and_then(|made| made.set_modified(time))
                .with_context(cannot_write)?;
        }
        // Who may read a key stays the same. The owner can go on writing.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::Permissions::from_mode(meta.permissions().mode() & 0o777 | 0o600);
            fs::set_permissions(&made, mode).with_context(cannot_write)?;
        }
        Ok(file.is_text && file.has_code)
    }

    /// Makes a link again if it leads to something in the copy.
    fn copy_link(&mut self, name: &str, path: &Path) -> Result<()> {
        let Ok(target) = real_path(path) else {
            self.odd
                .0
                .insert(name.to_owned(), ", a link that leads nowhere");
            return Ok(());
        };
        let content = &self.places.content;
        let inside = match target.strip_prefix(&content.path) {
            Ok(inside) => Some(Path::new(&content.name).join(inside)),
            Err(_) => target
                .strip_prefix(&self.site.root)
                .ok()
                .map(Path::to_owned),
        };
        let why = match inside {
            None => ", a link to outside the site (hint: put the file or folder itself there)",
            Some(inside) if !self.out.place().join(&inside).exists() => {
                ", a link to something that isn't in the copy"
            }
            #[cfg(unix)]
            Some(inside) => {
                // The same path without a `/` at its end.
                let inside: PathBuf = inside.components().collect();
                if let Some(target) = inside.to_str()
                    && let Written::Yes = self.out.link(name, target)?
                {
                    self.files += 1;
                    return Ok(());
                }
                ", a link whose name can't be used"
            }
            #[cfg(not(unix))]
            Some(_) => ", a link",
        };
        self.odd.0.insert(name.to_owned(), why);
        Ok(())
    }
}

fn has_changed(path: &Path) -> String {
    format!(
        "{} has just changed (hint: try again when nothing else changes the site)",
        path.display()
    )
}

/// Refuses a place if a link leads somewhere else on the way to it. The folders
/// had none when they were found, but somebody can put one there at any time.
fn check_place(path: &Path) -> Result<()> {
    if real_path(path).ok().as_deref() != Some(path) {
        bail!(has_changed(path));
    }
    Ok(())
}

/// Looks for PHP code in a file while it is read.
struct Watched {
    from: File,
    /// The end of what was read before, in lower case, as code can start in it.
    last: Vec<u8>,
    is_text: bool,
    has_code: bool,
}

impl Read for Watched {
    fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
        let length = self.from.read(into)?;
        if self.is_text && !self.has_code {
            let new = &into[..length];
            self.is_text = !new.contains(&0);
            self.last.extend(new.iter().map(u8::to_ascii_lowercase));
            self.has_code = [&b"<?php"[..], b"<?="]
                .iter()
                .any(|code| memchr::memmem::find(&self.last, code).is_some());
            let keep = self.last.len().saturating_sub("<?php".len() - 1);
            self.last.drain(..keep);
        }
        Ok(length)
    }
}

/// Whether a file is PHP by its name, or a copy of such a file. The last ending
/// counts, so `guide.php8.pdf` isn't.
fn is_php(name: &str) -> bool {
    let name = name.to_lowercase();
    if name == ".user.ini" {
        return true;
    }
    for ending in name.split('.').skip(1).collect::<Vec<_>>().iter().rev() {
        let word = ending.split(|c: char| !c.is_ascii_alphanumeric()).next();
        let word = word.unwrap_or("");
        let is_number = |text: &str| text.bytes().all(|b| b.is_ascii_digit());
        if ["phtml", "phar", "phps"].contains(&word)
            || word.strip_prefix("php").is_some_and(is_number)
        {
            return true;
        }
        if !BACKUP.contains(&word) && !is_number(word) {
            return false;
        }
    }
    false
}

/// The plugins that the site loses, each with what is known of it.
fn plugin_notes(site: &Site) -> Vec<String> {
    let mut all = left_out::installed(&site.root);
    all.extend(left_out::composer_plugins(&site.root));
    all.sort();
    all.dedup();
    // Alola does what these did.
    all.retain(|name| !site.stand_ins.has(name));
    let (off, on): (Vec<String>, Vec<String>) = all
        .into_iter()
        .partition(|name| left_out::is_off(name, &site.cfg.raw) || stand_ins::is_known(name));
    let known = |name: &String| KNOWN.iter().find(|(known, _)| known == name);
    let mut notes: Vec<String> = on
        .iter()
        .filter_map(known)
        .map(|(name, what)| format!("the plugin {name} is lost: {what}"))
        .collect();
    let others: Vec<String> = on
        .into_iter()
        .filter(|name| known(name).is_none())
        .collect();
    if !others.is_empty() {
        notes.push(format!(
            "these plugins are lost, with all that they add to the site:{}",
            listing(&others)
        ));
    }
    if !off.is_empty() {
        notes.push(format!(
            "these plugins were switched off, and are left out:{}",
            listing(&off)
        ));
    }
    notes
}

/// Changes a setting in the copy if it leads to another place than the folder
/// there, as a whole path does. Returns what to tell the owner.
fn set_folder(copy: &Path, setting: &str, place: &Named) -> Result<Option<String>> {
    let wanted = copy.join(&place.name);
    let is_right = || -> Result<bool> {
        let config = Config::load(copy)?.0;
        let given = config.raw[setting].as_str().unwrap_or("");
        let real = real_path(Path::new(given)).ok();
        Ok(real.is_some() && real == real_path(&wanted).ok())
    };
    if is_right()? {
        return Ok(None);
    }
    let value = match &*place.name {
        "" => "./".to_owned(),
        name => format!("{name}/"),
    };
    // Quoted as in JSON, which YAML reads too.
    let line = format!("{setting}: {}", serde_json::to_string(&value)?);
    for file in config_files(copy)? {
        let text = fs::read_to_string(&file)?;
        let is_it = |line: &str| {
            let line = line.trim_start_matches('\u{feff}').replace(['"', '\''], "");
            let rest = line.strip_prefix(setting);
            rest.is_some_and(|rest| rest.trim_start().starts_with(':'))
        };
        let mut start = 0;
        let mut lines = text.split_inclusive('\n').map(|old| {
            start += old.len();
            (start - old.len(), old.trim_end_matches(['\r', '\n']))
        });
        let Some((at, old)) = lines.find(|(_, old)| is_it(old)) else {
            continue;
        };
        let text = [&text[..at], &line, &text[at + old.len()..]].concat();
        fs::write(&file, text).with_context(|| format!("cannot write {}", file.display()))?;
        if is_right()? {
            let name = file.strip_prefix(copy).unwrap_or(&file).display();
            return Ok(Some(format!(
                "changed in {name}: {setting} is now {value}, as it led to a folder outside the copy"
            )));
        }
        break;
    }
    bail!(
        "setting \"{setting}\": it leads to {}, and Alola can't change it for the copy (hint: write \
         it in config/config.yml, on a line of its own, as a path that starts in the site's folder)",
        place.path.display()
    )
}

/// What visitors can get: each page and file with what becomes of it. The error
/// is about all files.
struct Offered {
    names: BTreeMap<String, String>,
    files: Files,
    error: Option<String>,
}

impl Offered {
    fn of(site: &Site) -> Offered {
        let mut report = Report::default();
        let mut names = Names::default();
        let pages = plan::pages(site, &mut names, &mut report);
        let (files, error) = match plan::files(site, &mut names, &mut report) {
            Ok(files) => (files, None),
            Err(error) => (Files::default(), Some(format!("{error:#}"))),
        };
        let pages = pages.into_iter().map(|page| (page.file, "page".to_owned()));
        let skipped = report.skipped.into_iter();
        let skipped = skipped.map(|page| (page.what, page.why.to_owned()));
        let made = site.stand_ins.files().filter(|file| site.offers(*file));
        let made = made.map(|file| (file.name().to_owned(), "made".to_owned()));
        let fates = files.all.iter();
        let fates = fates.map(|(name, file)| (name.clone(), format!("{:?}", file.fate)));
        Offered {
            names: pages.chain(skipped).chain(fates).chain(made).collect(),
            files,
            error,
        }
    }
}

/// What making all pages from both folders showed, if they are the same.
#[derive(Default)]
struct Compared {
    /// The pages that neither folder can make, each with the reason.
    failed: Vec<(String, String)>,
    /// The pages that are never twice the same.
    unsteady: Vec<String>,
    warnings: BTreeSet<String>,
    /// What pages link to and visitors can't get, with the pages.
    links: BTreeMap<String, Vec<String>>,
    /// Why no file of the site can go into an export.
    no_files: Option<String>,
}

type Page = Result<String, String>;

/// Makes all pages from both folders. A difference is an error.
fn compare(site: &Site, copy: &Site) -> Result<Compared> {
    let ids = |site: &Site| -> Vec<String> {
        let pages = site.pages.iter().chain(&site.error_pages);
        pages.map(|page| page.id.clone()).collect()
    };
    let (before, after) = (ids(site), ids(copy));
    if before != after {
        let lost = before.iter().find(|id| !after.contains(id));
        let new = after.iter().find(|id| !before.contains(id));
        let what = match (lost, new) {
            (Some(id), _) => format!("the page {id} is missing in it"),
            (_, Some(id)) => format!("it has the page {id}, which the site doesn't have"),
            _ => "its pages are in another order".into(),
        };
        bail!("the copy isn't the same as the site, as {what}");
    }
    let alike = Alike::new(site, copy);
    let (offers, copied) = (Offered::of(site), Offered::of(copy));
    let reason = |error: &Option<String>| error.as_ref().map(|text| alike.text(text, true));
    if reason(&offers.error) != reason(&copied.error) {
        let error = copied.error.or(offers.error).unwrap_or_default();
        bail!(
            "the copy isn't the same as the site, as only one of them can give its files to \
             visitors: {error}"
        );
    }
    let names: BTreeSet<&String> = offers.names.keys().chain(copied.names.keys()).collect();
    if let Some(name) = names
        .into_iter()
        .find(|name| offers.names.get(*name) != copied.names.get(*name))
    {
        bail!("the copy isn't the same as the site, as what visitors get at {name} would change");
    }
    let mut found = Compared {
        no_files: offers.error.map(|error| without_root(&error, &site.root)),
        ..Compared::default()
    };
    let (known, optional) = (offers.files.names(), offers.files.optional());
    let made = site.stand_ins.files().filter(|file| site.offers(*file));
    let made = made.collect();
    let host = address::HOSTS[0];
    let links = Links::new(site, &known, &optional, host, None, made);
    let mut seen = AllSeen::default();
    for id in before.iter().map(Some).chain([None]) {
        let id = id.map(String::as_str);
        let name = id.map_or(NOWHERE.into(), |id| site.id_file_name(id));
        let make = |site: &Site| -> Page {
            let made = site.make(id).map(|made| made.body);
            made.unwrap_or_else(|| Err("there is no such page".into()))
        };
        let first = match site.make(id) {
            Some(made) => {
                found.warnings.extend(made.warnings);
                made.body
            }
            None => continue,
        };
        if let Ok(body) = &first {
            let linked = html::write(&links, Place::new(id), body).1;
            seen.add(&name, linked, false);
        }
        let other = make(copy);
        let mut is_same = alike.is_same(&first, &other);
        let mut is_steady = true;
        let mut makes = (first.is_ok(), first.is_err());
        // The last reason why the copy can't, and whether it ever can.
        let mut fails = (other.as_ref().err().cloned(), other.is_ok());
        for _ in 0..TRIES {
            if is_same {
                break;
            }
            let (again, other) = (make(site), make(copy));
            is_steady &= alike.is_same(&first, &again);
            is_same = alike.is_same(&again, &other);
            makes = (makes.0 || again.is_ok(), makes.1 || again.is_err());
            fails.1 |= other.is_ok();
            fails.0 = other.err().or(fails.0);
        }
        if is_same {
            if let Err(reason) = first {
                let reason = without_root(&reason, &site.root);
                // Then pages with the same fault have the same reason.
                let start = format!("{name}: ");
                let reason = reason.strip_prefix(&start).unwrap_or(&reason).to_owned();
                found.failed.push((name, reason));
            }
            continue;
        }
        // However random the page is, the site can make it, and the copy can't.
        let is_lost = makes.0 && !fails.1 || !makes.1 && fails.0.is_some();
        if !is_steady && !is_lost {
            found.unsteady.push(name);
            continue;
        }
        let what = match fails.0 {
            Some(reason) if is_lost => format!("The copy can't make it: {reason}"),
            _ => alike.first_difference(&first, &other),
        };
        bail!("{name}: this page would not be the same in the copy, so there is none. {what}");
    }
    look_in_files(site, &links, &offers.files, &mut seen);
    for name in &seen.used {
        if !is_same_file((site, &offers.files), (copy, &copied.files), name)? {
            bail!("the copy isn't the same as the site, as {name} isn't the same in it");
        }
    }
    for (link, on) in seen.lost() {
        let pages = found.links.entry(link).or_default();
        pages.extend(on);
    }
    Ok(found)
}

/// Whether a file is the same in both sites, to the last byte.
fn is_same_file(site: (&Site, &Files), copy: (&Site, &Files), name: &str) -> Result<bool> {
    let open = |(site, files): (&Site, &Files)| {
        let file = files.all.get(name);
        let file = file.map(|file| site.files.open(&file.wanted)).transpose();
        file.with_context(|| format!("cannot read {name}"))
    };
    let (Some(Some(one)), Some(Some(other))) = (open(site)?, open(copy)?) else {
        return Ok(false);
    };
    let (mut one, mut other) = (BufReader::new(one.file), BufReader::new(other.file));
    loop {
        let (a, b) = (one.fill_buf()?, other.fill_buf()?);
        let length = a.len().min(b.len());
        if length == 0 || a[..length] != b[..length] {
            return Ok(a.is_empty() && b.is_empty());
        }
        one.consume(length);
        other.consume(length);
    }
}

/// Tells whether two texts are the same but for the places of the two folders,
/// which themes can print, and which a page can have as its own text.
struct Alike {
    /// The longest first, as one can be a part of another.
    places: Vec<(String, String)>,
    /// How reasons name the folder with the pages, if the copy has another one.
    content: Option<[String; 2]>,
}

impl Alike {
    fn new(site: &Site, copy: &Site) -> Alike {
        let mut places = Vec::new();
        for site in [site, copy] {
            let setting = |name: &str| site.cfg.raw[name].as_str().unwrap_or("").to_owned();
            let root = site.root.display().to_string();
            let own = [setting("content_dir"), setting("assets_dir"), root];
            for (at, place) in own.into_iter().enumerate() {
                let sign = format!("<place {at}>");
                // As in JSON.
                places.push((place.replace('/', "\\/"), sign.clone()));
                places.push((place, sign));
            }
        }
        places.retain(|(place, _)| !place.is_empty());
        places.sort_by_key(|(place, _)| std::cmp::Reverse(place.len()));
        let content = [site, copy].map(|site| {
            let name = site.id_file_name("");
            let folder = name.strip_suffix(&site.cfg.content_ext);
            folder.unwrap_or(&name).to_owned()
        });
        Alike {
            places,
            content: (content[0] != content[1]).then_some(content),
        }
    }

    fn text(&self, text: &str, is_reason: bool) -> String {
        let mut text = text.to_owned();
        for (place, sign) in &self.places {
            text = text.replace(place, sign);
        }
        if is_reason {
            for folder in self.content.iter().flatten() {
                text = text.replace(folder, "<place 0>");
            }
        }
        text
    }

    fn is_same(&self, a: &Page, b: &Page) -> bool {
        match (a, b) {
            (Ok(a), Ok(b)) => a == b || self.text(a, false) == self.text(b, false),
            (Err(a), Err(b)) => a == b || self.text(a, true) == self.text(b, true),
            _ => false,
        }
    }

    /// Shows the first line that differs, as it is on the page.
    fn first_difference(&self, before: &Page, after: &Page) -> String {
        let (is_reason, before, after) = match (before, after) {
            (Ok(before), Ok(after)) => (false, before, after),
            (Err(before), Err(after)) => (true, before, after),
            (_, Err(reason)) => return format!("The copy can't make it: {reason}"),
            (Err(reason), _) => return format!("The site can't make it: {reason}"),
        };
        let (olds, news) = (self.text(before, is_reason), self.text(after, is_reason));
        let (mut olds, mut news) = (olds.lines(), news.lines());
        let mut at = 0;
        // The places have no line ends, so the lines are the same ones.
        let same = loop {
            let (old, new) = (olds.next(), news.next());
            if old != new || old.is_none() {
                let (old, new) = (old.unwrap_or(""), new.unwrap_or(""));
                break old
                    .chars()
                    .zip(new.chars())
                    .take_while(|(a, b)| a == b)
                    .count();
            }
            at += 1;
        };
        let short = |text: &str| -> String {
            let line = text.lines().nth(at).unwrap_or("");
            // Some of what comes before helps to find the place.
            let start = if line.chars().count() > 200 {
                same.saturating_sub(40)
            } else {
                0
            };
            line.chars()
                .skip(start)
                .take(200)
                .collect::<String>()
                .trim()
                .to_owned()
        };
        format!(
            "Line {} was `{}`, and would be `{}`",
            at + 1,
            short(before),
            short(after)
        )
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::os::unix::ffi::OsStrExt;

    use super::*;

    fn folder(files: &[&str]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for name in ["content/index.md", "themes/default/index.twig"]
            .iter()
            .chain(files)
        {
            let path = dir.path().join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, "x").unwrap();
        }
        dir
    }

    fn read(dir: &tempfile::TempDir) -> Site {
        load(&real_path(dir.path()).unwrap(), Timestamp::UNIX_EPOCH).unwrap()
    }

    /// Copies one folder of the site after `change` was done to the site.
    fn copied(name: &str, change: impl FnOnce(&Path, &mut Copier)) -> (String, List) {
        let (dir, out) = (folder(&["aaa/a.txt"]), tempfile::tempdir().unwrap());
        let site = read(&dir);
        let places = Places::of(&site).unwrap();
        let mut copier = Copier::new(&site, places, OutFolder::new(out.path(), None).unwrap());
        change(&site.root, &mut copier);
        let folder = Folder {
            path: site.root.join(name),
            name: name.to_owned(),
            is_left: false,
            private: None,
        };
        let made = copier.copy_folder(&folder, &mut Vec::new());
        let error = made.map_or_else(|e| format!("{e:#}"), |()| String::new());
        (error, copier.odd)
    }

    #[test]
    fn a_folder_that_becomes_a_link_is_not_followed() {
        let other = folder(&["a.txt"]);
        let (error, _) = copied("aaa", |root, _| {
            fs::rename(root.join("aaa"), root.join("bbb")).unwrap();
            std::os::unix::fs::symlink(other.path(), root.join("aaa")).unwrap();
        });
        assert!(error.contains("aaa has just changed"), "{error}");
        let (error, _) = copied("aaa", |_, _| {});
        assert_eq!(error, "");
    }

    /// The folder was read before, and then changed.
    #[test]
    fn a_file_behind_a_new_link_is_not_copied() {
        let (dir, other) = (folder(&[]), folder(&["a.txt"]));
        let out = tempfile::tempdir().unwrap();
        let site = read(&dir);
        let places = Places::of(&site).unwrap();
        let mut copier = Copier::new(&site, places, OutFolder::new(out.path(), None).unwrap());
        std::os::unix::fs::symlink(other.path(), site.root.join("aaa")).unwrap();
        let made = copier.copy_file("aaa/a.txt", &site.root.join("aaa/a.txt"));
        let error = made.unwrap_err().to_string();
        assert!(error.contains("a.txt has just changed"), "{error}");
        assert!(!out.path().join("aaa").exists());
    }

    #[test]
    fn nobody_else_can_look_in_while_it_runs() {
        use std::os::unix::fs::PermissionsExt;
        let (dir, out) = (folder(&[]), tempfile::tempdir().unwrap());
        let site = read(&dir);
        let places = Places::of(&site).unwrap();
        let mut copier = Copier::new(&site, places, OutFolder::new(out.path(), None).unwrap());
        copier.out.write("a/b.txt", &mut &b"x"[..]).unwrap();
        for (name, wanted) in [("a", 0o700), ("a/b.txt", 0o600)] {
            let meta = out.path().join(name).metadata().unwrap();
            assert_eq!(meta.permissions().mode() & 0o777, wanted, "{name}");
        }
    }

    #[test]
    fn php_code_is_found_across_two_reads() {
        let dir = tempfile::tempdir().unwrap();
        for (text, wanted) in [("ab<?php", true), ("abc<?=", true), ("ab<?xml", false)] {
            let path = dir.path().join("a");
            fs::write(&path, text).unwrap();
            let mut file = Watched {
                from: File::open(&path).unwrap(),
                last: Vec::new(),
                is_text: true,
                has_code: false,
            };
            while file.read(&mut [0; 3]).unwrap() > 0 {}
            assert_eq!(file.has_code, wanted, "{text}");
        }
    }

    #[test]
    fn a_name_that_is_taken_is_an_error() {
        let (error, _) = copied("aaa", |_, copier| {
            copier.out.write("aaa/a.txt", &mut &b"x"[..]).unwrap();
        });
        assert!(error.starts_with("aaa/a.txt can't be copied"), "{error}");
    }

    /// Only some systems can have such a file, so this one is made up.
    #[test]
    fn a_name_that_is_not_utf8_is_named() {
        let (_, odd) = copied("aaa", |root, copier| {
            let kind = root.join("aaa/a.txt").metadata().unwrap().file_type();
            let top = Folder {
                path: root.to_owned(),
                name: String::new(),
                is_left: false,
                private: None,
            };
            let name = OsStr::from_bytes(b"caf\xe9.txt");
            copier
                .copy_entry(&top, name, kind, &mut Vec::new())
                .unwrap();
        });
        let note = odd.note("odd").unwrap();
        assert_eq!(note, "odd: caf\u{fffd}.txt, whose name isn't valid UTF-8");
    }

    #[test]
    fn a_copy_with_another_linked_file_is_refused() {
        let site = |page: &str| {
            let dir = folder(&["cv/index.html"]);
            fs::write(dir.path().join("content/index.md"), "[a](/cv)").unwrap();
            fs::write(dir.path().join("cv/index.html"), page).unwrap();
            let theme = dir.path().join("themes/default/index.twig");
            fs::write(theme, "{{ content }}").unwrap();
            dir
        };
        let (one, same) = (site("a"), site("a"));
        assert!(compare(&read(&one), &read(&same)).is_ok());
        for other in ["b", "ab", ""] {
            let other = site(other);
            let error = compare(&read(&one), &read(&other)).err().unwrap();
            let error = error.to_string();
            assert!(error.contains("cv/index.html isn't the same"), "{error}");
        }
    }

    #[test]
    fn copies_with_other_pages_are_refused() {
        let site = read(&folder(&["content/a.md"]));
        for (files, wanted) in [
            (&[][..], "the page a is missing"),
            (&["content/a.md", "content/b.md"], "it has the page b"),
        ] {
            let error = compare(&site, &read(&folder(files))).err().unwrap();
            assert!(error.to_string().contains(wanted), "{error}");
        }
        let dir = folder(&["content/a.md"]);
        fs::create_dir(dir.path().join("config")).unwrap();
        fs::write(dir.path().join("config/config.yml"), "pages_order: desc").unwrap();
        let error = compare(&site, &read(&dir)).err().unwrap();
        assert!(error.to_string().contains("in another order"), "{error}");
    }
}
