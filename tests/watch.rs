//! Reads a site again while it is in use. The timing and the choice of what
//! matters are tested in `src/watch.rs`, without real changes to files.

mod support;

use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use alola::site::Site;
use alola::watch::{Watching, watch};
use arc_swap::ArcSwap;
use support::{folder, get, patiently, write};
use tempfile::TempDir;

/// How long a change may take. It is this long for a very busy machine.
const LIMIT: Duration = Duration::from_secs(30);

/// Longer than a change normally takes, to show that nothing happens.
const PAUSE: Duration = Duration::from_millis(1500);

/// How to get a theme which is held back.
const HINT: &str = "a restart takes the new theme as it is";

const BROKEN: &str = "{{ a matches 'x' }}";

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
        rename(self.path(&new), self.path(name));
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

fn rename(from: impl AsRef<Path>, to: impl AsRef<Path>) {
    patiently(|| fs::rename(&from, &to));
}

fn remove_folder(folder: impl AsRef<Path>) {
    patiently(|| match fs::remove_dir_all(&folder) {
        // The rest of it went away in the meantime.
        Err(e) if cfg!(windows) && e.kind() == ErrorKind::NotFound => Ok(()),
        result => result,
    });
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
    patiently(|| fs::remove_file(site.path("content/new.md")));
    site.wait_for("/new", "Error 404");
}

#[test]
fn bad_edit_keeps_last_good_theme() {
    let site = watched(&[]);
    site.write("themes/default/index.twig", "{{ a matches 'x' }}");
    // So the broken theme was read, and is not in use.
    let is_kept = || site.site.load().keeps_theme();
    wait_until(is_kept, || "the edit is not noticed".into());
    assert_eq!(site.body("/"), "<p>Welcome</p>");
    site.write("content/index.md", "Edited");
    site.wait_for("/", "<p>Edited</p>");
    site.write("themes/default/index.twig", "new {{ content }}");
    site.wait_for("/", "new <p>Edited</p>");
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

    remove_folder(other.path().join("pages"));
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
        rename(site.path(folder), &old);
        rename(site.path("next"), site.path(folder));
        site.wait_for("/sub/page", "Next");
        // A change to the old one means nothing, and one to the new does.
        write(&old, "page.md", "Wrong");
        site.write("content/sub/page.md", &format!("Edited {round}"));
        site.wait_for("/sub/page", &format!("Edited {round}"));

        // By a new one, perhaps with the same number on the disk.
        remove_folder(site.path(folder));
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
    rename(site.path("content/a"), site.path("content/z"));
    site.wait_for("/z/b/c", "Edited");
    site.wait_for("/a/b/c", "Error 404");
    site.write("content/z/b/c.md", "Again");
    site.wait_for("/z/b/c", "Again");
    rename(site.path("content/z"), site.path("away"));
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
    rename(site.path("next"), site.path("current"));
    site.wait_for("/", "r2");
    site.write("r2/content/index.md", "Edited");
    site.wait_for("/", "Edited");
}

/// Kubernetes puts settings into a site like this.
#[cfg(unix)]
#[test]
fn settings_behind_a_link_are_watched() {
    use std::os::unix::fs::symlink;
    let root = folder(&[
        ("themes/default/index.twig", "{{ site_title }}"),
        ("config/..one/config.yml", "site_title: One"),
        ("config/..two/config.yml", "site_title: Two"),
    ]);
    let config = root.path().join("config");
    symlink("..one", config.join("..data")).unwrap();
    symlink("..data/config.yml", config.join("config.yml")).unwrap();
    let site = watched_at(root, "");
    assert_eq!(site.body("/"), "One");
    symlink("..two", config.join("..next")).unwrap();
    rename(config.join("..next"), config.join("..data"));
    site.wait_for("/", "Two");
    site.write("config/..two/config.yml", "site_title: Edited");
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
    // A late change from before could still come in between, but not each time.
    // What matters would do so every time.
    let is_ignored = (0..5).any(|round| {
        let before = site.settle();
        change_what_does_not_matter(&site, &format!("changed {round}"));
        std::thread::sleep(PAUSE);
        Arc::ptr_eq(&before, &site.site.load())
    });
    assert!(is_ignored, "it was read again");
}

fn change_what_does_not_matter(site: &Watched, text: &str) {
    site.write("themes/default/img/a.png", "a");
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
        site.write(name, text);
    }
    site.replace("themes/default/style.css", "again");
    patiently(|| fs::remove_file(site.path("themes/default/img/a.png")));
    read_all(site.dir.path());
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

