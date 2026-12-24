//! robots.txt, sitemap.xml and the feed, which some plugins of Pico make.

mod support;

use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use alola::export::{Report, build};
use alola::site::{PageResponse, Site};
use support::{folder, get, write};
use tempfile::TempDir;

const ROBOTS: (&str, &str) = ("plugins/PicoRobots/PicoRobots.php", "<?php");
const XML: (&str, &str) = ("plugins/PicoXMLSitemap.php", "<?php");
const FEED: (&str, &str) = ("plugins/RssMaker.php", "<?php");
const FEED_ON: (&str, &str) = ("config/feed.yml", "RssMaker.enabled: true");
const NEW: &str = "https://new.example/a/";

fn with(files: &[&[(&str, &str)]]) -> TempDir {
    folder(&files.concat())
}

fn load(root: &TempDir) -> Site {
    Site::load(root.path()).unwrap_or_else(|e| panic!("{e:#}"))
}

/// What a visitor gets, which must be there.
fn text(site: &Site, url: &str) -> PageResponse {
    let page = get(site, url);
    assert_eq!(page.status, 200, "{url}: {}", page.body);
    page
}

struct Export {
    out: TempDir,
    report: Report,
}

fn export(root: &TempDir, address: Option<&str>) -> Export {
    let out = tempfile::tempdir().unwrap();
    let report = build(root.path(), out.path(), address);
    assert_eq!(report.error, None);
    Export { out, report }
}

impl Export {
    fn text(&self, file: &str) -> String {
        fs::read_to_string(self.out.path().join(file)).unwrap_or_else(|e| panic!("{file}: {e}"))
    }

    fn has(&self, file: &str) -> bool {
        self.out.path().join(file).exists()
    }

    fn notes(&self) -> String {
        let notes = self.report.notes.iter();
        notes.map(|note| note.text.clone() + "\n").collect()
    }
}

/// What is between each `<name>` and `</name>`.
fn all<'t>(xml: &'t str, name: &str) -> Vec<&'t str> {
    let (start, end) = (format!("<{name}>"), format!("</{name}>"));
    let parts = xml.split(&*start).skip(1);
    parts
        .map(|part| part.split(&*end).next().unwrap())
        .collect()
}

/// Checks that each tag has its end, and that nothing is in the text which XML
/// doesn't allow.
fn is_well_formed(xml: &str) {
    let is_bad = |c: char| c < ' ' && !"\t\r\n".contains(c) || "\u{fffe}\u{ffff}".contains(c);
    assert!(!xml.contains(is_bad), "{xml:?}");
    let rest = xml.strip_prefix("<?xml version=\"1.0\" encoding=\"UTF-8\"?>");
    let mut open = Vec::new();
    for part in rest.expect(xml).split('<').skip(1) {
        let (tag, text) = part.split_once('>').expect(part);
        assert!(!text.contains("]]>"), "{part}");
        for entity in text.split('&').skip(1) {
            let name = entity.split(';').next().unwrap();
            assert!(
                ["amp", "lt", "gt", "quot", "apos"].contains(&name),
                "{part}"
            );
        }
        if let Some(name) = tag.strip_prefix('/') {
            assert_eq!(open.pop(), Some(name), "{xml}");
        } else if !tag.ends_with('/') {
            open.push(tag.split(' ').next().unwrap());
        }
    }
    assert!(open.is_empty(), "{open:?}");
}

