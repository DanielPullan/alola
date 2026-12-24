//! What readers have: the pages as they were published last, with their texts, and how the
//! rest of the site was. All of it is in the app's own folder.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use alola::plugins;
use alola::site::{Instead, Site};
use serde_json::{Map, Value, json};

use crate::files::{hash, private_folder, write_private};
use crate::offers::Store;
use crate::pages::{Content, ToPublish};
use crate::publishing;
use crate::sites::Open;
use crate::trouble::Trouble;

const FILE: &str = "readers.json";

/// The most files of a folder that are looked at to see whether anything changed.
const MOST_FILES: usize = 100_000;

/// The name that a page has when it is no draft.
pub fn public_name(file: &str) -> String {
    match file.rsplit_once('/') {
        Some((folder, name)) => format!("{folder}/{}", name.trim_start_matches('_')),
        None => file.trim_start_matches('_').to_owned(),
    }
}

/// A page that readers have.
#[derive(Debug, Clone, Default)]
struct Had {
    hash: String,
    title: String,
    /// The whole one.
    address: Option<String>,
}

/// Something that can be kept once a run is over.
#[derive(Debug, Clone, Default)]
pub struct Readers {
    /// When the last whole run was over.
    pub when: Option<u64>,
    had: BTreeMap<String, Had>,
    waiting: BTreeSet<String>,
    /// What the site was apart from its pages, a hash for each part.
    parts: Map<String, Value>,
    texts: PathBuf,
}

impl Readers {
    /// Those of the way of publishing that is chosen now.
    pub fn of(site: &Open) -> Readers {
        let mut all = Readers {
            texts: site.state.texts(),
            ..Readers::default()
        };
        let Some((way, last)) = publishing::last(site) else {
            return all;
        };
        all.when = last.when;
        let kept = site.state.read(FILE).filter(|kept| kept["way"] == way);
        let Some(kept) = kept else {
            // Another way was in between, but the hashes are still known.
            let had = last.sources.into_iter().map(|(file, hash)| {
                let had = Had {
                    hash,
                    ..Had::default()
                };
                (file, had)
            });
            all.had = had.collect();
            return all;
        };
        let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
        for (file, about) in kept["pages"].as_object().into_iter().flatten() {
            let had = Had {
                hash: text(&about["hash"]),
                title: text(&about["title"]),
                address: about["address"].as_str().map(str::to_owned),
            };
            all.had.insert(file.clone(), had);
        }
        let waiting = kept["waiting"].as_array().into_iter().flatten();
        all.waiting = waiting.map(text).collect();
        all.parts = kept["parts"].as_object().cloned().unwrap_or_default();
        all
    }

    fn page(&self, file: &str) -> Option<&Had> {
        self.had.get(&public_name(file))
    }

    pub fn hash(&self, file: &str) -> Option<&String> {
        self.page(file).map(|had| &had.hash)
    }

    pub fn address(&self, file: &str) -> Option<&String> {
        self.page(file)?.address.as_ref()
    }

    /// The file with the text that readers have.
    pub fn text(&self, file: &str) -> Option<PathBuf> {
        let hash = self.hash(file)?;
        let is_hash = hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit());
        let path = self.texts.join(hash);
        (is_hash && path.is_file()).then_some(path)
    }

    /// Whether the page was left out the last time, as its date was still to come.
    pub fn waited(&self, file: &str) -> bool {
        self.waiting.contains(file)
    }

    /// The file and title of each page that they have.
    pub fn pages(&self) -> impl Iterator<Item = (&String, &String)> {
        self.had.iter().map(|(file, had)| (file, &had.title))
    }

    /// What is another by now, apart from the pages.
    pub fn site_waits(&self, site: &Open, content: &Content) -> Vec<String> {
        if self.parts.is_empty() {
            return Vec::new();
        }
        let now = parts(site, content);
        let other = now
            .into_iter()
            .filter(|(name, hash)| self.parts.get(name) != Some(hash));
        other.map(|(name, _)| name).collect()
    }
}

/// How the site is now, to be kept if it gets to its readers.
#[derive(Debug, Clone)]
pub struct Now {
    pub pages: BTreeMap<String, String>,
    waiting: Vec<String>,
    addresses: BTreeMap<String, String>,
    parts: Map<String, Value>,
}

