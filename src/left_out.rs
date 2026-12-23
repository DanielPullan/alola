//! Parts of a Pico site that aren't used here. Pico would run or send them, so
//! the owner should know.

use std::fs;
use std::path::Path;

use serde_json::Value;

use crate::config::{Config, is_truthy};
use crate::content::is_ignored;
use crate::real_path::real_path;
use crate::stand_ins;
use crate::static_files::read_file;
use crate::windows;

/// How many names a line has.
const NAMED: usize = 10;

/// Whether this comes with Pico, or Pico keeps it private.
pub(crate) fn is_own(name: &str) -> bool {
    let name = windows::as_known(name);
    OWN.iter().any(|own| windows::as_known(own) == name)
}

/// What comes with Pico, or what Pico's `.htaccess` keeps private. An old
/// `config.php` holds settings.
const OWN: [&str; 20] = [
    "CHANGELOG.md",
    "CONTRIBUTING.md",
    "LICENSE",
    "LICENSE.md",
    "README.md",
    "composer.json",
    "composer.lock",
    "composer.phar",
    "config",
    "config.php",
    "content",
    "content-sample",
    "index.php",
    "index.php.dist",
    "lib",
    "plugins",
    "themes",
    "vendor",
    // Windows keeps notes in these.
    "Thumbs.db",
    "desktop.ini",
];

/// What people and programs add to the name of a file for a copy.
const BACKUP: [&str; 14] = [
    "backup", "bak", "bkp", "copy", "disabled", "dist", "new", "old", "orig", "original", "sav",
    "save", "swp", "tmp",
];

/// Whether a file is PHP by its name, or a copy of such a file. The last ending
/// counts, so `guide.php8.pdf` isn't.
pub(crate) fn is_php(name: &str) -> bool {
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

/// The names in a folder that aren't hidden, in order, and whether each is a
/// folder. Empty if it can't be read: most sites need none of these folders.
fn names_in(folder: &Path) -> Vec<(String, bool)> {
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    let mut names: Vec<(String, bool)> = entries
        .filter(|entry| !is_ignored(entry.file_name().as_encoded_bytes()))
        .map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            (name, entry.path().is_dir())
        })
        .collect();
    names.sort();
    names
}

/// The first of these names, and how many more there are.
pub(crate) fn listed(names: &[String]) -> String {
    let first = names[..names.len().min(NAMED)].join(", ");
    match names.len().saturating_sub(NAMED) {
        0 => first,
        more => format!("{first} and {more} more"),
    }
}

/// A list for the end of a note. A long one has a line for each name.
pub(crate) fn listing(names: &[String]) -> String {
    match names.len() {
        0..=5 => format!(" {}", names.join(", ")),
        _ => names.iter().map(|name| format!("\n    {name}")).collect(),
    }
}

/// `alola convert` leaves this file where there was a plugin which could be for
/// an older version of Pico, if the theme's templates depend on that.
pub(crate) const OLD_PLUGIN: &str = "plugins/older-plugin.txt";

/// The plugins in `plugins/`, in order, also those which are switched off.
/// Without Pico's example, which does nothing.
pub(crate) fn installed(root: &Path) -> Vec<String> {
    let mut names: Vec<String> = names_in(&root.join("plugins"))
        .into_iter()
        .filter_map(|(file, is_folder)| {
            let name = if is_folder {
                &*file
            } else {
                file.strip_suffix(".php")?
            };
            // A number in front only gives the order.
            let after = name.trim_start_matches(|c: char| c.is_ascii_digit());
            let name = match after.strip_prefix('-') {
                Some(after) if after.len() + 1 < name.len() => after,
                _ => name,
            };
            Some(name.to_owned())
        })
        .filter(|name| name != "DummyPlugin")
        .collect();
    names.sort();
    names.dedup();
    names
}

/// The plugins that Pico finds through Composer, in the file that Composer's
/// part for Pico writes. They needn't be in `plugins/`.
pub(crate) fn composer_plugins(root: &Path) -> Vec<String> {
    let list = read_file(&root.join("vendor/pico-plugin.php")).unwrap_or_default();
    let list = String::from_utf8_lossy(&list);
    let names = list.split("'installerName' => '").skip(1);
    let names = names.filter_map(|rest| Some(rest.split_once('\'')?.0.to_owned()));
    names.collect()
}

/// The plugins which could be for an older version of Pico. PicoDeprecated
/// looks at their versions before the settings are read, so one which is
/// switched off counts as well. So does the file that stands for one.
pub(crate) fn maybe_old_plugins(root: &Path) -> Vec<String> {
    let mut names = installed(root);
    names.retain(|name| name != "PicoDeprecated");
    if root.join(OLD_PLUGIN).is_file() {
        names.push(OLD_PLUGIN.into());
    }
    names
}

