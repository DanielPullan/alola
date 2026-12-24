//! The settings of a site, and the files such as `_meta.md` that count for all of it.

use std::collections::BTreeSet;
use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;

use alola::config::{Config, config_files};
use alola::security;
use alola::site::{Instead, Site};
use alola::{Because, PLUGINS_SETTING, plugins, real_path, unknown_plugins};
use serde_json::{Map, Value, json};

use crate::files::{hash, place_new, replace};
use crate::headers::set_setting;
use crate::offers::{Offers, Store};
use crate::pages::{self, Content};
use crate::plugins::Site as PluginSite;
use crate::sites::Open;
use crate::trouble::{Trouble, odd_request};

const USUAL_FILE: &str = "config.yml";

/// What the page of the app calls a setting, and its name in the file.
const PLAIN: [(&str, &str); 4] = [
    ("title", "site_title"),
    ("base_url", "base_url"),
    ("date_format", "date_format"),
    ("timezone", "timezone"),
];

/// A file in `config/`.
#[derive(Debug, Clone)]
struct File {
    path: PathBuf,
    /// `None` if it isn't there yet.
    old: Option<String>,
    new: String,
}

/// All of them, the one that counts first at the start.
#[derive(Debug, Clone)]
struct Files(Vec<File>);

impl Files {
    fn read(site: &Open) -> Result<Files, Trouble> {
        let mut files = Vec::new();
        for path in config_files(&site.root)? {
            // A link stays one, and what it leads to changes.
            let real = real_path(&path).map_err(|e| Trouble::io("read", &path, &e))?;
            let text = fs::read_to_string(&real).map_err(|e| Trouble::io("read", &path, &e))?;
            files.push(File {
                path: real,
                old: Some(text.clone()),
                new: text,
            });
        }
        Ok(Files(files))
    }

    fn hash(&self) -> String {
        let mut all = String::new();
        for file in &self.0 {
            // One that is about to be made isn't there for anybody else.
            let Some(text) = &file.old else { continue };
            all += &format!("{} {}\n", hash(text.as_bytes()), file.path.display());
        }
        hash(all.as_bytes())
    }

    /// As Pico reads them: the first file that has a setting counts.
    fn settings(&self, text: impl Fn(&File) -> &str) -> Map<String, Value> {
        let mut all = Map::new();
        for file in &self.0 {
            for (name, value) in alola::themes::settings(text(file)).unwrap_or_default() {
                all.entry(name).or_insert(value);
            }
        }
        all
    }

    fn now(&self) -> Map<String, Value> {
        self.settings(|file| &file.new)
    }

    /// The settings that differ from those on the disk.
    fn changes(&self) -> Map<String, Value> {
        let old = self.settings(|file| file.old.as_deref().unwrap_or(""));
        let mut new = self.now();
        for name in old.keys() {
            new.entry(name.clone()).or_insert(Value::Null);
        }
        new.retain(|name, value| old.get(name) != Some(value));
        new
    }

    fn set(&mut self, site: &Open, path: &[&str], value: Option<&Value>) -> Result<(), Trouble> {
        let has = |file: &File| {
            alola::themes::settings(&file.new).is_some_and(|all| all.contains_key(path[0]))
        };
        let mut having: Vec<usize> = (0..self.0.len()).filter(|at| has(&self.0[*at])).collect();
        match value {
            // Else the one in the next file would count.
            None => {}
            Some(_) if having.is_empty() => having.push(self.usual(site)),
            Some(_) => having.truncate(1),
        }
        for at in having {
            let file = &mut self.0[at];
            file.new = set_setting(&file.new, path, value).map_err(|stuck| {
                let name = file.path.file_name().unwrap_or_default().to_string_lossy();
                let line = stuck.line;
                let error = format!(
                    "config/{name}, line {line}: this is written in a way that can't be changed safely here."
                );
                Trouble::new(422, error, "Change it in the file itself.")
                    .with("file", format!("config/{name}"))
                    .with("line", line)
            })?;
        }
        Ok(())
    }