/// Pages of all kinds. Only some of them are for visitors.
const PAGES: &[(&str, &str)] = &[
    (".htaccess", "RewriteRule ^closed(/|$) - [F]\n"),
    (
        "content/closed.md",
        "---\nTitle: Shut\nDate: 2020-01-02\n---\nx",
    ),
    (
        "content/_draft.md",
        "---\nTitle: Draft\nDate: 2020-01-02\n---\nx",
    ),
    ("content/_in/a.md", "---\nDate: 2020-01-02\n---\nx"),
    (
        "content/hidden.md",
        "---\nHidden: true\nDate: 2020-01-02\n---\nx",
    ),
    ("content/404.md", "---\nDate: 2020-01-02\n---\nx"),
    ("content/bad.md", "---\nDate: 2020-01-02\na: [\n---\nx"),
    (
        "content/lost.md",
        "---\nDate: 2020-01-02\nTemplate: [none]\n---\nx",
    ),
    (
        "content/fails.md",
        "---\nDate: 2020-01-02\nTemplate: fails\n---\nx",
    ),
    ("content/both.md", "---\nDate: 2020-01-02\n---\nx"),
    ("content/both/index.md", "---\nDate: 2020-01-03\n---\nx"),
    ("content/quiet.md", "---\nRobots: NOINDEX,nofollow\n---\nx"),
    ("content/no.md", "---\nSitemap: false\n---\nx"),
    ("content/über uns.md", "x"),
    ("themes/default/fails.twig", "{{ [1]|upper }}{{ 1 % 0 }}"),
];

#[test]
fn nothing_is_made_by_itself() {
    let site = load(&folder(&[("plugins/Other.php", "<?php"), FEED]));
    for url in ["/robots.txt", "/sitemap.xml", "/feed"] {
        assert_eq!(get(&site, url).status, 404, "{url}");
    }
    let off = [
        ROBOTS,
        XML,
        (
            "config/a.yml",
            "PicoRobots.enabled: false\nPicoXMLSitemap:\n  enabled: false",
        ),
    ];
    assert_eq!(get(&load(&folder(&off)), "/sitemap.xml").status, 404);
    // These plugins are for older versions, so Pico needs that one for them.
    let off = [ROBOTS, ("config/a.yml", "PicoDeprecated.enabled: false")];
    assert_eq!(get(&load(&folder(&off)), "/sitemap.xml").status, 404);
}

#[test]
fn a_sitemap_has_the_pages_that_visitors_can_get() {
    let root = with(&[PAGES, &[ROBOTS]]);
    let site = load(&root);
    let page = text(&site, "/sitemap.xml");
    assert_eq!(page.content_type, "application/xml; charset=utf-8");
    is_well_formed(&page.body);
    let wanted = ["http://x/", "http://x/both", "http://x/%C3%BCber%20uns"];
    assert_eq!(all(&page.body, "loc"), wanted);
    assert_eq!(text(&site, "/?sitemap.xml").body, page.body);

    let made = export(&root, Some(NEW));
    let xml = made.text("sitemap.xml");
    is_well_formed(&xml);
    // An export doesn't look at the rules of a web server.
    let wanted = ["", "both/", "closed/", "%C3%BCber%20uns/"].map(|page| format!("{NEW}{page}"));
    assert_eq!(all(&xml, "loc"), wanted);
    assert_eq!(
        made.text("robots.txt"),
        format!("Sitemap: {NEW}sitemap.xml\n")
    );
    // Both are there now, so nothing says that they are missing.
    assert!(!made.notes().contains("plugin"), "{}", made.notes());
}

#[test]
fn the_other_sitemap_plugin_has_its_own_rules() {
    let root = with(&[PAGES, &[XML]]);
    write(
        root.path(),
        "content/dated.md",
        "---\nDate: 2021-03-04 10:00\n---\nx",
    );
    write(root.path(), "content/odd.md", "---\nDate: some day\n---\nx");
    write(root.path(), "config/z.yml", "timezone: Europe/Berlin");
    let site = load(&root);
    let xml = text(&site, "/sitemap.xml").body;
    is_well_formed(&xml);
    let wanted = ["", "both", "dated", "no", "odd", "quiet", "%C3%BCber%20uns"];
    assert_eq!(
        all(&xml, "loc"),
        wanted.map(|page| format!("http://x/{page}"))
    );
    // To Pico, a date without a time is midnight in UTC.
    let dates = ["2020-01-03T01:00:00+01:00", "2021-03-04T10:00:00+01:00"];
    assert_eq!(all(&xml, "lastmod"), dates);
    assert_eq!(get(&site, "/robots.txt").status, 404);
}

