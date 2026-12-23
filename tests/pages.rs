use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use alola::config::Config;
use alola::content::{
    ContentTree, MetaOptions, Page, PlaceholderCtx, build_pages, page_url, substitute,
};
use serde_json::{Map, Value, json};
use tempfile::TempDir;

/// A site with these pages, each given as an id and its text.
struct Site {
    root: TempDir,
}

impl Site {
    fn new(pages: &[(&str, &str)]) -> Site {
        let site = Site {
            root: tempfile::tempdir().unwrap(),
        };
        for (id, text) in pages {
            site.write(id, text.as_bytes());
        }
        site
    }

    fn write(&self, id: &str, text: &[u8]) {
        write(&self.root.path().join(format!("content/{id}.md")), text);
    }

    fn pages_at(&self, config: &str, base_url: &str) -> Vec<Page> {
        write(
            &self.root.path().join("config/config.yml"),
            config.as_bytes(),
        );
        let (cfg, _) = Config::load(self.root.path()).unwrap();
        let tree = ContentTree::scan(&cfg.content_dir, &cfg.content_ext).unwrap();
        build_pages(&tree, &cfg, base_url, &MetaOptions::default())
    }

    fn pages(&self, config: &str) -> Vec<Page> {
        self.pages_at(config, "http://x/")
    }

    fn ids(&self, config: &str) -> Vec<String> {
        self.pages(config).into_iter().map(|p| p.id).collect()
    }
}

fn write(path: &Path, text: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn find<'a>(pages: &'a [Page], id: &str) -> &'a Page {
    pages.iter().find(|p| p.id == id).unwrap()
}

/// Pages whose front matter is `Rank: <value>`, or has no rank if empty.
fn ranked(ranks: &[(&str, &str)]) -> Site {
    let site = Site::new(&[]);
    for (id, rank) in ranks {
        let line = if rank.is_empty() {
            String::new()
        } else {
            format!("Rank: {rank}\n")
        };
        site.write(id, format!("---\nTitle: x\n{line}---\n").as_bytes());
    }
    site
}

const BY_RANK: &str = "pages_order_by: meta\npages_order_by_meta: Rank\n";

fn basic() -> Site {
    Site::new(&[
        ("index", ""),
        ("about", ""),
        ("café", ""),
        ("my page", ""),
        ("sub/index", ""),
        ("sub/page", ""),
        ("_hidden", ""),
    ])
}

#[test]
fn alpha_order_and_hidden_flag() {
    let pages = basic().pages("");
    let ids: Vec<_> = pages.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "index",
            "about",
            "café",
            "my page",
            "sub/index",
            "sub/page",
            "_hidden"
        ]
    );
    for page in &pages {
        assert_eq!(page.hidden, page.id == "_hidden", "{}", page.id);
    }
}

#[test]
fn descending_order_puts_hidden_pages_first() {
    let ids = basic().ids("pages_order: DESC");
    assert_eq!(
        ids,
        [
            "_hidden",
            "sub/page",
            "sub/index",
            "my page",
            "café",
            "about",
            "index"
        ]
    );
}

#[test]
fn an_index_sorts_as_its_folder_and_text_by_bytes() {
    // As a plain id, `sub/index` would come after `sub/a` and `sub-a`.
    let site = Site::new(&[
        ("sub/a", ""),
        ("sub/index", ""),
        ("sub-a", ""),
        ("Zoo", ""),
        ("apple", ""),
        ("!first", ""),
        ("index", ""),
    ]);
    let expected = [
        "!first",
        "index",
        "Zoo",
        "apple",
        "sub/index",
        "sub-a",
        "sub/a",
    ];
    assert_eq!(site.ids(""), expected);
}

#[test]
fn error_pages_and_shadowed_pages_are_left_out() {
    let site = Site::new(&[
        ("404", ""),
        ("sub/404", ""),
        ("both", "file"),
        ("both/index", "folder"),
        ("4040", ""),
    ]);
    assert_eq!(site.ids(""), ["4040", "both/index"]);
}

#[test]
fn hidden_comes_from_meta_or_any_segment() {
    let site = Site::new(&[
        ("a", "---\nHidden: true\n---\n"),
        ("b", "---\nHidden: false\n---\n"),
        ("_c/d/e", ""),
        ("f/_g", ""),
        ("h_i", ""),
    ]);
    let pages = site.pages("");
    let hidden: Vec<_> = pages.iter().filter(|p| p.hidden).map(|p| &p.id).collect();
    assert_eq!(hidden, ["_c/d/e", "a", "f/_g"]);
}

