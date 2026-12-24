//! What has to be done to a folder, here or on a server, and doing it. How files get
//! there is up to a `Place`.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use alola::private_names::{folded, is_private_file, is_private_folder};

use super::list::{List, Published, Sending, move_paths};
use super::run::Stop;
use super::{
    BY_HAND, Done, Hand, Progress, Sources, Trouble, hex, old_plan, pour, random, some_of, sum_of,
};

/// What the name of a file ends with until all of it is there. A random part follows.
const NEW: &str = ".alola-new-";

/// In bytes. Each step up to a file may have 255, but old versions of `sftp` read
/// lines of 2048, and a line can have two paths.
const LONGEST: usize = 700;

/// What `Publisher::go` would do. The names are paths on the target, or in the repository.
#[derive(Debug, Clone, Default)]
pub struct Plan {
    /// Another one if anything is different.
    pub id: String,
    pub new: Vec<String>,
    pub changed: Vec<String>,
    pub removed: Vec<String>,
    /// These aren't as the app left them. They are in none of the lists above.
    pub by_hand: Vec<ByHand>,
    /// What the person should know, such as files that don't go along.
    pub problems: Vec<String>,
    /// How many files are the same.
    pub same: usize,
    /// How much there is to send.
    pub bytes: u64,
    /// Commits from before that aren't on the remote yet. Only for Git.
    pub waiting: usize,
    /// For the caller to fill, if it wants to: the pages of the site with their SHA-256.
    /// `List::sources` has them after a good run.
    pub sources: Sources,
    pub(super) target: String,
    made: Made,
    /// What the target had in the way of the plan.
    seen: Seen,
    /// Of the files that are different there.
    sums: BTreeMap<String, String>,
    /// The files that are up already, but not swapped in.
    ready: BTreeSet<String>,
    /// The files that are there as they should be.
    equal: BTreeSet<String>,
    /// New files whose names lead to a file that has another name.
    aliased: BTreeSet<String>,
    /// The folders that get another name first, in this order.
    renames: Vec<(String, String)>,
    /// What a broken run left.
    leftovers: Vec<String>,
}

/// A file on the target that somebody changed or put there.
#[derive(Debug, Clone, PartialEq)]
pub struct ByHand {
    pub file: String,
    /// Whether the site has no such file any more, so that it would be removed. Else it
    /// would be replaced.
    pub is_removal: bool,
    /// Whether the app never put a file there.
    pub is_strange: bool,
    /// Whether it was there before the app, and the site had the same one.
    pub is_adopted: bool,
}

impl Plan {
    /// One without files, for Git.
    pub(super) fn of(target: String) -> Plan {
        Plan {
            target,
            ..Plan::default()
        }
    }

    /// Whether there is nothing to do.
    pub fn is_empty(&self) -> bool {
        self.new.is_empty()
            && self.changed.is_empty()
            && self.removed.is_empty()
            && self.by_hand.is_empty()
            && self.waiting == 0
            && self.renames.is_empty()
    }

    pub fn to_json(&self) -> Value {
        let by_hand = self.by_hand.iter().map(|file| {
            json!({
                "file": file.file,
                "would": if file.is_removal { "remove" } else { "replace" },
                "strange": file.is_strange,
                "adopted": file.is_adopted,
            })
        });
        json!({
            "id": self.id,
            "new": self.new,
            "changed": self.changed,
            "removed": self.removed,
            "by_hand": by_hand.collect::<Vec<_>>(),
            "problems": self.problems,
            "same": self.same,
            "bytes": self.bytes,
            "waiting": self.waiting,
        })
    }
}

/// The files that are to be on the target.
#[derive(Debug, Clone, Default)]
pub(super) struct Made {
    folder: PathBuf,
    files: BTreeMap<String, Wanted>,
    problems: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
struct Wanted {
    sha256: String,
    size: u64,
}

impl Made {
    /// The finished site, as plain files.
    pub(super) fn files(folder: &Path, stop: &Stop) -> Result<Made, Trouble> {
        let is_private = |path: &str| {
            let path = path.to_lowercase();
            let (top, _) = path.split_once('/').unwrap_or(("", &path));
            let ends = |all: &[&str]| all.iter().any(|end| path.ends_with(end));
            // `alola build` leaves them out. This is for the day when something is wrong.
            top == "content" && ends(&[".md"])
                || top == "config" && ends(&[".yml", ".yaml"])
                || top == "themes" && ends(&[".twig"])
        };
        let why_not =
            |_: &str, name: &str| is_hidden(name).then_some("hidden files aren't for visitors");
        let made = Made::read(folder, &why_not, stop)?;
        if let Some(path) = made.files.keys().find(|path| is_private(path)) {
            return Err(Trouble::new(
                "private",
                format!("Nothing is published, as {path} isn't for visitors."),
                "This is a mistake in the app. Please report it.",
            ));
        }
        if made.files.is_empty() {
            return Err(Trouble::new(
                "empty",
                "The finished site has no files.",
                "Check that the site has a page that isn't a draft.",
            ));
        }
        Ok(made)
    }

