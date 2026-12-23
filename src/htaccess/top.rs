//! What the `.htaccess` in the site's own folder closes: with its rules for
//! addresses, and with those for names of files.
//!
//! The question is always the same: does somebody whom the server knows
//! nothing about get this file, which is there? Such a visitor has no cookie,
//! hasn't signed in, comes from no address that a rule names, and has an ordinary
//! browser.
//!
//! For a page it is the same question, but there is no file. So Pico makes the
//! page where a rule hands over to `index.php`.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use super::pattern::Pattern;
use super::{Access, Rules, directives, index_names, is_program, parts, read};
use crate::content::without_index;
use crate::static_files::is_html;

/// What web servers send for the address of a folder: the first that is there.
pub(crate) const INDEXES: [&str; 2] = ["index.html", "index.htm"];

/// Stands for a line in messages.
const SOME_FILES: &str = "a block for some files";

/// Stands for the whole path that a rule is asked about, in where it leads.
const WHOLE: char = '\0';

/// The names of the lines that are about addresses.
const ABOUT_PATHS: [&str; 7] = [
    "redirect",
    "redirectmatch",
    "redirectpermanent",
    "redirecttemp",
    "rewritecond",
    "rewritemap",
    "rewriterule",
];

/// Blocks that change nothing about the lines in them.
const PLAIN_BLOCKS: [&str; 3] = ["<ifdefine", "<ifmodule", "<ifversion"];

/// Flags of a `RewriteRule` that don't change who gets the file.
const HARMLESS_FLAGS: [&str; 22] = [
    "b",
    "bctls",
    "bne",
    "bnp",
    "co",
    "cookie",
    "dpi",
    "discardpath",
    "e",
    "env",
    "nc",
    "ne",
    "nocase",
    "noescape",
    "nosubreq",
    "ns",
    "passthrough",
    "pt",
    "qsa",
    "qsappend",
    "qsd",
    "qsdiscard",
];

/// What the part of a condition before the pattern can be about, if the rule only
/// changes the scheme or the host of an address.
const ABOUT_HOST: [&str; 14] = [
    "ENV:HTTPS",
    "HTTPS",
    "HTTP:CF-VISITOR",
    "HTTP:FRONT-END-HTTPS",
    "HTTP:X-FORWARDED-HOST",
    "HTTP:X-FORWARDED-PORT",
    "HTTP:X-FORWARDED-PROTO",
    "HTTP:X-FORWARDED-SCHEME",
    "HTTP:X-FORWARDED-SSL",
    "HTTP_HOST",
    "REQUEST_SCHEME",
    "SERVER_NAME",
    "SERVER_PORT",
    "SERVER_PORT_SECURE",
];

/// Parts of what ordinary browsers say of themselves, without the first letter,
/// as patterns write it in both cases.
const BROWSER: [&str; 16] = [
    "acintosh", "afari", "dge", "dg/", "ecko", "hrom", "indows", "inux", "irefox", "msie",
    "ndroid", "obile", "ozilla", "pera", "phone", "ebkit",
];

/// What some of them say in full.
const BROWSERS: [&str; 5] = [
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) \
     Chrome/143.0.0.0 Safari/537.36 Edg/143.0.0.0",
    "Mozilla/5.0 (X11; Linux x86_64; rv:146.0) Gecko/20100101 Firefox/146.0",
    "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) \
     Version/26.1 Safari/605.1.15",
    "Mozilla/5.0 (iPhone; CPU iPhone OS 18_7 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like \
     Gecko) Version/26.1 Mobile/15E148 Safari/604.1",
    "Mozilla/5.0 (Linux; Android 10; K) AppleWebKit/537.36 (KHTML, like Gecko) \
     Chrome/143.0.0.0 Mobile Safari/537.36 OPR/93.0.0.0",
];

/// The `.htaccess` in the site's own folder.
#[derive(Debug, Default)]
pub(crate) struct Top {
    /// The site's folder, to see whether another file is there.
    root: PathBuf,
    /// What it says about files with some names.
    names: Rules,
    rewrites: Vec<Rule>,
    redirects: Vec<Rule>,
    /// The site's path on its server, if a line says so. Without the first `/`.
    base: String,
    /// Whether a line says that, also if the path is empty.
    has_base: bool,
    /// What the server tries for the address of a folder, if a line says so.
    index: Option<Vec<String>>,
    /// Those of `unclear` that Alola can't read. They could be about any address.
    pub(crate) unread: Vec<String>,
    /// Lines that could close anything, as Alola can't tell what they do.
    pub(crate) unclear: Vec<String>,
    /// Whether the whole site has a password, or refuses some visitors.
    pub(crate) is_locked: bool,
}

/// What the file says about one file or page.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Verdict {
    pub(crate) access: Access,
    /// The line that says so, if it is about addresses.
    pub(crate) line: Option<String>,
    /// Whether it is only closed as Pico answers.
    is_pico: bool,
}

/// What a visitor gets at the address of a folder.
#[derive(Debug, PartialEq)]
pub(crate) struct Sent {
    pub(crate) access: Access,
    /// What says so, if it isn't open.
    pub(crate) line: Option<String>,
    /// The name of the file in it that the server sends, which can be a program.
    pub(crate) index: Option<String>,
    /// Whether a line names it. Otherwise the server's own settings do.
    pub(crate) is_sure: bool,
    /// Whether Pico's page is shown there.
    pub(crate) is_pico: bool,
}

#[derive(Debug)]
struct Rule {
    line: String,
    test: Test,
    is_not: bool,
    any_case: bool,
    /// All of these have to be true. In each, one is enough.
    conditions: Vec<Vec<Condition>>,
    does: Does,
    /// Where one of `mod_alias` leads, without the first `/`.
    target: String,
    /// The pattern as a text, and where it leads in the site's folder, if that is
    /// in there. It can have `$1` in it.
    leads: Option<(String, String)>,
}