#[test]
fn a_scheduled_post_shows_when_its_time_comes() {
    let time = jiff::Timestamp::now() + jiff::SignedDuration::from_secs(6);
    let time = time.strftime("%Y-%m-%d %H:%M:%S");
    let site = watched(&[
        ("config/z.yml", "alola_plugins: [ScheduledPosts]"),
        (
            "content/post.md",
            &format!("---\nDate: {time}\n---\nAt last"),
        ),
    ]);
    assert_eq!(get(&site.site.load(), "/post").status, 404);
    site.wait_for("/post", "At last");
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
            remove_folder(site.path("content/f7"));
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
    // A reload that is still running may end first. The thread for it has the site
    // too, so once nobody else has it, the thread is gone.
    wait_until(
        || Arc::strong_count(&site) == 1,
        || "the thread that reads the site goes on".into(),
    );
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
    // Whether to escape was decided for the other theme.
    let wanted = "http://x/themes/default default old new l.png &lt;";
    assert_eq!(get(&site, "/").body, wanted);

    // Also the time after that.
    let site = site.reload().unwrap();
    assert_eq!(get(&site, "/").body, wanted);

    write(
        root,
        "themes/b/index.twig",
        "{{ theme_url }} {{ site_title }}",
    );
    let site = site.reload().unwrap();
    assert_eq!(get(&site, "/").body, "http://x/themes/b <");
    let settings = "site_title: <\ntheme: b\ntwig_config: { autoescape: true }";
    write(root, "config/config.yml", settings);
    write(root, "themes/b/index.twig", "{{ a matches 'x' }}");
    let site = site.reload().unwrap();
    // It is meant for this theme.
    assert_eq!(get(&site, "/").body, "http://x/themes/b &lt;");
}

fn remove(root: &Path, name: &str) {
    fs::remove_file(root.join(name)).unwrap();
}

/// Someone may be halfway through copying a theme.
#[test]
fn a_theme_with_a_missing_template_does_not_replace_a_working_one() {
    let page = "{{ content }}";
    let list = "{% include ['gone.twig', 'part.twig'] %}";
    for (index, is_kept) in [
        ("{% include 'part.twig' %}", true),
        ("\n{% include './part.twig' with {a: 1} only %}", true),
        ("{{ include('part.twig') }}", true),
        ("{% extends 'part.twig' %}", true),
        ("{% import 'part.twig' as part %}", true),
        ("{% from 'part.twig' import a %}", true),
        (list, true),
        ("{% if false %}{% include 'part.twig' %}{% endif %}", true),
        ("{% include 'part.twig' ignore missing %}", false),
        ("{{ include('part.twig', ignore_missing = true) }}", false),
        ("{% include ['part.twig', 'other.twig'] %}", false),
        ("{% set name = 'part.twig' %}{% include name %}", false),
        ("{% include ['part.twig', name] %}", false),
        // Never there, so it is no worse than before.
        ("{% include 'gone.twig' %}", false),
        (page, false),
    ] {
        let root = folder(&[
            ("themes/default/index.twig", index),
            ("themes/default/part.twig", "{% macro a() %}{% endmacro %}"),
            ("themes/default/other.twig", ""),
        ]);
        let root = root.path();
        let site = Site::load(root).unwrap();
        remove(root, "themes/default/part.twig");
        let site = site.reload().unwrap();
        assert_eq!(site.keeps_theme(), is_kept, "{index}");
        let warnings = site.warnings.join("\n");
        let line = 1 + index.matches('\n').count();
        let place = format!("themes/default/index.twig:{line}: ");
        assert_eq!(warnings.contains(&place), is_kept, "{index}: {warnings}");
        if !is_kept {
            continue;
        }
        assert!(warnings.contains("part.twig"), "{index}: {warnings}");
        // Someone who takes out both means it.
        write(root, "themes/default/index.twig", page);
        let site = site.reload().unwrap();
        assert!(!site.keeps_theme(), "{index}");
        assert_eq!(get(&site, "/").body, "<p>Welcome</p>");
    }
}

