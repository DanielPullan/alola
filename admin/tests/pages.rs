//! Nobody loses what they have written, and nothing leaves `content/`.

mod support;

use alola_admin::files::hash;
use alola_admin::pages::{self, *};
use alola_admin::trouble::Trouble;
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
    let saved = save(&site.site, one, &text, Some(&seen), None).unwrap();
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
fn a_mark_at_the_start_stays() {
    let site = fixture(&[("content/bom.md", "\u{feff}---\r\nTitle: B\r\n---\r\nText")]);
    let seen = site.seen("bom.md");
    let whole = |site: &Fixture| hash(site.text("content/bom.md").as_bytes());
    assert_eq!(seen, whole(&site));
    let new = "---\nTitle: B\n---\nMore";
    let saved = save(&site.site, "bom.md", new, Some(&seen), None).unwrap();
    let wanted = "\u{feff}---\r\nTitle: B\r\n---\r\nMore";
    assert_eq!(site.text("content/bom.md"), wanted);
    assert_eq!(saved["seen"], whole(&site));
}

#[test]
fn a_file_that_has_changed_is_never_overwritten() {
    let site = blog();
    let one = "blog/one.md";
    let seen = site.seen(one);
    site.write("content/blog/one.md", "from elsewhere");
    let before = site.all();
    let trouble = refused(save(&site.site, one, "mine", Some(&seen), None), 409);
    assert_eq!(trouble.more["text"], "from elsewhere");
    assert_eq!(trouble.more["seen"], hash(b"from elsewhere"));
    refused(save(&site.site, one, "mine", None, None), 409);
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
    save(&site.site, one, "mine", Some(&seen), None).unwrap();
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
    refused(save(&site.site, one, "mine", Some(&seen), None), 404);
    // It is kept all the same.
    let kept = site.site.state.safety(one).unwrap();
    assert_eq!(kept.text, "mine");
    assert!(!site.has("content/blog/one.md"));
    save(&site.site, one, "mine", None, None).unwrap();
    assert_eq!(site.text("content/blog/one.md"), "mine");
}

#[test]
fn a_file_that_is_no_text_stays_as_it_is() {
    let site = blog();
    let path = site.site.root.join("content/latin.md");
    std::fs::write(&path, b"caf\xe9").unwrap();
    refused(pages::get(&site.site, "latin.md"), 422);
    let seen = hash(b"caf\xe9");
    refused(save(&site.site, "latin.md", "x", Some(&seen), None), 422);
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
    keep_safety(&site.site, one, "half a sen", Some(&seen), None).unwrap();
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
    drop_safety(&site.site, "blog/another-name.md", None).unwrap();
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
        save(&site.site, file, "x", None, None),
        save(&site.site, file, "x", seen, None),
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
        make(&site.site, folder, "New", true).unwrap_err();
    }
    let mut after = all_in(site.folder.path());
    // A text that couldn't be saved is kept, but only in the app's own folder.
    after.retain(|name, _| !name.contains("/unsaved/"));
    assert_eq!(after, before);
    // The last one is a name like any other, and only not there.
    for file in &WAYS_OUT[..WAYS_OUT.len() - 1] {
        keep_safety(&site.site, file, "x", None, None).unwrap_err();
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
    make(&site.site, "folder", "New", true).unwrap_err();
    assert_eq!(all_in(root), before);
}

#[cfg(unix)]
#[test]
fn a_site_whose_pages_are_elsewhere_is_not_opened() {
    use alola_admin::{sites::Open, state::State};
    let site = blog();
    let other = site.folder.path().join("other");
    std::fs::create_dir_all(other.join("themes")).unwrap();
    std::os::unix::fs::symlink(site.site.root.join("content"), other.join("content")).unwrap();
    let state = State::at(site.folder.path().join("state")).unwrap();
    let trouble = Open::at(&state, other.to_str().unwrap()).unwrap_err();
    assert!(trouble.error.contains("outside"), "{trouble:?}");
}