impl Now {
    /// `address` is that of the whole site.
    pub fn of(site: &Open, content: &Content, all: ToPublish, address: Option<&str>) -> Now {
        let mut addresses = BTreeMap::new();
        let instead = Instead {
            address: address.map(|address| format!("{}/", address.trim_end_matches('/'))),
            ..Instead::default()
        };
        if address.is_some()
            && let Ok(whole) = Site::load_with(&site.root, &instead)
        {
            for page in whole.pages.iter() {
                let file = format!("{}{}", page.id, whole.cfg.content_ext);
                addresses.insert(file, page.url.clone());
            }
        }
        Now {
            pages: all.pages,
            waiting: all.waiting,
            addresses,
            parts: parts(site, content),
        }
    }

    /// Whether this page is left out until its date.
    pub fn waits(&self, file: &str) -> bool {
        self.waiting.iter().any(|other| other == file)
    }

    /// Keeps it as what readers have.
    pub fn keep(&self, site: &Open, way: &Value) -> Result<(), Trouble> {
        let folder = site.state.texts();
        let cannot = |e: std::io::Error| Trouble::io("write", &folder, &e);
        private_folder(&folder).map_err(cannot)?;
        let mut pages = Map::new();
        let mut hashes = BTreeSet::new();
        for (file, text) in &self.pages {
            let hash = hash(text.as_bytes());
            let path = folder.join(&hash);
            if !path.is_file() {
                write_private(&path, text.as_bytes()).map_err(cannot)?;
            }
            let about = json!({
                "hash": hash,
                "title": crate::headers::fields(text).title,
                "address": self.addresses.get(file),
            });
            pages.insert(file.clone(), about);
            hashes.insert(hash);
        }
        let all = json!({
            "way": way, "pages": pages, "waiting": self.waiting, "parts": self.parts,
        });
        site.state.write(FILE, &all)?;
        for entry in fs::read_dir(&folder).into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.len() == 64 && !hashes.contains(&name) {
                let _ = fs::remove_file(entry.path());
            }
        }
        Ok(())
    }
}

/// A hash of the names, sizes and times in a folder. To read all of it would take too long
/// for a list of pages.
fn stamp(folder: &Path) -> String {
    let mut all = Vec::new();
    let mut folders = vec![folder.to_owned()];
    while let Some(next) = folders.pop() {
        for entry in fs::read_dir(&next).into_iter().flatten().flatten() {
            let (path, Ok(about)) = (entry.path(), entry.metadata()) else {
                continue;
            };
            if entry.file_name().to_string_lossy().starts_with('.') || all.len() >= MOST_FILES {
                continue;
            }
            if about.is_dir() {
                folders.push(path);
                continue;
            }
            let time = about
                .modified()
                .ok()
                .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
                .unwrap_or_default();
            let name = path.strip_prefix(folder).unwrap_or(&path).to_owned();
            all.push(format!("{} {} {time:?}", name.display(), about.len()));
        }
    }
    all.sort();
    hash(all.join("\n").as_bytes())
}

fn parts(site: &Open, content: &Content) -> Map<String, Value> {
    let config = &content.config;
    let mut settings = config.raw.as_object().cloned().unwrap_or_default();
    settings.shift_remove("theme");
    let mut options = settings.shift_remove("theme_config").unwrap_or_default();
    let menu = match &mut options {
        Value::Object(options) => options.shift_remove("menu").unwrap_or_default(),
        _ => Value::Null,
    };
    let mut others = Map::new();
    let mut texts = Vec::new();
    for offer in &content.offers().options {
        match &offer.store {
            Store::Config => {
                let name = &offer.field.name;
                let first = name.split('.').next().unwrap_or(name);
                for name in [name, first] {
                    if let Some(value) = settings.shift_remove(name) {
                        others.insert(name.to_owned(), value);
                    }
                }
            }
            Store::HeaderOf(_) => {
                // One such as index.md is a page, and says so itself.
                let text = offer.part().and_then(|file| {
                    let path = content.existing(&file).ok()?;
                    fs::read(path).ok()
                });
                texts.push(text.map(|text| hash(&text)));
            }
            _ => {}
        }
    }
    let on = plugins(&site.root, config).into_iter();
    let on: Vec<&str> = on
        .filter(|(_, because)| because.is_some())
        .map(|(name, _)| name)
        .collect();
    let theme = format!(
        "{} {}",
        config.theme,
        stamp(&site.root.join("themes").join(&config.theme))
    );
    let assets = stamp(&site.root.join("assets"));
    let all = [
        ("theme", json!(theme)),
        ("options", json!([options, others, texts])),
        ("menu", menu),
        ("settings", json!([settings, on])),
        ("pictures", json!(assets)),
    ];
    let all = all.into_iter();
    all.map(|(name, value)| (name.to_owned(), hash(value.to_string().as_bytes()).into()))
        .collect()
}