#[test]
fn pages_and_settings_say_more_about_a_sitemap() {
    let root = folder(&[
        ROBOTS,
        (
            "content/a.md",
            "---\nSitemap:\n    lastmod: 2017-12-01\n    changefreq: weekly\n    priority: 0.74\n---\nx",
        ),
        (
            "content/b.md",
            "---\nRobots: noindex\nSitemap:\n    lastmod: never\n    changefreq: often\n    priority: 7\n---\nx",
        ),
        ("content/_c.md", "---\nSitemap: true\n---\nx"),
        (
            "content/hidden.md",
            "---\nHidden: true\nSitemap: true\n---\nx",
        ),
        ("assets/a b.pdf", "x"),
        (
            "config/r.yml",
            "PicoRobots:\n  sitemap:\n    - url: '%base_url%?a'\n      changefreq: yearly\n    \
             - url: '%base_url%/assets/a%20b.pdf'\n      lastmod: '2020-02-03 04:05:06 UTC'\n    \
             - url: https://other.example/?a=1&b=2\n    - url: '%base_url%/_c'\n    \
             - url: '%base_url%/team/max'\n    - priority: 1\n",
        ),
    ]);
    let xml = text(&load(&root), "/sitemap.xml").body;
    is_well_formed(&xml);
    let wanted = [
        "http://x/",
        "http://x/a",
        "http://x/b",
        "http://x/a",
        "http://x/assets/a%20b.pdf",
        "https://other.example/?a=1&amp;b=2",
    ];
    assert_eq!(all(&xml, "loc"), wanted, "{xml}");
    let dates = ["2017-12-01T00:00:00+00:00", "2020-02-03T04:05:06+00:00"];
    assert_eq!(all(&xml, "lastmod"), dates);
    assert_eq!(all(&xml, "changefreq"), ["weekly", "yearly"]);
    assert_eq!(all(&xml, "priority"), ["0.7", "1"]);

    let made = export(&root, Some(NEW));
    let wanted = [
        NEW,
        "https://new.example/a/a/",
        "https://new.example/a/b/",
        "https://new.example/a/a/",
        "https://new.example/a/assets/a%20b.pdf",
        "https://other.example/?a=1&amp;b=2",
    ];
    assert_eq!(all(&made.text("sitemap.xml"), "loc"), wanted);
    assert!(made.has("assets/a b.pdf"));
    let notes = made.notes();
    assert!(
        notes.contains("the sitemap leaves out %base_url%/_c, %base_url%/team/max"),
        "{notes}"
    );
}

#[test]
fn addresses_of_the_settings_are_encoded() {
    let urls = [
        "'%base_url%/assets/ä b.pdf'",
        "'https://other.example/ü ber?q=é \"x\"#%20'",
    ];
    let config = format!(
        "PicoRobots:\n  sitemap:\n    - url: {}\n    - url: {}\n",
        urls[0], urls[1]
    );
    let root = folder(&[ROBOTS, ("assets/ä b.pdf", "x"), ("config/r.yml", &config)]);
    let other = "https://other.example/%C3%BC%20ber?q=%C3%A9%20%22x%22#%20";
    let xml = text(&load(&root), "/sitemap.xml").body;
    let wanted = ["http://x/", "http://x/assets/%C3%A4%20b.pdf", other];
    assert_eq!(all(&xml, "loc"), wanted);
    let made = export(&root, Some(NEW));
    let file = format!("{NEW}assets/%C3%A4%20b.pdf");
    assert_eq!(all(&made.text("sitemap.xml"), "loc"), [NEW, &file, other]);
    assert!(made.has("assets/ä b.pdf"));
}

