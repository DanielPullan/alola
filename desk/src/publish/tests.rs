//! What all ways have in common, with a folder as the target. The others are below.

mod git;
#[cfg(unix)]
mod sftp;

use std::fs;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::path::{Path, PathBuf};

use serde_json::json;
use tempfile::TempDir;

use super::*;

/// A finished site, a target, and the app's folder.
struct Case {
    dir: TempDir,
}

fn quiet(_: &Progress) {}

fn write(place: &Path, text: &str) {
    fs::create_dir_all(place.parent().unwrap()).unwrap();
    fs::write(place, text).unwrap();
}

/// All files below a folder, with their texts.
fn all(folder: &Path) -> BTreeMap<String, String> {
    let mut found = BTreeMap::new();
    let mut folders = vec![folder.to_owned()];
    while let Some(above) = folders.pop() {
        for entry in fs::read_dir(above).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
                continue;
            }
            let name = path.strip_prefix(folder).unwrap().to_str().unwrap();
            let text = String::from_utf8_lossy(&fs::read(&path).unwrap()).into_owned();
            found.insert(name.replace('\\', "/"), text);
        }
    }
    found
}

fn texts(files: &[(&str, &str)]) -> BTreeMap<String, String> {
    let text = |(name, text): &(&str, &str)| ((*name).to_owned(), (*text).to_owned());
    files.iter().map(text).collect()
}

impl Case {
    fn new() -> Case {
        let case = Case {
            dir: tempfile::tempdir().unwrap(),
        };
        for name in ["site", "built", "target"] {
            fs::create_dir(case.at(name)).unwrap();
        }
        case
    }

