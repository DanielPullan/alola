//! `alola convert`: a copy of a site without Pico and PHP.
#![cfg(unix)]

mod support;

use std::collections::BTreeSet;
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::Path;
use std::process::Command;

use alola::export::{Converted, build, convert};
use alola::site::Site;
use support::{folder, get, write};
use tempfile::TempDir;

/// Every file and link in a folder, and every folder with nothing in it, which
/// ends with `/`. In order.
fn files(top: &Path) -> Vec<String> {
    let mut found = BTreeSet::new();
    let mut folders = vec![top.to_owned()];
    while let Some(folder) = folders.pop() {
        let entries: Vec<_> = fs::read_dir(&folder).unwrap().collect();
        let name = |path: &Path| path.strip_prefix(top).unwrap().display().to_string();
        if entries.is_empty() && folder != top {
            found.insert(name(&folder) + "/");
        }
        for entry in entries {
            let path = entry.unwrap().path();
            if path.is_dir() && !path.is_symlink() {
                folders.push(path);
            } else {
                found.insert(name(&path));
            }
        }
    }
    found.into_iter().collect()
}

struct Copy {
    site: TempDir,
    out: TempDir,
    made: Converted,
}

impl Copy {
    fn of(files: &[(&str, &str)]) -> Copy {
        Copy::from(folder(files))
    }

    fn from(site: TempDir) -> Copy {
        let out = tempfile::tempdir().unwrap();
        let before = files(site.path());
        let made = convert(site.path(), out.path()).unwrap_or_else(|e| panic!("{e:#}"));
        assert_eq!(files(site.path()), before);
        Copy { site, out, made }
    }

    /// Without what each site here has: a page and a theme.
    fn files(&self) -> Vec<String> {
        let mut files = files(self.out.path());
        files.retain(|name| name != "themes/default/pico-theme.yml");
        files.retain(|name| !["content/index.md", "themes/default/index.twig"].contains(&&**name));
        files
    }

    fn notes(&self) -> String {
        self.made.notes.join("\n")
    }

    /// Checks some addresses in the server's program, before and after.
    fn serves(&self, urls: &[&str]) {
        let [before, after] = [&self.site, &self.out].map(|dir| Site::load(dir.path()).unwrap());
        for url in urls {
            let (before, after) = (get(&before, url), get(&after, url));
            assert_eq!(after.status, before.status, "{url}");
            assert_eq!(after.body, before.body, "{url}");
        }
    }
}

/// The error for a site, whose copy has to be gone.
fn error(site: &TempDir) -> String {
    let place = tempfile::tempdir().unwrap();
    let error = convert(site.path(), &place.path().join("new/copy")).unwrap_err();
    assert_eq!(files(place.path()), Vec::<String>::new());
    format!("{error:#}")
}

const PLAIN: &[(&str, &str)] = &[
    (".htaccess", "RewriteRule ^members(/|$) - [F]\n"),
    ("assets/Bücher/ä b.png", "x"),
    ("config/config.yml", "site_title: One\n"),
    (
        "config/more.yml",
        "site_title: Two\ntheme_config: {mine: 3}\n",
    ),
    ("content/über uns.md", "Über"),
    ("content/members.md", "Closed"),
    ("content/_hidden.md", "Hidden"),
    ("content/404.md", "Lost"),
    ("content/a.jpg", "x"),
    ("images/a.jpg", "x"),
    ("images/.htaccess", "Deny from all"),
    ("robots.txt", "x"),
    (
        "themes/default/index.twig",
        "{{ site_title }} {{ config.theme_config.mine }} {{ content }}{% for p in pages %} {{ p.id }}{% endfor %}",
    ),
    ("themes/default/pico-theme.yml", "api_version: 3\n"),
    ("themes/other/index.twig", "{{ content }}"),
];

const URLS: &[&str] = &[
    "/",
    "/%C3%BCber%20uns",
    "/members",
    "/_hidden",
    "/none",
    "/a.jpg",
];

/// What comes with Pico, in a release.
const PICO: &[(&str, &str)] = &[
    (".gitignore", "x"),
    (".git/config", "x"),
    ("CHANGELOG.md", "Pico Changelog\n==============\n"),
    ("README.md", "Pico\n====\n"),
    ("config/.gitignore", "*"),
    ("config/config.yml.template", "x"),
    ("content-sample/index.md", "Sample"),
    ("index.php", "<?php"),
    ("lib/Pico.php", "<?php"),
    ("plugins/DummyPlugin.php", "<?php"),
    ("vendor/autoload.php", "<?php"),
    (
        "vendor/composer/installed.json",
        "[{\"name\": \"twig/twig\"}]",
    ),
    ("vendor/twig/twig/README.md", "x"),
];

fn names(files: &[(&str, &str)]) -> Vec<String> {
    let names: BTreeSet<&str> = files.iter().map(|(name, _)| *name).collect();
    let names = names.into_iter().map(str::to_owned);
    names
        .filter(|name| !name.starts_with("themes/default/"))
        .collect()
}