#[derive(Debug)]
enum Test {
    /// Of a `RewriteRule`. It gets the path without its first `/`.
    Path(Pattern),
    /// Of a `RedirectMatch`.
    Address(Pattern),
    /// Of a `Redirect`: this path, without `/` at its ends, and all below.
    Below(String),
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Does {
    /// Nobody gets the file.
    Refuses,
    /// Sends the visitor to another host.
    Leaves,
    /// Sends the visitor to another address of this host.
    Moves,
    /// Pico answers.
    Hands,
    /// Something else on the server answers.
    Replaces,
    /// The later rules don't count.
    Stops,
}

/// What a visitor asks for.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Asked {
    File,
    Page,
    /// A folder that is there.
    Folder,
}

#[derive(Debug)]
struct Condition {
    about: About,
    says: Says,
}

/// What a condition looks at, to see whether a rule is only about `https` and
/// `www`.
#[derive(Debug, Clone, Copy, PartialEq)]
enum About {
    Host,
    /// It is for all addresses but some.
    NotAddress,
    /// It is for some addresses.
    Address,
    Other,
}

/// Where a rule leads that keeps the path of the address.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Same {
    /// The path is another one.
    No,
    /// To the very same file.
    File,
    /// The same path, but the visitor asks again, perhaps another host.
    Path,
}

#[derive(Debug)]
enum Says {
    /// The same for every file and page. `None` if nobody can know it here.
    Fixed(Option<bool>),
    /// About the address of the file, with what is around it.
    Address {
        before: &'static str,
        after: &'static str,
        pattern: Pattern,
        any_case: bool,
        is_not: bool,
    },
    /// Whether there is such a file, or such a folder.
    There { is_file: bool, is_not: bool },
    /// Whether it is a link on the disk. Alola takes none of those.
    Link { is_not: bool },
    /// Whether there is a file with this at the end of its name too.
    Beside { ending: String, is_not: bool },
}

/// The last text of the file, with what it says. A long one takes a while to
/// understand, and there is a question for each file that is sent.
#[derive(Debug, Default)]
pub(crate) struct Known(Mutex<Option<(String, Arc<Top>)>>);

impl Known {
    /// What the file in the site's folder `root` says now. It is always the same
    /// folder.
    pub(crate) fn top(&self, root: &Path) -> Arc<Top> {
        let Ok(text) = read(root) else {
            return Arc::new(Top::of(root));
        };
        let text = text.unwrap_or_default();
        let mut known = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        match &*known {
            Some((same, top)) if *same == text => top.clone(),
            _ => {
                let top = Arc::new(Top::new(root, &directives(&text)));
                *known = Some((text, top.clone()));
                top
            }
        }
    }
}

impl Top {
    /// That of the site's folder `root`, if there is one.
    pub(crate) fn of(root: &Path) -> Top {
        match read(root) {
            Ok(text) => Top::new(root, &directives(&text.unwrap_or_default())),
            Err(()) => Top {
                unclear: vec!["it can't be read".into()],
                unread: vec!["what can't be read".into()],
                ..Top::default()
            },
        }
    }

    fn new(root: &Path, lines: &[String]) -> Top {
        let mut top = Top {
            root: root.to_owned(),
            index: index_names(lines),
            ..Top::default()
        };
        // These are needed to read the others.
        for line in lines {
            let (name, rest) = parts(line);
            if name == "rewritebase" {
                top.base = rest.trim_matches('/').to_owned();
                top.has_base = true;
            }
        }
        let mut others = Vec::new();
        let mut blocks: Vec<String> = Vec::new();
        let mut conditions: Vec<Vec<Condition>> = Vec::new();
        let mut is_or = false;
        for line in lines {
            let (name, _) = parts(line);
            let is_plain = blocks.iter().all(|name| PLAIN_BLOCKS.contains(&&**name));
            if name.starts_with("</") {
                blocks.pop();
            } else if name.starts_with('<') {
                blocks.push(name.clone());
            }
            if !ABOUT_PATHS.contains(&&*name) {
                others.push(line.clone());
                continue;
            }
            let given = arguments(line);
            let given: Vec<&str> = given.iter().skip(1).map(String::as_str).collect();
            if name == "rewritecond" {
                let (condition, is_or_next) = Condition::new(&given);
                match conditions.last_mut() {
                    Some(any) if is_or => any.push(condition),
                    _ => conditions.push(vec![condition]),
                }
                is_or = is_or_next;
                continue;
            }
            let read = match &*name {
                _ if !is_plain => None,
                "rewriterule" => top.rewrite(&given, std::mem::take(&mut conditions)),
                _ => redirect(&name, &given, &top),
            };
            if name == "rewriterule" {
                conditions = Vec::new();
                is_or = false;
            }
            let Some(rule) = read else {
                top.unclear.push(line.clone());
                top.unread.push(line.clone());
                continue;
            };
            let Some(mut rule) = rule else {
                continue;
            };
            // Whatever the file is, this rule isn't for it.
            let fixed = |condition: &Condition| match condition.says {
                Says::Fixed(is_it) => is_it.or(Some(true)),
                _ => Some(true),
            };
            if rule.holds(fixed) == Some(false) {
                continue;
            }
            let is_known = rule.holds(|condition| match condition.says {
                Says::Fixed(is_it) => is_it,
                Says::There { is_file, is_not } => Some(is_file != is_not),
                Says::Link { is_not } => Some(is_not),
                _ => Some(true),
            });
            if is_known.is_none() && rule.does != Does::Stops {
                top.unclear.push(line.clone());
            }
            rule.line.clone_from(line);
            match &*name {
                "rewriterule" => top.rewrites.push(rule),
                _ => top.redirects.push(rule),
            }
        }
        let names = Rules::new(&others);
        if names.folder != Access::Open {
            let odd = others.iter().filter(|line| Rules::closes_all(line));
            let odd: Vec<String> = odd.cloned().collect();
            top.unclear.extend(odd.iter().cloned());
            top.unread.extend(odd);
            top.is_locked = names.folder == Access::Closed;
        }
        // This file is at the front page, and not Pico.
        let is_in_front =
            |name: &&str| is_html(name) && !INDEXES.contains(name) && top.root.join(name).is_file();
        for line in &others {
            let (name, rest) = parts(line);
            if name == "directoryindex"
                && rest.split(' ').any(|name| is_in_front(&name))
                && !top.unread.contains(line)
            {
                top.unclear.push(line.clone());
                top.unread.push(line.clone());
            }
        }
        top.unclear.extend(closed_index(&others));
        top.names = names.only_files();
        top
    }