    /// The place of the file for a setting that no file has.
    fn usual(&mut self, site: &Open) -> usize {
        let found = self
            .0
            .iter()
            .position(|file| file.path.ends_with(USUAL_FILE));
        found.unwrap_or_else(|| {
            let file = File {
                path: site.root.join("config").join(USUAL_FILE),
                old: None,
                new: String::new(),
            };
            self.0.insert(0, file);
            0
        })
    }

    /// What Alola does with these settings.
    fn config(&self, site: &Open) -> Result<Config, Trouble> {
        Ok(Config::load_with(&site.root, &self.changes())?.0)
    }

    fn plugins(&self, site: &Open) -> Result<Vec<(&'static str, Option<Because>)>, Trouble> {
        Ok(plugins(&site.root, &self.config(site)?))
    }

    /// Switches a plugin on or off. Whether it is, only Alola says. So this tries the ways
    /// there are, the smallest first, until that one plugin is as wanted and all others
    /// are as they were.
    fn switch(&mut self, site: &Open, name: &str, on: bool) -> Result<(), Trouble> {
        let before = self.plugins(site)?;
        let Some((_, because)) = before.iter().find(|(known, _)| *known == name) else {
            let error = format!("Alola has no plugin \"{name}\".");
            return Err(Trouble::new(422, error, "Load the settings again."));
        };
        if because.is_some() == on {
            return Ok(());
        }
        let now = self.now();
        let dotted = format!("{name}.enabled");
        let is_set = |value: Option<&Value>| value.is_some_and(|value| !value.is_null());
        // The first one counts if both are there.
        let nested = is_set(now.get(name).and_then(|own| own.get("enabled")));
        let own: Vec<&str> = match nested && !is_set(now.get(&dotted)) {
            true => vec![name, "enabled"],
            false => vec![&dotted],
        };
        let has_own = nested || is_set(now.get(&dotted));
        let mut names: Vec<Value> = match now.get(PLUGINS_SETTING) {
            Some(Value::Array(names)) => names.clone(),
            None | Some(Value::Null) => Vec::new(),
            Some(other) => vec![other.clone()],
        };
        let is_named = names.iter().any(|named| named == name);
        match on {
            true if !is_named => names.push(name.into()),
            true => {}
            false => names.retain(|named| named != name),
        }
        let names = Value::Array(names);
        let (own, list) = ((own.as_slice(), json!(on)), (&[PLUGINS_SETTING][..], names));
        let ways: &[&[&(&[&str], Value)]] = match (on, has_own, is_named) {
            (true, true, _) => &[&[&own], &[&list], &[&own, &list]],
            (true, false, _) => &[&[&list], &[&own]],
            (false, _, true) => &[&[&list], &[&own]],
            (false, _, false) => &[&[&own]],
        };
        let is_right = |files: &Files| -> Result<bool, Trouble> {
            let after = files.plugins(site)?;
            Ok(before
                .iter()
                .zip(&after)
                .all(|(was, is)| match was.0 == name {
                    true => is.1.is_some() == on,
                    false => was == is,
                }))
        };
        let mut why = None;
        for way in ways {
            let mut files = self.clone();
            let done = way
                .iter()
                .try_for_each(|(path, value)| files.set(site, path, Some(value)))
                .and_then(|()| is_right(&files));
            match done {
                Ok(true) => {
                    *self = files;
                    return Ok(());
                }
                Ok(false) => {}
                Err(trouble) => {
                    why.get_or_insert(trouble);
                }
            }
        }
        Err(why.unwrap_or_else(|| {
            let word = if on { "on" } else { "off" };
            let error = format!("{name} can't be switched {word} without changing something else.");
            Trouble::new(422, error, "Change it in the files in config/ itself.")
        }))
    }
}

/// One of the files such as `_meta.md`.
#[derive(Debug)]
struct Part {
    file: String,
    old: Option<String>,
    new: String,
}

/// What would change, before anything is written.
#[derive(Debug)]
pub struct Plan {
    files: Files,
    parts: Vec<Part>,
}

