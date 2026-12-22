//! Where a link in a page leads, and how the exported page says so.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap, HashSet};

use percent_encoding::percent_decode_str;

use super::address::{Form, cleaned, encoded, find};
use super::html::style_addresses;
use crate::config::url_path;
use crate::content::{encoded_url, page_url, without_index};
use crate::site::Site;
use crate::stand_ins::MadeFile;

/// What all pages of an export share.
pub(super) struct Links<'a> {
    site: &'a Site,
    /// The other files of the export, by their address.
    files: &'a HashSet<String>,
    /// Those of `files` which only come along if something links to them.
    pub(super) optional: &'a HashSet<String>,
    /// The made-up host that the pages have.
    pub(super) host: &'static str,
    /// Where the export will be, with a `/` at the end, if that is known.
    pub(super) address: Option<&'a str>,
    /// Those that Alola makes here.
    made: Vec<MadeFile>,
    /// If not, the pages have the addresses that the server gives them.
    is_export: bool,
    targets: RefCell<HashMap<String, Target<'a>>>,
}

/// The page that is being written.
pub(super) struct Place {
    /// `None` for the page for what isn't there.
    id: Option<String>,
    /// The way from the page's folder to the front page: `../` for each folder.
    up: String,
    /// The folders that a link such as `a.jpg` could start from, as the page's
    /// address in Pico says. `None` if the page sets one on another site.
    folders: Option<Vec<Vec<String>>>,
    /// Whether all of its links are to be whole addresses, as its text is going
    /// to be read elsewhere.
    is_whole: bool,
    /// The folder on another site where its links start, if it sets one.
    elsewhere: Option<String>,
}

/// What the owner should know about a page.
#[derive(Debug, Default)]
pub(super) struct Seen {
    pub(super) has_form: bool,
    /// Something needs a whole address, and none was given.
    pub(super) wants_address: bool,
    /// A template has cut or changed the address of the site.
    pub(super) has_changed: bool,
    /// Links with a `?` part.
    pub(super) queries: BTreeSet<String>,
    /// Links to `.php` files.
    pub(super) scripts: BTreeSet<String>,
    /// The ids of pages that are linked. They may turn out to have an error.
    pub(super) pages: BTreeSet<String>,
    /// The files that are linked.
    pub(super) used: BTreeSet<String>,
    /// Links to what isn't in the export, as decoded addresses.
    pub(super) missing: BTreeSet<String>,
}

/// What was seen in a style sheet.
#[derive(Default)]
pub(super) struct StyleSeen {
    pub(super) seen: Seen,
    /// It has an address that starts at the top folder of the host.
    pub(super) needs_top: bool,
}

/// A link to somewhere in the site.
#[derive(Debug, PartialEq)]
struct Own {
    /// Still percent-encoded, without the first `/`.
    path: String,
    query: Option<String>,
    part: Option<String>,
}

#[derive(Clone, Copy)]
enum Target<'a> {
    /// Its id, and whether the query names it.
    Page(&'a str, bool),
    /// The same for a file that Alola makes.
    Made(MadeFile, bool),
    File,
    Nothing,
}

/// The folder of a page in the export, as names. The front page has none.
pub(super) fn folder_of(id: &str) -> &str {
    without_index(id)
}

impl Place {
    pub(super) fn new(id: Option<&str>) -> Place {
        let folder = id.map_or("", folder_of);
        let names: Vec<String> = folder
            .split('/')
            .filter(|name| !name.is_empty())
            .map(str::to_owned)
            .collect();
        let above = names[..names.len().saturating_sub(1)].to_vec();
        let is_index = id.is_some_and(|id| id != folder);
        Place {
            id: id.map(str::to_owned),
            up: "../".repeat(names.len()),
            // Pico shows an index with and without a `/` at the end.
            folders: Some(if is_index {
                vec![above, names]
            } else {
                vec![above]
            }),
            is_whole: false,
            elsewhere: None,
        }
    }

    /// For the text of a page in a feed.
    pub(super) fn whole(id: &str) -> Place {
        Place {
            is_whole: true,
            ..Place::new(Some(id))
        }
    }

    /// The way to the front page, as a link.
    pub(super) fn front(&self) -> &str {
        match &*self.up {
            "" => "./",
            up => up,
        }
    }
}

