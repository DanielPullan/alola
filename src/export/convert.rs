//! `alola convert`: a copy of a site that needs neither Pico nor PHP.
//!
//! Everything in the site's folder goes along, but for what belongs to Pico's
//! program, PHP, and version control. What is left out is named. In the end each
//! page is made from both folders, and has to be the same.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result, bail};
use jiff::Timestamp;

use super::folder::{self, OutFolder, Written};
use super::names::Names;
use super::own_files::{Left, entries, is_litter};
use super::report::Report;
use super::{address, plan};
use crate::config::{Config, config_files};
use crate::left_out::{self, OLD_PLUGIN, listed};
use crate::private_names::{FolderKind, folded, folder_kind, is_private_file};
use crate::real_path::real_path;
use crate::site::{Site, check_folder};
use crate::stand_ins::{self, StandIns};
use crate::static_files::open_file;

/// What came of it.
#[derive(Debug)]
pub struct Converted {
    pub pages: usize,
    /// Those that aren't pages.
    pub files: usize,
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

/// Files of Pico's program and of Composer in the site's own folder. Folders
/// too.
const PROGRAM: [&str; 13] = [
    ".build",
    ".phpcs.xml",
    ".phpdoc.xml",
    ".travis.yml",
    "auth.json",
    "composer.json",
    "composer.lock",
    "composer.phar",
    "config.php",
    "index.php",
    "index.php.dist",
    "plugins",
    "vendor",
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

const ABOUT_OLD_PLUGIN: &str = "\
This site had a plugin in the folder plugins/, and `alola convert` left it out.

Keep this file. The settings have `autoescape: html`, and the theme is for an
older version of Pico. Such a theme only escapes text if there is a plugin that
may be for an older version too. For Alola, this file stands for that plugin.
";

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
    let mut copier = Copier {
        pages: page_files(&site, &places),
        site: &site,
        places,
        out: OutFolder::new(out, None)?,
        links: Vec::new(),
        private: Left::default(),
        php: Left::default(),
        odd: Left::default(),
        program: Left::default(),
        files: 0,
    };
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

struct Copier<'a> {
    site: &'a Site,
    places: Places,
    pages: HashSet<PathBuf>,
    out: OutFolder,
    /// Each with its path in the copy.
    links: Vec<(String, PathBuf)>,
    /// What goes along although it looks private.
    private: Left,
    php: Left,
    /// Links and other things that can't be copied.
    odd: Left,
    program: Left,
    files: usize,
}

impl Copier<'_> {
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
            self.out
                .write(OLD_PLUGIN, &mut ABOUT_OLD_PLUGIN.as_bytes())?;
            self.files += 1;
            changed.push(format!(
                "keep the new file {OLD_PLUGIN}. The theme escapes text because the site had \
                 plugins, and this file stands for them"
            ));
        }
        changed.extend(self.keep_made_files()?);
        let copy = load(self.out.place(), now).context("the copy can't be used")?;
        let unsteady = compare(self.site, &copy)?;

        let mut notes = plugin_notes(self.site);
        for (left, about) in [
            (
                &self.php,
                "PHP files aren't in the copy, and what they do is lost",
            ),
            (
                &self.private,
                "these look private, and are in the copy too. The copy is for you, and not for a \
                 web host",
            ),
            (&self.odd, "these can't be copied"),
        ] {
            let texts = left.texts(&BTreeSet::new());
            if !texts.is_empty() {
                notes.push(format!("{about}: {}", texts.join("; ")));
            }
        }
        if !unsteady.is_empty() {
            notes.push(format!(
                "these pages show something else each time, so they couldn't be compared: {}",
                listed(&unsteady)
            ));
        }
        notes.extend(changed);
        let program = self.program.texts(&BTreeSet::new());
        if !program.is_empty() {
            notes.push(format!(
                "left out, as Alola has no use for it: {}",
                program.join("; ")
            ));
        }
        Ok(Converted {
            pages: self.pages.len(),
            files: self.files,
            notes,
        })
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
        self.out.write(&name, &mut text.as_bytes())?;
        self.files += 1;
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
        // The folders on the way to what goes along in any case.
        let assets = self.places.assets.iter().map(|assets| &assets.path);
        let kept = self.pages.iter().chain([&content.path]).chain(assets);
        let needed: HashSet<PathBuf> = kept
            .flat_map(|path| path.ancestors().skip(1))
            .map(Path::to_owned)
            .collect();
        while let Some(folder) = folders.pop() {
            self.copy_folder(&folder, &needed, &mut folders)?;
        }
        for (name, path) in std::mem::take(&mut self.links) {
            self.copy_link(&name, &path)?;
        }
        Ok(())
    }

    fn copy_folder(
        &mut self,
        folder: &Folder,
        needed: &HashSet<PathBuf>,
        folders: &mut Vec<Folder>,
    ) -> Result<()> {
        let cannot_read = || format!("cannot read {}", folder.path.display());
        let mut is_empty = true;
        for entry in entries(&folder.path).with_context(cannot_read)? {
            let path = entry.path();
            let name = entry.file_name();
            let is_plain = name.to_str().is_some();
            let name = name.to_string_lossy().into_owned();
            if is_litter(&name) {
                continue;
            }
            let full = match &*folder.name {
                "" => name.clone(),
                above => format!("{above}/{name}"),
            };
            let kind = entry.file_type().with_context(cannot_read)?;
            let shown = match kind.is_dir() {
                true => format!("{full}/"),
                false => full.clone(),
            };
            let is_page = self.pages.contains(&path);
            let is_version_control = VERSION_CONTROL.contains(&&*name);
            is_empty &= is_version_control;
            let is_kept = is_page || self.places.has(&path);
            let is_left =
                !is_kept && (folder.is_left || is_version_control || self.is_program(&path, &full));
            if is_left && !folder.is_left {
                self.program.add(&shown);
            }
            if is_left && !(kind.is_dir() && needed.contains(&path)) {
                continue;
            }
            if !is_plain {
                self.odd.add_for(&shown, ", whose name isn't valid UTF-8");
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
                self.copy_file(&full, &path)?;
                if !is_page {
                    self.files += 1;
                    if let Some(private) = &folder.private {
                        self.private.add(private);
                    } else if self.looks_private(&full, &name) {
                        self.private.add(&full);
                    }
                }
            } else {
                self.odd.add_for(&full, ", which is no ordinary file");
            }
        }
        if is_empty && !folder.is_left && !folder.name.is_empty() {
            self.out.make_folder(&folder.name)?;
        }
        Ok(())
    }

    /// Whether this belongs to Pico's program. `name` is its path in the site.
    fn is_program(&self, path: &Path, name: &str) -> bool {
        if let Some(name) = name.strip_prefix("config/") {
            // Alola reads no other files there.
            return !name.contains('/')
                && name != ".htaccess"
                && (!name.ends_with(".yml") || name.starts_with('.') || path.is_dir());
        }
        // Only the file's own start counts, and a link could lead anywhere.
        let starts_with = |start: &str| {
            let mut text = Vec::new();
            let read = open_file(path).map(|file| file.take(200).read_to_end(&mut text));
            let text = String::from_utf8_lossy(&text).replace('\r', "");
            read.is_ok() && text.trim_start().starts_with(start)
        };
        PROGRAM.contains(&name)
            || name == "lib" && path.join("Pico.php").is_file()
            || name == "content-sample" && self.site.root.join("content").exists()
            || TEXTS
                .iter()
                .any(|(own, start)| name == *own && starts_with(start))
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

    fn copy_file(&mut self, name: &str, path: &Path) -> Result<()> {
        let cannot_read = || format!("cannot read {}", path.display());
        let mut file = open_file(path).with_context(cannot_read)?;
        let meta = file.metadata().with_context(cannot_read)?;
        if !meta.is_file() {
            bail!("{} has just changed, so try again", path.display());
        }
        if let Written::Taken = self.out.write(name, &mut file)? {
            bail!(
                "{name} can't be copied, as this system takes its name for that of another file \
                 (hint: rename one of them)"
            );
        }
        // Who may read a key stays the same. The owner can go on writing.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::Permissions::from_mode(meta.permissions().mode() & 0o777 | 0o600);
            fs::set_permissions(self.out.place().join(name), mode)
                .with_context(|| format!("cannot write {name}"))?;
        }
        Ok(())
    }

    /// Makes a link again if it leads to something in the copy.
    fn copy_link(&mut self, name: &str, path: &Path) -> Result<()> {
        let Ok(target) = real_path(path) else {
            self.odd.add_for(name, ", a link that leads nowhere");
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
            None => ", a link to outside the site",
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
        self.odd.add_for(name, why);
        Ok(())
    }
}