/// The host stays, as it is no part of a path.
#[test]
fn an_address_with_accents_is_spelt_in_one_way() {
    let config = "base_url: https://ü.example/ä b/\nPicoRobots:\n  sitemap:\n    \
                  - url: '%base_url%/assets/é.pdf'\n    - url: https://é.example\n    \
                  - url: https://é.example/é?é\n  robots:\n    - disallow: /ä b/x\n";
    let page = "---\nDate: 2020-01-01\n---\nx";
    let root = folder(&[
        ROBOTS,
        FEED,
        FEED_ON,
        ("assets/é.pdf", "x"),
        ("content/index.md", page),
        ("config/r.yml", config),
    ]);
    let others = ["https://é.example", "https://é.example/%C3%A9?%C3%A9"];
    let check = |sitemap: &str, feed: &str, robots: &str, base: &str, slash: &str| {
        let file = format!("{base}assets/%C3%A9.pdf");
        assert_eq!(all(sitemap, "loc"), [base, &file, others[0], others[1]]);
        assert_eq!(all(feed, "link"), [base, base]);
        assert!(
            feed.contains(&format!("href=\"{base}feed{slash}\"")),
            "{feed}"
        );
        assert!(
            robots.starts_with(&format!("Sitemap: {base}sitemap.xml\n")),
            "{robots}"
        );
    };
    let site = load(&root);
    let [sitemap, feed, robots] =
        ["/sitemap.xml", "/feed", "/robots.txt"].map(|url| text(&site, url).body);
    check(
        &sitemap,
        &feed,
        &robots,
        "https://ü.example/%C3%A4%20b/",
        "",
    );
    let made = export(&root, Some("https://ö.example/ö"));
    let [sitemap, feed, robots] =
        ["sitemap.xml", "feed/index.html", "robots.txt"].map(|file| made.text(file));
    check(&sitemap, &feed, &robots, "https://ö.example/%C3%B6/", "/");
    assert!(
        made.notes().contains("old folder /ä b/"),
        "{}",
        made.notes()
    );
}

#[test]
fn an_export_names_rules_for_the_old_folder() {
    let rules = "base_url: https://old.example/pico/\nPicoRobots:\n  robots:\n    \
                 - disallow: [/pico/private/, /pico, /picoo, /]\n      allow: /pico/private/me\n";
    let root = folder(&[ROBOTS, ("config/r.yml", rules)]);
    let wanted = "start with the site's old folder /pico/";
    for (address, is_noted) in [
        ("https://new.example/", true),
        (NEW, true),
        ("https://new.example/pico", false),
    ] {
        let notes = export(&root, Some(address)).notes();
        assert_eq!(notes.contains(wanted), is_noted, "{address}: {notes}");
        assert_eq!(
            notes.contains(": /pico/private/, /pico, /pico/private/me\n"),
            is_noted,
            "{address}: {notes}"
        );
    }
    let site = load(&root);
    assert!(text(&site, "/robots.txt").warnings.is_empty());
}

#[test]
fn robots_txt_has_the_rules_of_the_settings() {
    let rules = "PicoRobots:\n  robots:\n    - user_agents: BadBot\n      disallow: /\n    \
                 - disallow: [/private/, '/a&b/']\n      allow: /private/me\n    - user_agents: [A, B]\n    \
                 - allow: \"/x\\nDisallow: /\"\n";
    let root = folder(&[ROBOTS, ("config/r.yml", rules)]);
    let page = text(&load(&root), "/robots.txt");
    assert_eq!(page.content_type, "text/plain; charset=utf-8");
    let wanted = "Sitemap: http://x/sitemap.xml\n\nUser-agent: BadBot\nDisallow: /\n\n\
                  User-agent: *\nDisallow: /private/\nDisallow: /a&b/\nAllow: /private/me\n\n\
                  User-agent: A\nUser-agent: B\nDisallow: /\n\n\
                  User-agent: *\nAllow: /x Disallow: /\n";
    assert_eq!(page.body, wanted);
    let notes = export(&root, Some(NEW)).notes();
    assert!(
        notes.contains("robots.txt only counts in the top folder of a host"),
        "{notes}"
    );
    let notes = export(&root, Some("https://new.example")).notes();
    assert!(!notes.contains("robots.txt"), "{notes}");
}