fn dated() -> Site {
    Site::new(&[
        ("a-old", "---\nDate: 2019-01-01\n---\n"),
        ("b-new", "---\nDate: 2021-01-01\n---\n"),
        ("c-none", ""),
        ("d-mid", "---\nDate: 2020-01-01\n---\n"),
        ("e-mid", "---\nDate: 2020-01-01\n---\n"),
        ("f-hidden", "---\nDate: 2020-06-01\nHidden: true\n---\n"),
    ])
}

#[test]
fn date_order() {
    assert_eq!(
        dated().ids("pages_order_by: date"),
        ["c-none", "a-old", "d-mid", "e-mid", "b-new", "f-hidden"]
    );
    assert_eq!(
        dated().ids("pages_order_by: Date\npages_order: desc"),
        ["f-hidden", "b-new", "e-mid", "d-mid", "a-old", "c-none"]
    );
    let pages = dated().pages("");
    assert_eq!(find(&pages, "d-mid").time, Some(1_577_836_800));
    assert_eq!(find(&pages, "c-none").time, None);
}

#[test]
fn meta_order() {
    let site = ranked(&[("a", "10"), ("b", "9"), ("c", ""), ("d", "'9'"), ("e", "2")]);
    assert_eq!(site.ids(BY_RANK), ["e", "b", "d", "a", "c"]);
    assert_eq!(
        site.ids(&format!("{BY_RANK}pages_order: desc")),
        ["c", "a", "d", "b", "e"]
    );
}

#[test]
fn meta_order_ignores_hidden_unless_values_tie() {
    let site = Site::new(&[
        ("a", "---\nRank: 2\n---\n"),
        ("b", "---\nRank: 1\nHidden: true\n---\n"),
        ("c", "---\nRank: 1\n---\n"),
    ]);
    assert_eq!(site.ids(BY_RANK), ["c", "b", "a"]);
}

#[test]
fn meta_order_of_mixed_types_is_consistent() {
    // Compared pair by pair as PHP does, 2 < 10 < "1a" < 2 goes in a circle.
    // Values on one line are equal, so the id decides.
    let expected: [&[&str]; 13] = [
        &["false", "''"],
        &["-3"],
        &["1.5"],
        &["2"],
        &["10", "'10'"],
        &["1e3"],
        &["1a"],
        &["Ant"],
        &["zebra"],
        &["true"],
        &["[3]", "{a: 1}"],
        &["[1, 2]"],
        &[""],
    ];
    let mut values = expected.concat();
    values.sort();
    // Enough pages for the sort to notice an order that isn't consistent.
    let ids: Vec<String> = (0..320).map(|n| format!("p{n:03}")).collect();
    let value_of = |id: &str| values[id[1..].parse::<usize>().unwrap() % values.len()];
    let ranks: Vec<_> = ids.iter().map(|id| (id.as_str(), value_of(id))).collect();

    let sorted = ranked(&ranks).ids(BY_RANK);
    let place = |id: &String| {
        let value = value_of(id);
        let line = expected.iter().position(|line| line.contains(&value));
        (line, id.clone())
    };
    assert!(sorted.is_sorted_by_key(place), "{sorted:?}");
}

#[test]
fn an_unknown_order_leaves_pages_as_found() {
    assert_eq!(
        basic().ids("pages_order_by: random\npages_order: desc")[0],
        "_hidden"
    );
}

#[test]
fn page_fields() {
    let site = Site::new(&[
        (
            "a",
            "---\nTitle: 2020\nColour: red\nDate: nonsense\n---\nBody *x*",
        ),
        ("b", "\u{feff}# Hi"),
    ]);
    let pages = site.pages("");
    let a = find(&pages, "a");
    assert_eq!(a.title, "2020");
    assert_eq!(a.meta["Colour"], "red");
    assert!(a.raw_content.starts_with("---\nTitle"));
    assert_eq!(a.body(), "Body *x*");
    assert!(a.error.is_none());
    assert_eq!(a.warnings.len(), 1);
    assert!(a.warnings[0].contains("a.md:4: "), "{:?}", a.warnings);
    let b = find(&pages, "b");
    assert_eq!((b.title.as_str(), b.body()), ("", "\u{feff}# Hi"));
}