#[test]
fn a_plain_site_goes_along_without_pico() {
    let copy = Copy::of(&[PLAIN, PICO].concat());
    assert_eq!(copy.files(), names(PLAIN));
    assert_eq!((copy.made.pages, copy.made.files), (5, 11));
    copy.serves(URLS);
    let notes = copy.notes();
    for name in [
        ".git/",
        "CHANGELOG.md",
        "README.md",
        "config/config.yml.template",
        "content-sample/",
        "index.php",
        "lib/",
        "plugins/",
        "vendor/",
    ] {
        assert!(notes.contains(name), "no {name} in {notes}");
    }
    assert_eq!(copy.made.notes.len(), 1, "{notes}");
}

#[test]
fn a_site_without_anything_of_pico_has_no_notes() {
    let copy = Copy::of(PLAIN);
    assert_eq!(copy.files(), names(PLAIN));
    assert_eq!(copy.made.notes, Vec::<String>::new());
}

/// A second time gives the same.
#[test]
fn a_copy_can_be_copied() {
    let first = Copy::of(&[PLAIN, PICO].concat());
    let again = tempfile::tempdir().unwrap();
    convert(first.out.path(), again.path()).unwrap();
    assert_eq!(files(again.path()), files(first.out.path()));
}

#[test]
fn lost_plugins_are_named_first() {
    let copy = Copy::of(&[
        ("config/config.yml", "Off.enabled: false"),
        ("contact.php", "<?php"),
        ("plugins/PicoAuth/PicoAuth.php", "<?php"),
        ("plugins/PicoAuth/a.css", "x"),
        ("plugins/10-Mine.php", "<?php"),
        ("plugins/Off.php", "<?php"),
        ("themes/default/functions.php", "<?php"),
        ("themes/default/functions.php.bak", "<?php"),
    ]);
    assert_eq!(copy.files(), ["config/config.yml"]);
    let notes = &copy.made.notes;
    assert!(notes[0].contains("PicoAuth") && notes[0].contains("sign in"));
    assert!(notes[1].ends_with(": Mine"), "{notes:?}");
    assert!(notes[2].contains("switched off") && notes[2].ends_with(": Off"));
    assert!(notes[3].contains("contact.php, themes/default/functions.php"));
    assert!(notes[5].ends_with(": plugins/"), "{notes:?}");
}

#[test]
fn a_composer_install_names_the_plugins_of_composer() {
    let list = "<?php\nreturn array(\n    'phrozenbyte/pico-robots' => array(\n        \
                'installerName' => 'PicoRobots',\n        'classNames' => array(\n            \
                'PicoRobots',\n        ),\n    ),\n);\n";
    let copy = Copy::of(&[
        ("auth.json", "{}"),
        ("composer.json", "{}"),
        ("composer.lock", "{}"),
        ("index.php", "<?php"),
        ("lib/own.js", "x"),
        ("vendor/pico-plugin.php", list),
        ("vendor/picocms/pico/lib/Pico.php", "<?php"),
    ]);
    // This `lib` isn't Pico's.
    assert_eq!(copy.files(), ["config/alola.yml", "lib/own.js"]);
    assert!(copy.made.notes[0].contains("robots.txt, sitemap.xml"));
}

/// The plugins that made them are gone.
#[test]
fn a_sitemap_and_a_feed_stay() {
    let page = "---\nTitle: A\nDate: 2020-01-01\nText: |\n    x\nRobots: noindex\n---\nx";
    let theme =
        "{% for p in pages %}{{ p.meta.Text }}|{% endfor %}{{ content }}{{ config|keys|join }}";
    let rows: [(&[(&str, &str)], &str); 4] = [
        (
            &[
                ("plugins/PicoRobots/PicoRobots.php", "<?php"),
                ("plugins/RssMaker.php", "<?php"),
                (
                    "config/a.yml",
                    "RssMaker.enabled: true\nPicoRobots: {robots: [{allow: /x}]}",
                ),
            ],
            "alola_plugins: [PicoRobots, RssMaker]\n",
        ),
        // Without other settings, too.
        (
            &[("plugins/PicoXMLSitemap.php", "<?php")],
            "alola_plugins: [PicoXMLSitemap]\n",
        ),
        (&[("plugins/RssMaker.php", "<?php")], ""),
        (
            &[
                ("config/a.yml", "alola_plugins: PicoRobots"),
                ("plugins/PicoRobots.php", "<?php"),
            ],
            "",
        ),
    ];
    for (files, wanted) in rows {
        let more = [("content/a.md", page), ("themes/default/index.twig", theme)];
        let copy = Copy::of(&[files, &more].concat());
        let setting = fs::read_to_string(copy.out.path().join("config/alola.yml"));
        assert!(setting.unwrap_or_default().ends_with(wanted), "{files:?}");
        assert_eq!(
            copy.out.path().join("config/alola.yml").exists(),
            !wanted.is_empty()
        );
        copy.serves(&["/a", "/robots.txt", "/sitemap.xml", "/feed"]);
        assert!(!copy.notes().contains("lost"), "{}", copy.notes());
    }
    let copy = Copy::of(&[("plugins/RssMaker.php", "<?php")]);
    assert!(
        copy.notes()
            .contains("switched off, and are left out: RssMaker")
    );
    let site = folder(&[
        ("config/a.yml", "alola_plugins: PicoXMLSitemap"),
        ("plugins/PicoRobots.php", "<?php"),
    ]);
    let error = error(&site);
    assert!(
        error.contains("alola_plugins: [PicoRobots, PicoXMLSitemap]"),
        "{error}"
    );
}