    /// The site itself, for `alola serve`. Without what only this computer needs.
    pub(super) fn site(folder: &Path, stop: &Stop) -> Result<Made, Trouble> {
        let why_not = |path: &str, name: &str| {
            // Pico and its plugins are PHP, which Alola doesn't run.
            let is_picos = ["vendor", "node_modules", "auth.json"].contains(&path);
            let is_litter = ["desktop.ini", "thumbs.db"].contains(&&*name.to_lowercase());
            (is_picos || is_litter || is_hidden(name)).then_some("")
        };
        let mut made = Made::read(folder, &why_not, stop)?;
        if !made.files.keys().any(|path| path.starts_with("content/")) {
            return Err(Trouble::new(
                "empty",
                "The site has no folder content with pages in it.",
                "Check that the right site is open.",
            ));
        }
        let is_draft = |path: &&String| {
            path.starts_with("content/") && path.split('/').any(|name| name.starts_with('_'))
        };
        let drafts: Vec<String> = made.files.keys().filter(is_draft).cloned().collect();
        if !drafts.is_empty() {
            made.problems.push(format!(
                "Drafts go to the server too, as the site itself is sent. Only alola serve keeps them \
                 from visitors, no other web server does: {}",
                some_of(&drafts)
            ));
        }
        let private: Vec<String> = made
            .files
            .keys()
            .filter(|path| looks_private(path))
            .cloned()
            .collect();
        if !private.is_empty() {
            made.problems.push(format!(
                "These files go to the server too, and look as if they were private. If they are, move \
                 them out of the site: {}",
                some_of(&private)
            ));
        }
        Ok(made)
    }

    /// `why_not` says why a file stays here. Without a word if that is empty.
    fn read(
        folder: &Path,
        why_not: &dyn Fn(&str, &str) -> Option<&'static str>,
        stop: &Stop,
    ) -> Result<Made, Trouble> {
        let mut made = Made {
            folder: folder.to_owned(),
            ..Made::default()
        };
        let mut left = Vec::new();
        let mut maybe = Vec::new();
        let mut folders = vec![String::new()];
        while let Some(above) = folders.pop() {
            let place = made.folder.join(&above);
            let trouble = |e| Trouble::of_file(&format!("read {}", place.display()), &e);
            for entry in fs::read_dir(&place).map_err(trouble)? {
                stop.check()?;
                let entry = entry.map_err(trouble)?;
                let kind = entry.file_type().map_err(trouble)?;
                let name = entry.file_name();
                let Some(name) = name.to_str() else {
                    left.push((
                        format!("{above}{}", name.to_string_lossy()),
                        "its name isn't in UTF-8",
                    ));
                    continue;
                };
                let path = format!("{above}{name}");
                if let Some(why) = why_not(&path, name).or_else(|| why_unfit(&path)) {
                    if !why.is_empty() {
                        left.push((path, why));
                    }
                } else if kind.is_symlink() {
                    left.push((path, "it is a link to somewhere else"));
                } else if kind.is_dir() {
                    folders.push(path + "/");
                } else {
                    let key = is_key(&entry.path(), name).map_err(trouble)?;
                    if key == IsKey::Yes {
                        left.push((path, "it looks like a private key"));
                        continue;
                    }
                    if key == IsKey::Maybe {
                        maybe.push(path.clone());
                    }
                    let (sha256, size) = sum_of(&entry.path()).map_err(trouble)?;
                    made.files.insert(path, Wanted { sha256, size });
                }
            }
        }
        left.sort();
        let left = left.iter();
        made.problems = left
            .map(|(path, why)| format!("{} doesn't go along, as {why}.", path.escape_debug()))
            .collect();
        maybe.sort();
        made.problems.extend(about_maybe(&maybe));
        Ok(made)
    }

    fn folders(&self) -> BTreeSet<String> {
        self.files.keys().flat_map(|path| above(path)).collect()
    }

    /// Copies a file, and makes sure that it is the one of the plan.
    pub(super) fn copy(&self, path: &str, to: &mut File) -> Result<(), Trouble> {
        let trouble = |e| Trouble::of_file(&format!("copy {path}"), &e);
        let mut file = File::open(self.folder.join(path)).map_err(trouble)?;
        let (sum, _) = pour(&mut file, Some(to)).map_err(trouble)?;
        if self.files.get(path).map(|wanted| &wanted.sha256) != Some(&sum) {
            return Err(old_plan(&format!("{path} has changed just now.")));
        }
        Ok(())
    }

    pub(super) fn size(&self, path: &str) -> u64 {
        self.files.get(path).map_or(0, |wanted| wanted.size)
    }
}

/// Why a file with this path can't be sent. Names on the target come from a list, too, so
/// this keeps out all that a place could take for something else.
fn why_unfit(path: &str) -> Option<&'static str> {
    if path.contains(|c: char| c.is_control() || c == '\u{2028}' || c == '\u{2029}') {
        Some("its name has a line break or another sign that can't be seen")
    } else if path.contains('\\') {
        Some("its name has a \\ in it")
    } else if path.split('/').any(is_unfinished) {
        Some("its name has the ending that the app uses while it sends files")
    } else if path.len() > LONGEST {
        Some("its path is too long")
    } else if path.split('/').any(|n| ["", ".", ".."].contains(&n)) {
        Some("this isn't the name of a file")
    } else {
        None
    }
}

