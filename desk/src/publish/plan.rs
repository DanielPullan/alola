//! What has to be done to a folder, here or on a server, and doing it. How files get
//! there is up to a `Place`.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::list::{List, Published, Sending};
use super::{
    BY_HAND, Done, Hand, Progress, Sources, Trouble, hex, old_plan, pour, some_of, sum_of,
};

/// What a file is called until all of it is there.
pub(super) const NEW: &str = ".alola-new";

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
    }

    pub fn to_json(&self) -> Value {
        let by_hand = self.by_hand.iter().map(|file| {
            json!({
                "file": file.file,
                "would": if file.is_removal { "remove" } else { "replace" },
                "strange": file.is_strange,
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
    pub(super) fn files(folder: &Path) -> Result<Made, Trouble> {
        let is_private = |path: &str| {
            let (top, _) = path.split_once('/').unwrap_or(("", path));
            let ends = |all: &[&str]| all.iter().any(|end| path.to_lowercase().ends_with(end));
            // `alola build` leaves them out. This is for the day when something is wrong.
            path.split('/').any(|name| name == ".git")
                || top == "content" && ends(&[".md"])
                || top == "config" && ends(&[".yml", ".yaml"])
                || top == "themes" && ends(&[".twig"])
        };
        let made = Made::read(folder, &|_, _| true)?;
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
    pub(super) fn site(folder: &Path) -> Result<Made, Trouble> {
        let is_wanted = |path: &str, name: &str| {
            // Pico and its plugins are PHP, which Alola doesn't run.
            let is_picos = ["vendor", "node_modules", "auth.json"].contains(&path);
            let is_litter = ["desktop.ini", "thumbs.db"].contains(&&*name.to_lowercase());
            !is_picos && !is_litter && (!name.starts_with('.') || name == ".htaccess")
        };
        let mut made = Made::read(folder, &is_wanted)?;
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
                "Drafts go to the server too, as the site itself is sent. Visitors can't open them: {}",
                some_of(&drafts)
            ));
        }
        Ok(made)
    }

    fn read(folder: &Path, is_wanted: &dyn Fn(&str, &str) -> bool) -> Result<Made, Trouble> {
        let mut made = Made {
            folder: folder.to_owned(),
            ..Made::default()
        };
        let mut left = Vec::new();
        let mut folders = vec![String::new()];
        while let Some(above) = folders.pop() {
            let place = made.folder.join(&above);
            let trouble = |e| Trouble::of_file(&format!("read {}", place.display()), &e);
            for entry in fs::read_dir(&place).map_err(trouble)? {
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
                if !is_wanted(&path, name) {
                    continue;
                }
                if let Some(why) = why_unfit(&path) {
                    left.push((path, why));
                } else if kind.is_symlink() {
                    left.push((path, "it is a link to somewhere else"));
                } else if kind.is_dir() {
                    folders.push(path + "/");
                } else if is_key(&entry.path(), name).map_err(trouble)? {
                    left.push((path, "it looks like a private key"));
                } else {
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
    } else if path.ends_with(NEW) {
        Some("its name has the ending that the app uses while it sends files")
    } else if path.len() > LONGEST {
        Some("its path is too long")
    } else if path.split('/').any(|n| ["", ".", ".."].contains(&n)) {
        Some("this isn't the name of a file")
    } else {
        None
    }
}

/// Whether a file is a key that nobody else may have.
pub(super) fn is_key(path: &Path, name: &str) -> std::io::Result<bool> {
    let name = name.to_lowercase();
    let known = ["id_rsa", "id_dsa", "id_ecdsa", "id_ed25519"];
    if known.contains(&&*name) || [".ppk", ".p12", ".pfx"].iter().any(|e| name.ends_with(e)) {
        return Ok(true);
    }
    let mut start = Vec::new();
    File::open(path)?.take(200).read_to_end(&mut start)?;
    let start = String::from_utf8_lossy(&start);
    let first = start.trim_start().lines().next().unwrap_or("");
    Ok(first.starts_with("-----BEGIN") && first.contains("PRIVATE KEY"))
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

pub(super) type Seen = BTreeMap<String, There>;

/// A folder that a site goes to. Paths have `/`, and are below it. What takes files
/// says after each one how many are done, also when it then fails.
pub(super) trait Place {
    /// What is in these folders, of which `""` is the place itself and has to be there. Of
    /// one that isn't there, nothing is said.
    fn look(&self, folders: &BTreeSet<String>) -> Result<Seen, Trouble>;
    fn sums(&self, files: &[String]) -> Result<BTreeMap<String, String>, Trouble>;
    fn make_folders(&self, folders: &[String]) -> Result<(), Trouble>;
    /// Puts each file beside its place, with `NEW` at the end.
    fn send(
        &self,
        made: &Made,
        files: &[String],
        done: &mut dyn FnMut(usize),
    ) -> Result<(), Trouble>;
    /// Gives the new files their real names, in place of what is there.
    fn swap(&self, files: &[String], done: &mut dyn FnMut(usize)) -> Result<(), Trouble>;
    fn remove(&self, files: &[String], done: &mut dyn FnMut(usize)) -> Result<(), Trouble>;
    /// Only those that are empty.
    fn remove_folders(&self, folders: &[String]) -> Result<(), Trouble>;
    /// Whether two times that `look` gave can be the same.
    fn is_same_time(&self, one: &str, other: &str) -> bool {
        one == other
    }
}

pub(super) fn plan(
    place: &dyn Place,
    made: Made,
    last: &List,
    target: String,
) -> Result<Plan, Trouble> {
    let ours: BTreeSet<&String> = last.files.keys().chain(last.sending.keys()).collect();
    let mut folders = made.folders();
    folders.extend(ours.iter().flat_map(|path| above(path)));
    folders.insert(String::new());
    let seen = place.look(&folders)?;
    in_the_way(&made, &seen)?;

    let same_as_listed = |path: &str, there: &There| {
        last.files.get(path).is_some_and(|known| {
            known.size == there.size
                && !known.time.is_empty()
                && place.is_same_time(&known.time, &there.time)
        })
    };
    let is_file = |path: &str| seen.get(path).filter(|there| there.kind == Kind::File);
    // All that would be replaced or removed is read first, as a time alone proves little.
    let mut unsure = Vec::new();
    for (path, wanted) in &made.files {
        if let Some(there) = is_file(path) {
            let is_listed = last.files.get(path).map(|known| &known.sha256);
            if is_listed != Some(&wanted.sha256) || !same_as_listed(path, there) {
                unsure.push(path.clone());
            }
        }
    }
    let gone = ours.iter().filter(|path| !made.files.contains_key(**path));
    let gone: Vec<String> = gone
        .filter(|path| is_file(path).is_some())
        .map(|p| (*p).clone())
        .collect();
    unsure.extend(gone.iter().cloned());
    let sums = place.sums(&unsure)?;

    let is_ours = |path: &str, sum: &str| {
        last.files
            .get(path)
            .is_some_and(|known| known.sha256 == sum)
            || last
                .sending
                .get(path)
                .is_some_and(|known| known.sha256 == sum)
    };
    let mut plan = Plan {
        problems: made.problems.clone(),
        target,
        ..Plan::default()
    };
    // Names that some systems take for the same.
    let mut folded: BTreeMap<String, Vec<&String>> = BTreeMap::new();
    for path in seen.keys() {
        folded.entry(path.to_lowercase()).or_default().push(path);
    }
    for (path, wanted) in &made.files {
        let beside = format!("{path}{NEW}");
        let strange = |file: &str| ByHand {
            file: file.to_owned(),
            is_removal: false,
            is_strange: true,
        };
        match (is_file(path), sums.get(path)) {
            (Some(_), None) => {
                plan.same += 1;
                continue;
            }
            (Some(_), Some(sum)) if *sum == wanted.sha256 => {
                plan.same += 1;
                continue;
            }
            (Some(_), Some(sum)) if is_ours(path, sum) => plan.changed.push(path.clone()),
            (Some(_), Some(_)) => {
                plan.by_hand.push(ByHand {
                    is_strange: !last.files.contains_key(path),
                    ..strange(path)
                });
            }
            (None, _) => {
                let others = folded.get(&path.to_lowercase()).into_iter().flatten();
                let mut others = others
                    .filter(|other| !ours.contains(**other) && !made.files.contains_key(**other));
                match others.next() {
                    Some(other) => plan.by_hand.push(strange(other)),
                    None => plan.new.push(path.clone()),
                }
            }
        }
        plan.bytes += wanted.size;
        if let Some(there) = is_file(&beside) {
            match last.sending.get(path) {
                None => {
                    // The app didn't put it there, so it could be anything.
                    plan.new.retain(|new| new != path);
                    plan.changed.retain(|changed| changed != path);
                    plan.by_hand.push(strange(&beside));
                }
                Some(sent) => {
                    let is_whole = sent.is_up && there.size == wanted.size;
                    let is_asked = plan.by_hand.last().is_some_and(|file| file.file == *path);
                    if is_whole && sent.sha256 == wanted.sha256 && !is_asked {
                        plan.ready.insert(path.clone());
                    }
                }
            }
        }
    }
    for path in gone {
        match sums.get(&path) {
            Some(sum) if is_ours(&path, sum) => plan.removed.push(path),
            _ if last.files.contains_key(&path) => plan.by_hand.push(ByHand {
                file: path,
                is_removal: true,
                is_strange: false,
            }),
            // It was never swapped in, and something else is there now.
            _ => {}
        }
    }
    let sent: BTreeSet<&String> = plan.new.iter().chain(&plan.changed).collect();
    let left = last.sending.keys().filter(|path| !sent.contains(path));
    let left = left.map(|path| format!("{path}{NEW}"));
    plan.leftovers = left.filter(|path| is_file(path).is_some()).collect();
    plan.seen = seen;
    plan.sums = sums;
    plan.made = made;
    plan.id = plan.sum();
    Ok(plan)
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
    let beside = || {
        let names = made.files.keys().map(|path| format!("{path}{NEW}"));
        names
            .into_iter()
            .find(|path| kind(path).is_some_and(|kind| kind != Kind::File))
    };
    let (path, is) = match (folder, file()) {
        (Some(path), _) => (
            path.clone(),
            "is there, but the site needs a folder with this name",
        ),
        (_, Some(path)) => (path.clone(), "is there, but it isn't a plain file"),
        _ => match beside() {
            Some(path) => (path, "is there, but it isn't a plain file"),
            None => return Ok(()),
        },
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

    /// The path in the site that this file is in the way of.
    fn stands_for(&self, file: &str) -> Option<String> {
        if self.made.files.contains_key(file) {
            return Some(file.to_owned());
        }
        if let Some(path) = file.strip_suffix(NEW) {
            return Some(path.to_owned());
        }
        let folded = file.to_lowercase();
        let mut files = self.made.files.keys();
        files.find(|path| path.to_lowercase() == folded).cloned()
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
    step: &mut dyn FnMut(&Progress),
) -> Result<Done, Trouble> {
    if !plan.by_hand.is_empty() && hand == Hand::Stop {
        let names: Vec<String> = plan.by_hand.iter().map(|file| file.file.clone()).collect();
        return Err(Trouble::new(
            BY_HAND,
            format!(
                "Nothing was sent, as somebody else changed or made {}.",
                some_of(&names)
            ),
            "Look at these files there. Then either replace them, or keep them as they are.",
        ));
    }
    let mut send: Vec<String> = plan.new.iter().chain(&plan.changed).cloned().collect();
    let mut remove = plan.removed.clone();
    if hand == Hand::Replace {
        for file in &plan.by_hand {
            match file.is_removal {
                true => remove.push(file.file.clone()),
                false => send.extend(plan.stands_for(&file.file)),
            }
        }
    }
    send.sort_by(|a, b| (rank(a), a).cmp(&(rank(b), b)));
    send.dedup();
    let sent: BTreeSet<&String> = send.iter().collect();
    let asked: BTreeSet<&String> = plan.by_hand.iter().map(|file| &file.file).collect();

    // Only where something is going to change.
    let touched = send.iter().chain(&remove).chain(&plan.leftovers);
    let mut folders: BTreeSet<String> = touched.clone().flat_map(|path| above(path)).collect();
    folders.insert(String::new());
    let now = place.look(&folders)?;
    let beside: Vec<String> = send.iter().map(|path| format!("{path}{NEW}")).collect();
    for path in touched.chain(&beside).chain(&folders) {
        let is_folder = |there: &There| there.kind == Kind::Folder;
        let (was, is) = (plan.seen.get(path), now.get(path));
        // The time of a folder changes with what is in it.
        if was != is && !(was.is_some_and(is_folder) && is.is_some_and(is_folder)) {
            return Err(old_plan(&format!("{path} has changed there just now.")));
        }
    }

    // What is there already is the app's from now on, and what is gone isn't any more.
    list.files.retain(|path, _| plan.seen.contains_key(path));
    for (path, wanted) in &plan.made.files {
        if let Some(there) = plan.seen.get(path)
            && !asked.contains(path)
            && !sent.contains(path)
        {
            let file = Published {
                sha256: wanted.sha256.clone(),
                size: wanted.size,
                time: there.time.clone(),
            };
            list.files.insert(path.clone(), file);
            list.sending.remove(path);
        }
    }
    for path in plan.changed.iter().chain(&plan.removed) {
        if let (Some(there), Some(sum)) = (plan.seen.get(path), plan.sums.get(path)) {
            let file = Published {
                sha256: sum.clone(),
                size: there.size,
                time: there.time.clone(),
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
    let (ready, up): (Vec<_>, Vec<_>) = send
        .iter()
        .cloned()
        .partition(|path| plan.ready.contains(path));
    for path in &up {
        let wanted = &plan.made.files[path];
        let sending = Sending {
            sha256: wanted.sha256.clone(),
            size: wanted.size,
            is_up: false,
        };
        list.sending.insert(path.clone(), sending);
    }
    list.save()?;
    if !plan.leftovers.is_empty() {
        place.remove(&plan.leftovers, &mut |_| {})?;
    }
    let is_missing = |path: &String| !path.is_empty() && !now.contains_key(path);
    let send_folders: BTreeSet<String> = send.iter().flat_map(|path| above(path)).collect();
    let missing: Vec<String> = send_folders.into_iter().filter(is_missing).collect();
    if !missing.is_empty() {
        place.make_folders(&missing)?;
        list.folders.extend(missing);
        list.save()?;
    }

    tell("sending", ready.len(), &up, 0);
    for (at, files) in up.chunks(AT_ONCE).enumerate() {
        let before = at * AT_ONCE;
        let result = place.send(&plan.made, files, &mut |done| {
            if let Some(sending) = done
                .checked_sub(1)
                .and_then(|at| list.sending.get_mut(&files[at]))
            {
                sending.is_up = true;
            }
            tell("sending", ready.len(), &up, before + done);
        });
        list.save()?;
        result?;
    }

    // Where `A.png` is `a.png`, removing the old one later would remove the new one.
    let folded: BTreeSet<String> = send.iter().map(|path| path.to_lowercase()).collect();
    let (first, later): (Vec<String>, Vec<String>) = remove
        .iter()
        .cloned()
        .partition(|path| !path.is_ascii() || folded.contains(&path.to_lowercase()));
    let take_away =
        |files: &[String], before: usize, list: &mut List, tell: &mut dyn FnMut(usize)| {
            let result = place.remove(files, &mut |done| {
                if let Some(path) = done.checked_sub(1).map(|at| &files[at]) {
                    list.files.remove(path);
                    list.sending.remove(path);
                }
                tell(before + done);
            });
            list.save()?;
            result
        };
    if !first.is_empty() {
        take_away(&first, 0, list, &mut |_| {})?;
    }
    let mut result = Ok(());
    if !send.is_empty() {
        tell("swapping", send.len(), &send, 0);
        result = place.swap(&send, &mut |done| {
            if let Some(path) = done.checked_sub(1).map(|at| &send[at]) {
                let wanted = &plan.made.files[path];
                let file = Published {
                    sha256: wanted.sha256.clone(),
                    size: wanted.size,
                    time: String::new(),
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
        let before = send.len() * 2 + first.len();
        tell("removing", before, &later, 0);
        take_away(&later, before, list, &mut |done| {
            tell("removing", before, &later, done - before);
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