    fn at(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    /// Makes the finished site anew with just these.
    fn build(&self, files: &[(&str, &str)]) {
        fs::remove_dir_all(self.at("built")).unwrap();
        fs::create_dir(self.at("built")).unwrap();
        for (name, text) in files {
            write(&self.at("built").join(name), text);
        }
    }

    fn folder(&self) -> Publisher {
        let way = Way::Folder {
            folder: self.at("target"),
        };
        Publisher::new(way, &self.at("site"), &self.at("own")).unwrap()
    }

    fn plan(&self, publisher: &Publisher) -> Plan {
        publisher.plan(Some(&self.at("built"))).unwrap()
    }

    fn go(&self, publisher: &Publisher) -> Done {
        let plan = self.plan(publisher);
        publisher.go(&plan, Hand::Stop, &mut quiet).unwrap()
    }

    fn there(&self) -> BTreeMap<String, String> {
        all(&self.at("target"))
    }
}

/// What the tests below need, for each way.
fn publishes_changes_and_removes(case: &Case, publisher: &Publisher) {
    write(&case.at("target/theirs.txt"), "theirs");
    write(&case.at("target/blog/theirs.txt"), "theirs");
    let first = [
        ("index.html", "one"),
        ("blog/a/index.html", "a"),
        ("blog/b.html", "b"),
        ("assets/c.css", "c"),
    ];
    case.build(&first);
    let plan = case.plan(publisher);
    assert_eq!(plan.new.len(), 4);
    assert_eq!((plan.bytes, plan.same), (6, 0));
    assert!(plan.changed.is_empty() && plan.removed.is_empty() && plan.by_hand.is_empty());
    let mut heard = Vec::new();
    let done = publisher.go(&plan, Hand::Stop, &mut |step| heard.push(step.clone()));
    let done = done.unwrap();
    assert_eq!((done.sent, done.removed, done.kept), (4, 0, 0));
    assert!(
        heard.windows(2).all(|two| two[0].done <= two[1].done),
        "{heard:?}"
    );
    let last = heard.last().unwrap();
    assert_eq!((last.done, last.of), (8, 8));
    let theirs = [("theirs.txt", "theirs"), ("blog/theirs.txt", "theirs")];
    assert_eq!(case.there(), texts(&[&first[..], &theirs].concat()));
    assert!(
        publisher
            .last()
            .files
            .values()
            .all(|file| !file.time.is_empty())
    );

    let plan = case.plan(publisher);
    assert!(plan.is_empty(), "{plan:?}");
    assert_eq!(plan.same, 4);

    let second = [("index.html", "two"), ("blog/b.html", "b"), ("d.txt", "")];
    case.build(&second);
    let mut plan = case.plan(publisher);
    assert_eq!(plan.new, ["d.txt"]);
    assert_eq!(plan.changed, ["index.html"]);
    assert_eq!(plan.removed, ["assets/c.css", "blog/a/index.html"]);
    plan.sources = BTreeMap::from([("index.md".into(), "123".into())]);
    let done = publisher.go(&plan, Hand::Stop, &mut quiet).unwrap();
    assert_eq!((done.sent, done.removed), (2, 2));
    assert_eq!(case.there(), texts(&[&second[..], &theirs].concat()));
    assert!(!case.at("target/blog/a").exists() && !case.at("target/assets").exists());
    assert_eq!(publisher.last().sources, plan.sources);
    assert!(publisher.last().when.is_some());
    assert!(case.plan(publisher).is_empty());
}

fn a_change_by_hand_stops_all(case: &Case, publisher: &Publisher) {
    case.build(&[
        ("a.html", "a"),
        ("b.html", "b"),
        ("c.html", "c"),
        ("d.html", "d"),
    ]);
    case.go(publisher);
    // As long as before, and in the same minute.
    write(&case.at("target/a.html"), "A");
    write(&case.at("target/b.html"), "B");
    write(&case.at("target/new.html"), "theirs");
    let now = [
        ("a.html", "a2"),
        ("c.html", "c2"),
        ("d.html", "d"),
        ("new.html", "ours"),
    ];
    case.build(&now);
    let before = case.there();
    let plan = case.plan(publisher);
    assert_eq!(plan.changed, ["c.html"]);
    assert!(plan.new.is_empty() && plan.removed.is_empty());
    let by_hand = |file: &str, is_removal, is_strange| ByHand {
        file: file.into(),
        is_removal,
        is_strange,
    };
    assert_eq!(
        plan.by_hand,
        [
            by_hand("a.html", false, false),
            by_hand("new.html", false, true),
            by_hand("b.html", true, false)
        ]
    );
    let trouble = publisher.go(&plan, Hand::Stop, &mut quiet).unwrap_err();
    assert_eq!(trouble.code, BY_HAND);
    assert!(
        trouble.text.contains("a.html, new.html, b.html"),
        "{trouble}"
    );
    assert_eq!(case.there(), before);

    let done = publisher.go(&plan, Hand::Keep, &mut quiet).unwrap();
    assert_eq!((done.sent, done.removed, done.kept), (1, 0, 3));
    let kept = [
        ("a.html", "A"),
        ("b.html", "B"),
        ("c.html", "c2"),
        ("d.html", "d"),
        ("new.html", "theirs"),
    ];
    assert_eq!(case.there(), texts(&kept));

    // They are asked about again.
    let plan = case.plan(publisher);
    assert_eq!(plan.by_hand.len(), 3);
    let done = publisher.go(&plan, Hand::Replace, &mut quiet).unwrap();
    assert_eq!((done.sent, done.removed), (2, 1));
    assert_eq!(case.there(), texts(&now));
    assert!(case.plan(publisher).is_empty());
}

/// Ends the run at each step in turn, as if the computer had gone off, and goes on.
fn goes_on_after_a_crash(case: &Case, make: &dyn Fn() -> Publisher) {
    let old = [
        ("a.html", "old a"),
        ("b.css", "old b"),
        ("gone/c.html", "old c"),
        ("same", "s"),
    ];
    let new = [
        ("a.html", "new a"),
        ("b.css", "new b"),
        ("more/d.html", "new d"),
        ("same", "s"),
    ];
    let mut crashes = 0;
    for stop in 0.. {
        let publisher = make();
        case.build(&old);
        case.go(&publisher);
        case.build(&new);
        let plan = case.plan(&publisher);
        assert!(plan.by_hand.is_empty());
        let mut steps = 0;
        let run = catch_unwind(AssertUnwindSafe(|| {
            publisher.go(&plan, Hand::Stop, &mut |_| {
                if steps == stop {
                    resume_unwind(Box::new("off"));
                }
                steps += 1;
            })
        }));
        // Nothing with a real name is ever half there.
        for (name, text) in case.there() {
            let known = [&old[..], &new].concat().contains(&(&name, &text));
            assert!(known || name.ends_with(".alola-new"), "{stop}: {name}");
        }
        // The page is made for a third time meanwhile, or not.
        let mut newest = new;
        if stop % 2 == 1 {
            newest[0].1 = "newest a";
        }
        case.build(&newest);
        let publisher = make();
        let plan = case.plan(&publisher);
        assert!(plan.by_hand.is_empty(), "{stop}: {plan:?}");
        publisher.go(&plan, Hand::Stop, &mut quiet).unwrap();
        assert_eq!(case.there(), texts(&newest), "{stop}");
        assert!(case.plan(&publisher).is_empty());
        if run.is_ok() {
            break;
        }
        crashes += 1;
    }
    assert!(crashes >= 8, "{crashes}");
}

#[test]
fn a_folder_gets_changes_and_loses_what_is_gone() {
    let case = Case::new();
    publishes_changes_and_removes(&case, &case.folder());
}

#[test]
fn a_change_by_hand_in_a_folder_stops_all() {
    let case = Case::new();
    a_change_by_hand_stops_all(&case, &case.folder());
}

#[test]
fn a_folder_goes_on_after_a_crash() {
    let case = Case::new();
    goes_on_after_a_crash(&case, &|| case.folder());
}

#[test]
fn what_is_there_already_and_the_same_is_taken_over() {
    let case = Case::new();
    let files = [("a.html", "a"), ("b/c.html", "c")];
    case.build(&files);
    case.go(&case.folder());
    // Such as from another computer.
    fs::remove_dir_all(case.at("own")).unwrap();
    let plan = case.plan(&case.folder());
    assert!(plan.is_empty(), "{plan:?}");
    case.go(&case.folder());
    case.build(&files[..1]);
    assert_eq!(case.plan(&case.folder()).removed, ["b/c.html"]);
}

#[test]
fn a_list_that_cannot_be_read_removes_nothing() {
    let case = Case::new();
    case.build(&[("a.html", "a"), ("b.html", "b")]);
    case.go(&case.folder());
    for entry in fs::read_dir(case.at("own")).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|end| end == "json") {
            fs::write(path, "{\"version\": 1").unwrap();
        }
    }
    case.build(&[("a.html", "a2")]);
    let plan = case.plan(&case.folder());
    assert!(plan.problems[0].contains("can't be read"), "{plan:?}");
    assert!(plan.removed.is_empty());
    assert_eq!(plan.by_hand.len(), 1);
}