#[test]
fn a_rule_that_shuts_all_search_engines_out_unasked_is_named() {
    let shut_out = |rule: &str, more: &[(&str, &str)]| {
        let rules = format!("PicoRobots:\n  robots:\n    - {rule}\n");
        let root = with(&[&[ROBOTS, ("config/r.yml", &rules)], more]);
        let site = load(&root);
        let wanted = "robots.txt keeps all search engines from the whole site";
        let is_named = site.warnings.join("\n").contains(wanted);
        assert_eq!(
            export(&root, Some("https://new.example"))
                .notes()
                .contains(wanted),
            is_named
        );
        is_named
    };
    for rule in [
        "user_agents: '*'",
        "disallow: []",
        "{user_agents: [A, '*']}",
    ] {
        assert!(shut_out(rule, &[]), "{rule}");
        assert!(!shut_out(rule, &[("robots.txt", "x")]), "{rule}");
    }
    for rule in ["user_agents: BadBot", "disallow: /", "allow: /"] {
        assert!(!shut_out(rule, &[]), "{rule}");
    }
}

#[test]
fn a_feed_has_the_dated_pages_in_the_reverse_order_of_the_site() {
    let root = with(&[PAGES, &[FEED, FEED_ON]]);
    write(
        root.path(),
        "content/a.md",
        "---\nTitle: A & B <i>\nDescription: 1 < 2\nDate: 2021-03-04 10:00\n---\n*Hi*",
    );
    write(
        root.path(),
        "content/b.md",
        "---\nTitle: Odd\nDate: some day\n---\n",
    );
    write(
        root.path(),
        "config/z.yml",
        "site_title: Mine & yours\ntimezone: Europe/Berlin",
    );
    let site = load(&root);
    let page = text(&site, "/feed");
    assert_eq!(page.content_type, "application/rss+xml; charset=utf-8");
    is_well_formed(&page.body);
    let xml = page.body;
    assert_eq!(
        all(&xml, "title"),
        ["Mine &amp; yours", "", "Odd", "A &amp; B &lt;i&gt;"]
    );
    assert_eq!(
        all(&xml, "link"),
        ["http://x/", "http://x/both", "http://x/b", "http://x/a"]
    );
    assert_eq!(
        all(&xml, "guid"),
        ["http://x/both", "http://x/b", "http://x/a"]
    );
    // The date that can't be read isn't there.
    let dates = [
        "Fri, 03 Jan 2020 01:00:00 +0100",
        "Thu, 04 Mar 2021 10:00:00 +0100",
    ];
    assert_eq!(all(&xml, "pubDate"), dates);
    assert!(
        xml.contains("<description>1 &amp;lt; 2</description>"),
        "{xml}"
    );
    assert!(
        xml.contains("<atom:link href=\"http://x/feed\" rel=\"self\""),
        "{xml}"
    );
    assert_eq!(text(&site, "/feed/").body, xml);

    // An export doesn't look at the rules of a web server.
    fs::remove_file(root.path().join(".htaccess")).unwrap();
    let xml = text(&load(&root), "/feed").body;
    let made = export(&root, Some(NEW));
    let exported = made.text("feed/index.html");
    is_well_formed(&exported);
    assert_eq!(
        all(&exported, "guid"),
        ["closed/", "both/", "b/", "a/"].map(|page| format!("{NEW}{page}"))
    );
    // Otherwise they are the same.
    let same = exported
        .replace("/</", "</")
        .replace("feed/\"", "feed\"")
        .replace(NEW.trim_end_matches('/'), "http://x");
    assert_eq!(same, xml.replace("/</", "</"));
}

#[test]
fn a_site_ordered_by_date_has_a_feed_with_the_newest_first() {
    let root = folder(&[
        FEED,
        FEED_ON,
        ("config/z.yml", "pages_order_by: date"),
        ("content/a.md", "---\nDate: 2022-01-01\n---\nx"),
        ("content/b.md", "---\nDate: 2020-01-01\n---\nx"),
        ("content/c.md", "---\nDate: 2021-01-01\n---\nx"),
    ]);
    let xml = text(&load(&root), "/feed").body;
    assert_eq!(
        all(&xml, "guid"),
        ["http://x/a", "http://x/c", "http://x/b"]
    );
}

