//! From the settings to the finished site in a folder, and what the list of pages says.

mod support;

use std::fs;
use std::sync::Arc;
use std::time::{Duration, Instant};

use alola_desk::publishing::{accept, get, go, plan, progress, put, test};
use alola_desk::sites::Open;
use serde_json::{Value, json};
use support::{Fixture, all_in, fixture, text_of};

/// A site that goes to the folder `online`.
fn blog(files: &[(&str, &str)]) -> Fixture {
    let site = fixture(files);
    let target = site.folder.path().join("online");
    fs::create_dir(&target).unwrap();
    let wanted = json!({
        "way": "folder", "folder": target, "address": "https://example.com/",
    });
    put(&site.site, &wanted).unwrap();
    site
}

/// Waits until a run is over.
fn end(site: &Arc<Open>) -> Value {
    let start = Instant::now();
    loop {
        let now = progress(site);
        if now["busy"] == false {
            return now;
        }
        assert!(start.elapsed() < Duration::from_secs(60), "{now}");
        std::thread::sleep(Duration::from_millis(5));
    }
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
    assert_eq!(get(&site.site).unwrap()["last"], Value::Null);
    let changes = plan(&site.site).unwrap();
    assert_eq!(changes["nothing"], false);
    // Nothing is online because of a look.
    assert_eq!(site.state("one.md"), "not_online");
    assert!(!own(&site).is_empty());
    go(&site.site, &text_of(&changes["id"]), "stop").unwrap();
    let done = end(&site.site);
    assert_eq!(done["step"], "done", "{done}");
    assert_eq!(done["address"], "https://example.com/");
    assert!(get(&site.site).unwrap()["last"].is_number());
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
    assert_eq!(plan(&site.site).unwrap()["nothing"], true);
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
    assert_eq!(end(&site.site)["step"], "done");
    assert_eq!(fs::read_to_string(&one).unwrap(), "by hand");
    assert_eq!(site.state("two.md"), "online");
    assert_eq!(site.state("one.md"), "not_online");
    assert_eq!(publish(&site, "replace")["step"], "done");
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
    assert_eq!(get(&site.site).unwrap()["settings"], Value::Null);
    let target = site.folder.path();
    for wanted in [
        json!({}),
        json!({ "way": "folder" }),
        json!({ "way": "folder", "folder": "online" }),
        json!({ "way": "sftp", "host": "-oProxyCommand=x", "folder": "x" }),
        json!({ "way": "folder", "folder": target, "address": "example.com" }),
        json!({ "way": "folder", "folder": target, "address": "javascript:alert(1)" }),
        json!({ "way": "folder", "folder": target, "address": "https://" }),
        json!({ "way": "folder", "folder": target, "address": "https://a b/" }),
    ] {
        put(&site.site, &wanted).expect_err(&wanted.to_string());
    }
    assert_eq!(get(&site.site).unwrap()["settings"], Value::Null);
    for result in [
        test(&site.site),
        plan(&site.site),
        accept(&site.site, "x", true),
    ] {
        assert_eq!(result.unwrap_err().more["code"], "settings");
    }
    assert_eq!(progress(&site.site)["busy"], false);
}