    /// About the file with this path from the site's folder, with `/`.
    pub(crate) fn file(&self, path: &str) -> Verdict {
        let mut found = Verdict {
            access: self.names.file(path.rsplit('/').next().unwrap_or("")),
            ..Verdict::default()
        };
        // Many rules send visitors from `cv/index.html` to `cv/`, where they get it.
        // With a `RedirectMatch`, they would be sent there again and again.
        let (folder, last) = path.rsplit_once('/').unwrap_or(("", path));
        let own = match INDEXES.contains(&last) {
            true => vec![folder.to_owned(), format!("{folder}/")],
            false => Vec::new(),
        };
        let is_to_folder =
            |rule: &Rule| rule.does == Does::Moves && rule.leads_to(path, &own, self);
        let mut add = |access: Access, rule: &Rule| {
            if access > found.access {
                found.access = access;
                found.line = Some(rule.line.clone());
            }
        };
        for rule in &self.rewrites {
            match (rule.is_for(path, self, Asked::File), rule.does) {
                (Some(false), _) | (None, Does::Stops) => {}
                (Some(true), Does::Stops) => break,
                _ if is_to_folder(rule) => {}
                (None, _) => add(Access::Unclear, rule),
                (Some(true), _) => {
                    add(Access::Closed, rule);
                    break;
                }
            }
        }
        for rule in &self.redirects {
            match rule.is_for(path, self, Asked::File) {
                Some(false) => {}
                None => add(Access::Unclear, rule),
                Some(true) => add(Access::Closed, rule),
            }
        }
        found
    }