#[test]
fn a_change_after_the_plan_stops_all() {
    let case = Case::new();
    let publisher = case.folder();
    case.build(&[("a.html", "a"), ("b.html", "b")]);
    case.go(&publisher);
    case.build(&[("a.html", "a2"), ("b.html", "b"), ("c.html", "c")]);

    let plan = case.plan(&publisher);
    write(&case.at("target/a.html"), "by hand");
    let before = case.there();
    let trouble = publisher.go(&plan, Hand::Replace, &mut quiet).unwrap_err();
    assert_eq!(trouble.code, OLD_PLAN);
    assert_eq!(case.there(), before);

    write(&case.at("target/a.html"), "a");
    let plan = case.plan(&publisher);
    write(&case.at("target/c.html"), "by hand");
    let trouble = publisher.go(&plan, Hand::Stop, &mut quiet).unwrap_err();
    assert_eq!(trouble.code, OLD_PLAN);

    fs::remove_file(case.at("target/c.html")).unwrap();
    let plan = case.plan(&publisher);
    write(&case.at("built/a.html"), "a3");
    let trouble = publisher.go(&plan, Hand::Stop, &mut quiet).unwrap_err();
    assert_eq!(trouble.code, OLD_PLAN);
    assert_eq!(case.there()["a.html"], "a");
}

#[test]
fn another_case_of_a_name_loses_nothing() {
    let case = Case::new();
    let publisher = case.folder();
    case.build(&[("Pic.png", "p"), ("index.html", "i")]);
    case.go(&publisher);
    case.build(&[("pic.png", "p"), ("index.html", "i")]);
    case.go(&publisher);
    let there: Vec<String> = case.there().into_keys().collect();
    assert_eq!(there, ["index.html", "pic.png"]);

    // Somebody else's, where the two may be one file.
    write(&case.at("target/New.html"), "theirs");
    case.build(&[("pic.png", "p"), ("index.html", "i"), ("new.html", "n")]);
    let plan = case.plan(&publisher);
    assert_eq!(plan.by_hand[0].file, "New.html");
    publisher.go(&plan, Hand::Keep, &mut quiet).unwrap();
    assert_eq!(case.there()["New.html"], "theirs");
}

#[test]
fn a_strange_file_with_the_name_of_an_unfinished_one_stays() {
    let case = Case::new();
    let publisher = case.folder();
    write(&case.at("target/a.html.alola-new"), "theirs");
    write(&case.at("target/a.html"), "theirs too");
    case.build(&[("a.html", "a"), ("b.html", "b")]);
    let plan = case.plan(&publisher);
    let names: Vec<&str> = plan.by_hand.iter().map(|file| &*file.file).collect();
    assert_eq!(names, ["a.html", "a.html.alola-new"]);
    publisher.go(&plan, Hand::Keep, &mut quiet).unwrap();
    let there = case.there();
    assert_eq!(there["a.html.alola-new"], "theirs");
    assert_eq!(there["a.html"], "theirs too");
    assert_eq!(there["b.html"], "b");
}

