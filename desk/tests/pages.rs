//! Nobody loses what they have written, and nothing leaves `content/`.

mod support;

use std::collections::BTreeMap;

use alola_desk::files::hash;
use alola_desk::pages::{self, *};
use alola_desk::trouble::Trouble;
use serde_json::{Value, json};
use support::{Fixture, all_in, fixture, text_of};

const POST: &str = "---\nTitle: One\r\nOdd:   [1,  2] # mine\nDate: 2026-01-02\n---\nText\n";

fn blog() -> Fixture {
    fixture(&[("content/blog/one.md", POST)])
}

fn refused(result: Result<Value, Trouble>, status: u16) -> Trouble {
    let trouble = result.unwrap_err();
    assert_eq!(trouble.status, status, "{trouble:?}");
    assert!(!trouble.error.is_empty());
    trouble
}

#[test]
fn a_save_changes_only_what_was_written() {
    let site = blog();
    let one = "blog/one.md";
    let seen = site.seen(one);
    assert_eq!(seen, hash(POST.as_bytes()));
    // As a text field gives it back.
    let text = POST.replace("\r\n", "\n").replace("Text", "New text");
    let saved = save(&site.site, one, &text, Some(&seen)).unwrap();
    let now = site.text("content/blog/one.md");
    assert_eq!(now, POST.replace("Text", "New text"));
    assert_eq!(saved["seen"], hash(now.as_bytes()));
    // Nothing is left beside it.
    let names: Vec<String> = site.all().into_keys().collect();
    assert!(
        names.iter().all(|name| !name.contains("alola-new")),
        "{names:?}"
    );
}

#[test]
fn a_file_that_has_changed_is_never_overwritten() {
    let site = blog();
    let one = "blog/one.md";
    let seen = site.seen(one);
    site.write("content/blog/one.md", "from elsewhere");
    let before = site.all();
    let trouble = refused(save(&site.site, one, "mine", Some(&seen)), 409);
    assert_eq!(trouble.more["text"], "from elsewhere");
    assert_eq!(trouble.more["seen"], hash(b"from elsewhere"));
    refused(save(&site.site, one, "mine", None), 409);
    refused(
        change_state(&site.site, one, Some(&seen), "draft", None),
        409,
    );
    refused(rename(&site.site, one, Some(&seen), "two"), 409);
    refused(throw(&site.site, one, Some(&seen)), 409);
    assert_eq!(site.all(), before);
    // What couldn't be saved is safe.
    let page = pages::get(&site.site, one).unwrap();
    assert_eq!(page["safety"]["text"], "mine");
    // Once the person has seen the other text, it can go.
    let seen = text_of(&trouble.more["seen"]);
    save(&site.site, one, "mine", Some(&seen)).unwrap();
    assert_eq!(site.text("content/blog/one.md"), "mine");
    let page = pages::get(&site.site, one).unwrap();
    assert_eq!(page["safety"], Value::Null);
}

#[test]
fn a_file_that_has_gone_can_be_saved_anew() {
    let site = blog();
    let one = "blog/one.md";
    let seen = site.seen(one);
    std::fs::remove_file(site.site.root.join("content/blog/one.md")).unwrap();
    let trouble = refused(save(&site.site, one, "mine", Some(&seen)), 409);
    assert_eq!(trouble.more["text"], Value::Null);
    assert_eq!(trouble.more["seen"], Value::Null);
    assert!(!site.has("content/blog/one.md"));
    save(&site.site, one, "mine", None).unwrap();
    assert_eq!(site.text("content/blog/one.md"), "mine");
}

#[test]
fn a_file_that_is_no_text_stays_as_it_is() {
    let site = blog();
    let path = site.site.root.join("content/latin.md");
    std::fs::write(&path, b"caf\xe9").unwrap();
    refused(pages::get(&site.site, "latin.md"), 422);
    let seen = hash(b"caf\xe9");
    refused(save(&site.site, "latin.md", "x", Some(&seen)), 422);
    assert_eq!(std::fs::read(&path).unwrap(), b"caf\xe9");
    // It is in the list all the same.
    let all = list(&site.site).unwrap();
    let pages = all["pages"].as_array().unwrap();
    let latin = pages.iter().find(|page| page["file"] == "latin.md");
    assert!(latin.unwrap()["problem"].is_string());
}