/// An old theme only escapes text if there is a plugin. The copy has none.
#[test]
fn text_stays_escaped_without_the_plugin() {
    let site = |plugin| {
        folder(&[
            ("config/config.yml", "twig_config: {autoescape: html}"),
            ("content/index.md", "---\nTitle: <b>\n---\n"),
            ("themes/default/index.twig", "{{ meta.title }}"),
            ("themes/default/pico-theme.yml", "api_version: 1"),
            (plugin, "<?php"),
        ])
    };
    let marker = "plugins/older-plugin.txt";
    let copy = Copy::from(site("plugins/Old.php"));
    assert!(copy.files().contains(&marker.to_owned()));
    assert!(copy.notes().contains(marker));
    let page = |copy: &Copy| get(&Site::load(copy.out.path()).unwrap(), "/").body;
    assert_eq!(page(&copy), "&lt;b&gt;");
    let again = tempfile::tempdir().unwrap();
    convert(copy.out.path(), again.path()).unwrap();
    assert!(again.path().join(marker).exists());

    let copy = Copy::from(site("plugins/PicoDeprecated.php"));
    assert!(!copy.files().contains(&marker.to_owned()));
    assert_eq!(page(&copy), "<b>");
}

#[test]
fn a_page_that_differs_is_an_error_and_leaves_nothing() {
    let site = folder(&[
        ("content/sub/odd.md", "---\nTemplate: odd\n---\n"),
        ("themes/default/odd.twig", "a\n{% include 'part.php' %}"),
        ("themes/default/part.php", "part"),
    ]);
    let error = error(&site);
    assert!(error.starts_with("content/sub/odd.md: "), "{error}");
}

/// Neither the time nor something random is a difference.
#[test]
fn pages_that_change_all_the_time_can_be_copied() {
    let copy = Copy::of(&[
        ("config/config.yml", "date_format: '%s'"),
        ("content/now.md", "---\nDate: now\n---\n"),
        ("content/dice.md", "---\nTemplate: dice\n---\n"),
        (
            "themes/default/index.twig",
            "{{ meta.date_formatted }} {{ 'now'|date('U') }} {{ config.content_dir }}",
        ),
        (
            "themes/default/dice.twig",
            "{% for i in 1..9 %}{{ random(100000) }}{% endfor %}",
        ),
    ]);
    assert_eq!(copy.made.unsteady, 1, "{:?}", copy.made.notes);
    assert!(copy.made.notes[0].ends_with("compared: content/dice.md"));
}

#[test]
fn a_folder_in_the_site_or_with_files_is_refused() {
    let site = folder(&[]);
    let before = files(site.path());
    let error = convert(site.path(), &site.path().join("copy")).unwrap_err();
    assert!(error.to_string().contains("in the site's own folder"));
    let full = folder(&[]);
    let error = convert(site.path(), full.path()).unwrap_err();
    assert!(error.to_string().contains("is not empty"), "{error}");
    assert_eq!(files(site.path()), before);
    assert_eq!(files(full.path()), before);
}

#[test]
fn links_are_never_followed_out() {
    let other = folder(&[("secret/key.txt", "x")]);
    let site = folder(&[
        ("assets/real/a.png", "x"),
        ("themes/default/base.twig", "base"),
        ("vendor/a.js", "x"),
    ]);
    let at = |name: &str| site.path().join(name);
    symlink(other.path().join("secret"), at("assets/out")).unwrap();
    symlink(other.path().join("secret/key.txt"), at("key.txt")).unwrap();
    symlink("nothing", at("assets/dead")).unwrap();
    symlink("../vendor/a.js", at("assets/a.js")).unwrap();
    symlink("real", at("assets/near")).unwrap();
    // A whole path inside, which would lead back to the old site.
    symlink(
        at("themes/default/base.twig"),
        at("themes/default/two.twig"),
    )
    .unwrap();
    let copy = Copy::from(site);
    let wanted = [
        "assets/near",
        "assets/real/a.png",
        "themes/default/base.twig",
        "themes/default/two.twig",
    ];
    assert_eq!(copy.files(), wanted);
    let link = copy.out.path().join("themes/default/two.twig");
    let real = copy.out.path().canonicalize().unwrap();
    assert!(link.canonicalize().unwrap().starts_with(real));
    let notes = copy.notes();
    for text in [
        "assets/out, a link to outside the site",
        "key.txt, a link to outside the site",
        "assets/dead, a link that leads nowhere",
        "assets/a.js, a link to something that isn't in the copy",
    ] {
        assert!(notes.contains(text), "no {text} in {notes}");
    }
}

#[test]
fn a_linked_folder_of_pages_or_themes_outside_is_an_error() {
    let other = folder(&[]);
    for name in ["content", "themes"] {
        let site = folder(&[]);
        fs::remove_dir_all(site.path().join(name)).unwrap();
        symlink(other.path().join(name), site.path().join(name)).unwrap();
        let error = error(&site);
        assert!(
            error.contains(&format!("{name} is a link to outside")),
            "{error}"
        );
    }
}

