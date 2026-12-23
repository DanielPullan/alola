//! What the plugin PicoFilePrefixes does: in some folders, a page has an address
//! without the part of its file's name up to the first `.`, such as a date.

use std::collections::{HashMap, HashSet};

use serde_json::Value;

use crate::content::{Page, without_index};
use crate::php;

/// Gives such pages their short addresses. `settings` are the plugin's own.
pub(crate) fn shorten(pages: &mut [Page], settings: &Value) {
    let folders = |name: &str, default: &[&str]| -> Vec<String> {
        match settings.as_object().and_then(|all| all.get(name)) {
            Some(Value::Array(list)) => list.iter().filter_map(php::to_text).collect(),
            Some(_) => Vec::new(),
            None => default.iter().map(ToString::to_string).collect(),
        }
    };
    let (deep, flat) = (folders("recursiveDirs", &["blog"]), folders("dirs", &[]));
    let counts = |folder: &str| {
        let is_in = |top: &String| {
            let rest = folder.strip_prefix(&**top);
            top == "." || rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        };
        deep.iter().any(is_in) || flat.iter().any(|own| own == folder)
    };
    let ids: HashSet<&str> = pages.iter().map(|page| &*page.id).collect();
    let mut short: HashMap<String, usize> = HashMap::new();
    for (at, page) in pages
        .iter()
        .enumerate()
        .filter(|(_, page)| !page.is_draft())
    {
        let (folder, name) = page.id.rsplit_once('/').unwrap_or((".", &page.id));
        let Some((_, name)) = name.split_once('.').filter(|_| counts(folder)) else {
            continue;
        };
        let address = match folder {
            "." => name.to_owned(),
            folder => format!("{folder}/{name}"),
        };
        let is_taken = [address.clone(), format!("{address}/index")]
            .iter()
            .any(|id| ids.contains(&**id));
        if name.is_empty() || is_taken {
            continue;
        }
        // Of two, the one with the higher prefix gets it.
        let winner = short.entry(address).or_insert(at);
        if pages[*winner].id < page.id {
            *winner = at;
        }
    }
    for (address, at) in short {
        pages[at].address = address;
    }
}

/// The places of the pages with a short address, by that.
pub(crate) fn places(pages: &[Page]) -> HashMap<String, usize> {
    let short = pages.iter().enumerate();
    let short = short.filter(|(_, page)| page.address != page.id);
    short
        .map(|(at, page)| (without_index(&page.address).to_owned(), at))
        .collect()
}