#[test]
fn unsaved_text_stays_outside_the_site() {
    let site = blog();
    let one = "blog/one.md";
    let before = site.all();
    let seen = site.seen(one);
    keep_safety(&site.site, one, "half a sen", Some(&seen)).unwrap();
    let safety = pages::get(&site.site, one).unwrap()["safety"].clone();
    assert_eq!(
        (&safety["text"], &safety["seen"]),
        (&json!("half a sen"), &json!(seen))
    );
    assert_eq!(site.all(), before);
    // It goes along with a new name.
    let renamed = rename(&site.site, one, Some(&seen), "Another Name").unwrap();
    assert_eq!(renamed["file"], "blog/another-name.md");
    let page = pages::get(&site.site, "blog/another-name.md").unwrap();
    assert_eq!(page["safety"]["text"], "half a sen");
    drop_safety(&site.site, "blog/another-name.md").unwrap();
    let page = pages::get(&site.site, "blog/another-name.md").unwrap();
    assert_eq!(page["safety"], Value::Null);
    // A wrong click doesn't end it for good.
    let kept = all_in(&site.folder.path().join("state"));
    let has_it = |text: &Vec<u8>| String::from_utf8_lossy(text).contains("half a sen");
    assert!(kept.values().any(has_it));
}

/// What leads out of `content/`, or means something else on Windows.
const WAYS_OUT: &[&str] = &[
    "",
    ".",
    "..",
    "../config/config.yml",
    "../content/index.md",
    "../secret.md",
    "blog/../../secret.md",
    "blog/../index.md",
    "./index.md",
    "/etc/hosts",
    "/index.md",
    "//index.md",
    "blog//one.md",
    "blog/one.md/",
    "index.md\0",
    "..\\secret.md",
    "blog\\one.md",
    "C:\\secret.md",
    "\\\\server\\share\\x.md",
    "\\\\?\\C:\\x.md",
    ".hidden.md",
    ".git/x.md",
    "blog/one.md~",
    "blog",
    "image.png",
    "%2e%2e/secret.md",
];

/// These can be real names elsewhere, but no new page gets one.
const ONLY_WINDOWS: &[&str] = &[
    "C:secret.md",
    "index.md:stream.md",
    "con.md",
    "NUL.md",
    "com1.md",
    "aux/x.md",
    "blog./one.md",
    "a?.md",
];

#[track_caller]
fn nothing_works(site: &Fixture, file: &str) {
    let seen = Some("0");
    for result in [
        pages::get(&site.site, file),
        save(&site.site, file, "x", None),
        save(&site.site, file, "x", seen),
        change_state(&site.site, file, seen, "draft", None),
        rename(&site.site, file, seen, "x"),
        throw(&site.site, file, seen),
    ] {
        let trouble = result.unwrap_err();
        assert!(
            [404, 409, 422].contains(&trouble.status),
            "{file:?}: {trouble:?}"
        );
        assert_eq!(
            trouble.more.get("text").and_then(Value::as_str),
            None,
            "{file:?}"
        );
    }
}

#[test]
fn no_path_leaves_the_folder_with_the_pages() {
    let site = fixture(&[
        ("content/blog/one.md", POST),
        ("secret.md", "secret"),
        ("config/config.yml", "site_title: Mine"),
    ]);
    let before = all_in(site.folder.path());
    for file in WAYS_OUT.iter().chain(ONLY_WINDOWS) {
        nothing_works(&site, file);
    }
    for folder in WAYS_OUT
        .iter()
        .filter(|folder| !["", "blog"].contains(folder))
    {
        make(&site.site, folder, "New", None).unwrap_err();
    }
    let mut after = all_in(site.folder.path());
    // A text that couldn't be saved is kept, but only in the app's own folder.
    after.retain(|name, _| !name.contains("/unsaved/"));
    assert_eq!(after, before);
    // The last one is a name like any other, and only not there.
    for file in &WAYS_OUT[..WAYS_OUT.len() - 1] {
        keep_safety(&site.site, file, "x", None).unwrap_err();
    }
}

#[cfg(unix)]
#[test]
fn links_are_not_followed() {
    use std::os::unix::fs::symlink;
    let site = fixture(&[("secret/x.md", "secret"), ("content/blog/one.md", POST)]);
    let (root, content) = (&site.site.root, site.site.root.join("content"));
    symlink(root.join("secret/x.md"), content.join("file.md")).unwrap();
    symlink(root.join("secret"), content.join("folder")).unwrap();
    symlink(content.join("blog"), content.join("inside")).unwrap();
    symlink("nowhere.md", content.join("broken.md")).unwrap();
    let before = all_in(root);
    for file in [
        "file.md",
        "folder/x.md",
        "folder/new.md",
        "inside/one.md",
        "broken.md",
    ] {
        nothing_works(&site, file);
    }
    make(&site.site, "folder", "New", None).unwrap_err();
    assert_eq!(all_in(root), before);
}