/// Tells whether an address is a part of another one, as in links for sharing.
/// It reads the text once, for all addresses in it.
#[derive(Default)]
struct Around {
    /// How far it has read.
    at: usize,
    /// Where the last space, quote or the like ended.
    run: usize,
    /// Whether an address has started since then.
    is_inside: bool,
}

impl Around {
    /// `start` isn't before the one of the last call.
    fn is_inside(&mut self, text: &str, start: usize) -> bool {
        let is_end = |c: char| c.is_whitespace() || "\"'<>()`,".contains(c);
        let new = &text[self.at..start];
        if let Some((at, c)) = new.char_indices().rfind(|(_, c)| is_end(*c)) {
            self.run = self.at + at + c.len_utf8();
            self.is_inside = false;
        }
        // The `//` may have started before.
        let from = self.run.max(self.at.saturating_sub(r"\/\/".len() - 1));
        let run = &text.as_bytes()[from..start];
        self.is_inside |=
            run.windows(2).any(|two| two == b"//") || run.windows(4).any(|four| four == br"\/\/");
        self.at = start;
        self.is_inside
    }
}

/// Whether a link leads to another site, or to something like a mail program.
pub(super) fn is_elsewhere(link: &str) -> bool {
    let link = link.trim_start();
    let is_script = link
        .get(..11)
        .is_some_and(|start| start.eq_ignore_ascii_case("javascript:"));
    (has_scheme(link) || link.starts_with("//")) && !is_script
}

impl Own {
    /// `after` is what follows the host.
    fn new(after: &str) -> Own {
        let (rest, part) = match after.split_once('#') {
            Some((rest, part)) => (rest, Some(part.to_owned())),
            None => (after, None),
        };
        let (path, query) = match rest.split_once('?') {
            Some((path, query)) => (path, Some(query.to_owned())),
            None => (rest, None),
        };
        let mut names: Vec<&str> = Vec::new();
        for name in path.split('/') {
            match name {
                "" | "." => {}
                ".." => {
                    names.pop();
                }
                name => names.push(name),
            }
        }
        let last = path.rsplit('/').next().unwrap_or("");
        let is_folder = !names.is_empty() && matches!(last, "" | "." | "..");
        let end = if is_folder { "/" } else { "" };
        Own {
            path: names.join("/") + end,
            query,
            part,
        }
    }

    fn decoded(&self) -> String {
        percent_decode_str(&self.path)
            .decode_utf8_lossy()
            .into_owned()
    }

    fn is_script(&self) -> bool {
        let path = self.decoded().to_lowercase();
        path.ends_with(".php") || path.contains(".php/")
    }
}

/// Whether the text starts with a scheme, such as `mailto:`.
fn has_scheme(link: &str) -> bool {
    link.split_once(':').is_some_and(|(scheme, _)| {
        scheme.starts_with(|c: char| c.is_ascii_alphabetic())
            && scheme
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"+-.".contains(&b))
    })
}

/// What follows the host `host` in a whole address, whatever its scheme.
fn after_host<'t>(link: &'t str, host: &str) -> Option<&'t str> {
    let rest = ["https://", "http://", "//"].iter().find_map(|start| {
        let (head, rest) = link.split_at_checked(start.len())?;
        head.eq_ignore_ascii_case(start).then_some(rest)
    })?;
    let (head, after) = rest.split_at_checked(host.len())?;
    let is_end = after.is_empty() || after.starts_with(['/', '?', '#']);
    (is_end && head.eq_ignore_ascii_case(host)).then_some(after)
}