pub(super) fn is_hidden(name: &str) -> bool {
    name.starts_with('.') && name != ".htaccess"
}

/// Whether a file of the site itself has a name as private files have it. What each site
/// has is none of those.
fn looks_private(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path).to_lowercase();
    let top = path.split('/').next().unwrap_or("");
    let ends = |all: &[&str]| all.iter().any(|end| name.ends_with(end));
    let is_usual = ends(&[".md"])
        || top == "config" && ends(&[".yml", ".yaml"])
        || top == "themes" && ends(&[".twig", ".yml", ".yaml", ".json"])
        || name == ".htaccess";
    let mut folders = above(path).skip(1);
    !is_usual && is_private_file(&name)
        || folders.any(|folder| is_private_folder(folder.rsplit('/').next().unwrap_or("")))
        || top != "config" && path.contains('/') && is_private_folder(top)
}

fn has_name_of_key(name: &str) -> bool {
    let name = name.to_lowercase();
    let known = ["id_rsa", "id_dsa", "id_ecdsa", "id_ed25519"];
    known.contains(&&*name) || [".ppk", ".p12", ".pfx"].iter().any(|e| name.ends_with(e))
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum IsKey {
    No,
    /// A script or a plain text has one in it, perhaps as an example.
    Maybe,
    Yes,
}

pub(super) fn about_maybe(files: &[String]) -> Option<String> {
    (!files.is_empty()).then(|| {
        format!(
            "These files have a private key in them, or an example of one. If it is a real one, take it \
             out: {}",
            some_of(files)
        )
    })
}

/// How much of a file is looked at.
pub(super) const START: usize = 64 * 1024;

/// Whether a file is a key that nobody else may have.
pub(super) fn is_key(path: &Path, name: &str) -> std::io::Result<IsKey> {
    let mut start = Vec::new();
    File::open(path)?
        .take(START as u64)
        .read_to_end(&mut start)?;
    Ok(is_key_text(name, &start))
}

/// The same for the start of a file. Only the line that a key begins with proves nothing, as
/// programs that read keys have it too. The key itself has to follow.
pub(super) fn is_key_text(name: &str, start: &[u8]) -> IsKey {
    if has_name_of_key(name) {
        return IsKey::Yes;
    }
    let name = name.to_lowercase();
    let ends = |all: &[&str]| all.iter().any(|end| name.ends_with(end));
    let mut text = String::from_utf8_lossy(start).into_owned();
    if ends(&[".json"]) {
        text = text
            .replace("\\r", "")
            .replace("\\n", "\n")
            .replace('"', "\n");
    }
    let is_start =
        |line: &str| line.starts_with("-----BEGIN ") && line.ends_with("PRIVATE KEY-----");
    let is_base64 = |line: &str| {
        line.len() >= 32
            && line
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"+/=".contains(&b))
    };
    let lines: Vec<&str> = text.lines().map(str::trim_end).collect();
    let has_key = |at: usize| {
        // Old ones say first how they are locked.
        let mut rest = lines[at + 1..].iter();
        let first = rest.find(|line| !line.is_empty() && !line.contains(": "));
        is_start(lines[at]) && first.is_some_and(|line| is_base64(line))
    };
    // A post can show what a key looks like, and the search has the texts of all posts.
    let first = lines.iter().position(|line| !line.is_empty()).unwrap_or(0);
    let is_page = ends(&[".md", ".html", ".htm", ".xml"]) || name == "alola-search.json";
    let found = match is_page {
        true => !lines.is_empty() && has_key(first),
        false => (0..lines.len()).any(has_key),
    };
    match found {
        false => IsKey::No,
        true if ends(&[".js", ".css", ".txt"]) => IsKey::Maybe,
        true => IsKey::Yes,
    }
}

/// Whether a file or folder has a name that the app only gives for a while.
fn is_unfinished(name: &str) -> bool {
    let random = name.rsplit_once(NEW).map(|(_, random)| random);
    random.is_some_and(|text| text.len() == 8 && text.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// Another name on each call, so that no two runs can take the file of each other.
fn beside(path: &str) -> String {
    format!("{path}{NEW}{}", &random()[..8])
}

/// Two names with the same result can be one file on some systems. In capitals first, as `ß`
/// is `SS` there.
fn same_name(path: &str) -> String {
    folded(&path.to_uppercase())
}

/// The folders that a file is in, the outermost first.
fn above(path: &str) -> impl Iterator<Item = String> + '_ {
    path.match_indices('/').map(|(at, _)| path[..at].to_owned())
}

fn folder_of(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(folder, _)| folder)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Kind {
    File,
    Folder,
    /// Such as a link, which could lead anywhere.
    Other,
}

/// What is on the target.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct There {
    pub(super) kind: Kind,
    pub(super) size: u64,
    pub(super) time: String,
}