impl Plan {
    /// For a look at the site as it would be.
    pub fn instead(&self) -> Instead {
        let texts = self.parts.iter();
        Instead {
            settings: self.files.changes(),
            texts: texts
                .map(|part| (part.file.clone(), part.new.clone()))
                .collect(),
            ..Instead::default()
        }
    }
}

fn map<'a>(value: &'a Value, what: &str) -> Result<&'a Map<String, Value>, Trouble> {
    value
        .as_object()
        .ok_or_else(|| odd_request(format!("{what} has to be a map")))
}

fn some(value: &Value) -> Option<&Value> {
    Some(value).filter(|value| !value.is_null())
}

/// Works out what the wanted changes do to the files. `null` takes a value out. `header` has
/// the lines for files such as `_meta.md`.
pub fn plan(site: &Open, content: &Content, set: &Value) -> Result<Plan, Trouble> {
    let mut files = Files::read(site)?;
    let mut changed = Vec::new();
    let nothing = Map::new();
    let set = if set.is_null() {
        &nothing
    } else {
        map(set, "set")?
    };
    for (name, value) in set {
        match &**name {
            "header" => {
                for (file, lines) in map(value, "header")? {
                    let lines = map(lines, "the lines of a file")?;
                    changed.push(plan_part(content, file, lines)?);
                }
            }
            _ => plan_one(site, content, &mut files, name, value)?,
        }
    }
    Ok(Plan {
        files,
        parts: changed,
    })
}

fn plan_part(content: &Content, file: &str, set: &Map<String, Value>) -> Result<Part, Trouble> {
    if !part_files(content).contains(file) {
        let error = format!("The theme has no options in {file}.");
        return Err(Trouble::new(422, error, "Load the settings again."));
    }
    let old = pages::part(content, file)?;
    let text = old.as_deref().unwrap_or("");
    let new = pages::with_fields(content.offers(), text, set).map_err(|stuck| {
        let line = stuck.line;
        let error = format!(
            "{file}, line {line}: this is written in a way that can't be changed safely here."
        );
        Trouble::new(422, error, "Change it in the text itself.")
            .with("file", file)
            .with("line", line)
    })?;
    Ok(Part {
        file: file.to_owned(),
        old,
        new,
    })
}

fn plan_one(
    site: &Open,
    content: &Content,
    files: &mut Files,
    name: &str,
    value: &Value,
) -> Result<(), Trouble> {
    if name == "base_url" {
        crate::publishing::address(value)?;
    }
    if let Some((_, own)) = PLAIN.iter().find(|(known, _)| *known == name) {
        return files.set(site, &[own], some(value));
    }
    match name {
        "menu" => files.set(site, &["theme_config", "menu"], some(value)),
        "theme_config" => {
            for (name, value) in map(value, "theme_config")? {
                let path = path_of(files.now().get("theme_config"), name);
                let path: Vec<&str> = path.iter().map(String::as_str).collect();
                files.set(site, &[&["theme_config"], &*path].concat(), some(value))?;
            }
            Ok(())
        }
        "config" => {
            for (name, value) in map(value, "config")? {
                if !config_names(content.offers()).any(|known| known == name) {
                    let error = format!("The theme has no setting \"{name}\".");
                    return Err(Trouble::new(422, error, "Load the settings again."));
                }
                let path = path_of(Some(&Value::Object(files.now())), name);
                let path: Vec<&str> = path.iter().map(String::as_str).collect();
                files.set(site, &path, some(value))?;
            }
            Ok(())
        }
        "security" => {
            for (name, value) in map(value, "security")? {
                files.set(site, &[security::SETTING, name], some(value))?;
            }
            Ok(())
        }
        "plugins" => {
            for (name, on) in map(value, "plugins")? {
                let on = on
                    .as_bool()
                    .ok_or_else(|| odd_request("a plugin is true or false"))?;
                files.switch(site, name, on)?;
            }
            Ok(())
        }
        other => Err(odd_request(format!("there is no setting \"{other}\""))),
    }
}

/// A dot goes into a map, unless this is a whole name in the file.
fn path_of(map: Option<&Value>, name: &str) -> Vec<String> {
    match map.is_some_and(|map| map.get(name).is_some()) {
        true => vec![name.to_owned()],
        false => name.split('.').map(str::to_owned).collect(),
    }
}