#[test]
fn folders_of_the_settings_are_followed() {
    // By a path from the site, also in folders that are Pico's.
    let copy = Copy::of(&[
        (
            "config/config.yml",
            "content_dir: vendor/pages\nassets_dir: plugins/files",
        ),
        ("vendor/pages/index.md", "Mine"),
        ("vendor/other.js", "x"),
        ("plugins/files/a.png", "x"),
    ]);
    let wanted = [
        "config/config.yml",
        "plugins/files/a.png",
        "vendor/pages/index.md",
    ];
    assert_eq!(copy.files(), wanted);
    copy.serves(&["/"]);

    // By a whole path, in a file that has the setting in a comment too.
    let site = folder(&[("pages/index.md", "Mine"), ("files/a.png", "x")]);
    let path = |name: &str| site.path().join(name).display().to_string();
    let config = format!(
        "# content_dir: {0}\r\ncontent_dir: {0}\r\nassets_dir: '{1}'\r\nsite_title: x\r\n",
        path("pages"),
        path("files")
    );
    write(site.path(), "config/config.yml", &config);
    let copy = Copy::from(site);
    assert_eq!(
        copy.files(),
        ["config/config.yml", "files/a.png", "pages/index.md"]
    );
    let text = fs::read_to_string(copy.out.path().join("config/config.yml")).unwrap();
    assert!(
        text.ends_with(
            "\r\ncontent_dir: \"pages/\"\r\nassets_dir: \"files/\"\r\nsite_title: x\r\n"
        ),
        "{text}"
    );
    assert!(copy.notes().contains("content_dir is now pages/"));

    // Outside the site.
    let place = folder(&[
        ("site/config/config.yml", "content_dir: ../pages"),
        ("site/content/index.md", "Old"),
        ("site/themes/default/index.twig", "{{ content }}"),
        ("pages/index.md", "Mine"),
    ]);
    let out = tempfile::tempdir().unwrap();
    convert(&place.path().join("site"), out.path()).unwrap();
    let page = get(&Site::load(out.path()).unwrap(), "/").body;
    assert_eq!(page, "<p>Mine</p>");
    assert!(out.path().join("content-2/index.md").exists());
    let inside = place.path().join("pages/copy");
    assert!(convert(&place.path().join("site"), &inside).is_err());
    assert!(!inside.exists());
}

/// Then the texts that come with Pico are pages.
#[test]
fn a_site_whose_own_folder_has_the_pages_keeps_them_all() {
    let copy = Copy::of(&[
        ("README.md", "Pico\n====\n"),
        ("config/config.yml", "content_dir: ./"),
        ("index.md", "Front"),
        ("index.php", "<?php"),
        ("vendor/a/README.md", "x"),
        ("vendor/a/a.js", "x"),
    ]);
    let wanted = [
        "README.md",
        "config/config.yml",
        "index.md",
        "vendor/a/README.md",
    ];
    assert_eq!(copy.files(), wanted);
    copy.serves(&["/", "/README", "/vendor/a/README"]);
}

#[test]
fn private_looking_files_go_along_and_are_named() {
    let copy = Copy::of(&[
        (".env", "x"),
        ("README.md", "About my site"),
        ("backup/a.txt", "x"),
        ("backup/b.txt", "x"),
        ("content/list.sql", "x"),
        ("images/a.jpg", "x"),
    ]);
    assert_eq!(copy.files().len(), 6);
    assert_eq!(copy.made.notes.len(), 1);
    let note = &copy.made.notes[0];
    assert!(
        note.ends_with(": .env, backup/, content/list.sql"),
        "{note}"
    );
}

#[test]
fn a_key_stays_private_to_its_owner() {
    let site = folder(&[("site.key", "x")]);
    let mode = fs::Permissions::from_mode(0o400);
    fs::set_permissions(site.path().join("site.key"), mode).unwrap();
    let copy = Copy::from(site);
    let meta = copy.out.path().join("site.key").metadata().unwrap();
    assert_eq!(meta.permissions().mode() & 0o777, 0o600);
}

#[test]
fn a_file_that_cannot_be_read_halfway_takes_everything_away_again() {
    let site = folder(&[("a.txt", "x"), ("z/b.txt", "x")]);
    let file = site.path().join("z/b.txt");
    fs::set_permissions(&file, fs::Permissions::from_mode(0o0)).unwrap();
    let error = error(&site);
    assert!(
        error.contains("cannot read") && error.contains("z/b.txt"),
        "{error}"
    );
}

#[test]
fn empty_folders_stay_and_those_of_php_go() {
    let copy = Copy::of(&[("assets/.gitignore", "x"), ("cache/ab/1.php", "<?php")]);
    assert_eq!(copy.files(), ["assets/"]);
}

#[test]
fn the_command_says_what_it_did() {
    let site = folder(&[("plugins/PicoRobots.php", "<?php")]);
    let place = tempfile::tempdir().unwrap();
    let run = || {
        let mut command = Command::new(env!("CARGO_BIN_EXE_alola"));
        command.arg("convert").arg("--root").arg(site.path());
        command.args(["--out", "copy"]).current_dir(place.path());
        command.output().unwrap()
    };
    let output = run();
    assert!(output.status.success(), "{output:?}");
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(
        text.starts_with("Copied the site to copy: 1 page and 3 other"),
        "{text}"
    );
    let notes = String::from_utf8(output.stderr).unwrap();
    assert!(
        notes.starts_with("note: keep the new file config/alola.yml"),
        "{notes}"
    );
    // The second time, it isn't empty.
    assert_eq!(run().status.code(), Some(1));
}

