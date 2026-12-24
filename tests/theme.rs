//! `alola theme`: a theme from the list for a site that is there.

mod support;

use std::fmt::Write;
use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use alola::fetch::{Fetch, Wanted, sha256};
use alola::site::Site;
use alola::themes::{Changed, Theme, all, overview, read, set};
use anyhow::{Result, bail};
use support::{files, folder, get, write};
use tempfile::TempDir;

const INDEX: &str = "new {{ content }}<link href=\"{{ theme_url }}/css/a.css\">";
const FILES: [(&str, &str); 3] = [
    ("index.twig", INDEX),
    ("css/a.css", "b { color: red }"),
    ("README.md", "Mine"),
];
const TOP: &str =
    "https://raw.githubusercontent.com/ann/pico/0123456789012345678901234567890123456789/a/story/";

/// A list with `story`, whose files are these.
fn list(files: &[(&str, &str)]) -> Vec<Theme> {
    let mut text = "theme story\nauthor Ann\nrepository ann/pico\n\
        commit 0123456789012345678901234567890123456789\nfolder a/story\n"
        .to_owned();
    for (path, content) in files {
        let hash = sha256(&mut content.as_bytes()).unwrap();
        writeln!(text, "file {hash} {} {path}", content.len()).unwrap();
    }
    // The real list is a part of the program, so it lives as long.
    read(text.leak())
}

/// Stands for GitHub.
struct Files<'a>(&'a [(&'a str, &'a str)]);

impl Fetch for Files<'_> {
    fn get(&self, wanted: &[Wanted], folder: &Path) -> Result<()> {
        for (at, file) in wanted.iter().enumerate() {
            let path = file.url.strip_prefix(TOP).unwrap();
            let Some((_, content)) = self.0.iter().find(|(name, _)| *name == path) else {
                bail!("404 for {path}");
            };
            fs::write(folder.join(at.to_string()), content)?;
        }
        Ok(())
    }

    fn leads_to(&self, _: &str) -> Result<String> {
        unreachable!()
    }
}

/// Somebody presses Ctrl-C once everything is here.
struct Stopped<'a>(Files<'a>, std::cell::Cell<usize>);

impl Fetch for Stopped<'_> {
    fn get(&self, wanted: &[Wanted], folder: &Path) -> Result<()> {
        self.0.get(wanted, folder)
    }

    fn leads_to(&self, _: &str) -> Result<String> {
        unreachable!()
    }

    fn is_stopped(&self) -> bool {
        self.1.set(self.1.get().saturating_sub(1));
        self.1.get() == 0
    }
}

/// For what has to work, or fail, without asking for anything.
struct Offline;

impl Fetch for Offline {
    fn get(&self, _: &[Wanted], _: &Path) -> Result<()> {
        panic!("nothing should be fetched")
    }

    fn leads_to(&self, _: &str) -> Result<String> {
        panic!("nothing should be fetched")
    }
}

fn site(more: &[(&str, &str)]) -> TempDir {
    let old = [
        ("content/index.md", "Hello"),
        ("themes/old/index.twig", "old {{ content }}"),
    ];
    let config = (
        "config/config.yml",
        "site_title: Mine\ntheme: old # for now\n",
    );
    let has_config = more.iter().any(|(path, _)| path.starts_with("config/"));
    let config: &[_] = if has_config { &[] } else { &[config] };
    folder(&[&old, config, more].concat())
}

/// What the front page shows.
fn front(root: &Path) -> String {
    let site = Site::load(root).unwrap();
    get(&site, "/").body
}

fn done<'a>(result: Result<Changed<'a>>) -> Changed<'a> {
    result.unwrap_or_else(|e| panic!("{e:#}"))
}

/// Tries it, and sees that nothing in the site has changed.
fn refused(root: &Path, name: &str, themes: &[Theme], fetch: &dyn Fetch) -> String {
    let before = files(root);
    let folders = || fs::read_dir(root.join("themes")).unwrap().count();
    let count = folders();
    let Err(error) = set(root, name, themes, fetch) else {
        panic!("{name} was taken");
    };
    assert_eq!(files(root), before, "{name}");
    assert_eq!(folders(), count, "{name}");
    format!("{error:#}")
}