#[test]
fn broken_page_does_not_break_others() {
    let site = Site::new(&[
        ("a", "---\nTitle: A\n---\n"),
        ("_broken", "---\nTitle: ok\nx: [1\n---\nBody"),
        ("z", "---\nTitle: Z\n---\n"),
    ]);
    site.write("latin", b"---\nTitle: x\n---\ncaf\xe9");
    let pages = site.pages("");
    assert_eq!(pages.len(), 4);
    assert_eq!(pages.iter().filter(|p| p.error.is_none()).count(), 2);

    let broken = find(&pages, "_broken");
    let error = broken.error.as_ref().unwrap().to_string();
    assert!(error.contains("_broken.md:"), "{error}");
    assert!(broken.hidden);
    assert_eq!((broken.title.as_str(), broken.body()), ("", ""));
    // Themes can still look up the usual names.
    assert_eq!(broken.meta["title"], "");
    assert_eq!(broken.url, "http://x/_broken");

    let error = find(&pages, "latin").error.as_ref().unwrap().to_string();
    assert!(error.contains("latin.md:4: "), "{error}");
}

#[test]
fn a_page_that_cannot_be_read_is_an_error_on_that_page() {
    let site = Site::new(&[("a", ""), ("gone", "")]);
    let (cfg, _) = Config::load(site.root.path()).unwrap();
    let tree = ContentTree::scan(&cfg.content_dir, &cfg.content_ext).unwrap();
    fs::remove_file(cfg.content_dir.join("gone.md")).unwrap();
    let pages = build_pages(&tree, &cfg, "/", &MetaOptions::default());
    assert!(find(&pages, "a").error.is_none());
    let error = find(&pages, "gone").error.as_ref().unwrap().to_string();
    assert!(error.contains("gone.md: cannot read the file"), "{error}");
}

#[test]
fn page_urls() {
    for (id, rewritten, query) in [
        ("index", "", ""),
        ("sub/index", "sub", "?sub"),
        ("sub/page", "sub/page", "?sub%2Fpage"),
        ("my page", "my%20page", "?my%20page"),
        ("café", "caf%C3%A9", "?caf%C3%A9"),
        ("a~b_c-d.e(!)", "a~b_c-d.e%28%21%29", "?a~b_c-d.e%28%21%29"),
        ("indexes/myindex", "indexes/myindex", "?indexes%2Fmyindex"),
        // As in PHP, "0" counts as empty.
        ("0", "", ""),
    ] {
        assert_eq!(
            page_url(id, "http://x/", true),
            format!("http://x/{rewritten}")
        );
        assert_eq!(page_url(id, "/b/", false), format!("/b/{query}"));
    }
}

#[test]
fn rewriting_is_on_unless_the_site_turns_it_off() {
    let site = Site::new(&[("sub/page", "")]);
    assert_eq!(site.pages("")[0].url, "http://x/sub/page");
    assert_eq!(site.pages("rewrite_url: true")[0].url, "http://x/sub/page");
    assert_eq!(
        site.pages_at("rewrite_url: false", "/s/")[0].url,
        "/s/?sub%2Fpage"
    );
}

/// Replaces placeholders with these page and site settings.
fn fill(text: &str, rewrite: bool, meta: Value, config: Value) -> String {
    let (text, warning) = fill_with_warning(text, rewrite, meta, config);
    assert_eq!(warning, None);
    text
}

fn fill_with_warning(
    text: &str,
    rewrite: bool,
    meta: Value,
    config: Value,
) -> (String, Option<String>) {
    let empty = Map::new();
    let ctx = PlaceholderCtx {
        base_url: "http://x/",
        rewrite,
        plugins_url: "http://x/plugins/",
        themes_url: "http://x/themes/",
        theme_url: "http://x/themes/default",
        assets_url: "http://x/assets/",
        site_title: "My Site",
        page_id: Some("sub/index"),
        meta: meta.as_object().unwrap_or(&empty),
        config: &config,
        version: "2.1.4",
    };
    substitute(text, &ctx)
}

