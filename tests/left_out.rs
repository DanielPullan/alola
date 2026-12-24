//! Parts of a Pico site that Alola leaves out give a warning.

mod support;

use alola::site::Site;
use support::{folder, site, write};

/// The warnings with `part` in them.
fn with<'a>(site: &'a Site, part: &str) -> Vec<&'a String> {
    site.warnings.iter().filter(|w| w.contains(part)).collect()
}

/// Everything which comes with Pico, and what is served anyway.
const STOCK: &[(&str, &str)] = &[
    ("index.php", ""),
    ("index.php.dist", ""),
    ("README.md", ""),
    ("CHANGELOG.md", ""),
    ("CONTRIBUTING.md", ""),
    ("LICENSE.md", ""),
    ("composer.json", ""),
    ("composer.lock", ""),
    ("composer.phar", ""),
    (".htaccess", ""),
    (".git/config", ""),
    ("lib/Pico.php", ""),
    ("vendor/autoload.php", ""),
    ("content-sample/index.md", ""),
    ("config/config.yml.template", ""),
    ("plugins/DummyPlugin.php", ""),
    ("plugins/.gitignore", ""),
    ("assets/a.png", ""),
    ("themes/other/a.css", ""),
    ("notes.txt~", ""),
];

#[test]
fn a_stock_site_gives_no_warning() {
    let site = site(STOCK);
    assert!(site.warnings.is_empty(), "{:?}", site.warnings);
}

#[test]
fn plugins_are_named() {
    let files = [
        ("plugins/PicoMail.php", ""),
        ("plugins/10-Search/Search.php", ""),
        ("plugins/index.html", ""),
        ("plugins/Off/Off.php", ""),
        ("plugins/OffToo.php", ""),
        (
            "config/a.yml",
            "Off.enabled: false\nOffToo: {enabled: false}",
        ),
    ];
    let site = site(&[STOCK, &files].concat());
    let found = with(&site, "plugins/");
    assert_eq!(found.len(), 1, "{:?}", site.warnings);
    assert!(found[0].contains("aren't run"), "{found:?}");
    assert!(found[0].ends_with(": PicoMail, Search"), "{found:?}");
}

#[test]
fn pico_deprecated_has_a_word_of_its_own() {
    let site = site(&[("plugins/PicoDeprecated/PicoDeprecated.php", "")]);
    assert_eq!(site.warnings.len(), 1, "{:?}", site.warnings);
    assert!(site.warnings[0].contains("PicoDeprecated"));
    assert!(!site.warnings[0].contains("aren't run"));
    assert!(site.warnings[0].contains("Themes for older versions work"));
}

#[test]
fn files_which_a_web_server_would_send_are_named() {
    let files = [
        ("favicon.ico", ""),
        ("robots.txt", ""),
        ("images/a.png", ""),
        ("contact.php", ""),
    ];
    let site = site(&[STOCK, &files].concat());
    assert_eq!(site.warnings.len(), 2, "{:?}", site.warnings);
    let sent = with(&site, "assets/");
    assert!(
        sent[0].contains(": favicon.ico, images/, robots.txt (hint: "),
        "{sent:?}"
    );
    assert!(sent[0].contains("web server"), "{sent:?}");
    // Whoever moves them has to change the links too.
    let moved = "/images/a.jpg becomes /assets/images/a.jpg";
    assert!(sent[0].contains(moved), "{sent:?}");
    assert_eq!(with(&site, ": contact.php").len(), 1);
}

#[test]
fn many_files_in_the_root_do_not_flood_the_log() {
    let names: Vec<String> = (10..40).map(|n| format!("{n}.txt")).collect();
    let files: Vec<(&str, &str)> = names.iter().map(|name| (&**name, "")).collect();
    let site = site(&files);
    assert_eq!(site.warnings.len(), 1, "{:?}", site.warnings);
    let warning = &site.warnings[0];
    assert!(warning.contains("10.txt") && warning.contains("19.txt"));
    assert!(warning.contains("and 20 more"), "{warning}");
    assert!(!warning.contains("20.txt"), "{warning}");
}