/// The settings at the top level that the theme offers.
fn config_names(offers: &Offers) -> impl Iterator<Item = &String> {
    let all = offers.options.iter();
    let all = all.filter(|offer| offer.store == Store::Config);
    all.map(|offer| &offer.field.name)
}

/// The files in `content/` that hold options of the theme for the whole site.
fn part_files(content: &Content) -> BTreeSet<String> {
    let all = content.offers().options.iter();
    all.filter_map(|offer| match &offer.store {
        Store::HeaderOf(file) => Some(format!("{file}{}", content.config.content_ext)),
        _ => None,
    })
    .collect()
}

/// What the person has seen of all files that can change here.
fn seen(content: &Content, files: &Files) -> Result<String, Trouble> {
    let mut all = files.hash();
    for file in part_files(content) {
        if let Some(text) = pages::part(content, &file)? {
            all += &format!("\n{} {file}", hash(text.as_bytes()));
        }
    }
    Ok(hash(all.as_bytes()))
}

/// Puts a value where its name says, as it stands in the settings.
fn insert(all: &mut Map<String, Value>, path: &[String], value: Value) {
    match path {
        [] => {}
        [name] => {
            all.insert(name.clone(), value);
        }
        [name, rest @ ..] => {
            let below = all.entry(name.clone()).or_insert_with(|| json!({}));
            if let Value::Object(below) = below {
                insert(below, rest, value);
            }
        }
    }
}

pub fn get(site: &Open) -> Result<Value, Trouble> {
    let content = Content::of(site)?;
    let files = Files::read(site)?;
    let settings = files.now();
    let mut header = Map::new();
    for file in part_files(&content) {
        let text = pages::part(&content, &file)?;
        let values = pages::part_values(text.as_deref().unwrap_or(""));
        header.insert(file, values.into());
    }
    let mut config = Map::new();
    let whole = Value::Object(settings.clone());
    for name in config_names(content.offers()) {
        let path = path_of(Some(&whole), name);
        let value = path.iter().try_fold(&whole, |value, name| value.get(name));
        if let Some(value) = value {
            insert(&mut config, &path, value.clone());
        }
    }
    let mut theme_config = settings.get("theme_config").cloned().unwrap_or_default();
    if theme_config.is_null() {
        theme_config = json!({});
    }
    let menu = theme_config.get("menu").filter(|menu| menu.is_array());
    Ok(json!({
        "seen": seen(&content, &files)?,
        "title": content.config.site_title,
        "base_url": settings.get("base_url"),
        // Null if nothing is set. The example is what a date looks like now.
        "date_format": settings.get("date_format"),
        "date_example": content.date_example(),
        "timezone": content.config.timezone,
        "theme": content.config.theme,
        "menu": menu.cloned().unwrap_or_else(|| json!([])),
        "theme_config": theme_config,
        "config": config,
        "header": header,
        "plugins": plugin_list(site, &content, &files)?,
        "security": content.config.security.to_json(),
    }))
}

fn plugin_list(site: &Open, content: &Content, files: &Files) -> Result<Vec<Value>, Trouble> {
    let pages: Vec<_> = content
        .all()?
        .into_iter()
        .map(|(_, _, page)| page)
        .collect();
    let config = &content.config;
    let needs = PluginSite::new(&site.root, &config.theme, &config.raw, &pages);
    let has_list = |file: &&File| {
        alola::themes::settings(&file.new).is_some_and(|all| all.contains_key(PLUGINS_SETTING))
    };
    let file = files.0.iter().find(has_list);
    let file = file.and_then(|file| file.path.file_name());
    let setting = file.map_or("the settings".to_owned(), |name| {
        format!("{PLUGINS_SETTING} in config/{}", name.to_string_lossy())
    });
    let known = plugins(&site.root, config)
        .into_iter()
        .map(|(name, because)| {
            json!({
                "name": name,
                "on": because.is_some(),
                "because": because.map(|because| match because {
                    Because::Folder => format!("the folder plugins/{name}"),
                    Because::Setting => setting.clone(),
                }),
                "folder": because == Some(Because::Folder),
                "needs": needs.lacks(name),
                "known": true,
            })
        });
    let unknown = unknown_plugins(&site.root).into_iter();
    let unknown = unknown.map(|name| json!({ "name": name, "on": false, "known": false }));
    Ok(known.chain(unknown).collect())
}