#[test]
fn placeholders() {
    let meta = json!({"title": "Hi", "yes": true, "no": false, "none": null, "n": 1.0,
        "half": 0.5, "list": [1]});
    let config = json!({"theme": "default", "debug": null, "map": {"a": 1}});
    for (text, expected) in [
        (
            "%base_url%/a %meta.title% %site_title%",
            "http://x/a Hi My Site",
        ),
        ("%base_url%?sub/page", "http://x/sub/page"),
        (
            "%plugins_url%/p %themes_url%/t",
            "http://x/plugins/p http://x/themes/t",
        ),
        (
            "%assets_url%/a %theme_url%/b",
            "http://x/assets/a http://x/themes/default/b",
        ),
        ("%version% %config.theme%", "2.1.4 default"),
        ("%page_id%|%page_url%|%page_path%", "sub/index|sub|sub"),
        (
            "[%meta.yes%|%meta.no%|%meta.none%|%config.debug%]",
            "[1|||]",
        ),
        ("%meta.n% %meta.half%", "1 0.5"),
        // Not a scalar, or not known.
        (
            "%meta.list% %config.map% %meta.x% %",
            "%meta.list% %config.map% %meta.x% %",
        ),
        ("%META.title% 100%", "%META.title% 100%"),
    ] {
        assert_eq!(fill(text, true, meta.clone(), config.clone()), expected);
    }
    assert_eq!(
        fill("%base_url%?a %base_url%/b", false, json!({}), json!({})),
        "http://x/?a http://x/b"
    );
}

#[test]
fn placeholders_are_replaced_one_after_another() {
    let meta = json!({"a": "%meta.b%", "b": "%meta.a%", "c": "%config.d% %version%"});
    let config = json!({"d": "D"});
    // `a` becomes `b`, which comes later. `b` becomes `a`, which is done.
    assert_eq!(
        fill("%meta.a%|%meta.b%|%meta.c%", true, meta, config),
        "%meta.a%|%meta.a%|D %version%"
    );
}

#[test]
fn placeholders_that_multiply_are_stopped() {
    let mut meta = Map::new();
    for n in 0..100 {
        let next = format!("%meta.k{}%", n + 1);
        meta.insert(format!("k{n}"), next.repeat(10).into());
    }
    let start = Instant::now();
    let (out, warning) = fill_with_warning("%meta.k0%", true, meta.into(), json!({}));
    assert!(out.len() < 2 * 1024 * 1024, "{}", out.len());
    // Each step is ten times as many, and a million of `%meta.k6%` is too much.
    assert!(out.starts_with("%meta.k5%"), "{}", &out[..20]);
    let warning = warning.unwrap();
    assert!(warning.contains("%meta.k5%"), "{warning}");
    assert!(start.elapsed() < Duration::from_secs(2));
}

#[test]
fn many_placeholders_on_a_long_page_are_quick() {
    let meta: Map<String, Value> = (0..2000).map(|n| (n.to_string(), json!("x"))).collect();
    let body = "%meta.".repeat(50_000);
    let start = Instant::now();
    assert_eq!(fill(&body, true, meta.into(), json!({})), body);
    let took = start.elapsed();
    // 600 MB are searched here. That takes a tenth of a second, but several
    // seconds if the search itself isn't optimised.
    // CI has these checks in optimised code too, and says so.
    let is_optimised = !cfg!(debug_assertions) || std::env::var_os("ALOLA_OPTIMISED").is_some();
    let limit = if is_optimised { 5 } else { 30 };
    assert!(took < Duration::from_secs(limit), "took {took:?}");
}

/// As in Pico 3.
#[test]
fn order_by_a_value_in_a_value() {
    let site = ranked(&[
        ("a", "{x: {y: 3}, list: [1]}"),
        ("b", "{x: {y: 1}, list: [3]}"),
        ("c", "{x: 5}"),
        ("d", ""),
        ("e", "{x: {y: 2}, list: [2]}"),
    ]);
    let order = |name: &str, order: &str| {
        let config =
            format!("pages_order_by: meta\npages_order_by_meta: {name}\npages_order: {order}\n");
        site.ids(&config).join("")
    };
    assert_eq!(order("Rank.x.y", "asc"), "beacd");
    assert_eq!(order("Rank.x.y", "desc"), "dcaeb");
    assert_eq!(order("Rank.list.0", "asc"), "aebcd");
    assert_eq!(order("Rank.none.y", "asc"), "abcde");

    // Pico 2 only knows whole names.
    let site = Site::new(&[
        ("a", "---\nx.y: 2\nx: {y: 1}\n---\n"),
        ("b", "---\nx.y: 1\nx: {y: 2}\n---\n"),
    ]);
    let config = "pages_order_by: meta\npages_order_by_meta: x.y\n";
    assert_eq!(site.ids(config), ["b", "a"]);
}