#[cfg(unix)]
#[test]
fn a_site_whose_pages_are_elsewhere_is_not_opened() {
    use alola_desk::{sites::Open, state::State};
    let site = blog();
    let other = site.folder.path().join("other");
    std::fs::create_dir_all(other.join("themes")).unwrap();
    std::os::unix::fs::symlink(site.site.root.join("content"), other.join("content")).unwrap();
    let state = State::at(site.folder.path().join("state")).unwrap();
    let trouble = Open::open(&state, other.to_str().unwrap()).unwrap_err();
    assert!(trouble.error.contains("outside"), "{trouble:?}");
}

#[test]
fn a_page_from_draft_to_archive() {
    let site = fixture(&[
        ("content/blog/one.md", POST),
        ("config/config.yml", "alola_plugins: [ScheduledPosts]"),
    ]);
    let made = make(&site.site, "blog", "Zürich & me", None).unwrap();
    let draft = "blog/_zuerich-me.md";
    let draft = match made["file"] == draft {
        true => draft.to_owned(),
        false => text_of(&made["file"]),
    };
    assert!(draft.starts_with("blog/_z"), "{made}");
    assert_eq!(made["state"], "draft");
    make(&site.site, "blog", "Zürich & me", None).unwrap_err();

    let to = |file: &str, to: &str, date: Option<&str>| {
        let done = change_state(&site.site, file, Some(&site.seen(file)), to, date).unwrap();
        (text_of(&done["file"]), text_of(&done["state"]), done)
    };
    let (file, state, done) = to(&draft, "ready", Some("2999-01-02 09:00"));
    assert_eq!(state, "scheduled");
    assert_eq!(file, draft.replace('_', ""));
    assert_eq!(done["note"], Value::Null);
    assert_eq!(
        done["address"],
        format!("/{}", file.trim_end_matches(".md"))
    );
    let (file, state, _) = to(&file, "ready", Some("2020-01-02"));
    assert_eq!(state, "not_online");
    let (file, state, _) = to(&file, "archived", None);
    assert_eq!(state, "archived");
    let (file, state, _) = to(&file, "ready", None);
    assert_eq!(state, "not_online");
    let (_, state, _) = to(&file, "draft", None);
    assert_eq!(state, "draft");

    // All else in a page stays.
    let (_, _, _) = to("blog/one.md", "archived", None);
    let archived = POST.replacen("01-02\n", "01-02\nHidden: true\n", 1);
    assert_eq!(
        site.text("content/blog/one.md").replace("\r\n", "\n"),
        archived.replace("\r\n", "\n")
    );
    to("blog/one.md", "ready", None);
    assert_eq!(site.text("content/blog/one.md"), POST);
    for date in ["tomorrow", "2027-13-45", "2027", "", "2027-01-05\nx: 1"] {
        let seen = site.seen("blog/one.md");
        refused(
            change_state(&site.site, "blog/one.md", Some(&seen), "ready", Some(date)),
            422,
        );
    }
}

#[test]
fn a_date_to_come_says_if_it_does_not_count() {
    let site = blog();
    let seen = site.seen("blog/one.md");
    let done = change_state(
        &site.site,
        "blog/one.md",
        Some(&seen),
        "ready",
        Some("2999-01-01"),
    );
    let done = done.unwrap();
    assert_eq!(done["state"], "not_online");
    assert!(text_of(&done["note"]).contains("ScheduledPosts"), "{done}");
}

#[test]
fn names_that_are_taken_stay_as_they_are() {
    let site = fixture(&[
        ("content/a.md", "a"),
        ("content/_b.md", "b"),
        ("content/b.md", "other b"),
        ("content/c/index.md", "c"),
        ("content/404.md", "none"),
    ]);
    let before = site.all();
    let seen = |file: &str| Some(site.seen(file));
    refused(
        rename(&site.site, "a.md", seen("a.md").as_deref(), "B"),
        409,
    );
    refused(
        rename(&site.site, "a.md", seen("a.md").as_deref(), "c"),
        409,
    );
    refused(
        rename(&site.site, "a.md", seen("a.md").as_deref(), "?!"),
        422,
    );
    refused(
        rename(&site.site, "404.md", seen("404.md").as_deref(), "x"),
        422,
    );
    refused(
        rename(&site.site, "c/index.md", seen("c/index.md").as_deref(), "x"),
        422,
    );
    refused(
        change_state(&site.site, "_b.md", seen("_b.md").as_deref(), "ready", None),
        409,
    );
    refused(
        change_state(&site.site, "b.md", seen("b.md").as_deref(), "draft", None),
        409,
    );
    assert_eq!(site.all(), before);
    // A draft stays one.
    let seen = site.seen("_b.md");
    let done = rename(&site.site, "_b.md", Some(&seen), "../../Up here.md").unwrap();
    assert_eq!(done["file"], "_up-here.md");
}