#[test]
fn a_theme_is_fetched_and_used() {
    let (root, themes) = (site(&[]), list(&FILES));
    let changed = done(set(root.path(), "STORY", &themes, &Files(&FILES)));
    assert_eq!((&*changed.name, &*changed.before), ("story", "old"));
    assert!(changed.can_go_back);
    let theme = changed.theme.unwrap();
    assert_eq!((theme.author, theme.licence), ("Ann", None));
    assert!(theme.page().ends_with("/a/story"), "{}", theme.page());
    let read = |path: &str| fs::read_to_string(root.path().join(path)).unwrap();
    for (path, content) in FILES {
        assert_eq!(read(&format!("themes/story/{path}")), content);
    }
    assert_eq!(
        read("config/config.yml"),
        "site_title: Mine\ntheme: story # for now\n"
    );
    assert!(front(root.path()).contains("new"));
    // Nothing else is left behind, and the old theme stays.
    assert_eq!(files(root.path()).len(), 8);
    assert_eq!(fs::read_dir(root.path().join("themes")).unwrap().count(), 3);

    // Back, and here again, without the network.
    done(set(root.path(), "old", &themes, &Offline));
    assert!(front(root.path()).contains("old"));
    done(set(root.path(), "story", &themes, &Offline));
    // Once more is no mistake.
    let same = done(set(root.path(), "story", &themes, &Offline));
    assert_eq!(same.name, same.before);
}

#[test]
fn other_files_than_those_of_the_list_are_refused() {
    let (root, themes) = (site(&[]), list(&FILES));
    let with = |at: usize, content: &'static str| {
        let mut files = FILES;
        files[at].1 = content;
        files
    };
    for (files, part) in [
        (with(1, "b { color: rad }"), "css/a.css isn't the file"),
        (with(1, "b { color: red } "), "css/a.css isn't the file"),
        (with(0, "new {{ con"), "index.twig isn't the file"),
        (with(2, ""), "README.md isn't the file"),
    ] {
        let error = refused(root.path(), "story", &themes, &Files(&files));
        assert!(error.contains(part), "{error}");
        assert!(error.contains("hint: by hand"), "{error}");
    }
    let error = refused(root.path(), "story", &themes, &Files(&FILES[..2]));
    assert!(
        error.contains("the theme story couldn't be got: 404 for README.md"),
        "{error}"
    );
}

#[test]
fn ctrl_c_leaves_the_site_as_it_was() {
    let (root, themes) = (site(&[]), list(&FILES));
    // At the first time that it is asked for, and at the second, when the theme is there.
    for time in [1, 2] {
        let fetch = Stopped(Files(&FILES), time.into());
        let error = refused(root.path(), "story", &themes, &fetch);
        assert!(
            error.contains("stopped, and nothing has changed"),
            "{error}"
        );
    }
    // A theme that was there before stays.
    let fetch = Stopped(Files(&[]), 1.into());
    refused(root.path(), "default", &[], &fetch);
}

#[test]
fn what_a_desktop_leaves_in_a_folder_does_not_count() {
    let (root, themes) = (site(&[]), list(&FILES));
    done(set(root.path(), "story", &themes, &Files(&FILES)));
    done(set(root.path(), "old", &themes, &Offline));
    for name in [".DS_Store", "css/.DS_Store", "css/Thumbs.db", "desktop.ini"] {
        write(root.path(), &format!("themes/story/{name}"), "x");
    }
    done(set(root.path(), "story", &themes, &Offline));
}

#[test]
fn a_folder_with_other_files_stays() {
    let themes = list(&FILES);
    for (more, part) in [
        (
            &[("themes/story/own.txt", "x")][..],
            "own.txt isn't a part of it",
        ),
        (
            &[("themes/story/css/a.css", "mine")],
            "css/a.css is missing or changed",
        ),
    ] {
        let own = FILES.map(|(path, content)| (format!("themes/story/{path}"), content));
        let own: Vec<_> = own
            .iter()
            .map(|(path, content)| (&**path, *content))
            .collect();
        let root = site(&own);
        for (path, text) in more {
            write(root.path(), path, text);
        }
        let error = refused(root.path(), "story", &themes, &Offline);
        assert!(error.contains(part) && error.contains("rename"), "{error}");
    }
    let empty = site(&[]);
    fs::create_dir(empty.path().join("themes/story")).unwrap();
    let error = refused(empty.path(), "story", &themes, &Offline);
    assert!(error.contains("index.twig is missing"), "{error}");
}