#[test]
fn the_folders_in_the_settings_decide() {
    let moved = site(&[
        (
            "config/config.yml",
            "assets_dir: pub/files\ncontent_dir: pages",
        ),
        ("pages/index.md", "a"),
        ("pub/files/a.png", ""),
        ("assets/a.png", ""),
    ]);
    assert_eq!(moved.warnings.len(), 1, "{:?}", moved.warnings);
    assert!(
        moved.warnings[0].contains(": assets/ ("),
        "{:?}",
        moved.warnings
    );

    // Then the pages are among the other files.
    let whole = site(&[
        ("config/config.yml", "content_dir: ."),
        ("index.md", "a"),
        ("blog/index.md", "a"),
        ("favicon.ico", ""),
    ]);
    assert_eq!(whole.warnings.len(), 1, "{:?}", whole.warnings);
    assert!(
        whole.warnings[0].contains(": favicon.ico ("),
        "{:?}",
        whole.warnings
    );
}

/// What didn't change is the same line again, which a reload doesn't log.
#[test]
fn a_reload_finds_the_same_and_what_is_new() {
    let root = folder(&[
        ("favicon.ico", ""),
        ("plugins/A.php", ""),
        ("content/a.md", "<div>"),
    ]);
    let old = Site::load(root.path()).unwrap();
    assert_eq!(old.warnings.len(), 3, "{:?}", old.warnings);
    assert_eq!(old.reload().unwrap().warnings, old.warnings);
    write(root.path(), "plugins/B.php", "");
    let new = old.reload().unwrap();
    let news: Vec<_> = new
        .warnings
        .iter()
        .filter(|w| !old.warnings.contains(w))
        .collect();
    assert_eq!(news.len(), 1, "{news:?}");
    assert!(news[0].ends_with(": A, B"), "{news:?}");
}

#[cfg(unix)]
#[test]
fn a_linked_page_is_named_at_the_start() {
    let root = folder(&[("content/a.md", "a")]);
    std::os::unix::fs::symlink("a.md", root.path().join("content/b.md")).unwrap();
    let site = Site::load(root.path()).unwrap();
    assert_eq!(site.warnings.len(), 1, "{:?}", site.warnings);
    assert!(site.warnings[0].contains("content/b.md: "));
}

/// People do keep their pages elsewhere, but nobody should publish them unawares.
#[test]
fn pages_from_outside_the_site_are_named_at_the_start() {
    let other = tempfile::tempdir().unwrap();
    write(other.path(), "index.md", "from afar");
    let real = other.path().canonicalize().unwrap();
    let real = support::shown(&real).replace("//?/", "");
    let check = |site: Site| {
        assert!(support::get(&site, "/").body.contains("from afar"));
        assert_eq!(site.warnings.len(), 1, "{:?}", site.warnings);
        let warning = &site.warnings[0];
        assert!(
            warning.contains(&real) && warning.contains("outside"),
            "{warning}"
        );
    };
    let setting = format!("content_dir: '{}'", support::shown(other.path()));
    let theme = ("themes/default/index.twig", "{{ content }}");
    check(site(&[theme, ("config/config.yml", &setting)]));
    #[cfg(unix)]
    {
        let root = folder(&[theme]);
        std::fs::remove_dir_all(root.path().join("content")).unwrap();
        std::os::unix::fs::symlink(other.path(), root.path().join("content")).unwrap();
        check(Site::load(root.path()).unwrap());
        // A link within the site says nothing.
        let root = folder(&[theme, ("pages/index.md", "x")]);
        std::fs::remove_dir_all(root.path().join("content")).unwrap();
        std::os::unix::fs::symlink("pages", root.path().join("content")).unwrap();
        assert_eq!(Site::load(root.path()).unwrap().warnings, [] as [&str; 0]);
    }
}