/// The usual way to copy half a theme.
#[test]
fn a_new_include_waits_for_its_file() {
    let index = "themes/default/index.twig";
    let site = watched(&[]);
    site.write(index, "\n{% include 'new.twig' %}");
    let is_kept = || site.site.load().keeps_theme();
    wait_until(is_kept, || "the half theme is in use".into());
    assert_eq!(site.body("/"), "<p>Welcome</p>");
    site.write("content/index.md", "Edited");
    site.wait_for("/", "<p>Edited</p>");
    let warnings = site.site.load().warnings.join("\n");
    for part in [
        "index.twig:2: ",
        "\"new.twig\"",
        "until the file is there or this tag is gone",
        HINT,
    ] {
        assert!(warnings.contains(part), "no {part} in {warnings}");
    }
    site.write("themes/default/new.twig", "It is here");
    site.wait_for("/", "It is here");
}

#[test]
fn only_a_new_dead_include_holds_a_theme_back() {
    let index = "themes/default/index.twig";
    let dead = |name: &str| format!("{{% if false %}}{{% include '{name}' %}}{{% endif %}}");
    let root = folder(&[(index, &(dead("gone.twig") + "1"))]);
    let root = root.path();
    let first = Site::load(root).unwrap();
    for text in [
        dead("gone.twig") + "2",
        // The same file, named in another way.
        dead("./gone.twig") + "2",
        "{% include 'gone.twig' ignore missing %}2".into(),
        "{% include ['gone.twig', 'part.twig'] %}2".into(),
    ] {
        write(root, "themes/default/part.twig", "");
        write(root, index, &text);
        let site = first.reload().unwrap();
        assert!(!site.keeps_theme(), "{text}");
        assert_eq!(get(&site, "/").body, "2", "{text}");
    }
    for text in [
        dead("gone.twig") + &dead("new.twig"),
        "{% include ['gone.twig', 'new.twig'] %}".into(),
    ] {
        write(root, index, &text);
        let site = first.reload().unwrap();
        assert!(site.keeps_theme(), "{text}");
        assert_eq!(get(&site, "/").body, "1", "{text}");
        let warnings = site.warnings.join("\n");
        assert!(warnings.contains("new.twig\""), "{warnings}");
    }
    // A restart takes it, and from then on it is an old one.
    write(root, index, &(dead("new.twig") + "3"));
    let site = Site::load(root).unwrap();
    write(root, index, &(dead("new.twig") + "4"));
    let site = site.reload().unwrap();
    assert_eq!(get(&site, "/").body, "4");

    // In another template it is a new one.
    write(root, "themes/default/part.twig", &dead("new.twig"));
    assert!(site.reload().unwrap().keeps_theme());
}

/// Each theme here has one bad template, but only the old one shows its pages.
#[test]
fn half_a_theme_never_replaces_one_whose_pages_work() {
    let index = "themes/default/index.twig";
    let unused = "themes/default/unused.twig";
    let dead = "{% if false %}{% include 'gone.twig' %}{% endif %}{{ content }}";
    // Only one page shows the difference.
    let half = "{% if meta.title == 'A' %}{% include 'new.twig' %}{% endif %}{{ content }}";
    for (old_index, old_unused) in [(dead, ""), ("{{ content }}", "{{ a matches 'x' }}")] {
        let root = folder(&[
            (index, old_index),
            (unused, old_unused),
            ("content/a.md", "---\nTitle: A\n---\nPage"),
        ]);
        let root = root.path();
        let site = Site::load(root).unwrap();
        assert_eq!(get(&site, "/a").body, "<p>Page</p>");
        write(root, index, half);
        write(root, unused, "");
        let site = site.reload().unwrap();
        assert!(site.keeps_theme(), "{old_index} {old_unused}");
        assert_eq!(get(&site, "/a").body, "<p>Page</p>");
        write(root, "themes/default/new.twig", "new ");
        let site = site.reload().unwrap();
        assert_eq!(get(&site, "/a").body, "new <p>Page</p>");
    }
}

#[test]
fn a_theme_without_an_index_does_not_replace_one_which_has_it() {
    let root = folder(&[("themes/default/other.twig", "")]);
    let root = root.path();
    let site = Site::load(root).unwrap();
    remove(root, "themes/default/index.twig");
    write(root, "content/index.md", "Edited");
    let site = site.reload().unwrap();
    assert!(site.keeps_theme());
    assert_eq!(get(&site, "/").body, "<p>Edited</p>");
    let warnings = site.warnings.join("\n");
    assert!(warnings.contains("index.twig"), "{warnings}");
    assert!(warnings.contains(HINT), "{warnings}");

    // A theme which never had one is no worse without it.
    let site = Site::load(root).unwrap();
    write(root, "themes/default/other.twig", "new");
    assert!(!site.reload().unwrap().keeps_theme());
}