#[test]
fn what_is_not_for_the_target_stays_here() {
    let case = Case::new();
    let publisher = case.folder();
    let key = "-----BEGIN OPENSSH PRIVATE KEY-----\nabc";
    case.build(&[
        ("index.html", "i"),
        ("assets/mine", key),
        ("assets/id_ed25519", "x"),
    ]);
    let plan = case.plan(&publisher);
    assert_eq!(plan.new, ["index.html"]);
    assert_eq!(plan.problems.len(), 2);
    assert!(
        plan.problems[1].contains("assets/mine doesn't go along"),
        "{plan:?}"
    );

    // The site itself by mistake.
    for (name, text) in [("content/index.md", "x"), ("config/config.yml", "x")] {
        case.build(&[("index.html", "i"), (name, text)]);
        let trouble = publisher.plan(Some(&case.at("built"))).unwrap_err();
        assert_eq!(trouble.code, "private");
    }
}

#[cfg(unix)]
#[test]
fn nothing_goes_through_a_link_or_over_a_folder() {
    let case = Case::new();
    let publisher = case.folder();
    fs::create_dir(case.at("elsewhere")).unwrap();
    std::os::unix::fs::symlink(case.at("elsewhere"), case.at("target/blog")).unwrap();
    case.build(&[("blog/a.html", "a")]);
    let trouble = publisher.plan(Some(&case.at("built"))).unwrap_err();
    assert_eq!(trouble.code, "in_the_way");
    assert!(all(&case.at("elsewhere")).is_empty());
    for name in ["blog/a.html/x", "a.html.alola-new/x"] {
        write(&case.at("target").join(name), "x");
    }
    for name in ["a.html", "blog"] {
        case.build(&[(name, "a")]);
        let trouble = publisher.plan(Some(&case.at("built"))).unwrap_err();
        assert_eq!(trouble.code, "in_the_way", "{name}");
    }
}

#[test]
fn a_folder_that_cannot_be_right_is_refused() {
    let case = Case::new();
    let test = |folder: PathBuf| {
        let way = Way::Folder { folder };
        let publisher = Publisher::new(way, &case.at("site"), &case.at("own")).unwrap();
        publisher.test()
    };
    fs::create_dir(case.at("site/out")).unwrap();
    write(&case.at("file"), "");
    let code = |name: &str| test(case.at(name)).unwrap_err().code;
    assert_eq!(code("none"), "no_folder");
    assert_eq!(code("file"), "no_folder");
    assert_eq!(code("site/out"), "settings");
    assert_eq!(code("."), "settings");
    assert_eq!(test("target".into()).unwrap_err().code, "settings");
    assert!(test(case.at("target")).unwrap().notes.is_empty());
    assert!(case.there().is_empty());
}

#[test]
fn only_one_run_at_a_time() {
    let case = Case::new();
    let publisher = case.folder();
    case.build(&[("a.html", "a")]);
    let plan = case.plan(&publisher);
    let mut second = None;
    let first = publisher.go(&plan, Hand::Stop, &mut |_| {
        second.get_or_insert_with(|| publisher.go(&plan, Hand::Stop, &mut quiet));
    });
    first.unwrap();
    assert_eq!(second.unwrap().unwrap_err().code, "busy");
}

#[test]
fn settings_keep_their_meaning_in_json() {
    for value in [
        json!({ "way": "folder", "folder": "/x y" }),
        json!({ "way": "git", "remote": null, "branch": "main", "message": null }),
        json!({
            "way": "sftp", "host": "example.com", "port": 2222, "user": "ann",
            "folder": "www/site", "key": null, "what": "site",
        }),
    ] {
        assert_eq!(Way::from_json(&value).unwrap().to_json(), value);
    }
    for value in [
        json!({}),
        json!({ "way": "ftp" }),
        json!({ "way": "folder" }),
    ] {
        let trouble = Way::from_json(&value).unwrap_err();
        assert_eq!(trouble.to_json()["code"], "settings");
    }
}

#[test]
fn a_site_that_alola_made_can_be_published() {
    let case = Case::new();
    for (name, text) in [
        ("content/index.md", "---\nTitle: Hello\n---\nx"),
        ("content/_draft.md", "secret plan"),
        ("config/config.yml", "site_title: Mine\n"),
        ("themes/default/index.twig", "{{ content }}"),
        ("assets/a.txt", "a"),
    ] {
        write(&case.at("site").join(name), text);
    }
    fs::remove_dir_all(case.at("built")).unwrap();
    let report = alola::export::build(&case.at("site"), &case.at("built"), None);
    assert_eq!(report.error, None);
    case.go(&case.folder());
    let there = case.there();
    assert!(there.contains_key("index.html") && there.contains_key("assets/a.txt"));
    let is_private = |(name, text): (&String, &String)| {
        name.contains("draft") || name.contains("config") || text.contains("secret plan")
    };
    assert!(!there.iter().any(is_private), "{there:?}");
}