    /// What a visitor gets at the address of the folder with this path, such as `/cv`
    /// or `/cv/`. The file that is sent there has a verdict of its own, but if this
    /// one isn't open, nobody gets it here.
    pub(crate) fn sent_for(&self, folder: &str) -> Sent {
        let mut names = self.index.clone();
        let mut found = Verdict::default();
        let mut add = |access: Access, line: String| {
            if access > found.access {
                (found.access, found.line) = (access, Some(line));
            }
        };
        // The server takes the folder for a file with its name, and then for one
        // without any.
        let last = folder.rsplit('/').next().unwrap_or("");
        let for_folder = |rules: &Rules| rules.file(last).max(rules.file(""));
        add(for_folder(&self.names), SOME_FILES.into());
        let ends = folder.match_indices('/').map(|(at, _)| at);
        for above in ends.chain([folder.len()]).map(|end| &folder[..end]) {
            let line = format!("a line in {above}/.htaccess");
            match read(&self.root.join(above)) {
                Err(()) => add(Access::Unclear, line),
                Ok(None) => {}
                Ok(Some(text)) => {
                    let lines = directives(&text);
                    add(for_folder(&Rules::new(&lines)), line);
                    names = index_names(&lines).or(names);
                }
            }
        }
        let is_sure = names.is_some();
        let names = names.unwrap_or_else(|| {
            let usual = INDEXES.iter().chain(&["index.php"]);
            usual.map(|name| (*name).to_owned()).collect()
        });
        let place = self.root.join(folder);
        // As they are on disk, as many servers tell upper from lower case.
        let there: HashSet<String> = fs::read_dir(&place)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|entry| entry.path().is_file())
            .filter_map(|entry| entry.file_name().into_string().ok())
            .collect();
        let is_it = |name: &String| there.contains(name) || name.starts_with('/');
        let index = names.into_iter().find(is_it);
        let verdict = self.folder(folder, index.as_deref().unwrap_or(""));
        let is_pico = found.access == Access::Open
            && (verdict.is_pico || index.as_deref() == Some("/index.php"));
        if verdict.access > found.access {
            found = verdict;
        }
        if let Some(line) = self.unread.first()
            && found.access == Access::Open
        {
            (found.access, found.line) = (Access::Unclear, Some(line.clone()));
        }
        Sent {
            access: found.access,
            line: found.line,
            index: index.filter(|name| !name.starts_with('/')),
            is_sure,
            is_pico,
        }
    }

    /// What the lines about addresses say of a folder, with and without the last
    /// `/`. `index` is the file in it that the server sends.
    fn folder(&self, path: &str, index: &str) -> Verdict {
        let own = [path.to_owned(), format!("{path}/")];
        let mut same = own.to_vec();
        same.extend((!index.is_empty()).then(|| format!("{path}/{index}")));
        let mut found = Verdict::default();
        let mut has_stopped = [false; 2];
        let rewrites = self.rewrites.iter().map(|rule| (rule, true));
        let redirects = self.redirects.iter().map(|rule| (rule, false));
        for (rule, is_rewrite) in rewrites.chain(redirects) {
            for at in [0, 1] {
                if is_rewrite && has_stopped[at] {
                    continue;
                }
                let access = match (rule.is_for(&own[at], self, Asked::Folder), rule.does) {
                    (Some(false), _) | (None, Does::Stops) => continue,
                    (Some(true), Does::Stops) => {
                        has_stopped[at] = true;
                        continue;
                    }
                    // It only adds the last `/`, or the name of the file.
                    _ if rule.leads_to(&own[at], &same, self) => continue,
                    (Some(true), _) => Access::Closed,
                    (None, _) => Access::Unclear,
                };
                let is_pico = access == Access::Closed && rule.does == Does::Hands;
                // If one address leads to Pico and the other nowhere, nobody should
                // take the page for open.
                if access > found.access || access == found.access && found.is_pico && !is_pico {
                    found = Verdict {
                        access,
                        line: Some(rule.line.clone()),
                        is_pico,
                    };
                }
            }
        }
        found
    }

    /// The name that a `<Files>` block is asked about for this page, and the folders
    /// on the way that are there. It is the first name that isn't there, as the
    /// server takes the rest for something that the program gets.
    fn asked_name<'t>(&self, page: &'t str) -> (&'t str, Vec<&'t str>) {
        let mut folders = Vec::new();
        let ends = page.match_indices('/').map(|(at, _)| at);
        for end in ends.chain([page.len()]) {
            let start = page[..end].rfind('/').map_or(0, |at| at + 1);
            if end == page.len() || !self.root.join(&page[..end]).is_dir() {
                return (&page[start..end], folders);
            }
            folders.push(&page[..end]);
        }
        (page, folders)
    }

    /// About the page with this id.
    pub(crate) fn page(&self, id: &str) -> Verdict {
        let addresses = |name: &str| match name {
            "" => vec![String::new()],
            name => vec![name.to_owned(), format!("{name}/")],
        };
        let own = addresses(without_index(id));
        let others = addresses("no-such-page");
        let mut found = Verdict::default();
        // A folder with the same name has the first word.
        let name = &own[0];
        for (end, _) in name.match_indices('/').chain([(name.len(), "")]) {
            let folder = &name[..end];
            let access = Rules::of(&self.root.join(folder)).folder;
            if !folder.is_empty() && access > found.access {
                found.access = access;
                found.line = Some(format!("a line in {folder}/.htaccess"));
            }
        }
        // Such a block closes a page too, though there is no file.
        let (asked, folders) = self.asked_name(name);
        let mut names = self.names.file(asked);
        for folder in folders {
            names = names.max(Rules::of(&self.root.join(folder)).file(asked));
        }
        if !name.is_empty() && names > found.access {
            found.access = names;
            found.line = Some(SOME_FILES.into());
        }
        let mut has_stopped = false;
        let rewrites = self.rewrites.iter().map(|rule| (rule, true));
        let redirects = self.redirects.iter().map(|rule| (rule, false));
        for (rule, is_rewrite) in rewrites.chain(redirects) {
            if is_rewrite && has_stopped {
                continue;
            }
            let hits = |addresses: &[String]| -> Vec<Option<bool>> {
                let hits = addresses
                    .iter()
                    .map(|path| rule.is_for(path, self, Asked::Page));
                hits.collect()
            };
            let hit = hits(&own);
            let is_all = hit.iter().all(|hit| *hit == Some(true));
            if rule.does == Does::Stops {
                has_stopped = is_all;
                continue;
            }
            // One of the two addresses is enough, but not if the rule only adds
            // the last `/` or takes it away.
            let is_any = hit.contains(&Some(true));
            let is_slash = !is_all && hits(&others).contains(&Some(true));
            let access = match rule.does {
                // The later rules never see such a page. But whoever wrote them
                // meant them.
                Does::Hands => continue,
                Does::Refuses if is_any => Access::Closed,
                _ if is_any && is_slash => continue,
                Does::Leaves if is_any => Access::Closed,
                _ if is_any || hit.contains(&None) => Access::Unclear,
                _ => continue,
            };
            if access > found.access {
                found.access = access;
                found.line = Some(rule.line.clone());
            }
        }
        found
    }

    /// Reads a `RewriteRule`. `None` if it can't be read, and `Some(None)` if
    /// it closes nothing.
    fn rewrite(&self, given: &[&str], conditions: Vec<Vec<Condition>>) -> Option<Option<Rule>> {
        let (pattern, target, flags) = match given {
            [pattern, target] => (*pattern, *target, ""),
            [pattern, target, flags] => (*pattern, *target, *flags),
            _ => return None,
        };
        let mut does = None;
        let mut stops = false;
        let mut any_case = false;
        let mut is_redirect = false;
        for flag in flags.trim_matches(['[', ']']).split(',') {
            let flag = flag.trim().to_lowercase();
            let (name, value) = flag.split_once('=').unwrap_or((&flag, ""));
            match name {
                "" => {}
                "l" | "last" | "end" => stops = true,
                "f" | "forbidden" | "g" | "gone" => does = Some(Does::Refuses),
                "r" | "redirect" if is_moved(value) => is_redirect = true,
                "r" | "redirect" => does = Some(Does::Refuses),
                // The kind of file it is said to be, if it isn't a script.
                "t" | "type" if !is_program(value) => {}
                "nc" | "nocase" => any_case = true,
                name if HARMLESS_FLAGS.contains(&name) => {}
                // Such as skipping the next rules, or a chain of them.
                _ => return None,
            }
        }
        let (is_not, bare) = match pattern.strip_prefix('!') {
            Some(bare) => (true, bare),
            None => (false, pattern),
        };
        let does = match does {
            Some(does) => does,
            // Nobody can say where this leads.
            None if target == "-" && is_redirect => return None,
            None if target == "-" && stops => Does::Stops,
            None if target == "-" => return Some(None),
            None => match self.same(target, bare, is_redirect) {
                Same::File => return Some(None),
                Same::Path if !is_not && is_whole(bare) => {
                    if is_for_host(&conditions) {
                        return Some(None);
                    }
                    // Such as a sign-in on another server, for one folder.
                    if !has_address(&conditions) {
                        return None;
                    }
                    self.does(target, is_redirect)
                }
                _ => self.does(target, is_redirect),
            },
        };
        Some(Some(Rule {
            line: String::new(),
            test: Test::Path(Pattern::from_regex(bare)?),
            is_not,
            any_case,
            conditions,
            does,
            target: String::new(),
            leads: match is_not {
                true => None,
                false => self
                    .own_path(target, is_redirect)
                    .map(|to| (bare.to_owned(), to)),
            },
        }))
    }

    /// Where a rule with this target leads, as a path from the site's folder. `None`
    /// if that may be somewhere else.
    fn own_path(&self, target: &str, is_redirect: bool) -> Option<String> {
        let target = target.split('?').next().unwrap_or("");
        let host = ["https://", "http://"]
            .iter()
            .find_map(|scheme| target.strip_prefix(scheme))
            .map(|rest| {
                let mut hosts = ["%{HTTP_HOST}", "%{SERVER_NAME}"].iter();
                hosts.find_map(|host| rest.strip_prefix(host))
            });
        let path = match host {
            Some(rest) => rest?,
            None => target,
        };
        let found = if let Some(rest) = path.strip_prefix("%{REQUEST_URI}") {
            format!("{WHOLE}{rest}")
        } else if let Some(rest) = path.strip_prefix('/') {
            match &*self.base {
                "" => rest.to_owned(),
                base => rest.strip_prefix(base)?.strip_prefix('/')?.to_owned(),
            }
        } else if host.is_some() || is_redirect && !self.has_base {
            // Without `RewriteBase`, this leads to a path on the server's disk.
            return None;
        } else {
            path.to_owned()
        };
        (!found.contains(['%', '&', '#'])).then_some(found)
    }

    /// Whether a rule leads to the same path.
    fn same(&self, target: &str, pattern: &str, is_redirect: bool) -> Same {
        let target = target.strip_suffix("?%{QUERY_STRING}").unwrap_or(target);
        let front = match target.strip_suffix("%{REQUEST_URI}") {
            Some(front) => Some(front),
            None => target
                .strip_suffix("$1")
                .filter(|_| is_whole(pattern) && pattern.contains('('))
                .or(target.strip_suffix("$0").filter(|_| is_whole(pattern))),
        };
        let Some(front) = front.filter(|front| !front.contains(['?', '$'])) else {
            return Same::No;
        };
        let (host, folder) = match front.split_once("://") {
            Some((_, rest)) => rest.split_once('/').unwrap_or((rest, "")),
            None => ("", front),
        };
        // `%{REQUEST_URI}` has the folder of the site already.
        let is_uri = target.ends_with("%{REQUEST_URI}");
        let base = if is_uri || front.is_empty() {
            ""
        } else {
            &*self.base
        };
        match folder.trim_matches('/') == base {
            false => Same::No,
            true if host.is_empty() && !is_redirect => Same::File,
            true => Same::Path,
        }
    }

    /// What a rule with this target does.
    fn does(&self, target: &str, is_redirect: bool) -> Does {
        if let Some(host) = target_host(target) {
            return match ["%{HTTP_HOST}", "%{SERVER_NAME}"].contains(&host) {
                true => Does::Moves,
                false => Does::Leaves,
            };
        }
        if is_redirect {
            return Does::Moves;
        }
        let path = target.split('?').next().unwrap_or("");
        let path = path.trim_start_matches(['.', '/']);
        let path = path
            .strip_prefix(&*self.base)
            .map_or(path, |path| path.trim_start_matches('/'));
        let is_ending = |rest: &str| {
            let rest = rest.replace("\\.", ".");
            rest.starts_with('.') && rest[1..].chars().all(|c| c.is_ascii_alphanumeric())
        };
        // With `$1.php`, Pico's page would never show, so it is for other files.
        let is_pico = path == "index.php" || path.starts_with("index.php/");
        match is_pico || path.strip_prefix("$1").is_some_and(is_ending) {
            true => Does::Hands,
            false => Does::Replaces,
        }
    }

    /// The addresses that a file may have, without the first `/`: the likely
    /// one first. `named` is a pattern, which can name a folder above the site.
    fn addresses(&self, path: &str, named: Option<&Pattern>) -> Vec<String> {
        let mut all = vec![path.to_owned()];
        if !self.base.is_empty() {
            all.push(format!("{}/{path}", self.base));
        }
        for above in named.map(Pattern::folders).unwrap_or_default() {
            if self.may_be_above(&above) {
                all.push(format!("{above}/{path}"));
            }
        }
        all
    }

    /// Whether the site can be in this folder of its server. Not if the site has
    /// a folder of that name.
    fn may_be_above(&self, folder: &str) -> bool {
        let first = folder.split('/').next().unwrap_or("");
        !self.root.join(first).exists()
    }
}