/// Whether a file is PHP by its name, or a copy of such a file.
fn is_php(name: &str) -> bool {
    let name = name.to_lowercase();
    name.split('.').skip(1).any(|part| {
        let word = part.split(|c: char| !c.is_ascii_alphanumeric()).next();
        let word = word.unwrap_or("");
        let rest = word.strip_prefix("php");
        ["phtml", "phar"].contains(&word)
            || rest.is_some_and(|rest| rest == "s" || rest.bytes().all(|b| b.is_ascii_digit()))
    })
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
            "these plugins are lost, with all that they add to the site: {}",
            others.join(", ")
        ));
    }
    if !off.is_empty() {
        notes.push(format!(
            "these plugins were switched off, and are left out: {}",
            off.join(", ")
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

/// What visitors can get: each page and file with what becomes of it.
fn offered(site: &Site) -> BTreeMap<String, String> {
    let mut report = Report::default();
    let mut names = Names::default();
    let pages = plan::pages(site, &mut names, &mut report);
    let files = plan::files(site, &mut names, &mut report);
    let pages = pages.into_iter().map(|page| (page.file, "page".to_owned()));
    let skipped = report.skipped.into_iter();
    let skipped = skipped.map(|page| (page.what, page.why.to_owned()));
    // An error is about all files, and `alola build` says it again.
    let files = files.map(|files| files.all).unwrap_or_default().into_iter();
    let files = files.map(|(name, file)| (name, format!("{:?}", file.fate)));
    let made = site.stand_ins.files().filter(|file| site.offers(*file));
    let made = made.map(|file| (file.name().to_owned(), "made".to_owned()));
    pages.chain(skipped).chain(files).chain(made).collect()
}

/// Makes all pages from both folders. A difference is an error. Returns the
/// pages that are never twice the same.
fn compare(site: &Site, copy: &Site) -> Result<Vec<String>> {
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
    let (offers, copied) = (offered(site), offered(copy));
    let names: BTreeSet<&String> = offers.keys().chain(copied.keys()).collect();
    if let Some(name) = names
        .into_iter()
        .find(|name| offers.get(*name) != copied.get(*name))
    {
        bail!("the copy isn't the same as the site, as visitors wouldn't get {name} as before");
    }
    let mut unsteady = Vec::new();
    for id in before.iter().map(Some).chain([None]) {
        let name = id.map_or("the page for what isn't there".into(), |id| {
            site.id_file_name(id)
        });
        let make = |site: &Site| {
            let made = site.make(id.map(String::as_str)).map(|made| made.body);
            made.map(|made| made.map(|body| without_places(site, body)))
        };
        let is_same = |a: &Option<Result<String, String>>, b: &_| match (a, b) {
            // The reason can name a folder.
            (Some(Err(_)), Some(Err(_))) => true,
            (a, b) => a == b,
        };
        let (first, other) = (make(site), make(copy));
        if is_same(&first, &other) {
            continue;
        }
        let mut is_steady = true;
        let mut is_found = false;
        for _ in 0..TRIES {
            let again = make(site);
            is_steady &= is_same(&first, &again);
            is_found = is_same(&again, &make(copy));
            if is_found {
                break;
            }
        }
        if is_found {
            continue;
        }
        if !is_steady {
            unsteady.push(name);
            continue;
        }
        let text = |made: Option<Result<String, String>>| match made {
            Some(Ok(body)) => body,
            Some(Err(reason)) => format!("error: {reason}"),
            None => String::new(),
        };
        bail!(
            "{name}: this page would not be the same in the copy, so there is none. {}",
            first_difference(&text(first), &text(other))
        );
    }
    Ok(unsteady)
}

/// A theme can print the folders of the site.
fn without_places(site: &Site, body: String) -> String {
    let setting = |name: &str| site.cfg.raw[name].as_str().unwrap_or("").to_owned();
    let root = site.root.display().to_string();
    let places = [setting("content_dir"), setting("assets_dir"), root];
    let mut body = body;
    for (at, place) in places.iter().enumerate() {
        if !place.is_empty() {
            body = body.replace(place, &format!("<place {at}>"));
        }
    }
    body
}

fn first_difference(before: &str, after: &str) -> String {
    let (mut before, mut after) = (before.lines(), after.lines());
    let mut number = 0;
    loop {
        number += 1;
        let (old, new) = (before.next(), after.next());
        if old != new || old.is_none() {
            let short = |line: Option<&str>| -> String {
                let line = line.unwrap_or("").trim();
                line.chars().take(200).collect()
            };
            return format!(
                "Line {number} was `{}`, and would be `{}`",
                short(old),
                short(new)
            );
        }
    }
}