/// A file on its way.
#[derive(Debug, Clone)]
pub(super) struct Going {
    pub(super) path: String,
    /// What it is called until all of it is there.
    pub(super) beside: String,
}

pub(super) type Seen = BTreeMap<String, There>;

/// A folder that a site goes to. Paths have `/`, and are below it. What takes files
/// says after each one how many are done, also when it then fails.
pub(super) trait Place {
    /// What is in these folders, of which `""` is the place itself and has to be there. Of
    /// one that isn't there, nothing is said.
    fn look(&self, folders: &BTreeSet<String>) -> Result<Seen, Trouble>;
    /// `sizes` has all of these files.
    fn sums(&self, files: &[String], sizes: &Seen) -> Result<BTreeMap<String, String>, Trouble>;
    /// Which of these paths lead to something. Some systems take two names for the same, and
    /// `look` only gives the one that a file has.
    fn are_there(&self, paths: &[String]) -> Result<BTreeSet<String>, Trouble>;
    fn make_folders(&self, folders: &[String]) -> Result<(), Trouble>;
    /// Puts each file beside its place.
    fn send(
        &self,
        made: &Made,
        files: &[Going],
        done: &mut dyn FnMut(usize),
    ) -> Result<(), Trouble>;
    /// Gives the new files their real names, in place of what is there. Nothing stops it.
    fn swap(&self, files: &[Going], done: &mut dyn FnMut(usize)) -> Result<(), Trouble>;
    /// Nothing stops this either.
    fn rename_folder(&self, from: &str, to: &str) -> Result<(), Trouble>;
    fn remove(
        &self,
        files: &[String],
        stop: &Stop,
        done: &mut dyn FnMut(usize),
    ) -> Result<(), Trouble>;
    /// Only those that are empty.
    fn remove_folders(&self, folders: &[String]) -> Result<(), Trouble>;
    /// Whether two times that `look` gave can be the same.
    fn is_same_time(&self, one: &str, other: &str) -> bool {
        one == other
    }
}

/// What is in these folders, but for those that a link leads to, or another name.
fn look(place: &dyn Place, folders: &BTreeSet<String>) -> Result<Seen, Trouble> {
    let all = place.look(folders)?;
    let is_folder = |path: String| all.get(&path).is_some_and(|it| it.kind == Kind::Folder);
    let is_real = |(path, _): &(&String, &There)| above(path).all(is_folder);
    let real = all.iter().filter(is_real);
    Ok(real
        .map(|(path, there)| (path.clone(), there.clone()))
        .collect())
}

fn folders_of<'a>(paths: impl Iterator<Item = &'a String>) -> BTreeSet<String> {
    let top = std::iter::once(String::new());
    paths.flat_map(|path| above(path)).chain(top).collect()
}

