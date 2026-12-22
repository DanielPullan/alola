//! Reads a site again while it is in use. The timing and the choice of what
//! matters are tested in `src/watch.rs`, without real changes to files.

mod support;

use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use alola::site::Site;
use alola::watch::{Watching, watch};
use arc_swap::ArcSwap;
use support::{folder, get, write};
use tempfile::TempDir;

/// How long a change may take. It is this long for a very busy machine.
const LIMIT: Duration = Duration::from_secs(30);

/// Longer than a change normally takes, to show that nothing happens.
const PAUSE: Duration = Duration::from_millis(1500);

struct Watched {
    dir: TempDir,
    site: Arc<ArcSwap<Site>>,
    _watching: Watching,
}

fn watched(files: &[(&str, &str)]) -> Watched {
    watched_at(folder(files), "")
}

/// The site is in the folder `name` of `dir`.
fn watched_at(dir: TempDir, name: &str) -> Watched {
    let root = dir.path().join(name);
    let site = Arc::new(ArcSwap::from_pointee(Site::load(&root).unwrap()));
    let _watching = watch(root, site.clone()).unwrap();
    Watched {
        dir,
        site,
        _watching,
    }
}

impl Watched {
    fn path(&self, name: &str) -> std::path::PathBuf {
        self.dir.path().join(name)
    }

    fn write(&self, name: &str, text: &str) {
        write(self.dir.path(), name, text);
    }

    /// As many editors save.
    fn replace(&self, name: &str, text: &str) {
        let new = format!("{name}.new");
        self.write(&new, text);
        fs::rename(self.path(&new), self.path(name)).unwrap();
    }

    fn body(&self, url: &str) -> String {
        get(&self.site.load(), url).body
    }

    fn wait_for(&self, url: &str, wanted: &str) {
        let is_there = || self.body(url).contains(wanted);
        wait_until(is_there, || {
            format!("{url} has no {wanted:?}: {}", self.body(url))
        });
    }

    /// Waits until no change is on its way any more. macOS also reports what
    /// happened just before the start.
    fn settle(&self) -> Arc<Site> {
        let mut site = self.site.load_full();
        loop {
            std::thread::sleep(PAUSE);
            let now = self.site.load_full();
            if Arc::ptr_eq(&site, &now) {
                return site;
            }
            site = now;
        }
    }
}