/// Whether the pattern of a `RewriteRule` is for the whole site.
fn is_whole(pattern: &str) -> bool {
    let bare = pattern.strip_prefix('^').unwrap_or(pattern);
    let bare = bare.strip_suffix('$').unwrap_or(bare);
    let all = [
        "", "(.*)", "(.+)", "/?(.*)", "/?(.+)", ".*", ".+", ".", "/?.*",
    ];
    // `^$` is only for the front page.
    all.contains(&bare) && pattern != "^$"
}

/// Whether the rule only changes the scheme or the host: at least one condition
/// is about them, and the others only leave out some addresses.
fn is_for_host(conditions: &[Vec<Condition>]) -> bool {
    let is_host = |any: &Vec<Condition>| any.iter().all(|one| one.about == About::Host);
    let is_not_address = |any: &Vec<Condition>| any.len() == 1 && any[0].about == About::NotAddress;
    conditions.iter().any(is_host)
        && conditions
            .iter()
            .all(|any| is_host(any) || is_not_address(any))
}

/// Whether the conditions name some addresses.
fn has_address(conditions: &[Vec<Condition>]) -> bool {
    let is_address = |any: &Vec<Condition>| any.iter().all(|one| one.about == About::Address);
    conditions.iter().any(is_address)
}

/// The host that a target names.
fn target_host(target: &str) -> Option<&str> {
    let rest = match target.strip_prefix("//") {
        Some(rest) => rest,
        None => target.split_once("://")?.1,
    };
    // It may go on with a variable for the path.
    let rest = rest.strip_suffix("%{REQUEST_URI}").unwrap_or(rest);
    Some(rest.split('/').next().unwrap_or(rest))
}

/// Lines that close `index.php`, which makes all pages, if no later block opens
/// it again.
fn closed_index(lines: &[String]) -> Vec<String> {
    let mut found = Vec::new();
    for (at, line) in lines.iter().enumerate() {
        if !line.to_lowercase().starts_with("<files") {
            continue;
        }
        let rest = &lines[at..];
        let is_end = |line: &String| line.to_lowercase().starts_with("</files");
        let end = rest.iter().position(is_end).map_or(rest.len(), |at| at + 1);
        let mut probe = rest[..end].to_vec();
        let says_who = |line: &String| {
            let (name, _) = parts(line);
            ["require", "allow", "deny", "order"].contains(&&*name)
        };
        let says_who = probe.iter().any(says_who);
        let is_about_php = is_about_php(line);
        probe.retain(|line| !(is_about_php && is_php_handler(line)));
        let closes = Rules::new(&probe).only_files().file("index.php") != Access::Open;
        // The same names with nothing but a refusal.
        probe.truncate(1);
        probe.push("Require all denied".into());
        if Rules::new(&probe).only_files().file("index.php") == Access::Open {
            continue;
        }
        // One about something else leaves it as it was.
        if closes || says_who {
            found.clear();
        }
        if closes {
            found.push(line.clone());
        }
    }
    found
}