impl<'a> Links<'a> {
    pub(super) fn new(
        site: &'a Site,
        files: &'a HashSet<String>,
        optional: &'a HashSet<String>,
        host: &'static str,
        address: Option<&'a str>,
        made: Vec<MadeFile>,
    ) -> Links<'a> {
        Links {
            site,
            files,
            optional,
            host,
            address,
            made,
            is_export: true,
            targets: RefCell::default(),
        }
    }

    /// For what the server makes. `none` is empty, as the server looks for files
    /// itself.
    pub(super) fn for_server(
        site: &'a Site,
        none: &'a HashSet<String>,
        host: &'static str,
        address: &'a str,
    ) -> Links<'a> {
        let made = site.stand_ins.files().filter(|file| site.offers(*file));
        let made = made.collect();
        Links {
            is_export: false,
            ..Links::new(site, none, none, host, Some(address), made)
        }
    }

    /// The files that Alola makes for this export.
    pub(super) fn made(&self) -> &[MadeFile] {
        &self.made
    }

    /// Whether addresses name pages in the path.
    fn rewrites(&self) -> bool {
        self.site.cfg.rewrite_url.unwrap_or(true)
    }

    /// The page's own address in the site, percent-encoded.
    fn address_in(&self, place: &Place) -> String {
        let id = place.id.as_deref();
        id.map_or(String::new(), |id| page_url(id, "", self.rewrites()))
    }

    /// The whole address of the site, with a `/` at the end.
    pub(super) fn front_address(&self) -> &str {
        self.address.unwrap_or("")
    }

    /// The whole address of a page.
    pub(super) fn page_address(&self, id: &str) -> String {
        let url = page_url(id, self.front_address(), self.rewrites());
        let end = if self.is_export && !url.ends_with('/') {
            "/"
        } else {
            ""
        };
        url + end
    }

    pub(super) fn feed_address(&self) -> String {
        let (sign, end) = match self.is_export {
            true => ("", "/"),
            false if self.rewrites() => ("", ""),
            false => ("?", ""),
        };
        format!(
            "{}{sign}{}{end}",
            self.front_address(),
            MadeFile::Feed.name()
        )
    }

    /// An address from the settings as others can use it. `None` if visitors get
    /// nothing there. `is_seen` tells whether they get the page with this id.
    pub(super) fn address_for_all(
        &self,
        link: &str,
        is_seen: impl Fn(&str) -> bool,
        seen: &mut Seen,
    ) -> Option<String> {
        let place = Place {
            is_whole: true,
            ..Place::new(None)
        };
        let Some(own) = self.own(link.trim(), &place) else {
            let lower = link.to_ascii_lowercase();
            let is_web = ["https://", "http://"].iter().any(|s| lower.starts_with(s));
            return is_web.then(|| link.to_owned());
        };
        let is_there = match self.target(&own) {
            Target::Page(id, _) => is_seen(id),
            Target::Made(..) | Target::File => true,
            Target::Nothing => false,
        };
        is_there.then(|| self.written(&own, &place, true, seen))
    }

    /// Large sites have the same links on every page, so this keeps them.
    fn target(&self, own: &Own) -> Target<'a> {
        let key = match &own.query {
            Some(query) => format!("{}?{query}", own.path),
            None => own.path.clone(),
        };
        if let Some(target) = self.targets.borrow().get(&key) {
            return *target;
        }
        let target = self.look_up(own);
        self.targets.borrow_mut().insert(key, target);
        target
    }

    fn look_up(&self, own: &Own) -> Target<'a> {
        if self.files.contains(&own.decoded()) {
            return Target::File;
        }
        let top = match self.is_export {
            true => "/",
            false => self.site.own_address.as_deref().map_or("/", url_path),
        };
        let path = format!("{top}{}", own.path);
        let made = self.site.leads_to_made(&path, own.query.as_deref());
        let made = made.or_else(|| self.site.leads_to_made(&path, None));
        if let Some((file, is_named)) = made.filter(|(file, _)| self.made.contains(file)) {
            return Target::Made(file, is_named);
        }
        if !self.is_export && self.site.sends(&path) {
            return Target::File;
        }
        let page = self.site.leads_to(&path, own.query.as_deref());
        // To Pico, `/about?print` is a page called `print`.
        let page = page.or_else(|| self.site.leads_to(&path, None));
        page.map_or(Target::Nothing, |(id, is_named)| Target::Page(id, is_named))
    }

    /// Whether some file is below this address.
    fn is_folder(&self, own: &Own) -> bool {
        let folder = own.decoded();
        let folder = format!("{}/", folder.trim_end_matches('/'));
        self.files.iter().any(|file| file.starts_with(&folder))
    }

    /// Notes where a link leads, if that is a file which the export lacks.
    fn look(&self, own: &Own, seen: &mut Seen) {
        if own.path.is_empty() || self.is_known(own) || self.is_folder(own) {
            return;
        }
        let (scripts, missing) = (&mut seen.scripts, &mut seen.missing);
        let list = if own.is_script() { scripts } else { missing };
        list.insert(own.decoded());
    }

    /// Looks where the links in a style sheet lead. It is sent as it is.
    pub(super) fn look_in_style(&self, name: &str, text: &str) -> StyleSeen {
        let mut folder: Vec<String> = name.split('/').map(str::to_owned).collect();
        folder.pop();
        let place = Place {
            id: None,
            up: String::new(),
            folders: Some(vec![folder]),
            is_whole: false,
            elsewhere: None,
        };
        let mut found = StyleSeen::default();
        for link in style_addresses(text) {
            found.needs_top |= link.starts_with('/') && !link.starts_with("//");
            if let Some(own) = self.own(link.trim(), &place) {
                self.look(&own, &mut found.seen);
                self.note_used(&own, &mut found.seen);
            }
        }
        found
    }

    fn note_used(&self, own: &Own, seen: &mut Seen) {
        let name = own.decoded();
        if self.files.contains(&name) {
            seen.used.insert(name);
        }
    }

    fn is_known(&self, own: &Own) -> bool {
        !matches!(self.target(own), Target::Nothing)
    }

    /// The site's own host and the path that it is at, if its settings say so.
    fn own_host(&self) -> Option<(&str, &str)> {
        let url = self.site.own_address.as_deref()?;
        let (_, rest) = url.split_once("//")?;
        Some((rest.split('/').next()?, url_path(url)))
    }

    /// `path` without the folder that the site is in on its server.
    fn inside<'t>(&self, path: &'t str) -> Option<&'t str> {
        let folder = self.site.own_address.as_deref().map_or("/", url_path);
        if let Some(inside) = path.strip_prefix(folder) {
            return Some(inside);
        }
        // The address of the site itself, without the `/` at the end.
        let rest = path.strip_prefix(folder.trim_end_matches('/'))?;
        (rest.is_empty() || rest.starts_with(['?', '#'])).then_some(rest)
    }

    /// `None` if the link leads elsewhere, or isn't one that needs a change.
    fn own(&self, link: &str, place: &Place) -> Option<Own> {
        if let Some(after) = after_host(link, self.host) {
            return Some(Own::new(after));
        }
        if let Some((host, _)) = self.own_host()
            && let Some(after) = after_host(link, host)
        {
            return self.inside(after).map(Own::new);
        }
        if place.is_whole && (link.is_empty() || link.starts_with('#')) {
            return Some(Own::new(&(self.address_in(place) + link)));
        }
        if let Some(query) = link.strip_prefix('?') {
            // As in Pico without short addresses, `?about` can be a page.
            let own = Own::new(&format!("{}?{query}", self.address_in(place)));
            return matches!(self.target(&own), Target::Page(_, true)).then_some(own);
        }
        if link.is_empty() || link.starts_with('#') || link.starts_with("//") {
            return None;
        }
        // A script is going to fill these in.
        if has_scheme(link) || link.contains(['{', '}', '<', '>', '$', '\\']) {
            return None;
        }
        // A placeholder such as `%base_url%` that nothing has filled in.
        let path = link.split(['?', '#']).next().unwrap_or("");
        let is_encoded = path.split('%').skip(1).all(|part| {
            part.get(..2)
                .is_some_and(|hex| hex.bytes().all(|b| b.is_ascii_hexdigit()))
        });
        if !is_encoded {
            return None;
        }
        if link.starts_with('/') {
            return match self.inside(link) {
                Some(inside) => Some(Own::new(inside)),
                None => Some(Own::new(link)).filter(|own| self.is_known(own)),
            };
        }
        let owns = place.folders.as_ref()?.iter().map(|folder| {
            let mut own = folder
                .iter()
                .map(|name| encoded_url(name, "", true) + "/")
                .collect::<String>();
            own.push_str(link);
            Own::new(&own)
        });
        let owns: Vec<Own> = owns.collect();
        let known = owns.iter().position(|own| self.is_known(own));
        owns.into_iter().nth(known.unwrap_or(0))
    }

    /// The link for the exported page. `None` leaves it as it is. Some places
    /// need a `whole` address.
    pub(super) fn link(
        &self,
        link: &str,
        place: &Place,
        whole: bool,
        seen: &mut Seen,
    ) -> Option<String> {
        let link = link.trim();
        let own = self.own(link, place);
        let Some(own) = own else {
            if place.is_whole {
                return self.whole_elsewhere(link, place, seen);
            }
            if link.starts_with('?') {
                seen.queries.insert(link.to_owned());
            }
            return None;
        };
        // It is a whole address already, and perhaps the right one.
        if whole
            && self.address.is_none()
            && after_host(link, self.host).is_none()
            && has_scheme(link)
        {
            return None;
        }
        self.look(&own, seen);
        Some(self.written(&own, place, whole, seen))
    }

    /// The whole address for a link that leads to nothing of the site.
    fn whole_elsewhere(&self, link: &str, place: &Place, seen: &mut Seen) -> Option<String> {
        let (scheme, rest) = self.address?.split_once("//")?;
        if link.starts_with("//") {
            return Some(format!("{scheme}{link}"));
        }
        if link.starts_with('/') {
            let host = rest.split('/').next().unwrap_or("");
            return Some(format!("{scheme}//{host}{link}"));
        }
        if link.starts_with('?') {
            let page = self.address_in(place);
            let path = page.split('?').next().unwrap_or("");
            let own = Own::new(&format!("{path}{link}"));
            return Some(self.written(&own, place, true, seen));
        }
        let folder = place.elsewhere.as_ref()?;
        let is_part = !has_scheme(link) && !link.contains(['{', '}', '<', '>', '$', '\\']);
        is_part.then(|| format!("{folder}{link}"))
    }

    /// Makes a link that is known to lead to something, for places which may
    /// hold something else.
    pub(super) fn link_if_known(
        &self,
        link: &str,
        place: &Place,
        whole: bool,
        seen: &mut Seen,
    ) -> Option<String> {
        let own = self.own(link.trim(), place)?;
        self.is_known(&own)
            .then(|| self.link(link, place, whole, seen))?
    }

    fn written(&self, own: &Own, place: &Place, whole: bool, seen: &mut Seen) -> String {
        let mut query = own.query.clone();
        let mut path = own.path.clone();
        let mut is_same = false;
        self.note_used(own, seen);
        let target = self.target(own);
        if let Target::Made(file, is_named) = target
            && self.is_export
        {
            path = match file {
                MadeFile::Feed => format!("{}/", file.name()),
                file => file.name().to_owned(),
            };
            query = query.filter(|_| !is_named);
        }
        if let Target::Page(id, is_named) = target
            && self.is_export
        {
            path = page_url(id, "", true);
            if !path.is_empty() {
                path.push('/');
            }
            is_same = place.id.as_deref() == Some(id);
            seen.pages.insert(id.to_owned());
            if is_named {
                // The first part of the query is the page.
                query = query.and_then(|query| Some(query.split_once('&')?.1.to_owned()));
            }
            if let Some(query) = query.as_ref().filter(|query| !query.is_empty()) {
                seen.queries.insert(format!("{path}?{query}"));
            }
        }
        // Hosts show the page for what isn't there at any address.
        let front = match self.address {
            Some(address) if whole || place.is_whole || place.id.is_none() => address,
            _ => {
                seen.wants_address |= whole;
                &place.up
            }
        };
        let after = |sign: char, text: &Option<String>| {
            text.as_ref()
                .map_or(String::new(), |text| format!("{sign}{text}"))
        };
        let (query, part) = (after('?', &query), after('#', &own.part));
        if is_same && !whole && !place.is_whole && query.is_empty() && part.len() > 1 {
            return part;
        }
        // Otherwise the start would be taken for a scheme.
        let is_odd = front.is_empty()
            && path
                .split('/')
                .next()
                .is_some_and(|name| name.contains(':'));
        let front = if (front.is_empty() && path.is_empty()) || is_odd {
            "./"
        } else {
            front
        };
        format!("{front}{path}{query}{part}")
    }

    /// Replaces every address that Alola made in a text of any kind.
    pub(super) fn fill(&self, text: &str, place: &Place, whole: bool, seen: &mut Seen) -> String {
        let mut out = String::with_capacity(text.len());
        let mut done = 0;
        let mut around = Around::default();
        while let Some(found) = find(text, done, self.host) {
            out.push_str(&text[done..found.start]);
            done = found.end;
            let is_inside = around.is_inside(text, found.start);
            let whole =
                whole || is_inside || matches!(found.form, Form::Percent | Form::PercentTwice);
            let link = if found.form == Form::Host {
                seen.has_changed = true;
                let address = self.address.unwrap_or("").trim_end_matches('/');
                let address = address.split_once("//").map_or("", |(_, rest)| rest);
                // An address for mail has no folder.
                let is_mail = text[..found.start].ends_with('@');
                let host = address.split('/').next().unwrap_or("");
                out.push_str(if is_mail { host } else { address });
                continue;
            } else if found.tail.is_empty() {
                // The text may go on with a `/` of its own.
                self.front(place, whole, seen)
            } else {
                self.written(&Own::new(&found.tail), place, whole, seen)
            };
            out.push_str(&encoded(&link, found.form));
        }
        out.push_str(&text[done..]);
        out
    }

    /// Takes away what `fill` couldn't find in a finished page.
    pub(super) fn clean(&self, text: String, place: &Place, seen: &mut Seen) -> String {
        if !self.is_export {
            // Only templates cut addresses, and no text here has gone through one.
            return text;
        }
        let whole = match self.address {
            Some(address) => address.trim_end_matches('/'),
            None if place.up.is_empty() => ".",
            None => place.up.trim_end_matches('/'),
        };
        match cleaned(&text, self.host, whole) {
            Some(text) => {
                seen.has_changed = true;
                text
            }
            None => text,
        }
    }

    /// The front page without a `/` at the end.
    fn front(&self, place: &Place, whole: bool, seen: &mut Seen) -> String {
        let front = match self.address {
            Some(address) if whole || place.is_whole || place.id.is_none() => address,
            _ => {
                seen.wants_address |= whole;
                &place.up
            }
        };
        match front.trim_end_matches('/') {
            "" => ".".to_owned(),
            front => front.to_owned(),
        }
    }

    /// Whether a form sends to this site, or to a script on the same server.
    pub(super) fn is_own_form(&self, action: Option<&str>, place: &Place) -> bool {
        let action = action.unwrap_or("").trim();
        action.is_empty()
            || action.starts_with(['?', '#'])
            || !(has_scheme(action) || action.starts_with("//"))
            || self.own(action, place).is_some()
    }

    /// Takes the page's own `<base>` into account. Returns what stands for it.
    pub(super) fn set_base(&self, link: &str, place: &mut Place) -> Option<String> {
        let own = self.own(link.trim(), place);
        let is_empty = link.trim().is_empty();
        match own {
            Some(own) => {
                let folder = own.path.rsplit_once('/').map_or("", |(folder, _)| folder);
                let names = folder.split('/').filter(|name| !name.is_empty());
                let decoded =
                    names.map(|name| percent_decode_str(name).decode_utf8_lossy().into_owned());
                place.folders = Some(vec![decoded.collect()]);
                Some("./".into())
            }
            None if is_empty => None,
            None => {
                place.folders = None;
                let link = link.trim();
                let from = link.find("//").map_or(0, |at| at + 2);
                place.elsewhere = Some(match link[from..].rfind('/') {
                    Some(at) => link[..=from + at].to_owned(),
                    None => format!("{link}/"),
                });
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_around_an_address_is_found_in_steps() {
        let parts = ["/", "//", r"\/", r"\/\/", " ", "é", "'", ",", "a", "\u{a0}"];
        let mut number = 7_usize;
        for _ in 0..20_000 {
            let mut text = String::new();
            let mut around = Around::default();
            for _ in 0..12 {
                number = number.wrapping_mul(1_103_515_245).wrapping_add(12_345) % (1 << 31);
                text += parts[(number >> 8) % parts.len()];
                if (number >> 20) % 3 == 0 {
                    let run = text.rsplit([' ', '\'', ',', '\u{a0}']).next().unwrap();
                    let wanted = run.contains("//") || run.contains(r"\/\/");
                    assert_eq!(around.is_inside(&text, text.len()), wanted, "{text}");
                }
            }
        }
    }
}