fn wait_until(is_done: impl Fn() -> bool, why: impl Fn() -> String) {
    let start = Instant::now();
    while !is_done() {
        assert!(start.elapsed() < LIMIT, "{}", why());
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn content_edit_is_picked_up() {
    let site = watched(&[("content/about.md", "Old")]);
    site.write("content/about.md", "Changed");
    site.wait_for("/about", "Changed");
    site.replace("content/about.md", "Again");
    site.wait_for("/about", "Again");
    site.write("content/new.md", "New");
    site.wait_for("/new", "New");
    fs::remove_file(site.path("content/new.md")).unwrap();
    site.wait_for("/new", "Error 404");
}

#[test]
fn bad_edit_keeps_last_good_theme() {
    let site = watched(&[]);
    site.write("themes/default/index.twig", "{{ a matches 'x' }}");
    std::thread::sleep(Duration::from_secs(1));
    assert_eq!(get(&site.site.load(), "/").body, "<p>Welcome</p>");
    site.write("content/index.md", "Edited");
    site.wait_for("/", "<p>Edited</p>");
    site.write("themes/default/index.twig", "new {{ content }}");
    site.wait_for("/", "new <p>Edited</p>");
}

#[test]
fn a_site_with_broken_settings_stays_as_it_was() {
    let site = watched(&[("config/config.yml", "site_title: Old")]);
    site.write("themes/default/index.twig", "{{ site_title }}{{ content }}");
    site.wait_for("/", "Old");
    site.write("config/config.yml", "a: [");
    site.write("content/index.md", "Edited");
    std::thread::sleep(PAUSE);
    assert_eq!(site.body("/"), "Old<p>Welcome</p>");
    site.replace("config/config.yml", "site_title: New");
    site.wait_for("/", "New<p>Edited</p>");
}

#[test]
fn folders_which_are_made_later_are_noticed() {
    let site = watched(&[("themes/default/index.twig", "{{ site_title }}")]);
    site.write("config/config.yml", "site_title: Made");
    site.wait_for("/", "Made");
    site.write("config/config.yml", "site_title: Changed");
    site.wait_for("/", "Changed");

    let before = site.settle();
    site.write("assets/a.txt", "a");
    let is_new = || !Arc::ptr_eq(&before, &site.site.load());
    wait_until(is_new, || "the assets are not noticed".into());
}

#[test]
fn other_places_in_new_settings_are_watched_too() {
    let site = watched(&[]);
    let other = tempfile::tempdir().unwrap();
    write(other.path(), "pages/index.md", "Other");
    let settings = format!("content_dir: {}/pages\ntheme: new", other.path().display());
    // The theme isn't there yet, so this fails at first.
    site.write("config/config.yml", &settings);
    site.write("themes/new/pico-theme.yml", "api_version: 3");
    site.write("themes/new/index.twig", "new {{ content }}");
    site.wait_for("/", "new <p>Other</p>");
    write(other.path(), "pages/index.md", "Edited");
    site.wait_for("/", "new <p>Edited</p>");

    fs::remove_dir_all(other.path().join("pages")).unwrap();
    std::thread::sleep(PAUSE);
    assert_eq!(site.body("/"), "new <p>Edited</p>");
    write(other.path(), "pages/index.md", "Back");
    site.wait_for("/", "new <p>Back</p>");
}

#[test]
fn a_folder_which_is_replaced_is_still_watched() {
    let site = watched(&[("content/sub/page.md", "Old")]);
    for (round, folder) in ["content", "content/sub", "content", "content/sub"]
        .into_iter()
        .enumerate()
    {
        // By another folder of that name.
        write(site.dir.path(), "next/index.md", "Next");
        write(site.dir.path(), "next/sub/page.md", "Next");
        write(site.dir.path(), "next/page.md", "Next");
        let old = site.path(&format!("old{round}"));
        fs::rename(site.path(folder), &old).unwrap();
        fs::rename(site.path("next"), site.path(folder)).unwrap();
        site.wait_for("/sub/page", "Next");
        // A change to the old one means nothing, and one to the new does.
        write(&old, "page.md", "Wrong");
        site.write("content/sub/page.md", &format!("Edited {round}"));
        site.wait_for("/sub/page", &format!("Edited {round}"));

        // By a new one, perhaps with the same number on the disk.
        fs::remove_dir_all(site.path(folder)).unwrap();
        site.write("content/index.md", "Made");
        site.write("content/sub/page.md", &format!("Made {round}"));
        site.wait_for("/sub/page", &format!("Made {round}"));
        site.write("content/sub/page.md", &format!("Last {round}"));
        site.wait_for("/sub/page", &format!("Last {round}"));
    }
}

#[test]
fn new_folders_are_watched() {
    let site = watched(&[]);
    site.write("content/a/b/c.md", "Made");
    site.wait_for("/a/b/c", "Made");
    site.write("content/a/b/c.md", "Edited");
    site.wait_for("/a/b/c", "Edited");
    fs::rename(site.path("content/a"), site.path("content/z")).unwrap();
    site.wait_for("/z/b/c", "Edited");
    site.wait_for("/a/b/c", "Error 404");
    site.write("content/z/b/c.md", "Again");
    site.wait_for("/z/b/c", "Again");
    fs::rename(site.path("content/z"), site.path("away")).unwrap();
    site.wait_for("/z/b/c", "Error 404");
}

/// Servers often have a link `current` to the newest release.
#[cfg(unix)]
#[test]
fn a_site_whose_link_is_moved_is_read_from_there() {
    use std::os::unix::fs::symlink;
    let dir = tempfile::tempdir().unwrap();
    for name in ["r1", "r2"] {
        write(dir.path(), &format!("{name}/content/index.md"), name);
        let theme = format!("{name}/themes/default");
        write(dir.path(), &format!("{theme}/index.twig"), "{{ content }}");
        let settings = format!("{theme}/pico-theme.yml");
        write(dir.path(), &settings, "api_version: 3");
    }
    symlink("r1", dir.path().join("current")).unwrap();
    let site = watched_at(dir, "current");
    assert_eq!(site.body("/"), "<p>r1</p>");
    symlink("r2", site.path("next")).unwrap();
    fs::rename(site.path("next"), site.path("current")).unwrap();
    site.wait_for("/", "r2");
    site.write("r2/content/index.md", "Edited");
    site.wait_for("/", "Edited");
}

#[test]
fn what_does_not_matter_is_ignored() {
    let site = watched(&[
        ("assets/a.css", "a"),
        ("config/config.yml", "site_title: A"),
        ("themes/default/style.css", "a"),
        ("themes/default/img/a.png", "a"),
        ("content/photo.jpg", "a"),
    ]);
    site.write("content/index.md", "Edited");
    site.wait_for("/", "Edited");
    let before = site.settle();
    for name in [
        "assets/a.css",
        "assets/sub/new.md",
        "themes/default/style.css",
        "themes/default/img/a.png",
        "themes/default/new.js",
        "content/photo.jpg",
        "content/.index.md.swp",
        "content/index.md~",
        "content/#index.md#",
        "content/.DS_Store",
        "config/.config.yml.swp",
        "config/notes.txt",
        "notes.md",
        ".git/index",
        "node_modules/a.md",
        "vendor/a.twig",
    ] {
        site.write(name, "changed");
    }
    site.replace("themes/default/style.css", "again");
    fs::remove_file(site.path("themes/default/img/a.png")).unwrap();
    read_all(site.dir.path());
    std::thread::sleep(PAUSE);
    assert!(Arc::ptr_eq(&before, &site.site.load()), "it was read again");
}

fn read_all(dir: &Path) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            read_all(&path);
        } else {
            fs::read(path).unwrap();
        }
    }
}

