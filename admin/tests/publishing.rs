//! From the settings to the finished site in a folder, and what the list of pages says.

mod support;

use std::fs;
use std::sync::Arc;
use std::time::{Duration, Instant};

use alola_admin::pages;
use alola_admin::publishing::{accept, get, go, is_publishing, plan, progress, put, stop, test};
use alola_admin::settings;
use alola_admin::sites::Open;
use serde_json::{Value, json};
use support::{Fixture, all_in, fixture, text_of};

fn has_address(site: &Open, address: &str) {
    let seen = settings::get(site).unwrap()["seen"].clone();
    settings::put(
        site,
        &json!({ "set": { "base_url": address }, "seen": seen }),
    )
    .unwrap();
}

/// A site that goes to the folder `online`.
fn blog(files: &[(&str, &str)]) -> Fixture {
    let site = fixture(files);
    let target = site.folder.path().join("online");
    fs::create_dir(&target).unwrap();
    has_address(&site.site, "https://example.com/");
    let wanted = json!({ "way": "folder", "folder": target });
    put(&site.site, &wanted).unwrap();
    site
}

/// Waits until a run is over.
fn end(site: &Arc<Open>) -> Value {
    let start = Instant::now();
    loop {
        let now = progress(site);
        if now["state"] != "running" {
            return now;
        }
        assert!(start.elapsed() < Duration::from_secs(60), "{now}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn list(site: &Fixture) -> Value {
    pages::list(&site.site).unwrap()
}

fn page(site: &Fixture, file: &str) -> Value {
    let all = list(site)["pages"].as_array().unwrap().clone();
    let found = all.into_iter().find(|page| page["file"] == file);
    found.unwrap_or_else(|| panic!("no {file}"))
}

fn publish(site: &Fixture, hand: &str) -> Value {
    let plan = plan(&site.site).unwrap();
    go(&site.site, &text_of(&plan["id"]), hand).unwrap();
    end(&site.site)
}

/// What the app has in its own folder for a run.
fn own(site: &Fixture) -> Vec<String> {
    let all = all_in(&site.folder.path().join("state"));
    all.into_keys()
        .filter(|name| name.contains("made-"))
        .collect()
}

#[test]
fn what_readers_have_shows() {
    let site = blog(&[
        ("content/one.md", "---\nTitle: One\n---\nText"),
        ("content/_draft.md", "x"),
        ("content/old.md", "---\nHidden: true\n---\n"),
        ("content/_meta.md", "---\nLogo: x\n---\n"),
    ]);
    let before = site.all();
    assert_eq!(list(&site)["published_on"], Value::Null);
    assert_eq!(list(&site)["site_waits"], json!([]));
    let changes = plan(&site.site).unwrap();
    assert_ne!(changes["new"], json!([]));
    // Nothing is online because of a look.
    assert_eq!(site.state("one.md"), "not_online");
    assert!(!own(&site).is_empty());
    go(&site.site, &text_of(&changes["id"]), "stop").unwrap();
    let done = end(&site.site);
    assert_eq!(done["state"], "done", "{done}");
    assert_eq!(done["address"], "https://example.com/");
    assert!(list(&site)["published_on"].is_number());
    // What was made for it is gone, and the site is as it was.
    assert_eq!(own(&site), [""; 0]);
    assert_eq!(site.all(), before);

    let online = all_in(&site.folder.path().join("online"));
    let names: Vec<&String> = online.keys().collect();
    let has = |name: &str| names.iter().any(|file| file.contains(name));
    assert!(has("one") && !has("draft") && !has("_meta"), "{names:?}");

    assert_eq!(site.state("one.md"), "online");
    assert_eq!(site.state("old.md"), "archived");
    assert_eq!(site.state("_draft.md"), "draft");
    site.write("content/one.md", "---\nTitle: Two\n---\nText");
    assert_eq!(site.state("one.md"), "changed");
    publish(&site, "stop");
    assert_eq!(site.state("one.md"), "online");
}

#[test]
fn files_changed_by_hand_wait_for_an_answer() {
    let site = blog(&[("content/one.md", "One"), ("content/two.md", "Two")]);
    publish(&site, "stop");
    let online = site.folder.path().join("online");
    let file = |word: &str| {
        let all = all_in(&online).into_keys();
        let found = all.into_iter().find(|name| name.contains(word));
        online.join(found.unwrap())
    };
    let one = file("one");
    fs::write(&one, "by hand").unwrap();
    for name in ["one", "two"] {
        site.write(&format!("content/{name}.md"), "New");
    }
    let changes = plan(&site.site).unwrap();
    assert_eq!(changes["by_hand"].as_array().unwrap().len(), 1, "{changes}");
    let id = text_of(&changes["id"]);
    go(&site.site, &id, "stop").unwrap();
    let stopped = end(&site.site);
    assert_eq!(stopped["trouble"]["code"], "by_hand", "{stopped}");
    assert_eq!(fs::read_to_string(&one).unwrap(), "by hand");
    assert_eq!(site.state("two.md"), "changed");
    // The same plan goes on with the answer.
    go(&site.site, &id, "keep").unwrap();
    assert_eq!(end(&site.site)["state"], "done");
    assert_eq!(fs::read_to_string(&one).unwrap(), "by hand");
    assert_eq!(site.state("two.md"), "online");
    assert_eq!(site.state("one.md"), "not_online");
    assert_eq!(publish(&site, "replace")["state"], "done");
    assert!(fs::read_to_string(&one).unwrap().contains("New"));
    assert_eq!(site.state("one.md"), "online");
}

#[test]
fn only_the_plan_that_was_seen_is_done() {
    let site = blog(&[]);
    let first = text_of(&plan(&site.site).unwrap()["id"]);
    for (id, hand, status) in [("nope", "stop", 409), (&*first, "maybe", 400)] {
        assert_eq!(go(&site.site, id, hand).unwrap_err().status, status);
    }
    // Other settings end it.
    let other = site.folder.path().join("other");
    fs::create_dir(&other).unwrap();
    put(&site.site, &json!({ "way": "folder", "folder": other })).unwrap();
    let trouble = go(&site.site, &first, "stop").unwrap_err();
    assert_eq!(trouble.more["code"], "old_plan");
    assert_eq!(own(&site), [""; 0]);
    assert!(all_in(&other).is_empty());
}

#[test]
fn what_an_ended_program_left_goes() {
    let site = blog(&[]);
    plan(&site.site).unwrap();
    let left = own(&site);
    let folder = site.folder.path().join("state");
    let lock = left.iter().find(|name| name.ends_with(".lock")).unwrap();
    let publish = folder.join(lock).parent().unwrap().to_owned();
    fs::create_dir(publish.join("made-1-0")).unwrap();
    fs::write(publish.join("made-1-0/x"), "x").unwrap();
    fs::write(publish.join("made-1-0.lock"), "").unwrap();
    // Somebody still uses this one.
    fs::create_dir(publish.join("made-2-0")).unwrap();
    fs::write(publish.join("made-2-0/x"), "x").unwrap();
    let used = fs::File::create(publish.join("made-2-0.lock")).unwrap();
    used.lock().unwrap();
    plan(&site.site).unwrap();
    assert!(!publish.join("made-1-0").exists() && !publish.join("made-1-0.lock").exists());
    assert!(publish.join("made-2-0/x").exists());
}

#[test]
fn settings_that_cannot_work_are_refused() {
    let site = fixture(&[]);
    assert_eq!(get(&site.site).unwrap()["way"], Value::Null);
    for wanted in [
        json!({}),
        json!({ "way": "folder" }),
        json!({ "way": "folder", "folder": "online" }),
        json!({ "way": "sftp", "host": "-oProxyCommand=x", "folder": "x" }),
    ] {
        put(&site.site, &wanted).expect_err(&wanted.to_string());
    }
    assert_eq!(get(&site.site).unwrap()["way"], Value::Null);
    for result in [
        test(&site.site),
        plan(&site.site),
        accept(&site.site, "x", true),
    ] {
        assert_eq!(result.unwrap_err().more["code"], "settings");
    }
    assert_eq!(progress(&site.site)["state"], "idle");
}

#[test]
fn another_address_in_the_settings_is_the_one_that_is_published() {
    let site = blog(&[
        ("content/one.md", "---\nTitle: One\n---\n"),
        ("config/config.yml", "alola_plugins: [PicoRobots]\n"),
    ]);
    publish(&site, "stop");
    let online = |file: &str| fs::read_to_string(site.folder.path().join("online").join(file));
    let map = online("sitemap.xml").unwrap();
    assert!(map.contains("https://example.com/one"), "{map}");
    has_address(&site.site, "https://other.example/");
    assert_eq!(
        get(&site.site).unwrap()["address"],
        "https://other.example/"
    );
    let done = publish(&site, "stop");
    assert_eq!(done["address"], "https://other.example/");
    for file in ["sitemap.xml", "robots.txt"] {
        let text = online(file).unwrap();
        assert!(text.contains("https://other.example/"), "{text}");
        assert!(!text.contains("example.com"), "{text}");
    }
    let one = page(&site, "one.md");
    assert_eq!(one["address"], "https://other.example/one");
}

#[test]
fn what_would_change_is_known_page_by_page() {
    let one = "---\nTitle: One\n---\nText";
    let soon = "---\nTitle: Soon\nDate: 2999-01-01\n---\n";
    let site = blog(&[
        ("content/blog/one.md", one),
        ("content/blog/two.md", "---\nTitle: Two\n---\n"),
        ("content/blog/soon.md", soon),
        ("config/config.yml", "alola_plugins: [ScheduledPosts]\n"),
    ]);
    publish(&site, "stop");
    let two = page(&site, "blog/two.md");
    assert_eq!(two["address"], "https://example.com/blog/two");
    assert_eq!(
        (&two["online"], &two["waits"]),
        (&json!(true), &json!(false))
    );
    let later = page(&site, "blog/soon.md");
    assert_eq!(
        (&later["online"], &later["waits"]),
        (&json!(false), &json!(false))
    );
    assert_eq!(later["missed"], false);
    assert_eq!(
        (
            list(&site)["site_waits"].clone(),
            list(&site)["gone"].clone()
        ),
        (json!([]), json!([]))
    );

    // Another text: the one from before is kept.
    site.write("content/blog/one.md", &one.replace("Text", "New"));
    let now = page(&site, "blog/one.md");
    assert_eq!(
        (&now["waits"], &now["has_before"]),
        (&json!(true), &json!(true))
    );
    assert_eq!(
        pages::before(&site.site, "blog/one.md").unwrap()["text"],
        one
    );
    // A draft is still online until the next time, and so is one that is gone.
    let seen = site.seen("blog/two.md");
    pages::change_state(&site.site, "blog/two.md", Some(&seen), "draft", None).unwrap();
    let draft = page(&site, "blog/_two.md");
    assert_eq!(
        (&draft["state"], &draft["online"], &draft["waits"]),
        (&json!("draft"), &json!(true), &json!(true))
    );
    let seen = site.seen("blog/one.md");
    pages::throw(&site.site, "blog/one.md", Some(&seen)).unwrap();
    assert_eq!(
        list(&site)["gone"],
        json!([{"file": "blog/one.md", "title": "One"}])
    );
    assert_eq!(
        pages::thrown(&site.site).unwrap()["files"][0]["online"],
        true
    );
    // The day has come, and nobody has published since.
    site.write("content/blog/soon.md", &soon.replace("2999", "2020"));
    assert_eq!(page(&site, "blog/soon.md")["missed"], true);
    site.write("content/blog/new.md", "---\nDate: 2020-01-01\n---\n");
    assert_eq!(page(&site, "blog/new.md")["missed"], false);

    publish(&site, "stop");
    assert_eq!(list(&site)["gone"], json!([]));
    assert_eq!(page(&site, "blog/_two.md")["online"], false);
    // Only texts that readers have are kept.
    let texts = site.site.state.texts();
    assert_eq!(fs::read_dir(texts).unwrap().count(), 3);
}

#[test]
fn what_else_of_the_site_would_change_is_known() {
    let config = "site_title: A\ntheme_config:\n    footer: x\n    menu: []\n";
    let site = blog(&[("config/config.yml", config), ("assets/a.png", "a")]);
    publish(&site, "stop");
    let waits = || list(&site)["site_waits"].clone();
    for (file, old, new, what) in [
        (
            "config/config.yml",
            "site_title: A",
            "site_title: B",
            "settings",
        ),
        ("config/config.yml", "footer: x", "footer: y", "options"),
        ("config/config.yml", "menu: []", "menu: [a]", "menu"),
        (
            "config/config.yml",
            "site_title: A",
            "site_title: A\nalola_plugins: [PicoRobots]",
            "settings",
        ),
        ("themes/default/index.twig", "{{", "longer {{", "theme"),
    ] {
        let text = site.text(file);
        site.write(file, &text.replace(old, new));
        assert_eq!(waits(), json!([what]), "{new}");
        site.write(file, &text);
        if what == "theme" {
            // It has another time now. A look at the changes finds that it is the same.
            plan(&site.site).unwrap();
        }
        assert_eq!(waits(), json!([]), "{new}");
    }
    site.write("assets/b.png", "b");
    assert_eq!(waits(), json!(["pictures"]));
}

#[test]
fn a_change_that_shows_nowhere_does_not_wait_for_ever() {
    let site = blog(&[("content/one.md", "---\nTitle: One\n---\nText")]);
    publish(&site, "stop");
    site.write("content/one.md", "---\nTitle: One # why\n---\nText");
    assert_eq!(site.state("one.md"), "changed");
    let changes = plan(&site.site).unwrap();
    assert_eq!(
        (&changes["changed"], &changes["new"]),
        (&json!([]), &json!([]))
    );
    assert_eq!(site.state("one.md"), "online");
}

#[test]
fn a_new_look_does_not_find_the_old_one_in_its_way() {
    let site = blog(&[]);
    // The page of the app may have gone away from the first ones.
    let looks: Vec<_> = (0..4)
        .map(|_| {
            let site = site.site.clone();
            std::thread::spawn(move || plan(&site))
        })
        .collect();
    let ends: Vec<_> = looks.into_iter().map(|look| look.join().unwrap()).collect();
    assert!(ends.iter().any(Result::is_ok));
    for end in ends.into_iter().filter_map(Result::err) {
        assert!([json!("busy"), json!("stopped")].contains(&end.more["code"]));
    }
    let last = text_of(&plan(&site.site).unwrap()["id"]);
    go(&site.site, &last, "stop").unwrap();
    assert_eq!(end(&site.site)["state"], "done");
}

#[test]
fn a_stop_says_when_it_is_too_late() {
    let site = blog(&[]);
    // Nothing is going on.
    stop(&site.site).unwrap();
    let id = text_of(&plan(&site.site).unwrap()["id"]);
    go(&site.site, &id, "stop").unwrap();
    // Either nothing changed, or it is said that something did.
    let answer = stop(&site.site);
    match end(&site.site)["state"].as_str() {
        Some("stopped") => {
            assert!(answer.is_ok());
            assert_eq!(progress(&site.site)["trouble"], Value::Null);
            assert!(all_in(&site.folder.path().join("online")).is_empty());
            // The next run isn't stopped by that.
            publish(&site, "stop");
        }
        state => {
            assert_eq!(state, Some("done"));
            assert_eq!(answer.unwrap_err().more["code"], "too_late");
        }
    }
}

#[test]
fn it_is_known_while_a_site_is_being_published() {
    let site = blog(&[]);
    assert!(!is_publishing(&site.site));
    let id = text_of(&plan(&site.site).unwrap()["id"]);
    assert!(!is_publishing(&site.site));
    go(&site.site, &id, "stop").unwrap();
    // It can only be over already if it has ended.
    assert!(is_publishing(&site.site) || progress(&site.site)["state"] == "done");
    end(&site.site);
    let start = Instant::now();
    while is_publishing(&site.site) {
        assert!(start.elapsed() < Duration::from_secs(10));
    }
}

#[test]
fn only_places_of_the_site_are_shown() {
    use alola_admin::reveal::place;
    let site = blog(&[("content/one.md", "x"), ("secret.txt", "x")]);
    assert_eq!(place(&site.site, "site", None).unwrap(), site.site.root);
    assert_eq!(
        place(&site.site, "page", Some("one.md")).unwrap(),
        site.site.root.join("content/one.md")
    );
    assert!(place(&site.site, "out", None).unwrap().ends_with("online"));
    for (what, file) in [
        ("page", None),
        ("page", Some("../secret.txt")),
        ("page", Some("../config")),
        ("page", Some("/etc/hosts")),
        ("page", Some("nope.md")),
        ("site", Some("one.md")),
        ("out", Some("x")),
        ("/etc", None),
        ("", None),
    ] {
        place(&site.site, what, file).expect_err(&format!("{what} {file:?}"));
    }
    fs::remove_dir_all(site.folder.path().join("online")).unwrap();
    place(&site.site, "out", None).unwrap_err();
}

#[test]
fn the_page_gets_the_public_key_and_never_the_private_one() {
    let site = fixture(&[]);
    let key = site.folder.path().join("id");
    fs::write(&key, "-----BEGIN OPENSSH PRIVATE KEY-----\nsecret").unwrap();
    let way = json!({"way": "sftp", "host": "example.com", "folder": "www", "key": key});
    let now = put(&site.site, &way).unwrap();
    assert_eq!(
        (&now["host"], &now["public_key"]),
        (&json!("example.com"), &Value::Null)
    );
    fs::write(site.folder.path().join("id.pub"), "ssh-ed25519 AAAA me\n").unwrap();
    let now = get(&site.site).unwrap();
    assert_eq!(now["public_key"], "ssh-ed25519 AAAA me");
    assert!(!now.to_string().contains("secret"));
}

#[test]
fn what_to_know_is_in_words_and_names_the_page() {
    let site = blog(&[
        (
            "config/config.yml",
            "alola_plugins: [ScheduledPosts, RssMaker]\n",
        ),
        (
            "content/index.md",
            "---\nTitle: Home\n---\n[x](assets/gone.pdf)",
        ),
        ("content/_draft.md", "---\nTitle: Not yet\n---\nx"),
        ("content/_other.md", "x"),
        (
            "content/later.md",
            "---\nTitle: Later\nDate: 2999-01-01\n---\nx",
        ),
        ("content/about.md", "---\nTitle: About us\n---\nx"),
        ("assets/x.txt", "x"),
        ("about/index.html", "mine"),
    ]);
    let all = text_of(&json!(plan(&site.site).unwrap()["problems"].to_string()));
    for no in [
        "Pico",
        "`",
        "starts with",
        "export",
        "Not yet",
        "HTML",
        "feed",
        "_other",
        "Later",
        "later",
    ] {
        assert!(!all.contains(no), "{no}: {all}");
    }
    assert!(
        all.contains("“About us” isn't published, as another page"),
        "{all}"
    );
}