pub(super) fn plan(
    place: &dyn Place,
    made: Made,
    last: &List,
    target: String,
) -> Result<Plan, Trouble> {
    let listed = last.files.keys().chain(last.sending.keys());
    let mut seen = look(place, &folders_of(made.files.keys().chain(listed)))?;
    // From here on, all is as if folders with a new case had it already.
    let (mut last, mut renames) = (last.clone(), Vec::new());
    let aliased = loop {
        let found = aliased(place, &made, &seen)?;
        let Some(to) = found.iter().find(|path| !made.files.contains_key(*path)) else {
            break found;
        };
        let from = old_folder(to, &made, &last, &seen)?;
        last.move_folder(&from, to);
        move_paths(&mut seen, &from, to);
        renames.push((from, to.clone()));
    };
    let ours: BTreeSet<&String> = last.files.keys().chain(last.sending.keys()).collect();
    in_the_way(&made, &seen)?;

    let is_file = |path: &str| seen.get(path).filter(|there| there.kind == Kind::File);
    let same_as_listed = |path: &str, there: &There| {
        last.files.get(path).is_some_and(|known| {
            known.size == there.size
                && !known.time.is_empty()
                && place.is_same_time(&known.time, &there.time)
        })
    };
    // Of another size, it can't be ours, however large it is.
    let can_be_ours = |path: &str, size: u64| {
        last.files.get(path).is_some_and(|known| known.size == size)
            || last.sending.get(path).is_some_and(|sent| sent.size == size)
    };
    // All that would be replaced or removed is read first, as a time alone proves little.
    let mut unsure = Vec::new();
    let mut equal = BTreeSet::new();
    let mut unfinished = BTreeMap::new();
    for (path, wanted) in &made.files {
        if let Some(there) = is_file(path) {
            let is_listed = last.files.get(path).map(|known| &known.sha256);
            if is_listed == Some(&wanted.sha256) && same_as_listed(path, there) {
                equal.insert(path.clone());
            } else if there.size == wanted.size || can_be_ours(path, there.size) {
                unsure.push(path.clone());
            }
        }
        if !equal.contains(path)
            && let Some(sent) = last.sending.get(path)
            && sent.is_up
            && sent.sha256 == wanted.sha256
            && is_file(&sent.beside).is_some_and(|there| there.size == wanted.size)
        {
            unfinished.insert(path, &sent.beside);
            unsure.push(sent.beside.clone());
        }
    }
    let gone = ours.iter().filter(|path| !made.files.contains_key(**path));
    let gone: Vec<(&String, &There)> = gone
        .filter_map(|path| is_file(path).map(|there| (*path, there)))
        .collect();
    let fitting = gone
        .iter()
        .filter(|(path, there)| can_be_ours(path, there.size));
    unsure.extend(fitting.map(|(path, _)| (*path).clone()));
    let sums = place.sums(&unsure, &seen)?;

    let is_ours = |path: &str| {
        let Some(sum) = sums.get(path) else {
            return false;
        };
        last.files
            .get(path)
            .is_some_and(|known| known.sha256 == *sum)
            || last
                .sending
                .get(path)
                .is_some_and(|sent| sent.sha256 == *sum)
    };
    let mut plan = Plan {
        problems: made.problems.clone(),
        target,
        ..Plan::default()
    };
    for (path, _) in gone {
        let known = last.files.get(path);
        let is_adopted = known.is_some_and(|known| known.is_adopted);
        if is_ours(path) && !is_adopted {
            plan.removed.push(path.clone());
        } else if known.is_some() {
            plan.by_hand.push(ByHand {
                file: path.clone(),
                is_removal: true,
                is_strange: is_adopted,
                is_adopted,
            });
        }
        // Else it was never swapped in, and something else is there now.
    }
    let removed: BTreeSet<String> = plan.removed.iter().map(|path| same_name(path)).collect();
    let mut by_hand = Vec::new();
    for (path, wanted) in &made.files {
        let is_there = is_file(path).is_some();
        if equal.contains(path) || sums.get(path) == Some(&wanted.sha256) {
            equal.insert(path.clone());
            continue;
        }
        let is_free = if is_there {
            is_ours(path)
        } else {
            // Our own old file with this name in another form goes first.
            !aliased.contains(path) || removed.contains(&same_name(path))
        };
        plan.bytes += wanted.size;
        if !is_free {
            by_hand.push(ByHand {
                file: path.clone(),
                is_removal: false,
                is_strange: !last.files.contains_key(path),
                is_adopted: false,
            });
            continue;
        }
        let up = unfinished.get(path);
        if up.is_some_and(|beside| sums.get(*beside) == Some(&wanted.sha256)) {
            plan.ready.insert(path.clone());
        }
        match is_there {
            true => plan.changed.push(path.clone()),
            false => plan.new.push(path.clone()),
        }
    }
    by_hand.append(&mut plan.by_hand);
    plan.by_hand = by_hand;
    plan.same = equal.len();
    let journal = last.sending.iter();
    let left = journal.filter(|(path, _)| !plan.ready.contains(*path));
    let left = left.map(|(_, sent)| sent.beside.clone());
    plan.leftovers = left.filter(|path| is_file(path).is_some()).collect();
    let known: BTreeSet<&String> = last.sending.values().map(|sent| &sent.beside).collect();
    let strange = seen.keys().filter(|path| !known.contains(path));
    let strange = strange.filter(|path| is_unfinished(path.rsplit('/').next().unwrap_or(path)));
    let strange: Vec<String> = strange.cloned().collect();
    if !strange.is_empty() {
        plan.problems.push(format!(
            "There are unfinished files that this app doesn't know, perhaps from another computer. They \
             stay there. If nobody else is publishing, you can remove them yourself: {}",
            some_of(&strange)
        ));
    }
    for (from, to) in &renames {
        plan.problems
            .push(format!("The folder {from} there becomes {to}."));
    }
    plan.renames = renames;
    plan.aliased = aliased;
    plan.seen = seen;
    plan.sums = sums;
    plan.equal = equal;
    plan.made = made;
    plan.id = plan.sum();
    Ok(plan)
}

/// The new files whose names already lead to a file, which has another name: some systems
/// don't tell `A` from `a`, or two forms of `é`. Also the folders for them.
fn aliased(place: &dyn Place, made: &Made, seen: &Seen) -> Result<BTreeSet<String>, Trouble> {
    let mut ask = BTreeSet::new();
    for path in made.files.keys().filter(|path| !seen.contains_key(*path)) {
        // Below a folder that isn't there, there is nothing.
        let missing = above(path).find(|folder| !seen.contains_key(folder));
        ask.insert(missing.unwrap_or(path.clone()));
    }
    let ask: Vec<String> = ask.into_iter().collect();
    if ask.is_empty() {
        return Ok(BTreeSet::new());
    }
    place.are_there(&ask)
}