/// Changes the settings, if they are still what the person has seen.
pub fn put(site: &Open, wanted: &Value) -> Result<Value, Trouble> {
    let _settings = site.changes_settings();
    let _pages = site.changes_pages();
    let content = Content::of(site)?;
    let plan = plan(site, &content, &wanted["set"])?;
    if wanted["seen"].as_str() != Some(&seen(&content, &plan.files)?) {
        return Err(settings_changed());
    }
    try_out(site, &plan)?;
    write(site, &content, &plan)?;
    get(site)
}

fn settings_changed() -> Trouble {
    let error = "The settings have changed since you opened them.";
    let hint = "Another program has written to them. Load them again.";
    Trouble::new(409, error, hint)
}

/// A site that works mustn't stop because of a setting.
fn try_out(site: &Open, plan: &Plan) -> Result<(), Trouble> {
    plan.files.config(site)?;
    if Site::load(&site.root).is_err() {
        return Ok(());
    }
    Site::load_with(&site.root, &plan.instead()).map_err(|e| {
        let trouble = Trouble::from(e);
        let error = format!(
            "The site can't be shown with this change: {}",
            trouble.error
        );
        Trouble { error, ..trouble }
    })?;
    Ok(())
}

/// All or nothing: after an error, what was written goes back.
fn write(site: &Open, content: &Content, plan: &Plan) -> Result<(), Trouble> {
    let mut done: Vec<&File> = Vec::new();
    let mut parts_done: Vec<&Part> = Vec::new();
    let changed = plan.files.0.iter();
    let changed = changed.filter(|file| file.old.as_deref() != Some(&*file.new));
    let write = || -> Result<(), Trouble> {
        for file in changed {
            write_file(site, file)?;
            done.push(file);
        }
        for part in &plan.parts {
            if part.old.as_deref().unwrap_or("") != part.new {
                pages::write_part(content, &part.file, part.old.as_deref(), &part.new)?;
                parts_done.push(part);
            }
        }
        Ok(())
    };
    write().inspect_err(|_| {
        for part in parts_done {
            // It looks too, and an empty text is as good as none.
            let old = part.old.as_deref().unwrap_or("");
            let _ = pages::write_part(content, &part.file, Some(&part.new), old);
        }
        for file in done {
            // Only what this has written goes, and not what somebody has put there since.
            let is_ours = || match fs::read(&file.path)? == file.new.as_bytes() {
                true => Ok(()),
                false => Err(std::io::Error::from(ErrorKind::Interrupted)),
            };
            let _ = match &file.old {
                Some(old) => replace(&file.path, old.as_bytes(), is_ours),
                None => is_ours().and_then(|()| fs::remove_file(&file.path)),
            };
        }
    })
}

fn write_file(site: &Open, file: &File) -> Result<(), Trouble> {
    let trouble = |e: std::io::Error| match e.kind() {
        ErrorKind::AlreadyExists | ErrorKind::Interrupted => settings_changed(),
        _ => Trouble::io("save", &file.path, &e),
    };
    let Some(old) = &file.old else {
        fs::create_dir_all(site.root.join("config")).map_err(trouble)?;
        return place_new(&file.path, file.new.as_bytes(), None).map_err(trouble);
    };
    replace(&file.path, file.new.as_bytes(), || {
        match fs::read(&file.path)? == old.as_bytes() {
            true => Ok(()),
            false => Err(std::io::Error::from(ErrorKind::Interrupted)),
        }
    })
    .map_err(trouble)
}

/// For a new blog.
pub fn set_title(site: &Open, title: &str) -> Result<(), Trouble> {
    let seen = get(site)?["seen"].clone();
    put(site, &json!({ "set": { "title": title }, "seen": seen })).map(|_| ())
}