#[test]
fn a_theme_of_the_site_needs_no_list() {
    let root = site(&[("themes/slipway/index.twig", "slip {{ content }}")]);
    let themes = list(&FILES);
    let changed = done(set(root.path(), "Slipway", &themes, &Offline));
    assert_eq!(changed.name, "slipway");
    assert!(changed.theme.is_none());
    assert!(front(root.path()).contains("slip"));
}

#[test]
fn a_theme_that_breaks_the_site_is_not_used() {
    let bad = [("index.twig", "{% if %}")];
    let root = site(&[]);
    let error = refused(root.path(), "story", &list(&bad), &Files(&bad));
    assert!(error.contains("so it keeps old"), "{error}");
    // One that was there stays.
    let root = site(&[("themes/own/index.twig", "{{ nothing() }}")]);
    refused(root.path(), "own", &[], &Offline);

    let broken = site(&[("config/config.yml", "theme: gone\n")]);
    let error = refused(broken.path(), "story", &list(&FILES), &Offline);
    assert!(error.contains("has to work before"), "{error}");
}

#[test]
fn it_says_which_templates_are_missing() {
    let post = ("content/blog/a.md", "---\nTemplate: post\n---\nx");
    let root = site(&[post, ("themes/old/post.twig", "x")]);
    let themes = list(&FILES);
    let changed = done(set(root.path(), "story", &themes, &Files(&FILES)));
    assert_eq!(changed.lacks, ["post.twig"]);
    assert!(
        get(&Site::load(root.path()).unwrap(), "/blog/a")
            .body
            .contains("new")
    );

    // One without an index could show nothing else.
    let root = site(&[("themes/own/post.twig", "x"), ("content/index.md", post.1)]);
    let error = refused(root.path(), "own", &themes, &Offline);
    assert!(error.contains("index.twig"), "{error}");
}

#[test]
fn names_are_never_guessed() {
    let (root, mut themes) = (site(&[]), list(&FILES));
    let error = refused(root.path(), "stories", &themes, &Offline);
    assert!(error.contains("Near it are: story"), "{error}");
    let error = refused(root.path(), "zzz", &themes, &Offline);
    assert!(!error.contains("Near"), "{error}");
    themes.extend(all());
    for name in [
        "", ".", "..", "../old", "old/", "a/b", r"a\b", "/etc", ".git", "C:", "con", "a\nb", " ",
        "old.", "story\0",
    ] {
        let error = refused(root.path(), name, &themes, &Offline);
        assert!(error.contains("can't be the name"), "{name:?}: {error}");
    }
}

#[test]
fn only_the_setting_changes() {
    let themes = list(&FILES);
    for (file, text, wanted) in [
        (
            "config/config.yml",
            "theme: 'old'\r\na: 1\r\n",
            "theme: 'story'\r\na: 1\r\n",
        ),
        (
            "config/config.yml",
            "\u{feff}theme: \"old\"",
            "\u{feff}theme: \"story\"",
        ),
        (
            "config/look.yml",
            "own:\n  theme: x\ntheme: old\n",
            "own:\n  theme: x\ntheme: story\n",
        ),
    ] {
        let root = site(&[(file, text)]);
        done(set(root.path(), "story", &themes, &Files(&FILES)));
        let now = fs::read_to_string(root.path().join(file)).unwrap();
        assert_eq!(now, wanted, "{text}");
        assert!(front(root.path()).contains("new"), "{text}");
    }
    // A site without the setting has the theme `default`.
    let default = ("themes/default/index.twig", "x");
    let root = site(&[default, ("config/a.yml", "site_title: A\n")]);
    done(set(root.path(), "story", &themes, &Files(&FILES)));
    let made = fs::read_to_string(root.path().join("config/config.yml")).unwrap();
    assert_eq!(made, "theme: story\n");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = |name: &str| {
            root.path()
                .join(name)
                .metadata()
                .unwrap()
                .permissions()
                .mode()
        };
        assert_eq!(mode("config/config.yml") & 0o777, mode("config") & 0o666);
    }
    assert!(front(root.path()).contains("new"));
}