/// As `git checkout` and rsync do.
#[test]
fn many_changes_at_once_all_arrive() {
    let site = watched(&[]);
    for round in 0..3 {
        for n in 0..300 {
            let name = format!("content/f{}/p{n}.md", n % 20);
            let _ = fs::remove_file(site.path(&name));
            site.write(&name, "");
            site.replace(&name, &format!("round {round}"));
        }
        if round == 1 {
            fs::remove_dir_all(site.path("content/f7")).unwrap();
        }
    }
    let is_done = || {
        let site = site.site.load();
        let is_last = |n: usize| {
            let page = get(&site, &format!("/f{}/p{n}", n % 20));
            page.body.contains("round 2")
        };
        site.pages.len() == 301 && (0..300).all(is_last)
    };
    wait_until(is_done, || {
        format!("{} pages", site.site.load().pages.len())
    });
}

#[test]
fn nothing_is_read_any_more_once_the_guard_is_gone() {
    let Watched {
        dir,
        site,
        _watching,
    } = watched(&[]);
    drop(_watching);
    let before = site.load_full();
    write(dir.path(), "content/index.md", "Edited");
    std::thread::sleep(PAUSE);
    assert!(Arc::ptr_eq(&before, &site.load()));
}

// From here on nothing is watched. These are about what `Site::reload` keeps.

#[test]
fn only_a_newly_broken_template_keeps_the_theme() {
    let root = folder(&[
        ("themes/default/other.twig", "{{ a matches 'x' }}"),
        ("content/other.md", "---\nTemplate: other\n---\n"),
    ]);
    let root = root.path();
    let site = Site::load(root).unwrap();
    assert_eq!(get(&site, "/other").status, 500);

    // This one was broken before, so it holds up nothing.
    write(root, "themes/default/index.twig", "1 {{ content }}");
    let site = site.reload().unwrap();
    assert_eq!(get(&site, "/").body, "1 <p>Welcome</p>");
    assert!(!site.keeps_theme());

    write(root, "themes/default/index.twig", "2 {{ content }}");
    write(root, "themes/default/new.twig", "\n{{ a matches 'x' }}");
    write(root, "content/index.md", "Edited");
    let site = site.reload().unwrap();
    assert_eq!(get(&site, "/").body, "1 <p>Edited</p>");
    assert!(site.keeps_theme());
    let warnings = site.warnings.join("\n");
    for part in ["new.twig:2:", "(hint: ", "stays in use"] {
        assert!(warnings.contains(part), "no {part} in {warnings}");
    }
    // Also the time after that.
    let site = site.reload().unwrap();
    assert_eq!(get(&site, "/").body, "1 <p>Edited</p>");
    assert_eq!(site.warnings.join("\n"), warnings);

    write(root, "themes/default/new.twig", "");
    let site = site.reload().unwrap();
    assert_eq!(get(&site, "/").body, "2 <p>Edited</p>");
    assert!(!site.keeps_theme());
}