/// The folder that has to become `to`, which the system takes for the same. Stops if there is
/// anything in it that isn't ours, as a new name could break that.
fn old_folder(to: &str, made: &Made, last: &List, seen: &Seen) -> Result<String, Trouble> {
    let is_same =
        |path: &&String| same_name(path) == same_name(to) && seen[*path].kind == Kind::Folder;
    let from = seen.keys().find(is_same);
    let below = |path: &str, folder: &str| {
        let rest = path.strip_prefix(folder);
        rest.is_some_and(|rest| rest.starts_with('/'))
    };
    let is_ours = |path: &str| match seen[path].kind {
        Kind::File => {
            let known = last.files.get(path);
            known.is_some_and(|known| !known.is_adopted && known.size == seen[path].size)
                || last.sending.values().any(|sent| sent.beside == path)
        }
        Kind::Folder => last.files.keys().any(|file| below(file, path)),
        Kind::Other => false,
    };
    if let Some(from) = from
        && !made.files.keys().any(|path| below(path, from))
        && last.files.keys().any(|path| below(path, from))
        && seen
            .keys()
            .filter(|path| below(path, from))
            .all(|path| is_ours(path))
    {
        return Ok(from.clone());
    }
    let other = from.map_or("another name", |name| name);
    Err(Trouble::new(
        "in_the_way",
        format!("The site needs the folder {to}, but there it is the same as {other}."),
        format!(
            "Rename that folder there to {to} yourself, by way of a third name if need be. Or give the \
             one in your site its old name again."
        ),
    ))
}

/// Stops if something is where a folder or file has to be, and isn't one.
fn in_the_way(made: &Made, seen: &Seen) -> Result<(), Trouble> {
    let kind = |path: &str| seen.get(path).map(|there| there.kind);
    let folders = made.folders();
    let folder = folders
        .iter()
        .find(|path| kind(path).is_some_and(|kind| kind != Kind::Folder));
    let file = || {
        made.files
            .keys()
            .find(|path| kind(path).is_some_and(|kind| kind != Kind::File))
    };
    let (path, is) = match (folder, file()) {
        (Some(path), _) => (
            path.clone(),
            "is there, but the site needs a folder with this name",
        ),
        (_, Some(path)) => (path.clone(), "is there, but it isn't a plain file"),
        _ => return Ok(()),
    };
    Err(Trouble::new(
        "in_the_way",
        format!("{path} {is}."),
        "The app didn't touch it. Move or remove it there yourself, or choose another folder.",
    ))
}

impl Plan {
    fn sum(&self) -> String {
        let mut hash = Sha256::new();
        hash.update(self.to_json().to_string());
        hash.update(&self.target);
        hash.update(format!("{:?}{:?}", self.made.files, self.seen));
        hex(hash.finalize())[..32].to_owned()
    }
}

/// Pages come last, so that what they need is there before them.
fn rank(path: &str) -> u8 {
    let path = path.to_lowercase();
    let ends = |all: &[&str]| all.iter().any(|end| path.ends_with(end));
    match () {
        _ if ends(&[".html", ".md", ".xml", ".json"]) => 2,
        _ if ends(&[".twig", ".yml", ".yaml"]) => 1,
        _ => 0,
    }
}

/// How many files go before the list is written.
const AT_ONCE: usize = 200;

