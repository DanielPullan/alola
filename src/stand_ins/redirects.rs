//! Old addresses that lead to new ones: `Redirects` in the settings and `Aliases` in
//! the front matter of a page. This is Alola's own, and no plugin of Pico.

use std::collections::HashMap;

use serde_json::Value;

use super::tags::listed;
use crate::content::{Page, encoded_url, page_url, safe_url_segments};
use crate::export::spelt;
use crate::php;

/// The header of pages with their old addresses, and its key.
pub(crate) const HEADER: (&str, &str) = ("Aliases", "aliases");

/// How many redirects can follow each other.
const MOST_STEPS: usize = 10;

/// What file systems allow for a name.
const LONGEST_NAME: usize = 200;

/// Where an old address leads.
#[derive(Debug, Clone)]
pub(crate) enum To {
    /// The place of a page, and what follows its address, such as `#part`.
    Page(usize, String),
    /// Another address in the site, still percent-encoded.
    Path(String),
    /// On another site, or on this one if nobody knew.
    Web(String),
}

/// By the old addresses, decoded and without a `/` at the ends.
#[derive(Debug, Default)]
pub(crate) struct Redirects(HashMap<String, To>);

impl Redirects {
    /// `own` is the site's own address, if the settings have it. `at` finds the page
    /// at an address, and `why_not` says what is in the way of an old one.
    pub(crate) fn new(
        settings: &Value,
        pages: &[Page],
        own: Option<&str>,
        at: impl Fn(&str) -> Option<usize>,
        why_not: impl Fn(&str) -> Option<&'static str>,
        warnings: &mut Vec<String>,
    ) -> Redirects {
        let mut found: HashMap<String, To> = HashMap::new();
        let mut add = |old: &str, to: Result<To, &'static str>| {
            let address = address(old);
            let shown = address.as_ref().map_or(old.into(), |old| format!("/{old}"));
            let reason = match (address, to) {
                (None, _) => "this can't be an old address",
                (_, Err(reason)) => reason,
                (Some(old), _) if found.contains_key(&old) => "there is another one, which counts",
                (Some(old), Ok(to)) => match why_not(&old) {
                    Some(reason) => reason,
                    None => {
                        found.insert(old, to);
                        return;
                    }
                },
            };
            warnings.push(format!("no redirect from {shown}, as {reason}"));
        };
        for (old, new) in settings.as_object().into_iter().flatten() {
            if old != "enabled" {
                let new = php::to_text(new).ok_or("it must lead to one address");
                add(old, new.and_then(|new| target(&new, own, &at)));
            }
        }
        // Nobody can get the others.
        for (place, page) in (pages.iter().enumerate()).filter(|(_, page)| !page.is_draft()) {
            for old in listed(&page.meta, HEADER.1) {
                add(&old, Ok(To::Page(place, String::new())));
            }
        }
        let mut ends = HashMap::new();
        for (old, to) in &found {
            let mut to = to;
            let mut steps = 0;
            while let Some(next) = next(to, &found)
                && steps <= MOST_STEPS
            {
                (to, steps) = (next, steps + 1);
            }
            if steps <= MOST_STEPS {
                ends.insert(old.clone(), to.clone());
            } else {
                warnings.push(format!(
                    "no redirect from /{old}, as it goes round in a circle, or through more than \
                     {MOST_STEPS} others"
                ));
            }
        }
        Redirects(ends)
    }

    pub(crate) fn get(&self, old: &str) -> Option<&To> {
        self.0.get(old)
    }

    /// The old addresses in order.
    pub(crate) fn all(&self) -> Vec<&str> {
        let mut all: Vec<&str> = self.0.keys().map(String::as_str).collect();
        all.sort_unstable();
        all
    }
}

fn next<'a>(to: &To, found: &'a HashMap<String, To>) -> Option<&'a To> {
    match to {
        To::Path(path) => found.get(&asked(path)?),
        // What follows the address of a page can name another one.
        To::Page(_, more) => found.get(&asked(more).filter(|name| !name.is_empty())?),
        To::Web(_) => None,
    }
}

/// The address that a visitor gets for this one: the first part of the query names a
/// page, if it isn't a value.
pub(crate) fn asked(url: &str) -> Option<String> {
    let url = url.split('#').next()?;
    let (path, query) = url.split_once('?').unwrap_or((url, ""));
    let first = query.split('&').next()?;
    let is_name = !first.is_empty() && first != "0" && !first.contains('=');
    address(if is_name { first } else { path })
}

/// An address in the site as names with a `/` between them.
fn address(text: &str) -> Option<String> {
    let names = safe_url_segments(text.trim())?;
    let is_fine = |name: &String| name.len() <= LONGEST_NAME && !name.contains(char::is_control);
    let is_plain = !text.contains(['?', '#', '\\']) && names.iter().all(is_fine);
    is_plain.then(|| names.join("/"))
}

fn target(
    text: &str,
    own: Option<&str>,
    at: impl Fn(&str) -> Option<usize>,
) -> Result<To, &'static str> {
    const NO_WEB: &str =
        "it must lead to an address of the site, or to one with https:// or http://";
    let text = text.trim();
    let path = match own.and_then(|own| inside(text, own)) {
        Some(path) => path,
        None if ["https://", "http://"]
            .iter()
            .any(|start| text.starts_with(start)) =>
        {
            let url = spelt(text);
            return if url.is_ascii() {
                Ok(To::Web(url))
            } else {
                Err(NO_WEB)
            };
        }
        None => text,
    };
    let end = path.find(['?', '#']).unwrap_or(path.len());
    let (path, more) = path.split_at(end);
    if path.starts_with("//")
        || path
            .split('/')
            .next()
            .is_some_and(|name| name.contains(':'))
    {
        return Err(NO_WEB);
    }
    let names = address(path).ok_or(NO_WEB)?;
    let more = spelt(&format!("/{more}"))[1..].to_owned();
    Ok(match at(&names) {
        Some(place) => To::Page(place, more),
        None => {
            let slash = if path.ends_with('/') && !names.is_empty() {
                "/"
            } else {
                ""
            };
            To::Path(encoded_url(&names, "", true) + slash + &more)
        }
    })
}

/// What follows the address `own` of the site, whether with https or http.
pub(crate) fn inside<'t>(url: &'t str, own: &str) -> Option<&'t str> {
    let (_, url) = url.split_once("://")?;
    url.strip_prefix(own.split_once("://")?.1)
}

impl To {
    /// The whole address. `base_url` is that of the site.
    pub(crate) fn url(&self, pages: &[Page], base_url: &str, rewrite: bool) -> String {
        match self {
            To::Page(at, more) => page_url(&pages[*at].address, base_url, rewrite) + more,
            To::Path(path) => format!("{base_url}{path}"),
            To::Web(url) => url.clone(),
        }
    }
}
