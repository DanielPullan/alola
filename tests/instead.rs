//! A look at a site before it is saved: `Site::load_with`.

mod support;

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use alola::site::{Instead, PageRequest, Site};
use serde_json::json;
use support::{folder, get};

/// Shows the page and the titles of all that aren't hidden.
const THEME: (&str, &str) = (
    "themes/default/index.twig",
    "{{ meta.title }}|{{ content }}|{% for p in pages if not p.hidden %}{{ p.title }},{% endfor %}|\
     {{ site_title }}|{{ config.theme_config.colour }}|{{ base_url }}|{{ theme_url }}",
);

const FILES: &[(&str, &str)] = &[
    THEME,
    ("content/index.md", "---\nTitle: Home\n---\nfront"),
    ("content/blog/one.md", "---\nTitle: One\n---\nsaved"),
    ("content/blog/_idea.md", "---\nTitle: Idea\n---\nidea"),
    ("content/blog/_other.md", "---\nTitle: Other\n---\nother"),
    (
        "content/blog/soon.md",
        "---\nTitle: Soon\nDate: 2999-01-01\n---\nsoon",
    ),
    (
        "content/blog/later.md",
        "---\nTitle: Later\nDate: 2999-01-02\n---\nlater",
    ),
    (
        "config/config.yml",
        "site_title: Mine\nbase_url: https://example.com/blog/\nalola_plugins: [ScheduledPosts]\n\
         theme_config: { colour: red }\n",
    ),
];

fn text(file: &str, text: &str) -> BTreeMap<String, String> {
    BTreeMap::from([(file.to_owned(), text.to_owned())])
}

fn shown(file: &str) -> Instead {
    Instead {
        shown: vec![file.to_owned()],
        ..Instead::default()
    }
}

fn body(site: &Site, url: &str) -> (u16, String) {
    let page = get(site, url);
    (page.status, page.body)
}

/// Every file with its bytes.
fn all(folder: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut found = BTreeMap::new();
    let mut folders = vec![folder.to_owned()];
    while let Some(next) = folders.pop() {
        for entry in fs::read_dir(next).unwrap() {
            let path = entry.unwrap().path();
            match path.is_dir() {
                true => folders.push(path),
                false => {
                    let bytes = fs::read(&path).unwrap();
                    found.insert(path.display().to_string(), bytes);
                }
            }
        }
    }
    found
}

#[test]
fn nothing_instead_is_the_site_itself() {
    let root = folder(FILES);
    let plain = Site::load(root.path()).unwrap();
    let same = Site::load_with(root.path(), &Instead::default()).unwrap();
    for url in ["/", "/blog/one", "/blog/idea", "/blog/soon", "/none"] {
        assert_eq!(body(&plain, url), body(&same, url), "{url}");
    }
    assert_eq!(plain.warnings, same.warnings);
}

#[test]
fn a_text_stands_for_a_file_and_the_disk_stays_as_it_is() {
    let root = folder(FILES);
    let before = all(root.path());
    let instead = Instead {
        texts: text("blog/one.md", "---\nTitle: New\n---\nunsaved"),
        ..Instead::default()
    };
    let site = Site::load_with(root.path(), &instead).unwrap();
    let (status, page) = body(&site, "/blog/one");
    assert_eq!(status, 200);
    assert!(page.starts_with("New|<p>unsaved</p>"), "{page}");
    assert!(body(&site, "/").1.contains("Home,New,"));
    assert_eq!(all(root.path()), before);
}

#[test]
fn a_text_can_stand_for_a_file_that_is_not_there() {
    let root = folder(FILES);
    let instead = Instead {
        texts: text("notes/new.md", "---\nTitle: New\n---\nhere"),
        ..Instead::default()
    };
    let site = Site::load_with(root.path(), &instead).unwrap();
    assert_eq!(body(&site, "/notes/new").0, 200);
    assert!(!root.path().join("content/notes").exists());
}