/// Runs the command, and gives what it wrote to stdout and stderr.
fn command(site: &Path) -> (String, String) {
    let place = tempfile::tempdir().unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_alola"));
    command.arg("convert").arg("--root").arg(site);
    command.arg("--out").arg(place.path().join("copy"));
    let output = command.output().unwrap();
    assert!(output.status.success(), "{output:?}");
    let text = |bytes| String::from_utf8(bytes).unwrap();
    (text(output.stdout), text(output.stderr))
}

fn mode(path: &Path) -> u32 {
    path.metadata().unwrap().permissions().mode() & 0o777
}

fn set_mode(path: &Path, mode: u32) {
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

/// It never looks the same twice, but the site can make it.
#[test]
fn a_page_that_only_the_site_can_make_is_an_error_also_if_it_is_random() {
    let site = folder(&[
        (
            "themes/default/index.twig",
            "{{ random(100000000) }}{% include 'part.php' %}",
        ),
        ("themes/default/part.php", "part"),
    ]);
    let error = error(&site);
    assert!(error.starts_with("content/index.md: "), "{error}");
    assert!(error.contains("part.php"), "{error}");
}

#[test]
fn pages_that_fail_in_both_are_named_with_their_reason() {
    let site = folder(&[
        ("content/a.md", "---\nTemplate: none\n---\n"),
        ("content/b.md", "---\nTemplate: bad\n---\n"),
        ("content/c.md", "---\nTemplate: bad\n---\n"),
        ("themes/default/bad.twig", "{{ nofunc() }}"),
        ("themes/default/index.twig", "fine"),
    ]);
    let (said, notes) = command(site.path());
    let line = |part: &str| notes.lines().find(|line| line.contains(part)).unwrap();
    assert!(
        line("nofunc").contains("content/b.md, content/c.md"),
        "{notes}"
    );
    assert!(line("none.twig").contains("content/a.md"), "{notes}");
    assert!(
        !notes.contains(&site.path().display().to_string()),
        "{notes}"
    );
    assert!(said.contains("3 pages can't be made"), "{said}");
    assert!(!said.contains("The pages are the same"), "{said}");
}

#[test]
fn a_page_that_fails_for_another_reason_is_an_error() {
    let site = folder(&[
        ("themes/default/index.twig", "{% include 'part.php' %}"),
        ("themes/default/part.php", "{{ nofunc() }}"),
    ]);
    let error = error(&site);
    assert!(error.contains("nofunc"), "{error}");
}

/// The reason has the name of the folder, which is another one in the copy.
#[test]
fn a_page_outside_can_fail_in_both() {
    let place = folder(&[
        ("site/config/config.yml", "content_dir: ../pages"),
        ("site/themes/default/index.twig", "{{ content }}"),
        ("pages/index.md", "Mine"),
        ("pages/bad.md", "---\na: [\n---\n"),
    ]);
    let out = tempfile::tempdir().unwrap();
    let made = convert(&place.path().join("site"), out.path()).unwrap();
    assert!(made.notes.join("\n").contains("bad.md"), "{:?}", made.notes);
}

#[test]
fn the_warnings_of_the_site_are_said() {
    let copy = Copy::of(&[("config/config.yml", "mine: 3")]);
    assert!(
        copy.notes()
            .contains("config/config.yml: unknown setting \"mine\"")
    );
    let warned = copy
        .notes()
        .contains(&copy.site.path().display().to_string());
    assert!(!warned, "{}", copy.notes());
}

#[test]
fn a_site_can_have_its_own_path_as_text() {
    let site = folder(&[(
        "themes/default/index.twig",
        "{{ config.mine }} {{ config.content_dir }} {{ config|json_encode }} {{ content }}",
    )]);
    let path = site.path().canonicalize().unwrap().display().to_string();
    write(
        site.path(),
        "config/config.yml",
        &format!("mine: {path}/content/x"),
    );
    write(
        site.path(),
        "content/index.md",
        &format!("It is in {path}, in {path}/content/."),
    );
    assert_eq!(Copy::from(site).made.unsteady, 0);
}

#[test]
fn a_difference_is_shown_as_it_is() {
    let site = folder(&[
        (
            "themes/default/index.twig",
            "a\n{{ config.content_dir }}{% include 'part.php' ignore missing %}",
        ),
        ("themes/default/part.php", "part"),
    ]);
    let path = site.path().canonicalize().unwrap().join("content");
    let error = error(&site);
    assert!(
        error.contains(&format!("Line 2 was `{}/part`", path.display())),
        "{error}"
    );
}

#[test]
fn php_is_told_by_the_last_ending_and_by_what_is_in_a_file() {
    let code = "text\n<?php echo 1;";
    let long = "x".repeat(70_000) + "<?= 1 ?>";
    let copy = Copy::of(&[
        ("a.inc", code),
        ("assets/guide.php8.pdf", code),
        ("content/how.md", "```\n<?php\n```\n"),
        ("content/index.php.png", "x"),
        ("long.html", &long),
        ("notes.md", code),
        ("script", code),
        ("themes/default/contact.php.twig", "x"),
        ("x.html", "<?PHP echo 1;"),
        ("xml.xml", "<?xml version='1.0'?>"),
        // These stay behind.
        (".user.ini", "x"),
        ("b.php", "x"),
        ("b.php.bak", "x"),
        ("b.php.old.2", "x"),
        ("b.php5~", "x"),
        ("b.phtml", "x"),
        ("b.PHP_old", "x"),
    ]);
    let wanted = [
        "a.inc",
        "assets/guide.php8.pdf",
        "content/how.md",
        "content/index.php.png",
        "long.html",
        "notes.md",
        "script",
        "themes/default/contact.php.twig",
        "x.html",
        "xml.xml",
    ];
    assert_eq!(copy.files(), wanted);
    let notes = &copy.made.notes;
    let note = |part: &str| notes.iter().find(|note| note.contains(part)).unwrap();
    assert!(
        note("PHP code").ends_with(": a.inc, long.html, script, x.html"),
        "{notes:?}"
    );
    let left = [
        ".user.ini",
        "b.PHP_old",
        "b.php",
        "b.php.bak",
        "b.php.old.2",
        "b.php5~",
        "b.phtml",
    ];
    let left = format!(":\n    {}", left.join("\n    "));
    assert!(note("aren't in the copy").ends_with(&left), "{notes:?}");
}

#[test]
fn a_folder_of_the_settings_is_made_whatever_is_in_it() {
    let other = tempfile::tempdir().unwrap();
    for is_link in [false, true] {
        let site = folder(&[]);
        let files = site.path().join("files");
        fs::create_dir(&files).unwrap();
        if is_link {
            symlink(other.path(), files.join("out")).unwrap();
        } else {
            fs::write(files.join("index.php"), "<?php").unwrap();
        }
        let config = format!("assets_dir: {}", files.display());
        write(site.path(), "config/config.yml", &config);
        assert_eq!(Copy::from(site).files(), ["config/config.yml", "files/"]);
    }
}

#[test]
fn folders_and_files_keep_their_rights_and_times() {
    let site = folder(&[
        ("private/k.txt", "x"),
        ("shut/a.txt", "x"),
        ("open/a.txt", "x"),
    ]);
    let at = |name: &str| site.path().join(name);
    let time = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000_000);
    let file = fs::File::options()
        .write(true)
        .open(at("private/k.txt"))
        .unwrap();
    file.set_modified(time).unwrap();
    set_mode(&at("private/k.txt"), 0o444);
    set_mode(&at("private"), 0o700);
    set_mode(&at("shut"), 0o500);
    set_mode(&at("open"), 0o775);
    set_mode(site.path(), 0o750);
    let place = tempfile::tempdir().unwrap();
    let out = place.path().join("copy");
    convert(site.path(), &out).unwrap();
    for (name, wanted) in [
        ("", 0o750),
        ("private", 0o700),
        ("private/k.txt", 0o644),
        ("shut", 0o700),
        ("open", 0o775),
    ] {
        assert_eq!(mode(&out.join(name)), wanted, "{name}");
    }
    let meta = out.join("private/k.txt").metadata().unwrap();
    assert_eq!(meta.modified().unwrap(), time);
    set_mode(&at("shut"), 0o700);

    // A folder that is there already isn't opened.
    let mine = place.path().join("mine");
    fs::create_dir(&mine).unwrap();
    set_mode(&mine, 0o700);
    convert(site.path(), &mine).unwrap();
    assert_eq!(mode(&mine), 0o700);
}