pub(super) fn go(
    place: &dyn Place,
    plan: &Plan,
    list: &mut List,
    hand: Hand,
    stop: &Stop,
    step: &mut dyn FnMut(&Progress),
) -> Result<Done, Trouble> {
    if !plan.by_hand.is_empty() && hand == Hand::Stop {
        let names = |is_adopted| {
            let files = plan
                .by_hand
                .iter()
                .filter(|file| file.is_adopted == is_adopted);
            some_of(&files.map(|file| file.file.clone()).collect::<Vec<_>>())
        };
        let (changed, adopted) = (names(false), names(true));
        let mut text = "Nothing was sent.".to_owned();
        if !changed.is_empty() {
            text += &format!(
                " This isn't as the app left it: {changed}. Somebody changed it by hand, or published \
                 from another computer."
            );
        }
        if !adopted.is_empty() {
            text +=
                &format!(" Your site no longer has this, but {adopted} was there before the app.");
        }
        return Err(Trouble::new(
            BY_HAND,
            text,
            "Look at these files there. Then either replace them, or keep them as they are.",
        ));
    }
    let mut send: Vec<String> = plan.new.iter().chain(&plan.changed).cloned().collect();
    let mut remove = plan.removed.clone();
    if hand == Hand::Replace {
        for file in &plan.by_hand {
            match file.is_removal {
                true => remove.push(file.file.clone()),
                false => send.push(file.file.clone()),
            }
        }
    }
    send.sort_by(|a, b| (rank(a), a).cmp(&(rank(b), b)));
    send.dedup();
    remove.sort();
    let sent: BTreeSet<&String> = send.iter().collect();

    for (from, to) in &plan.renames {
        // Some systems do nothing if only the case is new, so it goes by way of a third name.
        // The list always has the present one, and a broken run then sends these files anew.
        let between = beside(to);
        for (from, to) in [(from, &between), (&between, to)] {
            place.rename_folder(from, to)?;
            list.move_folder(from, to);
            list.save()?;
        }
    }

    // Only where something is going to change.
    let ready: Vec<Going> = send
        .iter()
        .filter(|path| plan.ready.contains(*path))
        .filter_map(|path| {
            let beside = list.sending.get(path)?.beside.clone();
            let path = path.clone();
            Some(Going { path, beside })
        })
        .collect();
    let touched = || {
        let ready = ready.iter().map(|going| &going.beside);
        send.iter()
            .chain(&remove)
            .chain(&plan.leftovers)
            .chain(ready)
    };
    let now = look(place, &folders_of(touched()))?;
    let folders = folders_of(touched());
    if let Some(path) = different(&now, &plan.seen, touched().chain(&folders)) {
        return Err(old_plan(&format!("{path} has changed there just now.")));
    }

    // What is gone isn't the app's any more.
    list.files.retain(|path, _| plan.seen.contains_key(path));
    if hand == Hand::Keep {
        // It never was, so it isn't asked about again.
        for file in plan.by_hand.iter().filter(|file| file.is_adopted) {
            list.files.remove(&file.file);
        }
    }
    for path in &plan.equal {
        let (Some(there), Some(wanted)) = (plan.seen.get(path), plan.made.files.get(path)) else {
            continue;
        };
        let was_sent = list.sending.remove(path);
        let is_adopted = match list.files.get(path) {
            Some(known) => known.is_adopted,
            None => was_sent.is_none_or(|sent| sent.sha256 != wanted.sha256),
        };
        let file = Published {
            sha256: wanted.sha256.clone(),
            size: wanted.size,
            time: there.time.clone(),
            is_adopted,
        };
        list.files.insert(path.clone(), file);
    }
    for path in plan.changed.iter().chain(&plan.removed) {
        if let (Some(there), Some(sum)) = (plan.seen.get(path), plan.sums.get(path)) {
            let file = Published {
                sha256: sum.clone(),
                size: there.size,
                time: there.time.clone(),
                is_adopted: list.files.get(path).is_some_and(|known| known.is_adopted),
            };
            list.files.insert(path.clone(), file);
        }
    }
    let of = send.len() * 2 + remove.len();
    let mut tell = |name: &'static str, before: usize, files: &[String], done: usize| {
        step(&Progress {
            step: name,
            done: before + done,
            of,
            file: files.get(done).cloned().unwrap_or_default(),
        });
    };

    // From here on, a broken run leaves files. So the list says first what may be there.
    if !plan.leftovers.is_empty() {
        place.remove(&plan.leftovers, stop, &mut |_| {})?;
    }
    let up = send.iter().filter(|path| !plan.ready.contains(*path));
    let up: Vec<String> = up.cloned().collect();
    for path in &up {
        let wanted = &plan.made.files[path];
        let sending = Sending {
            sha256: wanted.sha256.clone(),
            size: wanted.size,
            is_up: false,
            beside: beside(path),
        };
        list.sending.insert(path.clone(), sending);
    }
    let going = |path: &String| Going {
        path: path.clone(),
        beside: list.sending[path].beside.clone(),
    };
    let up_going: Vec<Going> = up.iter().map(going).collect();
    let all_going: Vec<Going> = send.iter().map(going).collect();
    let is_missing = |path: &String| !path.is_empty() && !now.contains_key(path);
    let send_folders: BTreeSet<String> = send.iter().flat_map(|path| above(path)).collect();
    let missing: Vec<String> = send_folders.into_iter().filter(is_missing).collect();
    // Before they are made, as a run can stop between two of them.
    list.folders.extend(missing.iter().cloned());
    list.save()?;
    if !missing.is_empty() {
        place.make_folders(&missing)?;
    }

    tell("sending", ready.len(), &up, 0);
    for (at, files) in up_going.chunks(AT_ONCE).enumerate() {
        let before = at * AT_ONCE;
        let result = place.send(&plan.made, files, &mut |done| {
            if let Some(sending) = done
                .checked_sub(1)
                .and_then(|at| list.sending.get_mut(&files[at].path))
            {
                sending.is_up = true;
            }
            tell("sending", ready.len(), &up, before + done);
        });
        list.save()?;
        result?;
    }

    // Sending can take long, and somebody may have written there meanwhile.
    if !send.is_empty() {
        let now = look(place, &folders_of(touched()))?;
        let ready = ready.iter().map(|going| &going.beside);
        let mut changed = different(&now, &plan.seen, send.iter().chain(&remove).chain(ready));
        if changed.is_none() {
            changed = changed_inside(place, plan, &now, send.iter().chain(&remove))?;
        }
        if let Some(path) = changed {
            return Err(old_plan(&format!("{path} has changed there just now.")));
        }
        let is_whole = |going: &&Going| {
            let there = now.get(&going.beside);
            there.is_some_and(|there| there.size == plan.made.size(&going.path))
        };
        if let Some(going) = all_going.iter().find(|going| !is_whole(going)) {
            let path = &going.path;
            return Err(old_plan(&format!("{path} didn't arrive in full.")));
        }
        stop.check()?;
    }

    // Where two names can be one file, removing the old one later would remove the new one.
    let is_first = !plan.aliased.is_empty();
    let (mut first, later) = match is_first {
        true => (remove.clone(), Vec::new()),
        false => (Vec::new(), remove.clone()),
    };
    let replaced = plan.by_hand.iter().map(|file| &file.file);
    let gone: BTreeSet<String> = remove.iter().map(|path| same_name(path)).collect();
    let replaced = replaced.filter(|path| {
        sent.contains(*path) && plan.aliased.contains(*path) && !gone.contains(&same_name(path))
    });
    first.extend(replaced.cloned());
    let take_away =
        |files: &[String], stop: &Stop, list: &mut List, tell: &mut dyn FnMut(usize)| {
            let result = place.remove(files, stop, &mut |done| {
                if let Some(path) = done.checked_sub(1).map(|at| &files[at]) {
                    list.files.remove(path);
                    if !sent.contains(path) {
                        list.sending.remove(path);
                    }
                }
                tell(done);
            });
            list.save()?;
            result
        };
    if !first.is_empty() {
        // From here to the end of the swap, nothing stops it.
        take_away(&first, &Stop::default(), list, &mut |_| {})?;
    }
    let mut result = Ok(());
    if !send.is_empty() {
        tell("swapping", send.len(), &send, 0);
        result = place.swap(&all_going, &mut |done| {
            if let Some(path) = done.checked_sub(1).map(|at| &send[at]) {
                let wanted = &plan.made.files[path];
                let file = Published {
                    sha256: wanted.sha256.clone(),
                    size: wanted.size,
                    time: String::new(),
                    is_adopted: list.files.get(path).is_some_and(|known| known.is_adopted),
                };
                list.files.insert(path.clone(), file);
                list.sending.remove(path);
            }
            tell("swapping", send.len(), &send, done);
        });
    }
    list.save()?;
    result?;
    if !later.is_empty() {
        let before = send.len() * 2;
        let mut finish = || {
            let now = look(place, &folders_of(later.iter()))?;
            let mut changed = different(&now, &plan.seen, later.iter());
            if changed.is_none() {
                changed = changed_inside(place, plan, &now, later.iter())?;
            }
            if let Some(path) = changed {
                return Err(old_plan(&format!("{path} has changed there just now.")));
            }
            tell("removing", before, &later, 0);
            take_away(&later, stop, list, &mut |done| {
                tell("removing", before, &later, done);
            })
        };
        finish().map_err(|trouble| match send.is_empty() {
            true => trouble,
            false => Trouble {
                text: format!(
                    "The new files are online, but not all old ones are gone. {}",
                    trouble.text
                ),
                ..trouble
            },
        })?;
    }
    let needed: BTreeSet<String> = list.files.keys().flat_map(|path| above(path)).collect();
    let empty: Vec<String> = list
        .folders
        .iter()
        .rev()
        .filter(|path| !needed.contains(*path))
        .cloned()
        .collect();
    if !empty.is_empty() {
        place.remove_folders(&empty)?;
        list.folders.retain(|path| needed.contains(path));
    }
    list.sending.clear();

    // All is online already. Without the times, the next plan only takes longer.
    let folders = send
        .iter()
        .map(|path| folder_of(path).to_owned())
        .chain([String::new()]);
    if !send.is_empty()
        && let Ok(seen) = place.look(&folders.collect())
    {
        for path in &send {
            if let (Some(file), Some(there)) = (list.files.get_mut(path), seen.get(path))
                && file.size == there.size
            {
                file.time = there.time.clone();
            }
        }
    }
    list.finish(&plan.sources)?;
    let kept = if hand == Hand::Keep {
        plan.by_hand.len()
    } else {
        0
    };
    Ok(Done {
        sent: send.len(),
        removed: remove.len(),
        kept,
        text: match (send.len(), remove.len()) {
            (0, 0) => "There was nothing to do. All is as it should be.".into(),
            (sent, removed) => format!("Published. Files sent: {sent}, removed: {removed}."),
        },
    })
}

/// The first path that isn't as it was.
fn different<'a>(
    now: &Seen,
    was: &Seen,
    paths: impl Iterator<Item = &'a String>,
) -> Option<&'a String> {
    let is_folder = |there: &There| there.kind == Kind::Folder;
    let mut paths = paths;
    paths.find(|path| {
        let (was, now) = (was.get(*path), now.get(*path));
        // The time of a folder changes with what is in it.
        was != now && !(was.is_some_and(is_folder) && now.is_some_and(is_folder))
    })
}

/// The same for what is in the files, as a server may only tell the minute.
fn changed_inside<'a>(
    place: &dyn Place,
    plan: &Plan,
    now: &Seen,
    paths: impl Iterator<Item = &'a String>,
) -> Result<Option<&'a String>, Trouble> {
    let paths: Vec<&String> = paths.filter(|path| plan.sums.contains_key(*path)).collect();
    let names: Vec<String> = paths.iter().map(|path| (*path).clone()).collect();
    let sums = place.sums(&names, now)?;
    let mut paths = paths.into_iter();
    Ok(paths.find(|path| sums.get(*path) != plan.sums.get(*path)))
}