/// Whether a block for some files leaves pictures and pages alone.
fn is_about_php(block: &str) -> bool {
    let probe = [block.to_owned(), "Require all denied".to_owned()];
    let rules = Rules::new(&probe);
    ["a.jpg", "a.html", "a.css", "a"]
        .iter()
        .all(|name| rules.file(name) == Access::Open)
}

/// Whether a line only says which PHP runs the programs.
fn is_php_handler(line: &str) -> bool {
    let (name, rest) = parts(line);
    let rest = rest.to_lowercase();
    let is_usual = rest.starts_with("application/x-")
        || rest.starts_with("x-httpd-")
        || rest.starts_with("php")
        || rest.starts_with("proxy:") && rest.contains("fcgi://");
    // PHP on the same computer is often named by its port alone.
    let is_here = ["proxy:fcgi://127.0.0.1:", "proxy:fcgi://localhost:"]
        .iter()
        .any(|start| rest.starts_with(start));
    // One that ends like this is a program itself.
    name == "sethandler" && (is_usual && rest.contains("php") || is_here) && !rest.ends_with(".php")
}

/// Whether a status leads somewhere else. Others are for errors.
fn is_moved(status: &str) -> bool {
    matches!(status, "" | "permanent" | "temp" | "seeother")
        || status.len() == 3 && status.starts_with('3')
}

/// Reads one of the lines for `mod_alias`, in the same way.
fn redirect(name: &str, given: &[&str], top: &Top) -> Option<Option<Rule>> {
    let is_status = |word: &str| {
        ["permanent", "temp", "seeother", "gone"].contains(&word)
            || word.len() == 3 && word.bytes().all(|b| b.is_ascii_digit())
    };
    let first = given.first()?.to_lowercase();
    let (status, given) = match name {
        "redirect" | "redirectmatch" if is_status(&first) => (first, &given[1..]),
        _ => (String::new(), given),
    };
    let (from, to) = match given {
        [from, to] => (*from, *to),
        [from] if !is_moved(&status) => (*from, ""),
        _ => return None,
    };
    let does = match target_host(to) {
        _ if !is_moved(&status) => Does::Refuses,
        Some(_) => Does::Leaves,
        None => Does::Moves,
    };
    let test = if name == "redirectmatch" {
        // The whole site goes to another host, which may be one with a sign-in.
        let bare = from.strip_prefix('^').unwrap_or(from);
        let is_all = is_whole(from) || bare.strip_prefix('/').is_some_and(is_whole);
        if does == Does::Leaves && is_all && to.ends_with("$1") {
            return None;
        }
        Test::Address(Pattern::from_regex(from)?)
    } else {
        // The whole site has moved, with all paths.
        let path = to.split_once("://").map(|(_, to)| to);
        let is_top = path.is_some_and(|to| to.find('/').is_none_or(|at| at + 1 == to.len()));
        if does == Does::Leaves && from == "/" && is_top {
            return Some(None);
        }
        Test::Below(from.trim_matches('/').to_owned())
    };
    Some(Some(Rule {
        line: String::new(),
        test,
        is_not: false,
        any_case: false,
        conditions: Vec::new(),
        does,
        target: to.trim_start_matches('/').to_owned(),
        leads: match name {
            "redirectmatch" => top.own_path(to, true).map(|to| (from.to_owned(), to)),
            _ => None,
        },
    }))
}

impl Rule {
    /// Whether the rule is for this file. `None` if that isn't clear.
    fn is_for(&self, path: &str, top: &Top, asked: Asked) -> Option<bool> {
        let is_hit = match &self.test {
            Test::Path(pattern) => {
                // Some write the first `/`, though there is none here.
                let found = fits(pattern, path, self.any_case);
                match found == Some(false) && !self.is_not && pattern.starts_with_slash() {
                    true if fits(pattern, &format!("/{path}"), true) != Some(false) => None,
                    _ => found,
                }
            }
            Test::Address(pattern) => {
                let mut all = top.addresses(path, Some(pattern));
                // Many lines that lead to another place of the same host are for
                // an older site, and not for one in a folder of its server.
                if self.does == Does::Moves {
                    let is_likely = |all: &String| {
                        let above = all.strip_suffix(path).unwrap_or("");
                        self.target.starts_with(above)
                    };
                    all.retain(is_likely);
                }
                agree(
                    all.iter()
                        .map(|path| fits(pattern, &format!("/{path}"), false)),
                )
            }
            Test::Below(folder) => {
                let is_it = top.addresses(path, None);
                let is_it = is_it.iter().any(|path| is_under(path, folder));
                // The site may be in a folder of its server.
                let is_maybe = folder.match_indices('/').any(|(at, _)| {
                    top.may_be_above(&folder[..at]) && is_under(path, &folder[at + 1..])
                });
                (is_it || !is_maybe).then_some(is_it)
            }
        };
        let is_hit = is_hit.map(|is_hit| is_hit != self.is_not);
        if is_hit == Some(false) {
            return is_hit;
        }
        let holds = self.holds(|condition| condition.is_true(path, top, asked));
        match (is_hit, holds) {
            (_, Some(false)) => Some(false),
            (Some(true), Some(true)) => Some(true),
            _ => None,
        }
    }

    /// Whether the rule sends whoever asks for `path` to one of the paths `wanted`, all
    /// from the site's folder. If in doubt, it doesn't.
    fn leads_to(&self, path: &str, wanted: &[String], top: &Top) -> bool {
        let Some((pattern, to)) = &self.leads else {
            return false;
        };
        let text = match self.test {
            Test::Path(_) => path.to_owned(),
            _ if top.base.is_empty() => format!("/{path}"),
            _ => format!("/{}/{path}", top.base),
        };
        let is_wanted = |found: &str| wanted.iter().any(|wanted| wanted == found);
        if let Some(rest) = to.strip_prefix(WHOLE) {
            return !rest.contains('$') && is_wanted(&format!("{path}{rest}"));
        }
        let Some((front, back)) = to.split_once("$1") else {
            return !to.contains('$') && is_wanted(to);
        };
        if front.contains('$') || back.contains('$') {
            return false;
        }
        // Nothing here says what the group took. But if it took what it needs to for
        // this, the pattern still fits with that in the place of the group.
        wanted.iter().any(|wanted| {
            let taken = wanted.strip_prefix(front);
            let taken = taken.and_then(|rest| rest.strip_suffix(back));
            let pattern = taken.and_then(|taken| with_group(pattern, taken));
            let pattern = pattern.and_then(|pattern| Pattern::from_regex(&pattern));
            pattern.is_some_and(|pattern| fits(&pattern, &text, self.any_case) == Some(true))
        })
    }