/// As with the plugin. A template can keep the text for some visitors.
#[test]
fn a_feed_has_the_description_of_a_page_but_never_its_text() {
    let page = "---\nTitle: A\nDescription: About it\nDate: 2020-01-01\n---\nSecret";
    let root = folder(&[FEED, FEED_ON, ("content/a.md", page)]);
    let served = text(&load(&root), "/feed").body;
    let made = export(&root, Some(NEW)).text("feed/index.html");
    for xml in [served, made] {
        is_well_formed(&xml);
        assert!(
            !xml.contains("Secret") && !xml.contains("content:"),
            "{xml}"
        );
        assert_eq!(all(&xml, "description")[1], "About it");
    }
}

#[test]
fn odd_characters_do_no_harm() {
    let odd = "---\nTitle: \"a ]]> \\x01\\uFFFE b\"\nDescription: \"]]>\\x0b\"\nDate: 2020-01-01\n---\n]]> \u{1}\u{b}\u{ffff} <![CDATA[ &nbsp; </item>";
    // Windows has no names with a `<`.
    let name = match cfg!(windows) {
        true => "content/a'&b.md",
        false => "content/a'&<b.md",
    };
    let root = folder(&[FEED, FEED_ON, ROBOTS, ("content/a.md", odd), (name, "x")]);
    let site = load(&root);
    let xml = text(&site, "/feed").body;
    is_well_formed(&xml);
    assert_eq!(all(&xml, "title")[1], "a ]]&gt;  b");
    is_well_formed(&text(&site, "/sitemap.xml").body);
    let made = export(&root, Some(NEW));
    is_well_formed(&made.text("feed/index.html"));
    is_well_formed(&made.text("sitemap.xml"));
}

#[test]
fn an_empty_site_has_empty_files() {
    let root = folder(&[FEED, FEED_ON, ROBOTS]);
    fs::remove_file(root.path().join("content/index.md")).unwrap();
    let site = load(&root);
    for (url, item) in [("/feed", "item"), ("/sitemap.xml", "url")] {
        let xml = text(&site, url).body;
        is_well_formed(&xml);
        assert!(all(&xml, item).is_empty(), "{xml}");
    }
    write(
        root.path(),
        "content/index.md",
        "---\nRobots: noindex\n---\nx",
    );
    let notes = export(&root, Some(NEW)).notes();
    assert!(notes.contains("the sitemap has no pages"), "{notes}");
    let notes = export(&folder(&[ROBOTS]), Some(NEW)).notes();
    assert!(!notes.contains("the sitemap has no pages"), "{notes}");
}

#[test]
fn a_file_or_a_rule_of_the_site_comes_first() {
    let own = [
        ROBOTS,
        FEED,
        FEED_ON,
        ("robots.txt", "mine"),
        ("feed/index.html", "mine"),
        ("content/index.md", "[a](/feed/index.html)"),
    ];
    let root = folder(&own);
    let site = load(&root);
    // The server doesn't send such files, and names them at the start.
    assert_eq!(get(&site, "/robots.txt").status, 404);
    assert_eq!(get(&site, "/feed").status, 404);
    assert!(
        site.warnings
            .iter()
            .any(|warning| warning.contains("aren't sent") && warning.contains("robots.txt"))
    );
    let made = export(&root, Some(NEW));
    assert_eq!(made.text("robots.txt"), "mine");
    assert_eq!(made.text("feed/index.html"), "mine");
    assert!(made.has("sitemap.xml"));

    let root = folder(&[ROBOTS, (".htaccess", "RewriteRule ^sitemap\\.xml$ - [F]")]);
    assert_eq!(get(&load(&root), "/sitemap.xml").status, 404);
    let made = export(&root, Some(NEW));
    assert!(made.has("sitemap.xml"));
}