#[test]
fn a_draft_shows_as_the_page_that_it_would_be() {
    let root = folder(FILES);
    let site = Site::load_with(root.path(), &shown("blog/_idea.md")).unwrap();
    let (status, page) = body(&site, "/blog/idea");
    assert_eq!(status, 200);
    assert!(page.contains("idea") && page.contains("Idea,"), "{page}");
    // Nobody asked for the other one.
    assert_eq!(body(&site, "/blog/other").0, 404);
    assert!(!page.contains("Other"), "{page}");

    // Also in a folder for drafts, and in the place of a page that is there.
    let more = [
        ("content/_drafts/plan.md", "plan"),
        ("content/blog/_one.md", "the new one"),
    ];
    let root = folder(&[FILES, &more].concat());
    let site = Site::load_with(root.path(), &shown("_drafts/plan.md")).unwrap();
    assert!(body(&site, "/drafts/plan").1.contains("plan"));
    let site = Site::load_with(root.path(), &shown("blog/_one.md")).unwrap();
    assert!(body(&site, "/blog/one").1.contains("the new one"));
}

#[test]
fn a_post_to_come_shows_and_the_others_wait() {
    let root = folder(FILES);
    let site = Site::load_with(root.path(), &shown("blog/soon.md")).unwrap();
    assert_eq!(body(&site, "/blog/soon").0, 200);
    assert_eq!(body(&site, "/blog/later").0, 404);
}

#[test]
fn settings_and_the_theme_can_be_others() {
    let other = [("themes/other/index.twig", "other {{ site_title }}")];
    let root = folder(&[FILES, &other].concat());
    let with = |settings: serde_json::Value| {
        let instead = Instead {
            settings: settings.as_object().unwrap().clone(),
            ..Instead::default()
        };
        Site::load_with(root.path(), &instead)
    };
    let site = with(json!({"site_title": "Yours", "theme_config": {"colour": "blue"}})).unwrap();
    assert!(body(&site, "/").1.contains("|Yours|blue|"));
    let site = with(json!({"theme": "other"})).unwrap();
    assert_eq!(body(&site, "/").1, "other Mine");
    let site = with(json!({"alola_plugins": []})).unwrap();
    assert_eq!(body(&site, "/blog/soon").0, 200);
    let error = with(json!({"theme": "../content"})).unwrap_err();
    assert!(format!("{error:#}").contains("theme"), "{error:#}");
}

#[test]
fn every_address_can_be_below_another() {
    let root = folder(FILES);
    let instead = Instead {
        address: Some("http://127.0.0.1:1234/abc/".into()),
        ..Instead::default()
    };
    let site = Site::load_with(root.path(), &instead).unwrap();
    let page = site.handle(&PageRequest {
        path: "/".into(),
        host: "127.0.0.1:1234".into(),
        ..PageRequest::default()
    });
    let wanted = "|http://127.0.0.1:1234/abc|http://127.0.0.1:1234/abc/themes/default";
    assert!(page.body.contains(wanted), "{}", page.body);
    let one = site.pages.iter().find(|page| page.id == "blog/one");
    assert_eq!(one.unwrap().url, "http://127.0.0.1:1234/abc/blog/one");
}

#[test]
fn the_theme_can_be_in_another_folder() {
    let here = [("themes/here/index.twig", "here")];
    let root = folder(&[FILES, &here].concat());
    let other = folder(&[
        (
            "themes/away/index.twig",
            "away {{ site_title }} {{ theme_url }}",
        ),
        ("themes/away/style.css", "a{}"),
    ]);
    let before = all(root.path());
    let instead = Instead {
        settings: json!({"theme": "away"}).as_object().unwrap().clone(),
        themes: Some(other.path().join("themes")),
        ..Instead::default()
    };
    let site = Site::load_with(root.path(), &instead).unwrap();
    assert!(body(&site, "/").1.starts_with("away Mine "));
    assert_eq!(all(root.path()), before);
    // It isn't looked for in both.
    let instead = Instead {
        settings: json!({"theme": "here"}).as_object().unwrap().clone(),
        ..instead
    };
    assert!(Site::load_with(root.path(), &instead).is_err());
}