/// The rule closes the picture only while the PHP file is there.
#[test]
fn a_file_that_visitors_would_newly_get_is_an_error() {
    let site = folder(&[
        (
            ".htaccess",
            "RewriteEngine on\nRewriteCond %{REQUEST_FILENAME}.php -f\nRewriteRule ^assets/ - [F]\n",
        ),
        ("assets/a.png", "x"),
        ("assets/a.png.php", "<?php"),
    ]);
    let error = error(&site);
    assert!(
        error.contains("visitors") && error.contains("assets/a.png"),
        "{error}"
    );
}

/// One of two texts each time. A single second look would often not find the
/// same.
#[test]
fn a_page_with_few_random_texts_is_compared() {
    let names: Vec<String> = (0..30).map(|n| format!("content/p{n}.md")).collect();
    let mut files: Vec<(&str, &str)> = names.iter().map(|name| (&**name, "x")).collect();
    files.push(("themes/default/index.twig", "{{ random(1) }}"));
    assert_eq!(Copy::of(&files).made.notes, Vec::<String>::new());
}

#[test]
fn a_bad_place_for_the_copy_or_the_pages_is_named() {
    let place = folder(&[
        ("site/config/config.yml", "content_dir: ../pages"),
        ("site/themes/default/index.twig", "{{ content }}"),
        ("pages/index.md", "Mine"),
    ]);
    let site = place.path().join("site");
    let inside = place.path().join("pages/copy");
    let error = format!("{:#}", convert(&site, &inside).unwrap_err());
    assert!(error.contains("pages/copy is in the site's"), "{error}");
    assert!(!inside.exists());

    write(&site, "config/config.yml", "content_dir: ..");
    let out = tempfile::tempdir().unwrap();
    let error = format!("{:#}", convert(&site, out.path()).unwrap_err());
    assert!(error.contains("has the whole site in it"), "{error}");
}