/// In Pico the plugin answers before the page does.
#[test]
fn a_page_with_the_same_address_is_not_seen() {
    let root = folder(&[
        FEED,
        FEED_ON,
        ROBOTS,
        ("content/feed.md", "A page"),
        ("content/feed/a.md", "Below"),
    ]);
    let site = load(&root);
    assert!(text(&site, "/feed").body.contains("<rss"));
    let xml = text(&site, "/sitemap.xml").body;
    assert_eq!(all(&xml, "loc"), ["http://x/", "http://x/feed/a"]);
    let made = export(&root, Some(NEW));
    assert!(made.text("feed/index.html").contains("<rss"));
    assert!(made.has("feed/a/index.html"));
    assert!(
        made.report
            .skipped
            .iter()
            .any(|item| item.what == "feed" && item.why == "no-address")
    );
}

#[test]
fn an_export_needs_an_address_for_them() {
    let links = "[a](%base_url%/feed) [b](%base_url%/?sitemap.xml) [c](/robots.txt)";
    let root = folder(&[ROBOTS, FEED, FEED_ON, ("content/a/b.md", links)]);
    let made = export(&root, None);
    for file in ["robots.txt", "sitemap.xml", "feed"] {
        assert!(!made.has(file), "{file}");
    }
    let notes = made.notes();
    let wanted = "robots.txt, sitemap.xml, feed: left out, as they need whole addresses";
    assert!(
        notes.contains(wanted) && notes.contains("--address"),
        "{notes}"
    );

    let made = export(&root, Some(NEW));
    let page = made.text("a/b/index.html");
    for link in ["../../feed/", "../../sitemap.xml", "../../robots.txt"] {
        assert!(page.contains(&format!("href=\"{link}\"")), "{page}");
    }
    let notes = made.notes();
    assert!(
        !notes.contains("isn't there") && !notes.contains("does nothing"),
        "{notes}"
    );
    assert!(
        notes.contains("web hosts send an index.html as HTML") && notes.contains("page feed"),
        "{notes}"
    );
}

#[test]
fn a_setting_does_the_same_without_a_plugin() {
    let setting = ("config/alola.yml", "alola_plugins: [PicoRobots, RssMaker]");
    let theme = (
        "themes/default/index.twig",
        "{{ config|keys|join(' ') }}{{ meta|keys|join(' ') }}",
    );
    let pages = [PAGES, &[("PicoRobots.txt", "x"), theme]].concat();
    let own = load(&with(&[&pages, &[setting]]));
    let plugin = load(&with(&[
        &pages,
        &[ROBOTS, FEED, ("config/alola.yml", "RssMaker.enabled: true")],
    ]));
    for url in ["/robots.txt", "/sitemap.xml", "/feed"] {
        assert_eq!(text(&own, url).body, text(&plugin, url).body, "{url}");
    }
    // Themes don't see the setting, but the plugin's own header.
    let page = text(&own, "/").body;
    assert!(
        !page.contains("alola") && page.contains("sitemap"),
        "{page}"
    );
    assert!(
        !own.warnings.join("\n").contains("setting"),
        "{:?}",
        own.warnings
    );

    for (value, wanted) in [
        ("[PicoRobot]", "no plugin \"PicoRobot\""),
        ("{a: 1}", "must be a list"),
        ("PicoRobots", ""),
    ] {
        let site = load(&folder(&[(
            "config/alola.yml",
            &format!("alola_plugins: {value}"),
        )]));
        let warnings = site.warnings.join("\n");
        assert_eq!(
            warnings.contains("alola_plugins"),
            !wanted.is_empty(),
            "{warnings}"
        );
        assert!(warnings.contains(wanted), "{warnings}");
        assert_eq!(get(&site, "/sitemap.xml").status == 200, wanted.is_empty());
    }
}

#[test]
fn what_has_no_effect_is_named() {
    let site = load(&folder(&[(
        "config/a.yml",
        "RssMaker.enabled: true\nPicoRobots:\n  robots: []",
    )]));
    let warnings = site.warnings.join("\n");
    for name in ["RssMaker", "PicoRobots"] {
        assert!(
            warnings.contains(&format!("setting \"{name}\" has no effect")),
            "{warnings}"
        );
    }
    let site = load(&folder(&[ROBOTS, ("themes/default/sitemap.twig", "x")]));
    let warnings = site.warnings.join("\n");
    assert!(
        warnings.contains("themes/default/sitemap.twig: Alola doesn't use this"),
        "{warnings}"
    );
    assert!(!warnings.contains("aren't run"), "{warnings}");
}