#[test]
fn a_page_from_draft_to_archive() {
    let site = fixture(&[
        ("content/blog/one.md", POST),
        ("config/config.yml", "alola_plugins: [ScheduledPosts]"),
    ]);
    let made = make(&site.site, "blog", "Zürich & me", true).unwrap();
    let draft = "blog/_zuerich-me.md";
    let draft = match made["file"] == draft {
        true => draft.to_owned(),
        false => text_of(&made["file"]),
    };
    assert!(draft.starts_with("blog/_z"), "{made}");
    assert_eq!(made["state"], "draft");
    let again = make(&site.site, "blog", "Zürich & me", true).unwrap();
    assert_eq!(again["file"], draft.replace(".md", "-2.md"));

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
    let list = thrown(&site.site).unwrap();
    assert_eq!(list["files"][0]["file"], one);
    assert_eq!(list["files"][0]["title"], "One");
    assert_eq!(list["files"][0]["online"], false);
    assert_eq!(pages::list(&site.site).unwrap()["in_bin"], 1);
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
fn pages_that_their_template_makes_are_known() {
    let hidden = "---\nTemplate: feed\nHidden: true\n---\nFor programs";
    let site = fixture(&[
        ("content/feed.md", hidden),
        ("content/empty.md", "---\nTemplate: gallery\n---\n\n"),
        (
            "content/text.md",
            "---\nTemplate: gallery\nHidden: true\n---\nText",
        ),
        ("content/post.md", "---\nTemplate: post\n---\n"),
        ("content/none.md", "---\nTitle: No text yet\n---\n"),
    ]);
    let all = pages::list(&site.site).unwrap();
    let all = all["pages"].as_array().unwrap().iter();
    let filled = all.filter(|page| page["fills_itself"] == true);
    let mut filled: Vec<&str> = filled.map(|page| page["file"].as_str().unwrap()).collect();
    filled.sort_unstable();
    assert_eq!(filled, ["empty.md", "feed.md"]);
}

#[test]
fn files_that_belong_to_the_theme_are_no_drafts() {
    let site = fixture(&[
        ("content/_meta.md", "---\nLogo: x\n---\n"),
        ("content/blog/_meta.md", "a draft"),
    ]);
    let all = pages::list(&site.site).unwrap();
    assert!(!all.to_string().contains("\"_meta.md\""), "{all}");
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
    let new = change_fields(&site.site, POST, set.as_object().unwrap(), None).unwrap();
    assert_eq!(new["fields"]["title"], "New");
    assert_eq!(new["fields"]["description"], "Short");
    assert_eq!(new["fields"]["date"], "");
    assert_eq!(new["headers"]["Odd"], json!([1, 2]));
    assert_eq!(new["other"], "Odd:   [1,  2] # mine");
    assert!(text_of(&new["text"]).contains("Odd:   [1,  2] # mine\n"));
    assert_eq!(site.all(), before);
    let set = json!({"Title": "New"});
    let trouble = change_fields(
        &site.site,
        "---\na: [\n---\n",
        set.as_object().unwrap(),
        None,
    );
    assert_eq!(refused(trouble, 422).more["line"], 2);
}

#[test]
fn a_text_that_was_not_chosen_goes_into_the_bin() {
    let site = blog();
    let before = site.all();
    let one = "blog/one.md";
    let mine = POST.replace("Text", "My own");
    let kept = keep_in_bin(&site.site, one, &mine).unwrap();
    assert_eq!(site.all(), before);
    // Once is enough, and another text is another one.
    assert_eq!(keep_in_bin(&site.site, one, &mine).unwrap(), kept);
    assert_ne!(keep_in_bin(&site.site, one, "broken: [").unwrap(), kept);
    assert_eq!(
        thrown(&site.site).unwrap()["files"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    let back = put_back(&site.site, &text_of(&kept["id"])).unwrap();
    assert_eq!(back["file"], "blog/one-2.md");
    assert_eq!(site.text("content/blog/one-2.md"), mine);
    assert_eq!(site.text("content/blog/one.md"), POST);
    #[cfg(unix)]
    {
        // A server has to be able to read it, unlike what is in the app's folder.
        use std::os::unix::fs::PermissionsExt;
        let rights = |name: &str| {
            let about = site.site.root.join(name).metadata().unwrap();
            about.permissions().mode() & 0o777
        };
        assert_eq!(
            rights("content/blog/one-2.md"),
            rights("content/blog/one.md")
        );
    }
    refused(keep_in_bin(&site.site, "../x.md", "x"), 422);
}

#[test]
fn a_new_page_has_a_free_name_and_what_its_kind_needs() {
    let site = fixture(&[
        ("content/a/index.md", "x"),
        ("themes/default/post.twig", "{{ content }}"),
    ]);
    let new = |folder: &str, title: &str, is_post: bool| {
        let made = make(&site.site, folder, title, is_post).unwrap();
        let file = text_of(&made["file"]);
        assert_eq!(made["seen"], site.seen(&file));
        (site.text(&format!("content/{file}")), file)
    };
    // The folder for posts isn't there yet.
    let (text, file) = new("blog", "Boats: a list", true);
    assert_eq!(file, "blog/_boats-a-list.md");
    assert!(
        text.starts_with("---\nTitle: \"Boats: a list\"\nDate: 2"),
        "{text}"
    );
    assert!(text.ends_with("\nTemplate: post\n---\n\n"), "{text}");
    let (text, file) = new("blog", "", true);
    assert_eq!(file, "blog/_untitled.md");
    assert!(text.starts_with("---\nDate: 2"), "{text}");
    assert_eq!(new("blog", "?!", true).1, "blog/_untitled-2.md");
    let (text, file) = new("", "A", false);
    // The address /a is taken.
    assert_eq!((&*file, &*text), ("_a-2.md", "---\nTitle: A\n---\n\n"));
    assert_eq!(
        new("", "", false),
        (String::new(), "_untitled.md".to_owned())
    );
    for folder in ["../x", "nope", ".git", "/tmp"] {
        make(&site.site, folder, "x", false).expect_err(folder);
    }
    assert!(!site.has("content/nope"));
}

#[test]
fn words_are_found_in_the_texts() {
    let long = "word ".repeat(40);
    let text = format!("---\nTitle: Secret\n---\n{long}\nİstanbul GRÜNE\n\n<b>Boote</b> {long}");
    let site = fixture(&[
        ("content/one.md", &text),
        ("content/_two.md", "grüne boote"),
    ]);
    let find = |words: &str| {
        let found = find(&site.site, words).unwrap()["found"].clone();
        found.as_array().unwrap().clone()
    };
    let found = find(" grüne ");
    assert_eq!(found.len(), 2);
    let one = found
        .iter()
        .find(|found| found["file"] == "one.md")
        .unwrap();
    let excerpt = text_of(&one["excerpt"]);
    assert!(
        excerpt.contains("İstanbul GRÜNE <b>Boote</b> word"),
        "{excerpt}"
    );
    assert!(excerpt.starts_with('…') && excerpt.ends_with('…'));
    for words in ["secret", "", "  "] {
        assert!(find(words).is_empty(), "{words}");
    }
}

#[test]
fn a_list_says_what_is_not_saved() {
    let site = blog();
    let one = "blog/one.md";
    let safety = || {
        let all = pages::list(&site.site).unwrap();
        let all = all["pages"].as_array().unwrap().clone();
        all.into_iter().find(|page| page["file"] == one).unwrap()["safety"].clone()
    };
    assert_eq!(safety(), Value::Null);
    keep_safety(&site.site, one, "half", Some(&site.seen(one)), None).unwrap();
    assert!(safety().is_number());
    // The same text with other line ends is nothing to save.
    keep_safety(&site.site, one, &POST.replace("\r\n", "\n"), None, None).unwrap();
    assert_eq!(safety(), Value::Null);
}

/// The texts in the bin, the newest first.
fn in_bin(site: &Fixture) -> Vec<String> {
    let all = site.site.state.thrown().into_iter();
    all.map(|old| std::fs::read_to_string(site.site.state.bin().join(old.id).join("page")).unwrap())
        .collect()
}

#[test]
fn two_windows_take_nothing_from_each_other() {
    let site = blog();
    let one = "blog/one.md";
    let (a, b) = (Some("a"), Some("b"));
    let seen = site.seen(one);
    let seen = Some(&*seen);
    let keep = |text: &str, window| keep_safety(&site.site, one, text, seen, window).unwrap();
    // One window writes over its own.
    keep("A", a);
    keep("A long", a);
    assert!(in_bin(&site).is_empty());
    keep("B", b);
    assert_eq!(in_bin(&site), ["A long"]);
    // It is put away once, and the same text isn't another one.
    keep("B", a);
    keep("A long", a);
    keep("C", b);
    assert_eq!(in_bin(&site), ["A long"]);
    // The other one saves.
    save(&site.site, one, "A, saved", seen, a).unwrap();
    let mut bin = in_bin(&site);
    bin.sort();
    assert_eq!(bin, ["A long", "C"]);
    assert_eq!(pages::get(&site.site, one).unwrap()["safety"], Value::Null);
    // Its own older copy goes with a save, and that of another window not.
    let seen = site.seen(one);
    keep_safety(&site.site, one, "older", Some(&seen), a).unwrap();
    save(&site.site, one, "newer", Some(&seen), a).unwrap();
    keep_safety(&site.site, one, "D", Some(&seen), b).unwrap();
    drop_safety(&site.site, one, a).unwrap();
    let bin = in_bin(&site);
    assert!(bin.contains(&"D".to_owned()) && !bin.contains(&"older".to_owned()));
}

#[test]
fn what_is_not_saved_goes_into_the_bin_and_comes_back() {
    let site = blog();
    let one = "blog/one.md";
    let seen = site.seen(one);
    keep_safety(&site.site, one, "half", Some(&seen), Some("a")).unwrap();
    let id = text_of(&throw(&site.site, one, Some(&seen)).unwrap()["id"]);
    let bin = thrown(&site.site).unwrap()["files"].clone();
    assert_eq!(bin.as_array().unwrap().len(), 1, "{bin}");
    put_back(&site.site, &id).unwrap();
    let page = pages::get(&site.site, one).unwrap();
    assert_eq!(
        (&page["text"], &page["safety"]["text"]),
        (&json!(POST), &json!("half"))
    );
    assert_eq!(page["safety"]["seen"], seen);
    assert!(in_bin(&site).is_empty());
}

#[test]
fn an_unsaved_text_without_its_file_is_in_the_bin() {
    let site = blog();
    let one = "blog/one.md";
    let text = POST.replace("Text", "Unsaved");
    keep_safety(&site.site, one, &text, Some(&site.seen(one)), None).unwrap();
    assert_eq!(pages::list(&site.site).unwrap()["in_bin"], 0);
    let content = site.site.root.join("content/blog");
    std::fs::rename(content.join("one.md"), content.join("two.md")).unwrap();
    assert_eq!(pages::list(&site.site).unwrap()["in_bin"], 1);
    let lost = thrown(&site.site).unwrap()["files"][0].clone();
    assert_eq!(
        (&lost["file"], &lost["title"], &lost["unsaved"]),
        (&json!(one), &json!("One"), &json!(true))
    );
    let id = text_of(&lost["id"]);
    assert_eq!(put_back(&site.site, &id).unwrap()["file"], one);
    assert_eq!(site.text("content/blog/one.md"), text);
    assert_eq!(pages::list(&site.site).unwrap()["in_bin"], 0);
    refused(put_back(&site.site, &id), 404);
    refused(put_back(&site.site, "unsaved-../../x"), 404);
}

#[test]
fn a_change_of_state_is_whole_or_not_at_all() {
    // With one letter more, the name is too long for any disk.
    let one = format!("{}.md", "a".repeat(252));
    let site = fixture(&[(&format!("content/{one}"), POST)]);
    let date = Some("2027-01-02");
    let done = change_state(&site.site, &one, Some(&site.seen(&one)), "draft", date);
    let trouble = done.unwrap_err();
    assert!(trouble.error.contains("rename"), "{trouble:?}");
    assert_eq!(site.text(&format!("content/{one}")), POST);
}

#[test]
fn what_a_program_that_ended_left_behind_is_cleared_up() {
    use alola_admin::sites::Open;
    let site = blog();
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .arg("--list")
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let id = child.id();
    child.wait().unwrap();
    let own = std::process::id();
    let gone = |place: &str| format!("{place}/.alola-new-{id}-1");
    site.write(
        &gone("content/blog"),
        "---\nTitle: Rescued\n---\nnowhere else",
    );
    site.write(&format!("content/.alola-new-{id}-2"), POST);
    site.write(&format!("content/.alola-new-{own}-3"), "still at it");
    site.write(&format!("content/.alola-new-{id}-4.md"), "not ours");
    site.write(&gone("assets"), "half a picture");
    site.write(&format!("themes/.alola-new-{id}/x/index.twig"), "x");
    site.write("config/config.yml", "site_title: A\n");
    site.write(&gone("config"), "site_title: B\n");
    site.write(&format!("config/.alola-new-{id}-2"), "site_title: A\n");
    let state = alola_admin::state::State::at(site.folder.path().join("state")).unwrap();
    let safety = json!({"file": "blog/one.md", "text": "last words", "seen": null, "time": 1});
    let unsaved = site.site.state.unsaved();
    std::fs::create_dir_all(&unsaved).unwrap();
    std::fs::write(
        unsaved.join(format!(".alola-new-{id}-1")),
        safety.to_string(),
    )
    .unwrap();

    Open::at(&state, site.site.root.to_str().unwrap()).unwrap();
    let left: Vec<String> = all_in(&site.site.root)
        .into_keys()
        .filter(|name| name.contains(".alola-new-"))
        .collect();
    let mut wanted = [
        format!("content/.alola-new-{own}-3"),
        format!("content/.alola-new-{id}-4.md"),
        gone("config"),
    ];
    wanted.sort();
    assert_eq!(left, wanted);
    assert!(std::fs::read_dir(&unsaved).unwrap().next().is_none());
    let bin = thrown(&site.site).unwrap()["files"].clone();
    let mut files: Vec<_> = bin
        .as_array()
        .unwrap()
        .iter()
        .map(|one| text_of(&one["file"]))
        .collect();
    files.sort();
    assert_eq!(files, ["blog/_unsaved.md", "blog/one.md"]);
    let mut texts = in_bin(&site);
    texts.sort();
    assert_eq!(
        texts,
        ["---\nTitle: Rescued\n---\nnowhere else", "last words"]
    );
}