#[test]
fn a_missing_template_of_a_page_keeps_the_theme_unless_the_page_changed() {
    let post = "---\nTemplate: post\n---\n";
    let root = folder(&[
        ("themes/default/post.twig", "post"),
        ("content/a.md", post),
        ("content/404.md", post),
    ]);
    let root = root.path();
    let first = Site::load(root).unwrap();
    remove(root, "themes/default/post.twig");
    let site = first.reload().unwrap();
    assert!(site.keeps_theme());
    assert_eq!(get(&site, "/a").body, "post");
    let warnings = site.warnings.join("\n");
    assert!(warnings.contains("content/a.md"), "{warnings}");
    assert!(warnings.contains("post.twig"), "{warnings}");
    assert!(warnings.contains(HINT), "{warnings}");

    // The 404 page alone counts as well.
    remove(root, "content/a.md");
    let site = site.reload().unwrap();
    assert!(site.keeps_theme());
    write(root, "content/404.md", "---\nTemplate: post\n---\nEdited");
    let site = site.reload().unwrap();
    assert!(!site.keeps_theme());
    // A new page is one which changed.
    write(root, "content/b.md", post);
    assert!(!first.reload().unwrap().keeps_theme());
}

/// As after `alola theme` while the server runs.
#[test]
fn another_theme_without_the_template_of_a_page_is_taken() {
    let root = folder(&[
        ("themes/default/post.twig", "post"),
        ("themes/other/index.twig", "other"),
        ("content/a.md", "---\nTemplate: post\n---\n"),
    ]);
    let site = Site::load(root.path()).unwrap();
    assert_eq!(get(&site, "/a").body, "post");
    write(root.path(), "config/config.yml", "theme: other");
    let site = site.reload().unwrap();
    assert!(!site.keeps_theme());
    assert_eq!(get(&site, "/a").body, "other");
}

#[test]
fn a_theme_which_never_worked_only_stays_if_the_new_one_is_worse() {
    let broken = "{{ a matches 'x' }}";
    let start = || {
        let root = folder(&[("themes/default/index.twig", broken)]);
        let site = Site::load(root.path()).unwrap();
        (root, site)
    };
    let name = |name: &str| format!("themes/default/{name}.twig");

    // As many as before, and the old one is mended.
    let (root, site) = start();
    write(root.path(), &name("index"), "{{ content }}");
    write(root.path(), &name("new"), broken);
    let site = site.reload().unwrap();
    assert!(!site.keeps_theme());
    assert_eq!(get(&site, "/").body, "<p>Welcome</p>");

    // Two for one, but every page works now.
    let (root, site) = start();
    write(root.path(), &name("index"), "{{ content }}");
    write(root.path(), &name("new"), broken);
    write(root.path(), &name("new2"), broken);
    let site = site.reload().unwrap();
    assert!(!site.keeps_theme());
    assert_eq!(get(&site, "/").body, "<p>Welcome</p>");

    // The old one is still there, so the new one is only worse.
    let (root, site) = start();
    write(root.path(), &name("new"), broken);
    let site = site.reload().unwrap();
    assert!(site.keeps_theme());
    let warnings = site.warnings.join("\n");
    assert!(warnings.contains("stays in use"), "{warnings}");
    assert!(warnings.contains(HINT), "{warnings}");
    assert!(!warnings.contains("working"), "{warnings}");
}