    /// Whether all conditions hold, if each is what `is_true` says.
    fn holds(&self, is_true: impl Fn(&Condition) -> Option<bool>) -> Option<bool> {
        let mut all = Some(true);
        for any in &self.conditions {
            let mut one = Some(false);
            for condition in any {
                match is_true(condition) {
                    Some(true) => one = Some(true),
                    None if one == Some(false) => one = None,
                    _ => {}
                }
            }
            match one {
                Some(false) => return Some(false),
                None => all = None,
                Some(true) => {}
            }
        }
        all
    }
}

/// The pattern with `text` in the place of its first group. `None` if that isn't
/// sure to be what the group takes.
fn with_group(pattern: &str, text: &str) -> Option<String> {
    // These take as little as they can.
    if ["*?", "+?", "??", "}?"]
        .iter()
        .any(|lazy| pattern.contains(lazy))
    {
        return None;
    }
    let mut depth = 0;
    let mut start = None;
    let mut is_escaped = false;
    let mut is_class = false;
    for (at, c) in pattern.char_indices() {
        match c {
            _ if is_escaped => is_escaped = false,
            '\\' => is_escaped = true,
            ']' => is_class = false,
            _ if is_class => {}
            '[' => is_class = true,
            '(' => {
                if start.is_none() {
                    if pattern[at..].starts_with("(?") {
                        return None;
                    }
                    start = Some(at);
                }
                depth += 1;
            }
            ')' => {
                depth -= 1;
                if depth == 0 {
                    let after = &pattern[at + 1..];
                    if after.starts_with(['*', '+', '{']) {
                        return None;
                    }
                    let plain = |c: char| match c.is_alphanumeric() || "/-_ ".contains(c) {
                        true => c.to_string(),
                        false => format!("\\{c}"),
                    };
                    let text: String = text.chars().map(plain).collect();
                    return Some(format!("{}({text}){after}", &pattern[..start?]));
                }
            }
            _ => {}
        }
    }
    None
}