#[test]
fn addresses_without_rewriting() {
    let root = folder(&[
        ROBOTS,
        FEED,
        FEED_ON,
        ("config/z.yml", "rewrite_url: false"),
        (
            "content/a b.md",
            "---\nDate: 2020-01-01\n---\n[x](%base_url%?a%20b)",
        ),
    ]);
    let site = load(&root);
    assert_eq!(get(&site, "/sitemap.xml").status, 404);
    let xml = text(&site, "/?sitemap.xml").body;
    assert_eq!(all(&xml, "loc"), ["http://x/", "http://x/?a%20b"]);
    let xml = text(&site, "/?feed").body;
    assert_eq!(all(&xml, "guid"), ["http://x/?a%20b"]);
}

#[test]
fn many_pages_take_no_long_time() {
    fn site(count: usize) -> TempDir {
        let root = folder(&[FEED, FEED_ON, ROBOTS]);
        for n in 0..count {
            let page = format!("---\nTitle: {n}\nDate: 2020-01-01\n---\n[a](%base_url%/p{n}) text");
            write(root.path(), &format!("content/p{n}.md"), &page);
        }
        root
    }
    fn time(root: &Path) -> Duration {
        let site = Site::load(root).unwrap();
        let start = Instant::now();
        for url in ["/sitemap.xml", "/feed"] {
            assert_eq!(get(&site, url).status, 200);
        }
        start.elapsed()
    }
    let (small, large) = (site(1000), site(5000));
    let best = |root: &TempDir| (0..3).map(|_| time(root.path())).min().unwrap();
    let (small, large) = (best(&small), best(&large));
    assert!(
        large < small * 15 + Duration::from_millis(200),
        "{small:?} {large:?}"
    );
    assert!(large < support::at_most(20.0), "{large:?}");
}

/// The server doesn't read the site again for this.
#[test]
fn a_new_rule_counts_at_once() {
    let page = "---\nTitle: Inside\nDate: 2020-01-01\n---\nx";
    let root = folder(&[ROBOTS, FEED, FEED_ON, ("content/in/a.md", page)]);
    let site = load(&root);
    let has = || {
        let urls = ["/sitemap.xml", "/feed"];
        urls.map(|url| text(&site, url).body.contains("http://x/in/a"))
    };
    assert_eq!(has(), [true, true]);
    write(root.path(), ".htaccess", "RewriteRule ^in(/|$) - [F]");
    assert_eq!(has(), [false, false]);
    fs::remove_file(root.path().join(".htaccess")).unwrap();
    assert_eq!(has(), [true, true]);
}

/// A menu makes each page of a large site slow. A sitemap costs no more than all
/// pages once.
#[test]
fn a_sitemap_takes_as_long_as_the_pages() {
    let menu = "{% for p in pages %}<a href=\"{{ p.url }}\">{{ p.title }}</a>{% endfor %}";
    let root = folder(&[ROBOTS, ("themes/default/index.twig", menu)]);
    for n in 0..500 {
        write(root.path(), &format!("content/p{n}.md"), "x");
    }
    let site = load(&root);
    let start = Instant::now();
    for n in 0..500 {
        text(&site, &format!("/p{n}"));
    }
    let pages = start.elapsed();
    let start = Instant::now();
    text(&site, "/sitemap.xml");
    let first = start.elapsed();
    assert!(
        first < pages * 3 + Duration::from_millis(200),
        "{first:?} {pages:?}"
    );
    let start = Instant::now();
    for _ in 0..5 {
        text(&site, "/sitemap.xml");
    }
    let again = start.elapsed();
    assert!(
        again < pages + Duration::from_millis(200),
        "{again:?} {pages:?}"
    );
}