#[test]
fn what_is_no_ordinary_file_is_named() {
    let site = folder(&[]);
    let _socket = std::os::unix::net::UnixListener::bind(site.path().join("s")).unwrap();
    let copy = Copy::from(site);
    assert_eq!(copy.files(), Vec::<String>::new());
    assert!(copy.notes().contains("s, which is no ordinary file"));
}

#[test]
fn what_may_be_the_owners_is_told_from_the_program() {
    let copy = Copy::of(&[
        ("config/config.yml", "x: 1"),
        ("config/config.yml.template", "x"),
        ("config/notes.txt", "x"),
        (
            "content/index.md",
            "<img src=\"/vendor/mine/a.png\"> <a href=\"/contact.php\">C</a>",
        ),
        ("contact.php", "<?php"),
        ("vendor/autoload.php", "<?php"),
        ("vendor/bootstrap.css", "x"),
        (
            "vendor/composer/installed.json",
            r#"[{"name": "twig\/twig"}]"#,
        ),
        ("vendor/mine/a.png", "x"),
        ("vendor/twig/twig/a", "x"),
    ]);
    let notes = &copy.made.notes;
    let note = |part: &str| notes.iter().find(|note| note.contains(part)).unwrap();
    let mine = ": config/notes.txt, vendor/bootstrap.css, vendor/mine/";
    assert!(note("may be yours").ends_with(mine), "{notes:?}");
    let program = ": config/config.yml.template, vendor/";
    assert!(note("belongs to").ends_with(program), "{notes:?}");
    let linked = note("link to");
    for part in [
        "contact.php (linked from content/index.md)",
        "vendor/mine/a.png (linked from content/index.md)",
    ] {
        assert!(linked.contains(part), "{linked}");
    }
}

#[test]
fn every_name_is_said() {
    let names: Vec<String> = (10..40).map(|n| format!("assets/key{n}.pem")).collect();
    let files: Vec<(&str, &str)> = names.iter().map(|name| (&**name, "x")).collect();
    let notes = Copy::of(&files).notes();
    for name in names {
        assert!(notes.contains(&name), "no {name} in {notes}");
    }
}

#[test]
fn a_linked_folder_in_the_content_gets_a_hint_once() {
    let other = tempfile::tempdir().unwrap();
    let site = folder(&[]);
    symlink(other.path(), site.path().join("content/far")).unwrap();
    let notes = Copy::from(site).notes();
    assert!(
        notes.contains("put the file or folder itself there"),
        "{notes}"
    );
    assert_eq!(notes.matches("content/far").count(), 1, "{notes}");
}

/// `alola build` then makes no export, and the copy is no better.
#[test]
fn a_theme_that_is_closed_is_said() {
    let copy = Copy::of(&[
        ("themes/default/.htaccess", "Deny from all"),
        ("themes/default/a.css", "x"),
    ]);
    assert!(
        copy.notes().contains("none of the theme's files"),
        "{}",
        copy.notes()
    );
}

#[test]
fn a_whole_path_in_braces_is_refused() {
    let site = folder(&[]);
    let content = site.path().join("content").display().to_string();
    write(
        site.path(),
        "config/config.yml",
        &format!("{{content_dir: '{content}'}}"),
    );
    let error = error(&site);
    assert!(error.contains("on a line of its own"), "{error}");
}

#[test]
fn pages_without_their_template_are_named_together_after_private_files() {
    let names: Vec<String> = (1..=8).map(|n| format!("content/p{n}.md")).collect();
    let mut files: Vec<(&str, &str)> = names
        .iter()
        .map(|name| (&**name, "---\nTemplate: noBlog\n---\n"))
        .collect();
    files.extend([
        ("content/one.md", "---\nTemplate: other\n---\n"),
        ("form.html", "<?php"),
        ("site.key", "x"),
    ]);
    let notes = Copy::of(&files).made.notes;
    assert_eq!(notes.len(), 4, "{notes:?}");
    assert!(notes[0].contains("look private"), "{notes:?}");
    assert!(
        notes[1].contains("visitors would see the code itself"),
        "{notes:?}"
    );
    // A long list has a line for each name.
    let wanted = "the theme has no template \"noBlog.twig\", so these 8 pages can't be made, \
                  neither from the site nor from the copy:\n    content/p1.md\n    content/p2.md\n";
    assert!(notes[2].starts_with(wanted), "{notes:?}");
    let wanted = "the theme has no template \"other.twig\", so this page can't be made, neither \
                  from the site nor from the copy: content/one.md";
    assert_eq!(notes[3], wanted);
}