#[test]
fn a_broken_template_with_another_name_is_not_new_unless_it_is_used() {
    let broken = "{{ a matches 'x' }}";
    for (index, page, is_kept) in [
        ("{{ content }}", "Welcome", false),
        ("{% include 'new.twig' ignore missing %}", "Welcome", true),
        // This page fails with either theme, so nothing is won.
        ("{{ content }}", "---\nTemplate: new\n---\n", true),
    ] {
        let root = folder(&[
            ("themes/default/index.twig", "{{ content }}"),
            ("themes/default/old.twig", broken),
            ("content/index.md", page),
        ]);
        let root = root.path();
        let site = Site::load(root).unwrap();
        let place = |name: &str| root.join("themes/default").join(name);
        fs::rename(place("old.twig"), place("new.twig")).unwrap();
        write(root, "themes/default/index.twig", index);
        let is_worse = site.reload().unwrap().keeps_theme();
        assert_eq!(is_worse, is_kept, "{index} {page}");
    }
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

/// Each of these has more wrong with it than the running one, but nothing that
/// a page shows.
#[test]
fn a_theme_which_mends_the_site_is_taken() {
    let index = "themes/default/index.twig";
    let gone = "{% include 'gone.twig' %}";
    let hidden = "{% if false %}{% include 'gone.twig' %}{% endif %}{{ content }}";
    for (old, files) in [
        (
            BROKEN,
            vec![
                ("config/config.yml", "theme: b"),
                ("themes/b/pico-theme.yml", "api_version: 3"),
                ("themes/b/index.twig", "{{ content }}"),
                ("themes/b/one.twig", BROKEN),
                ("themes/b/two.twig", BROKEN),
            ],
        ),
        (
            BROKEN,
            vec![
                (index, "{{ content }}"),
                ("themes/default/one.twig", gone),
                ("themes/default/two.twig", gone),
            ],
        ),
        // It only fails when a page is made.
        ("{{ [1]|upper }}", vec![(index, hidden)]),
    ] {
        let root = folder(&[(index, old)]);
        let site = Site::load(root.path()).unwrap();
        assert_eq!(get(&site, "/").status, 500);
        for (name, text) in &files {
            write(root.path(), name, text);
        }
        let site = site.reload().unwrap();
        assert!(!site.keeps_theme(), "{files:?}");
        assert_eq!(get(&site, "/").body, "<p>Welcome</p>", "{files:?}");
    }
}

/// `/` is mended each time, and another page would break.
#[test]
fn a_theme_which_mends_one_page_and_breaks_another_is_not_taken() {
    let gone = "{% include 'gone.twig' %}";
    let own = "---\nTemplate: other\n---\nOwn";
    for (name, text, url) in [
        ("content/a.md", own, "/a"),
        ("content/404.md", own, "/nowhere"),
        ("content/sub/404.md", own, "/sub/nowhere"),
        // Pico's own page uses the index.
        (
            "content/index.md",
            "---\nTemplate: other\n---\n",
            "/nowhere",
        ),
    ] {
        let is_built_in = name == "content/index.md";
        let (mended, breaks) = if is_built_in {
            ("themes/default/other.twig", "themes/default/index.twig")
        } else {
            ("themes/default/index.twig", "themes/default/other.twig")
        };
        let root = folder(&[(mended, BROKEN), (breaks, "{{ content }}"), (name, text)]);
        let root = root.path();
        let site = Site::load(root).unwrap();
        assert_eq!(get(&site, "/").status, 500, "{name}");
        let before = get(&site, url);
        assert_ne!(before.status, 500, "{name}");

        write(root, mended, "{{ content }}");
        write(root, breaks, gone);
        let site = site.reload().unwrap();
        assert!(site.keeps_theme(), "{name}");
        assert_eq!(get(&site, url).body, before.body, "{name}");
        write(root, breaks, "new");
        let site = site.reload().unwrap();
        assert_eq!(get(&site, url).body, "new", "{name}");
    }
}

/// One page for each template is enough, however many there are.
#[test]
fn a_site_with_many_pages_gets_its_mended_theme() {
    let index = "themes/default/index.twig";
    let root = folder(&[(index, BROKEN)]);
    let root = root.path();
    for n in 0..3000 {
        write(root, &format!("content/p{n}.md"), "Page");
    }
    let site = Site::load(root).unwrap();
    let text = "{% for page in pages %}{{ page.id }} {{ page.url }} {% endfor %}";
    write(root, index, &text.repeat(5));
    write(root, "themes/default/unused.twig", BROKEN);
    let site = site.reload().unwrap();
    assert!(!site.keeps_theme(), "{}", site.warnings.join("\n"));
    assert_eq!(get(&site, "/").status, 200);
}

#[test]
fn a_file_which_is_never_loaded_is_named_as_such() {
    for (name, part) in [(".part.twig", "hidden"), (".parts/a.twig", "hidden")] {
        let root = folder(&[]);
        let root = root.path();
        let site = Site::load(root).unwrap();
        write(root, &format!("themes/default/{name}"), "x");
        let index = format!("{{% include '{name}' %}}");
        write(root, "themes/default/index.twig", &index);
        let site = site.reload().unwrap();
        assert!(site.keeps_theme(), "{name}");
        let warnings = site.warnings.join("\n");
        assert!(warnings.contains(part), "{name}: {warnings}");
        assert!(!warnings.contains("until the file is there"), "{warnings}");
        assert!(warnings.contains(HINT), "{name}: {warnings}");
        // The page says so too.
        let body = get(&Site::load(root).unwrap(), "/").body;
        assert!(body.contains(part), "{name}: {body}");
    }
}