fn is_under(path: &str, folder: &str) -> bool {
    folder.is_empty()
        || path
            .strip_prefix(folder)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// Whether the pattern fits. If only the case is in the way, nobody can tell.
fn fits(pattern: &Pattern, text: &str, any_case: bool) -> Option<bool> {
    let fits = pattern.matches(text, true);
    (any_case || fits == pattern.matches(text, false)).then_some(fits)
}

/// What all of them say, if they say the same.
fn agree(mut all: impl Iterator<Item = Option<bool>>) -> Option<bool> {
    let first = all.next()?;
    all.all(|other| other == first).then_some(first)?
}

impl Condition {
    /// Reads a `RewriteCond`, and whether an `[OR]` follows it.
    fn new(given: &[&str]) -> (Condition, bool) {
        let unknown = |about| Condition {
            about,
            says: Says::Fixed(None),
        };
        let (subject, wanted, flags) = match given {
            [subject, wanted] => (*subject, *wanted, ""),
            [subject, wanted, flags] => (*subject, *wanted, *flags),
            _ => return (unknown(About::Other), false),
        };
        let flags = flags.trim_matches(['[', ']']).to_lowercase();
        let has = |names: [&str; 2]| flags.split(',').any(|flag| names.contains(&flag.trim()));
        let any_case = has(["nc", "nocase"]);
        let found = match is_about_host(subject) {
            true => unknown(About::Host),
            false => match Condition::read(subject, wanted, any_case) {
                Some(says) => Condition {
                    about: match says {
                        Says::Address { is_not: true, .. } => About::NotAddress,
                        Says::Address { .. } => About::Address,
                        _ => About::Other,
                    },
                    says,
                },
                None => unknown(About::Other),
            },
        };
        (found, has(["or", "ornext"]))
    }

    /// `None` if nobody can know here whether it holds.
    fn read(subject: &str, wanted: &str, any_case: bool) -> Option<Says> {
        let (is_not, wanted) = match wanted.strip_prefix('!') {
            Some(wanted) => (true, wanted),
            None => (false, wanted),
        };
        let subject = subject.replace("%{SCRIPT_FILENAME}", "%{REQUEST_FILENAME}");
        let subject = subject
            .replace("%{DOCUMENT_ROOT}/%{REQUEST_URI}", "%{REQUEST_FILENAME}")
            .replace("%{DOCUMENT_ROOT}%{REQUEST_URI}", "%{REQUEST_FILENAME}");
        // Tests on the disk.
        if let Some(ending) = subject.strip_prefix("%{REQUEST_FILENAME}")
            && wanted.starts_with('-')
        {
            let is_file = match wanted {
                "-f" | "-s" => true,
                "-d" => false,
                "-l" | "-h" | "-L" => return Some(Says::Link { is_not }),
                _ => return None,
            };
            let ending = ending.replace("\\.", ".");
            if ending.is_empty() || ending == "/" && !is_file {
                return Some(Says::There { is_file, is_not });
            }
            let is_plain = |c: char| c.is_ascii_alphanumeric() || ".-_".contains(c);
            return (is_file && ending.chars().all(is_plain))
                .then_some(Says::Beside { ending, is_not });
        }
        let is_equal = wanted.strip_prefix('=');
        let is_compared = wanted.starts_with(['<', '>', '-']) && is_equal.is_none();
        let around = match &*subject {
            "%{REQUEST_URI}" | "%{REQUEST_FILENAME}" => Some(("/", "")),
            "%{THE_REQUEST}" => Some(("GET /", " HTTP/1.1")),
            _ => None,
        };
        if let Some((before, after)) = around {
            // The folder of the site on its server isn't known.
            let is_whole = subject == "%{REQUEST_FILENAME}"
                && wanted.starts_with('^')
                && !wanted.starts_with("^.")
                && !wanted.starts_with("^(.");
            if is_compared || is_equal.is_some() || is_whole {
                return None;
            }
            return Some(Says::Address {
                before,
                after,
                pattern: Pattern::from_regex(wanted)?,
                any_case,
                is_not,
            });
        }
        // Some of these try it on many values.
        let pattern = match is_equal.is_some() || is_compared {
            true => None,
            false => Pattern::from_regex(wanted),
        };
        let is_it = |value: &str| match is_equal {
            Some(wanted) => Some(value == wanted.trim_matches('"')),
            None => fits(pattern.as_ref()?, value, any_case),
        };
        let found = match &*subject {
            "%{REQUEST_METHOD}" => is_it("GET"),
            "%{QUERY_STRING}"
            | "%{REMOTE_USER}"
            | "%{HTTP_COOKIE}"
            | "%{HTTP:Cookie}"
            | "%{HTTP:Authorization}"
            | "%{ENV:REDIRECT_STATUS}" => is_it(""),
            // It isn't one that somebody would name.
            "%{REMOTE_ADDR}" | "%{REMOTE_HOST}" => {
                // If it closes for all but some, this is enough.
                let few = ["203.0.113.7".to_owned(), "2001:db8::7".to_owned()];
                // One for many addresses isn't about a few unwanted visitors.
                let many = (1..=255).map(|n| format!("{n}.{n}.{n}.{n}"));
                let many = many.filter(|_| !is_not);
                let mut all = few.into_iter().chain(many);
                (!all.any(|address| is_it(&address) != Some(false))).then_some(false)
            }
            "%{HTTP_USER_AGENT}" | "%{HTTP:User-Agent}" => {
                // It names bots, and none of what ordinary browsers have.
                let lower = wanted.to_lowercase();
                let is_plain = !BROWSER.iter().any(|name| lower.contains(name));
                let mut all = BROWSERS.iter();
                let is_none = all.all(|browser| is_it(browser) == Some(false));
                (!is_not && is_plain && is_none).then_some(false)
            }
            // Anybody can come without one, but those from a page of the site do
            // have one. So only a rule that lets everybody through is clear.
            "%{HTTP_REFERER}" => {
                let without = is_it("").map(|is_it| is_it != is_not);
                return (without == Some(false)).then_some(Says::Fixed(without));
            }
            _ => None,
        };
        found.map(|is_it| Says::Fixed(Some(is_it != is_not)))
    }

    fn is_true(&self, path: &str, top: &Top, asked: Asked) -> Option<bool> {
        match &self.says {
            Says::Fixed(is_it) => *is_it,
            Says::There { is_file, is_not } => {
                let is_there = match asked {
                    Asked::File => *is_file,
                    Asked::Page if *is_file => top.root.join(path).is_file(),
                    Asked::Page => top.root.join(path).is_dir(),
                    Asked::Folder => !*is_file,
                };
                Some(is_there != *is_not)
            }
            Says::Link { is_not } => {
                let is_it = asked == Asked::Page && top.root.join(path).is_symlink();
                Some(is_it != *is_not)
            }
            Says::Address {
                before,
                after,
                pattern,
                any_case,
                is_not,
            } => {
                let all = top.addresses(path, Some(pattern));
                let all = all.iter().map(|path| {
                    let text = format!("{before}{path}{after}");
                    fits(pattern, &text, *any_case)
                });
                agree(all).map(|is_it| is_it != *is_not)
            }
            Says::Beside { ending, is_not } => {
                let other = top.root.join(format!("{path}{ending}"));
                Some(other.is_file() != *is_not)
            }
        }
    }
}

/// Whether each variable in the first part of a condition is about the scheme or
/// the host.
fn is_about_host(subject: &str) -> bool {
    let mut names = subject.split("%{").skip(1).peekable();
    names.peek().is_some()
        && names.all(|rest| {
            let name = rest.split('}').next().unwrap_or("").to_uppercase();
            ABOUT_HOST.contains(&&*name)
        })
}

/// Files that a line closes, by their paths, each with the line. A folder in
/// which one line closes everything is one entry, with `/` at its end. `open`
/// are the other files.
pub(crate) fn by_folder<'a>(
    closed: &[(String, String)],
    open: impl Iterator<Item = &'a str>,
) -> BTreeMap<String, String> {
    let folders = |path: &str| -> Vec<String> {
        let ends = path.match_indices('/');
        ends.map(|(at, _)| path[..=at].to_owned()).collect()
    };
    // Those with nothing else have their line here.
    let mut lines: HashMap<String, Option<&str>> = HashMap::new();
    for path in open {
        lines.extend(folders(path).into_iter().map(|folder| (folder, None)));
    }
    for (path, line) in closed {
        for folder in folders(path) {
            let known = lines.entry(folder).or_insert(Some(line));
            *known = known.filter(|known| known == line);
        }
    }
    let entry = |(path, line): &(String, String)| {
        let whole = folders(path)
            .into_iter()
            .find(|folder| lines[folder].is_some());
        (whole.unwrap_or_else(|| path.clone()), line.clone())
    };
    closed.iter().map(entry).collect()
}

/// The words of a line. Quotes keep one together, and so does `\ `.
fn arguments(line: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut chars = line.chars().peekable();
    while let Some(first) = chars.next() {
        if first == ' ' {
            continue;
        }
        let quote = ['"', '\''].contains(&first).then_some(first);
        let mut word = match quote {
            Some(_) => String::new(),
            None => first.to_string(),
        };
        let mut is_escaped = first == '\\';
        for c in chars.by_ref() {
            if is_escaped {
                // Only the quote itself loses its `\`.
                if Some(c) == quote {
                    word.pop();
                }
                word.push(c);
                is_escaped = false;
                continue;
            }
            if Some(c) == quote || quote.is_none() && c == ' ' {
                break;
            }
            is_escaped = c == '\\';
            word.push(c);
        }
        words.push(word);
    }
    // Flags with a space between them.
    if let Some(at) = words.iter().skip(1).position(|word| word.starts_with('['))
        && words[at + 1..].len() > 1
        && at >= 2
    {
        let flags = words.split_off(at + 1).concat();
        words.push(flags);
    }
    words
}