#[test]
fn a_kept_theme_keeps_its_own_settings_and_gets_the_new_ones_of_the_site() {
    let index = "{{ theme_url }} {{ config.theme }} {{ config.theme_config.own }} \
                 {{ config.theme_config.set }} {{ meta.logo }} {{ site_title }}";
    let theme = "api_version: 3\ntheme_config:\nown: old\nset: old\nmeta: { Logo: logo }";
    let root = folder(&[
        ("themes/default/index.twig", index),
        ("themes/default/pico-theme.yml", theme),
        ("content/index.md", "---\nLogo: l.png\n---\n"),
        ("config/config.yml", "site_title: <"),
    ]);
    let root = root.path();
    let site = Site::load(root).unwrap();
    let wanted = "http://x/themes/default default old old l.png &lt;";
    assert_eq!(get(&site, "/").body, wanted);

    // Another theme with a broken template has no last good version.
    write(root, "themes/b/index.twig", "{{ a matches 'x' }}");
    write(root, "themes/b/pico-theme.yml", "api_version: 3\nown: b");
    write(root, "themes/default/pico-theme.yml", "api_version: 3");
    let settings =
        "site_title: <\ntheme: b\ntheme_config: { set: new }\ntwig_config: { autoescape: false }";
    write(root, "config/config.yml", settings);
    let site = site.reload().unwrap();
    assert!(site.keeps_theme());
    let wanted = "http://x/themes/default default old new l.png <";
    assert_eq!(get(&site, "/").body, wanted);

    write(root, "themes/b/index.twig", "{{ theme_url }}");
    let site = site.reload().unwrap();
    assert_eq!(get(&site, "/").body, "http://x/themes/b");
}

#[test]
fn a_reload_shows_a_broken_page_and_updates_the_rest() {
    let root = folder(&[("content/a.md", "Old"), ("content/b.md", "Old")]);
    let site = Site::load(root.path()).unwrap();
    write(root.path(), "content/a.md", "---\na: [\n---\n");
    write(root.path(), "content/b.md", "New");
    let site = site.reload().unwrap();
    let page = get(&site, "/a");
    assert_eq!(page.status, 500);
    assert!(page.body.contains("content/a.md:2"), "{}", page.body);
    assert_eq!(get(&site, "/b").body, "<p>New</p>");
}

/// The files of a theme are those of the templates in use.
#[cfg(unix)]
#[tokio::test]
async fn a_kept_theme_keeps_its_files() {
    use axum::body::{Body, to_bytes};
    use axum::http::Request;
    use tower::ServiceExt;

    let root = folder(&[
        ("config/config.yml", "theme: current"),
        ("themes/v1/index.twig", "1"),
        ("themes/v1/pico-theme.yml", "api_version: 3"),
        ("themes/v1/a.css", "one"),
        ("themes/v2/index.twig", "{{ a matches 'x' }}"),
        ("themes/v2/pico-theme.yml", "api_version: 3"),
        ("themes/v2/a.css", "two"),
    ]);
    let link = root.path().join("themes/current");
    std::os::unix::fs::symlink("v1", &link).unwrap();
    let mut site = Site::load(root.path()).unwrap();
    fs::remove_file(&link).unwrap();
    std::os::unix::fs::symlink("v2", &link).unwrap();
    for (template, wanted) in [("{{ a matches 'x' }}", ["1", "one"]), ("2", ["2", "two"])] {
        write(root.path(), "themes/v2/index.twig", template);
        site = site.reload().unwrap();
        let shared = Arc::new(ArcSwap::from_pointee(site));
        for (url, wanted) in ["/", "/themes/current/a.css"].into_iter().zip(wanted) {
            let request = Request::get(url).body(Body::empty()).unwrap();
            let response = alola::server::router(shared.clone()).oneshot(request).await;
            let body = to_bytes(response.unwrap().into_body(), 100).await.unwrap();
            assert_eq!(body, wanted, "{url}");
        }
        site = Site::load(root.path()).unwrap();
    }
}