/// Whether the settings switch this plugin off.
pub(crate) fn is_off(name: &str, settings: &Value) -> bool {
    let own = [
        &settings[format!("{name}.enabled")],
        &settings[name]["enabled"],
    ];
    let set = own.into_iter().find(|value| !value.is_null());
    set.is_some_and(|value| !is_truthy(value))
}

/// The plugins which Pico would run, but for those whose work Alola does. And
/// what to say of PicoDeprecated, if it is one of them.
pub(crate) fn plugins_on(root: &Path, settings: &Value) -> (Vec<String>, Option<String>) {
    let mut names = installed(root);
    names.retain(|name| !is_off(name, settings) && !stand_ins::is_known(name));
    let count = names.len();
    names.retain(|name| name != "PicoDeprecated");
    let deprecated = (names.len() < count).then(|| {
        "the plugin PicoDeprecated isn't run: plugins for older versions of Pico, and an old \
         config.php, don't work. Themes for older versions work without it"
            .into()
    });
    (names, deprecated)
}

/// Those that ask visitors to sign in.
pub(crate) const SIGN_IN: [&str; 2] = ["PicoAuth", "PicoUsers"];

/// The warning for a site that has one of them, as nothing else keeps its private
/// pages private.
pub(crate) fn sign_in(root: &Path, settings: &Value) -> Option<String> {
    let mut there = installed(root);
    there.extend(composer_plugins(root));
    let is_on = |name: &&str| there.iter().any(|there| there == name) && !is_off(name, settings);
    let names: Vec<&str> = SIGN_IN.into_iter().filter(is_on).collect();
    (!names.is_empty()).then(|| {
        format!(
            "nobody has to sign in, as Alola doesn't run {}. Pages that needed it are open to \
             everybody now",
            names.join(" and ")
        )
    })
}

/// About the plugins which Pico would run.
pub(crate) fn plugins(root: &Path, settings: &Value) -> Vec<String> {
    let (names, deprecated) = plugins_on(root, settings);
    let mut warnings = Vec::from_iter(sign_in(root, settings));
    warnings.extend(deprecated);
    if !names.is_empty() {
        warnings.push(format!(
            "the plugins in plugins/ aren't run, as there are no plugins yet: {}",
            listed(&names)
        ));
    }
    warnings
}

/// The files and folders in the site's own folder which Pico's web server would
/// send, with whether each is a folder.
pub(crate) fn names_in_root(root: &Path, cfg: &Config) -> Vec<(String, bool)> {
    let real_root = real_path(root).unwrap_or_else(|_| root.to_owned());
    let assets = Path::new(cfg.raw["assets_dir"].as_str().unwrap_or("assets"));
    let used = [assets, &cfg.content_dir].map(|dir| real_path(dir).unwrap_or(dir.into()));
    let holds_pages = used[1] == real_root;
    let is_left_out = |(name, is_folder): &(String, bool)| {
        if is_own(name) {
            return false;
        }
        if holds_pages && (*is_folder || name.ends_with(&cfg.content_ext)) {
            return false;
        }
        let real = real_path(&root.join(name));
        !real.is_ok_and(|real| {
            used.iter()
                .any(|dir| dir != &real_root && dir.starts_with(&real))
        })
    };
    names_in(root).into_iter().filter(is_left_out).collect()
}

/// About those files and folders.
pub(crate) fn files_in_root(root: &Path, cfg: &Config) -> Vec<String> {
    let (scripts, files): (Vec<_>, Vec<_>) = names_in_root(root, cfg)
        .into_iter()
        .partition(|(name, is_folder)| !is_folder && name.ends_with(".php"));
    let named = |names: Vec<(String, bool)>| {
        let names: Vec<String> = names
            .into_iter()
            .map(|(name, is_folder)| if is_folder { name + "/" } else { name })
            .collect();
        listed(&names)
    };
    let mut warnings = Vec::new();
    if !files.is_empty() {
        warnings.push(format!(
            "files in the site's own folder aren't sent, but Pico's web server sends them: {} \
             (hint: let a web server in front send them, or move them to assets/. Their addresses \
             change then, so links to them have to change too: /images/a.jpg becomes \
             /assets/images/a.jpg)",
            named(files)
        ));
    }
    if !scripts.is_empty() {
        warnings.push(format!(
            "PHP files in the site's own folder aren't run: {}",
            named(scripts)
        ));
    }
    warnings
}