#[test]
fn settings_that_are_not_plain_are_left_alone() {
    let themes = list(&FILES);
    for config in [
        &[
            ("config/a.yml", "theme: old\n"),
            ("config/config.yml", "theme: old\n"),
        ][..],
        &[("config/config.yml", "{theme: old}")],
        &[("config/config.yml", "a: 1\n\"theme\": old\n")],
    ] {
        let root = site(config);
        let before = files(&root.path().join("config"));
        let error = format!(
            "{:#}",
            set(root.path(), "story", &themes, &Files(&FILES))
                .err()
                .unwrap()
        );
        assert_eq!(files(&root.path().join("config")), before);
        for part in ["the settings are as before", "`theme: story`", "config.yml"] {
            assert!(error.contains(part), "{error}");
        }
        assert!(front(root.path()).contains("old"));
    }
}

#[cfg(unix)]
#[test]
fn rights_stay_and_are_respected() {
    use std::os::unix::fs::PermissionsExt;
    let (root, themes) = (site(&[]), list(&FILES));
    let path = |name: &str| root.path().join(name);
    let mode = |name: &str| path(name).metadata().unwrap().permissions().mode() & 0o777;
    let set_mode = |name: &str, mode: u32| {
        fs::set_permissions(path(name), fs::Permissions::from_mode(mode)).unwrap();
    };
    set_mode("config/config.yml", 0o640);
    set_mode("themes", 0o555);
    // root may write anywhere.
    if fs::write(path("themes/try"), "").is_err() {
        let error = refused(root.path(), "story", &themes, &Offline);
        assert!(error.contains("cannot write"), "{error}");
    }
    set_mode("themes", 0o755);
    done(set(root.path(), "story", &themes, &Files(&FILES)));
    assert_eq!(mode("config/config.yml"), 0o640);
    // Others can read the theme, as a web server has to.
    assert_eq!(mode("themes/story"), mode("themes/old"));
    assert_eq!(
        mode("themes/story/css/a.css"),
        mode("themes/old/index.twig")
    );
}

#[test]
fn the_list_has_two_groups() {
    let text = "theme b\nauthor Bo\n\ntheme a\nauthor Al\nlicence MIT\nmade-for-alola yes\n";
    let root = site(&[("themes/a/index.twig", "x")]);
    let wanted = "Made for Alola: these work with any blog\n\
        a  Al  MIT\n\n\
        Pico themes: many want settings of their own, see their README\n\
        b  Bo  no licence stated\n\n\
        Other themes that this site has\n\
        default\nold   (in use)\n";
    assert_eq!(overview(root.path(), &read(text)), wanted);
    let themes = read(text);
    assert!(!themes[0].is_made_for_alola && themes[1].is_made_for_alola);
    // A group without themes isn't there.
    let only = overview(root.path(), &themes[..1]);
    assert!(only.starts_with("Pico themes"), "{only}");
    assert!(!only.contains("Made for Alola"), "{only}");
}

fn alola(dir: &Path, args: &[&str]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_alola"));
    command.current_dir(dir).args(args).output().unwrap()
}

#[test]
fn the_command_lists_and_changes() {
    let empty = TempDir::new().unwrap();
    let output = alola(empty.path(), &["theme"]);
    assert!(output.status.success(), "{output:?}");
    let text = String::from_utf8(output.stdout).unwrap();
    let line = |name: &str| {
        text.lines()
            .find(|line| line.starts_with(name))
            .unwrap()
            .to_owned()
    };
    assert!(text.starts_with("Made for Alola"), "{text}");
    assert!(line("moonlight ").ends_with(" MIT"), "{text}");
    assert!(line("story ").contains("Mohamed Safouan Besrour"));
    assert!(line("anatole-pico-theme ").ends_with("no licence stated"));
    assert!(!text.contains("in use"));

    let root = site(&[("themes/it's/index.twig", "its")]);
    let text = String::from_utf8(alola(root.path(), &["theme"]).stdout).unwrap();
    assert!(
        text.contains("\nold   (in use)\n") && text.contains("\nit's\n"),
        "{text}"
    );
    let output = alola(root.path(), &["theme", "it's"]);
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(
        text.starts_with("The site now has the theme it's\n"),
        "{text}"
    );
    let old = if cfg!(windows) { "\"old\"" } else { "'old'" };
    assert!(text.contains(&format!(" theme {old}\n")), "{text}");
    let output = alola(root.path(), &["theme", "nothing-like-it"]);
    assert_eq!(output.status.code(), Some(1));
}