#[test]
fn what_is_in_the_bin_comes_back() {
    let site = blog();
    let before = site.all();
    let one = "blog/one.md";
    let binned = throw(&site.site, one, Some(&site.seen(one))).unwrap();
    assert!(!site.has("content/blog/one.md"));
    let list = thrown(&site.site);
    assert_eq!(list["bin"][0]["file"], one);
    assert_eq!(list["bin"][0]["title"], "One");
    let id = text_of(&binned["id"]);

    // Its folder has gone, and later its name is taken.
    std::fs::remove_dir(site.site.root.join("content/blog")).unwrap();
    assert_eq!(put_back(&site.site, &id).unwrap()["file"], one);
    assert_eq!(site.all(), before);
    refused(put_back(&site.site, &id), 404);
    let binned = throw(&site.site, one, Some(&site.seen(one))).unwrap();
    site.write("content/blog/one.md", "another");
    let back = put_back(&site.site, &text_of(&binned["id"])).unwrap();
    assert_eq!(back["file"], "blog/one-2.md");
    assert_eq!(site.text("content/blog/one.md"), "another");
    assert_eq!(site.text("content/blog/one-2.md"), POST);
    for id in ["", ".", "..", "../bin", "/", "1/../2"] {
        refused(put_back(&site.site, id), 404);
    }
}

#[test]
fn what_readers_have_shows() {
    let site = fixture(&[
        ("content/blog/one.md", POST),
        ("content/_draft.md", "x"),
        ("content/old.md", "---\nHidden: true\n---\n"),
    ]);
    assert_eq!(site.state("blog/one.md"), "not_online");
    let now = texts_now(&site.site).unwrap();
    let names: Vec<&String> = now.keys().collect();
    assert_eq!(names, ["blog/one.md", "index.md", "old.md"]);
    set_published(&site.site, &now).unwrap();
    assert_eq!(site.state("blog/one.md"), "online");
    site.write("content/blog/one.md", "---\nTitle: x\n---\n");
    assert_eq!(site.state("blog/one.md"), "changed");
    assert_eq!(site.state("old.md"), "archived");
    assert_eq!(site.state("_draft.md"), "draft");
    set_published(&site.site, &BTreeMap::new()).unwrap();
    assert_eq!(site.state("blog/one.md"), "not_online");
}

#[test]
fn files_that_belong_to_the_theme_are_no_drafts() {
    let site = fixture(&[
        ("content/_meta.md", "---\nLogo: x\n---\n"),
        ("content/blog/_meta.md", "a draft"),
    ]);
    assert_eq!(site.state("_meta.md"), "part");
    assert_eq!(site.state("blog/_meta.md"), "draft");
    let seen = site.seen("_meta.md");
    refused(
        change_state(&site.site, "_meta.md", Some(&seen), "ready", None),
        422,
    );
    refused(rename(&site.site, "_meta.md", Some(&seen), "x"), 422);
    refused(throw(&site.site, "_meta.md", Some(&seen)), 422);
}

#[test]
fn fields_change_in_the_text_and_nowhere_else() {
    let site = blog();
    let before = site.all();
    let set = json!({"Title": "New", "Description": "Short", "Date": null});
    let new = change_fields(&site.site, POST, set.as_object().unwrap()).unwrap();
    assert_eq!(new["fields"]["title"], "New");
    assert_eq!(new["fields"]["description"], "Short");
    assert_eq!(new["fields"]["date"], "");
    assert_eq!(new["others"]["Odd"], json!([1, 2]));
    assert!(text_of(&new["text"]).contains("Odd:   [1,  2] # mine\n"));
    assert_eq!(site.all(), before);
    let set = json!({"Title": "New"});
    let trouble = change_fields(&site.site, "---\na: [\n---\n", set.as_object().unwrap());
    assert_eq!(refused(trouble, 422).more["line"], 2);
}
