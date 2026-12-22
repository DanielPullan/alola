//! `alola convert`: a copy of a site without Pico and PHP.
#![cfg(unix)]

mod support;

use std::collections::BTreeSet;
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::Path;
use std::process::Command;

use alola::export::{Converted, convert};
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
    ("config/more.yml", "site_title: Two\nmine: 3\n"),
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
        "{{ site_title }} {{ config.mine }} {{ content }}{% for p in pages %} {{ p.id }}{% endfor %}",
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
    assert!(notes[3].contains("contact.php; themes/default/functions.php"));
    assert!(notes[4].ends_with(": plugins/"), "{notes:?}");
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
    assert_eq!(copy.made.notes.len(), 1, "{:?}", copy.made.notes);
    assert!(copy.notes().ends_with("compared: content/dice.md"));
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
        note.ends_with(": .env; backup/; content/list.sql"),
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