/// The page for what isn't there isn't one of those that were copied.
#[test]
fn the_last_sentence_is_true_if_no_page_is_left() {
    let bad = ("themes/default/bad.twig", "{{ nofunc() }}");
    let page = "---\nTemplate: bad\n---\n";
    let said = |files: &[(&str, &str)]| {
        let (said, notes) = command(folder(files).path());
        // One fault is said once.
        assert_eq!(notes.matches("nofunc").count(), 1, "{notes}");
        said.trim_end()
            .split_once("other files. ")
            .unwrap()
            .1
            .to_owned()
    };
    let none = said(&[("themes/default/index.twig", bad.1)]);
    assert_eq!(
        none,
        "1 page can't be made, neither from the site nor from the copy."
    );
    let one = said(&[bad, ("content/a.md", page)]);
    let end = "The other one is the same as before, and needs neither Pico nor PHP";
    assert_eq!(one, format!("{none} {end}"));
    let more = said(&[bad, ("content/a.md", page), ("content/b.md", "x")]);
    let end = "All others are the same as before, and need neither Pico nor PHP";
    assert_eq!(more, format!("{none} {end}"));
}

/// The folders that the copy adds something to can be new.
#[test]
fn others_can_read_the_new_files() {
    let copy = Copy::of(&[("plugins/PicoRobots.php", "<?php")]);
    let mode = |path: &Path| path.metadata().unwrap().permissions().mode() & 0o777;
    let site = mode(copy.site.path());
    for (name, wanted) in [("config", site), ("config/alola.yml", site & 0o666)] {
        assert_eq!(mode(&copy.out.path().join(name)), wanted, "{name}");
    }
    let site = folder(&[("plugins/PicoRobots.php", "<?php")]);
    fs::set_permissions(site.path(), fs::Permissions::from_mode(0o755)).unwrap();
    let copy = Copy::from(site);
    assert_eq!(mode(&copy.out.path().join("config")), 0o755);
    assert_eq!(mode(&copy.out.path().join("config/alola.yml")), 0o644);
}

/// What a link to a folder needs, and what the pages in such folders need.
#[test]
fn what_is_linked_through_a_folder_counts_as_linked() {
    let copy = Copy::of(&[
        ("content/index.md", "[a](/cv) [b](/tool/) [c](/door)"),
        (
            "cv/index.html",
            "<a href=send.php>a</a><a href=../deep/>b</a>",
        ),
        ("cv/send.php", "<?php"),
        ("cv/never.php", "<?php"),
        ("deep/index.htm", "<link rel=stylesheet href=a.css>"),
        ("deep/a.css", "a { b: url(b.php) }"),
        ("deep/b.php", "<?php"),
        ("tool/index.php", "<?php"),
        ("tool/a.jpg", "x"),
        ("door/index.php", "<?php"),
        ("other/index.html", "<a href=/cv/never.php>x</a>"),
    ]);
    let notes = copy.notes();
    let note = copy
        .made
        .notes
        .iter()
        .find(|note| note.starts_with("pages link to these"));
    let note = note.unwrap_or_else(|| panic!("{notes}"));
    for wanted in [
        "cv/send.php (linked from cv/index.html)",
        "deep/b.php (linked from deep/a.css)",
        "door/index.php (linked from content/index.md)",
        "tool/index.php (linked from content/index.md)",
    ] {
        assert!(note.contains(wanted), "{wanted}\n{note}");
    }
    assert!(!note.contains("never"), "{note}");
}

/// Everything that an export can have at once.
#[test]
fn a_copy_builds_to_the_same_files() {
    let site = folder(&[
        (
            "config/config.yml",
            "base_url: https://old.example/\nRssMaker.enabled: true\n",
        ),
        ("plugins/PicoRobots.php", "<?php"),
        ("plugins/RssMaker.php", "<?php"),
        ("content/index.md", "[a](/cv) [b](/closed/) é"),
        (
            "content/news.md",
            "---\nTitle: Né\nDate: 2020-01-01\n---\nx",
        ),
        ("content/cv.md", "The page"),
        (
            "cv/index.html",
            "<link rel=stylesheet href=cv.css><a href=cv.pdf>é</a>",
        ),
        ("cv/cv.css", "a { b: url(_c.png) }"),
        ("cv/_c.png", "x"),
        ("cv/cv.pdf", "x"),
        ("cv/other.pdf", "x"),
        ("closed/index.html", "x"),
        ("closed/.htaccess", "Require all denied"),
        (
            "themes/default/index.twig",
            "<html><head><title>é</title></head>{{ content }}</html>",
        ),
    ]);
    let copy = Copy::from(site);
    for address in [None, Some("https://new.example/below")] {
        let [before, after] = [&copy.site, &copy.out].map(|root| {
            let out = tempfile::tempdir().unwrap();
            let report = build(root.path(), out.path(), address);
            assert_eq!(report.error, None);
            let all = files(out.path()).into_iter();
            let all = all.map(|name| (fs::read(out.path().join(&name)).unwrap(), name));
            all.collect::<Vec<_>>()
        });
        let names: Vec<&str> = before.iter().map(|(_, name)| &**name).collect();
        for name in ["cv/index.html", "cv/_c.png", "cv/cv.pdf"] {
            assert!(names.contains(&name), "{names:?}");
        }
        for name in ["feed/index.html", "robots.txt", "sitemap.xml"] {
            assert_eq!(names.contains(&name), address.is_some(), "{names:?}");
        }
        assert!(
            !names
                .iter()
                .any(|name| name.contains("closed") || name.contains("other"))
        );
        let front = before
            .iter()
            .find(|(_, name)| name == "index.html")
            .unwrap();
        assert!(String::from_utf8_lossy(&front.0).contains("<meta charset"));
        assert!(before == after, "{names:?}");
    }
}
