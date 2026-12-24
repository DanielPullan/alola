//! Plugins of Pico whose work Alola does: pagination, tags, search, excerpts,
//! prefixes of files, contents, pictures, categories and menus. The templates are the examples of the plugins' own guides.
//! Then what only Alola has: redirects, scheduled posts, smaller pictures, related
//! posts and reading time.

mod support;

use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use alola::export::{Report, build, convert};
use alola::site::Site;
use image::ImageFormat;
use support::{folder, get, shown, write};
use tempfile::TempDir;

fn load(root: &TempDir) -> Site {
    Site::load(root.path()).unwrap_or_else(|e| panic!("{e:#}"))
}

/// What a visitor gets, without line ends and spaces at the start of lines.
fn text(site: &Site, url: &str) -> String {
    let page = get(site, url);
    assert_eq!(page.status, 200, "{url}: {}", page.body);
    page.body.lines().map(str::trim).collect()
}

struct Export {
    out: TempDir,
    report: Report,
}

fn export(root: &TempDir) -> Export {
    let out = tempfile::tempdir().unwrap();
    let report = build(root.path(), out.path(), None);
    assert_eq!(report.error, None);
    Export { out, report }
}

impl Export {
    fn text(&self, file: &str) -> String {
        let text = fs::read_to_string(self.out.path().join(file));
        let text = text.unwrap_or_else(|e| panic!("{file}: {e}"));
        let text = text.trim_start_matches('\u{feff}');
        text.lines().map(str::trim).collect()
    }

    fn has(&self, file: &str) -> bool {
        self.out.path().join(file).exists()
    }

    fn notes(&self) -> String {
        let notes = self.report.notes.iter().map(|note| &*note.text);
        let skipped = self.report.skipped.iter().map(|page| &*page.text);
        notes
            .chain(skipped)
            .map(|text| format!("{text}\n"))
            .collect()
    }
}

/// The three ways to have a plugin, and two not to.
fn ways(plugin: &str) -> [(Vec<(String, String)>, bool); 5] {
    let file = || (format!("plugins/{plugin}.php"), "<?php".to_owned());
    let setting = |text: String| ("config/z.yml".to_owned(), text);
    let on = format!("{plugin}.enabled: true");
    let named = format!("alola_plugins: [{plugin}]");
    let off = format!("{plugin}.enabled: false");
    [
        (vec![file(), setting(on)], true),
        (vec![setting(named.clone())], true),
        (vec![], false),
        (vec![file(), setting(off.clone())], false),
        (vec![setting(format!("{named}\n{off}"))], false),
    ]
}

/// Checks that `is_on` holds for a site just as the plugin is on.
fn follows_the_switch(plugin: &str, files: &[(&str, &str)], is_on: impl Fn(&Site) -> bool) {
    for (more, wanted) in ways(plugin) {
        let more = more.iter().map(|(name, text)| (&**name, &**text));
        let site = load(&folder(
            &files.iter().copied().chain(more).collect::<Vec<_>>(),
        ));
        assert_eq!(is_on(&site), wanted, "{:?}", site.warnings);
        let warnings = site.warnings.join("\n");
        assert!(!warnings.contains("aren't run"), "{warnings}");
        assert!(!warnings.contains("unknown setting"), "{warnings}");
    }
}

/// Checks that five times as many pages take about five times as long.
fn takes_linear_time(make: impl Fn(usize) -> TempDir, run: impl Fn(&Path)) {
    let (small, large) = (make(1000), make(5000));
    let time = |root: &TempDir| {
        let start = Instant::now();
        run(root.path());
        start.elapsed()
    };
    // Other work on the computer can slow down any of them, so one good round will do.
    // What isn't linear takes 25 times as long in each.
    let rounds = (0..8).map(|_| (time(&small), time(&large)));
    let mut seen = Vec::new();
    for (small, large) in rounds {
        if large < small * 12 + Duration::from_millis(200) {
            return;
        }
        seen.push((small, large));
    }
    panic!("{seen:?}");
}

/// A site of posts, and the settings of the plugins.
fn posts(count: usize, settings: &str, files: &[(&str, &str)]) -> TempDir {
    let root = folder(files);
    write(root.path(), "config/z.yml", settings);
    for n in 0..count {
        let day = n % 28 + 1;
        let page = format!(
            "---\nTitle: P{n}\nDate: {}-01-{day:02}\nTags: blog, t{}\n---\nSome *text* {n}",
            2000 + n / 28 % 90,
            n % 7
        );
        write(root.path(), &format!("content/blog/{n}.post{n}.md"), &page);
    }
    root
}

const FRONT: &str = "\
{% if current_page.id == 'index' %}
{% for page in paged_pages %}<h3><a href=\"{{ page.url }}\">{{ page.title }}</a></h3>{% endfor %}
{% if prev_page_url %}<a href=\"{{ prev_page_url }}\">Previous</a>{% endif %}
{% if next_page_url %}<a href=\"{{ next_page_url }}\">Next</a>{% endif %}
<p>{{ page_of_page }}</p>
{% else %}{{ content }}{% endif %}";

fn dated(names: &[(&'static str, &'static str)]) -> Vec<(String, String)> {
    let page = |(name, date): &(&str, &str)| {
        let text = format!("---\nTitle: {name}\nDate: {date}\n---\nx");
        (format!("content/{name}.md"), text)
    };
    names.iter().map(page).collect()
}

fn paged(settings: &str, template: &str) -> TempDir {
    let days = [
        ("a", "2020-01-01"),
        ("b", "2 March 2020"),
        ("c", "2020-02-01"),
        ("d", "2020-01-01"),
        ("e", "2021-01-01"),
    ];
    let root = folder(&[
        ("plugins/10-Pagination.php", "<?php"),
        ("content/about.md", "---\nTitle: About\n---\nx"),
        ("config/z.yml", settings),
        ("themes/default/index.twig", template),
    ]);
    for (name, text) in dated(&days) {
        write(root.path(), &name, &text);
    }
    root
}

#[test]
fn pagination_splits_the_dated_pages() {
    let root = paged("pagination_limit: 2", FRONT);
    let site = load(&root);
    let item = |name: &str| format!("<h3><a href=\"http://x/{name}\">{name}</a></h3>");
    let first = format!(
        "{}{}<a href=\"http://x/page/2\">Next</a><p>Page 1 of 3.</p>",
        item("e"),
        item("b")
    );
    assert_eq!(text(&site, "/"), first);
    assert_eq!(text(&site, "/page/1"), first);
    assert_eq!(
        text(&site, "/page/2"),
        format!(
            "{}{}<a href=\"http://x/page/1\">Previous</a><a href=\"http://x/page/3\">Next</a>\
             <p>Page 2 of 3.</p>",
            item("c"),
            item("a")
        )
    );
    assert!(text(&site, "/page/3/").starts_with(&item("d")));
    for url in [
        "/page/0",
        "/page/4",
        "/page/x",
        "/page/02",
        "/page",
        "/nothing/page/1",
    ] {
        assert_eq!(get(&site, url).status, 404, "{url}");
    }

    let made = export(&root);
    let page = made.text("page/2/index.html");
    assert!(page.contains("<a href=\"../../c/\">c</a>"), "{page}");
    assert!(
        page.contains("<a href=\"../../page/1/\">Previous</a>"),
        "{page}"
    );
    assert!(made.text("page/3/index.html").contains("Page 3 of 3."));
    assert!(made.has("page/1/index.html") && !made.has("page/4"));
    assert!(!made.notes().contains("isn't there"), "{}", made.notes());
}

#[test]
fn pagination_has_its_settings_and_its_html() {
    let show = "{{ pagination_links|raw }}|{{ prev_page_link|raw }}|{{ page_number }}/{{ total_pages }}|{{ page_indicator }}";
    let site = load(&paged(
        "pagination_limit: 3\npagination_filter_date: false\npagination_page_indicator: seite\n\
         pagination_flip_links: true\npagination_output_format: list\npagination_next_text: '< Older'\n\
         pagination_prev_text: 'Newer >'",
        show,
    ));
    let (prev, next) = (
        "<a href=\"http://x/seite/1\" id=\"prev_page_link\">Newer ></a>",
        "<a href=\"http://x/seite/3\" id=\"next_page_link\">< Older</a>",
    );
    assert_eq!(
        text(&site, "/seite/2"),
        format!("<ul id=\"pagination\"><li>{next}</li><li>{prev}</li></ul>|{prev}|2/3|seite")
    );
    let site = load(&paged("", show));
    assert_eq!(text(&site, "/"), "||1/1|page");
    let site = load(&paged("pagination_limit: 4\nrewrite_url: false", FRONT));
    assert!(text(&site, "/").contains("http://x/?page%2F2"));
    assert!(text(&site, "/?page%2F2").contains("Page 2 of 2."));
}

/// The guide's second way, and lists in folders for which the theme makes the links.
#[test]
fn pagination_works_below_the_front_page() {
    let list = "{% for page in paged_pages %}{{ page.title }} {% endfor %}\
                <a href=\"{{ next_page_url }}\">next</a>";
    let files = [
        ("content/blog/index.md", "x"),
        ("content/blog/2020.md", "real"),
    ];
    let sub_page =
        "pagination_sub_page: true\npagination_page_indicator: blog\npagination_limit: 2";
    let root = paged(sub_page, list);
    for (name, text) in files {
        write(root.path(), name, text);
    }
    let site = load(&root);
    assert!(text(&site, "/blog").starts_with("e b <a href=\"http://x/blog/2\""));
    assert!(text(&site, "/blog/2").starts_with("c a "));
    assert_eq!(get(&site, "/2").status, 404);
    assert!(export(&root).text("blog/3/index.html").starts_with("d "));

    let links = "{{ page_number }}{% for n in 1..total_pages %}\
                 <a href=\"{{ current_page.url }}/page/{{ n }}\">{{ n }}</a>{% endfor %}";
    let root = paged("pagination_limit: 2", links);
    write(root.path(), "content/blog/index.md", "x");
    assert!(text(&load(&root), "/blog/page/2").starts_with('2'));
    let made = export(&root);
    assert!(made.text("blog/page/3/index.html").starts_with('3'));
    assert!(
        made.text("a/page/2/index.html")
            .contains("href=\"../../../a/page/3/\"")
    );
}

#[test]
fn pagination_follows_the_switch() {
    let files = [
        ("themes/default/index.twig", "[{{ page_of_page }}]"),
        ("content/a.md", "---\nDate: 2020-01-01\n---\n"),
    ];
    follows_the_switch("Pagination", &files, |site| {
        text(site, "/") == "[Page 1 of 1.]" && get(site, "/page/1").status == 200
    });
}

#[test]
fn pagination_of_many_pages_takes_linear_time() {
    let theme = [("themes/default/index.twig", FRONT)];
    takes_linear_time(
        |count| posts(count, "alola_plugins: [Pagination]", &theme),
        |root| {
            let out = tempfile::tempdir().unwrap();
            assert_eq!(build(root, out.path(), None).error, None);
        },
    );
}

/// The copy has no plugins, and shows the same all the same.
#[test]
fn a_copy_without_plugins_does_the_same() {
    let root = paged("pagination_limit: 2", FRONT);
    let out = tempfile::tempdir().unwrap();
    let made = convert(root.path(), out.path()).unwrap_or_else(|e| panic!("{e:#}"));
    let notes = made.notes.join("\n");
    assert!(
        notes.contains("itself: Pagination") && !notes.contains("lost"),
        "{notes}"
    );
    let (site, copy) = (load(&root), load(&out));
    for url in ["/", "/page/3"] {
        assert_eq!(text(&site, url), text(&copy, url), "{url}");
    }
}

const TAGGED: &[(&str, &str)] = &[
    ("content/_draft.md", "---\nTags: blog\n---\nx"),
    (
        "content/blog/index.md",
        "---\nTitle: Blog\nFilter: blog\nTemplate: blog-list\n---\nAll:",
    ),
    (
        "content/blog/first.md",
        "---\nTitle: First\nTags: blog, pancakes\n---\nx",
    ),
    (
        "content/blog/second.md",
        "---\nTitle: Second\nTags:\n  - blog\n  - 2020\n---\nx",
    ),
    (
        "content/other.md",
        "---\nTitle: Other\nTags: blogs,pancakes\n---\nx",
    ),
    (
        "content/tags.md",
        "---\nTitle: Tags\nTemplate: tags\n---\nx",
    ),
    (
        "themes/default/blog-list.twig",
        "{{ content }}{% for page in pages|apply_tag_filter if page.title %}\
         <a href=\"{{ page.url }}\">{{ page.title }}</a>{% endfor %}",
    ),
    (
        "themes/default/index.twig",
        "{% for tag in meta.tags %}{{ tag }}:{% for page in pages if page.title and page.meta.tags %}\
         {% if tag in page.meta.tags and not (page.id ends with 'index') and page.id != current_page.id %}\
         {{ page.title }} {% endif %}{% endfor %}{% endfor %}|{{ pages|apply_tag_filter|length }}",
    ),
    (
        "themes/default/tags.twig",
        "{% set tag = url_param('tag', 'string') %}{% set tags = get_all_tags() %}\
         {% if tag %}{% for page in pages if page.title and tags and not (page.id ends with 'index') %}\
         {% if page.meta.tags is iterable %}{% set pageTags = page.meta.tags %}\
         {% else %}{% set pageTags = page.meta.tags|split(',') %}{% endif %}\
         {% for pageTag in pageTags %}{% if pageTag|trim == tag %}{{ page.title }} {% endif %}{% endfor %}\
         {% endfor %}{% else %}\
         {% for tag in tags|sort %}<a href=\"{{ current_page.url }}/?tag={{ tag }}\">{{ tag }}</a> {% endfor %}\
         {% endif %}",
    ),
    ("plugins/PicoTags.php", "<?php"),
];

#[test]
fn tags_filter_the_pages() {
    let root = folder(TAGGED);
    let site = load(&root);
    let first = "<a href=\"http://x/blog/first\">First</a>";
    let second = "<a href=\"http://x/blog/second\">Second</a>";
    assert_eq!(text(&site, "/blog"), format!("<p>All:</p>{first}{second}"));
    // Without a `Filter`, the filter does nothing.
    assert_eq!(
        text(&site, "/blog/first"),
        "blog:Second Other pancakes:Other |7"
    );
    let link = |tag: &str| format!("<a href=\"http://x/tags/?tag={tag}\">{tag}</a> ");
    assert_eq!(
        text(&site, "/tags"),
        ["2020", "blog", "blogs", "pancakes"]
            .map(link)
            .concat()
            .trim()
    );
    assert_eq!(text(&site, "/tags?tag=pancakes"), "First Other");

    let made = export(&root);
    let page = made.text("blog/index.html");
    assert!(
        page.contains("<a href=\"../blog/first/\">First</a>"),
        "{page}"
    );
    let notes = made.notes();
    assert!(
        notes.contains("the link tags/?tag=blog leads to the page, but"),
        "{notes}"
    );
}

#[test]
fn the_list_of_all_tags_has_none_that_only_hidden_pages_have() {
    let files = [
        (
            "themes/default/index.twig",
            "{{ get_all_tags()|join(',') }}|{{ pages|apply_tag_filter|length }}",
        ),
        ("content/index.md", "---\nFilter: secret\n---\n"),
        ("content/a.md", "---\nTags: x\n---\n"),
        ("content/b.md", "---\nHidden: true\nTags: x,secret\n---\n"),
        ("content/_c.md", "---\nTags: draft\n---\n"),
        ("config/z.yml", "alola_plugins: [PicoTags]"),
    ];
    // A page can still list them, as templates see hidden pages.
    assert_eq!(text(&load(&folder(&files)), "/"), "x|1");
}

#[test]
fn tags_follow_the_switch() {
    let show = (
        "themes/default/index.twig",
        "{{ pages|apply_tag_filter|length }}{{ meta.tags|join('+') }}",
    );
    let page = ("content/index.md", "---\nTags: a,b\nFilter: b\n---\n");
    follows_the_switch("PicoTags", &[show, page], |site| {
        let page = get(site, "/");
        let hint = "needs the plugin PicoTags (hint: with `alola_plugins: [PicoTags]`";
        assert_eq!(
            page.status == 200,
            !page.body.contains(hint),
            "{}",
            page.body
        );
        page.body == "1a+b"
    });
}

#[test]
fn tags_of_many_pages_take_linear_time() {
    let theme = [
        (
            "themes/default/index.twig",
            "{% for page in pages|apply_tag_filter %}{{ page.title }}{% endfor %}{{ get_all_tags()|length }}",
        ),
        ("content/index.md", "---\nFilter: blog\n---\n"),
    ];
    takes_linear_time(
        |count| posts(count, "alola_plugins: [PicoTags]", &theme),
        |root| {
            let site = Site::load(root).unwrap();
            assert!(get(&site, "/").body.ends_with('8'));
        },
    );
}

/// The template of the plugin's guide, with the rank.
const RESULTS: &str = "\
{% if search_terms %}{% set search_results = pages|apply_search %}{% if search_results %}\
<h2>Search results for {{ search_terms|e('html') }}</h2>\
{% for page in search_results %}<a href=\"{{ page.url }}\">{{ page.title }}</a> {{ page.search_rank }};{% endfor %}\
{% else %}<p>No results found for {{ search_terms|e('html') }}.</p>{% endif %}{% endif %}";

const SEARCHED: &[(&str, &str)] = &[
    (
        "content/search.md",
        "---\nTitle: Results\nTemplate: search\n---\n",
    ),
    (
        "content/blog/search.md",
        "---\nTitle: Results\nTemplate: search\n---\n",
    ),
    (
        "content/blog/cake.md",
        "---\nTitle: A cake\n---\nCake, cake and cakes. The end",
    ),
    (
        "content/blog/tea.md",
        "---\nTitle: Tea\n---\nWith a cake. The cup, the pot, the end",
    ),
    (
        "content/bread.md",
        "---\nTitle: Bread\n---\nNo pancakes, but caf\u{e9}",
    ),
    ("content/secret.md", "---\nTitle: Cake\n---\nx"),
    (
        "config/z.yml",
        "search_excludes: [secret]\nPicoSearch: {low_value_words: [the]}",
    ),
    ("plugins/40-PicoSearch.php", "<?php"),
    ("themes/default/search.twig", RESULTS),
];

#[test]
fn search_ranks_the_pages() {
    let root = folder(SEARCHED);
    let site = load(&root);
    let found = |url: &str| -> Vec<String> {
        let page = text(&site, url);
        let links = page.split("<a href=\"http://x/").skip(1);
        let link = |link: &str| link.trim_end().replace("\">", " ").replace("</a>", "");
        links.map(link).collect()
    };
    let cakes = [
        "blog/cake A cake 5;",
        "blog/tea Tea 0.2;",
        "bread Bread 0.01;",
    ];
    assert_eq!(found("/search/cake"), cakes);
    assert_eq!(found("/search?q=CAKE"), cakes);
    assert_eq!(found("/search/cake/page/2"), cakes);
    assert_eq!(found("/blog/search/cake"), cakes[..2]);
    assert_eq!(found("/blog/search?q=cake"), cakes[..2]);
    // Words that say little only count if there are no others.
    assert_eq!(found("/search/the%20pot"), ["blog/tea Tea 0.2;"]);
    assert_eq!(found("/search/the")[0], "blog/tea Tea 0.12;");
    assert_eq!(found("/search/caf%C3%A9"), ["bread Bread 0.2;"]);
    // The front matter counts too, as with the plugin: `Template`.
    assert_eq!(
        found("/search/te")[..2],
        ["blog/tea Tea 0.6;", "blog/search Results 0.1;"]
    );
    assert!(text(&site, "/search/zz+%3Cb%3E").contains("No results found for zz &lt;b&gt;."));
    assert_eq!(text(&site, "/search"), "");
    assert_eq!(get(&site, "/bread/search/cake").status, 404);
}

/// The plugin finds hidden pages. Here a search must not give away what nobody gets a
/// link to, also if the template only shows how many were found.
#[test]
fn search_finds_only_what_visitors_can_see() {
    let template = "{{ pages|apply_search|length }}:\
        {% for page in pages if page.search_rank %}{{ page.id }} {% endfor %}";
    let files = [
        SEARCHED[0],
        ("themes/default/search.twig", template),
        ("content/hidden.md", "---\nHidden: true\n---\nwalrus"),
        ("content/_draft.md", "walrus"),
        ("content/closed.md", "walrus"),
        ("content/club/minutes.md", "walrus"),
        ("content/seen.md", "---\nMood: walrus\n---\nx"),
        (".htaccess", "RewriteRule ^closed - [F]"),
        ("club/.htaccess", "Require all denied"),
        ("config/z.yml", "alola_plugins: [PicoSearch]"),
    ];
    // The rules are read each time, so the folder has to stay.
    let root = folder(&files);
    let site = load(&root);
    for url in ["/search/walrus", "/search?q=walrus"] {
        assert_eq!(text(&site, url), "1:seen", "{url}");
    }
    write(root.path(), ".htaccess", "");
    assert_eq!(text(&site, "/search/walrus"), "2:closed seen");
}

/// Each page of a list for the search, as its address, its title and its words.
fn list(made: &Export, folder: &str) -> Vec<[String; 3]> {
    let list = made.text(&format!("{folder}/alola-search.json"));
    let list: serde_json::Value = serde_json::from_str(&list).unwrap();
    let text = |value: &serde_json::Value| value.as_str().unwrap().to_owned();
    let pages = list["pages"].as_array().unwrap().iter();
    pages
        .map(|page| [text(&page[0]), text(&page[1]), text(&page[2])])
        .collect()
}

#[test]
fn an_export_has_lists_for_its_search_pages() {
    let made = export(&folder(SEARCHED));
    let addresses = |folder: &str| -> Vec<String> {
        let pages = list(&made, folder).into_iter();
        pages.map(|[address, ..]| address).collect()
    };
    // Not the page that the setting excludes.
    assert_eq!(
        addresses("search"),
        [
            "../",
            "../blog/cake/",
            "../blog/search/",
            "../blog/tea/",
            "../bread/",
            "../search/"
        ]
    );
    assert_eq!(
        addresses("blog/search"),
        ["../../blog/cake/", "../../blog/search/", "../../blog/tea/"]
    );
    // The words are in order, and each is there three times at most.
    let bread = &list(&made, "search")[4];
    assert_eq!(bread[1], "Bread");
    assert_eq!(bread[2], "bread but caf\u{e9} no pancakes, title:");
    let page = made.text("blog/search/index.html");
    let script = "<script src=\"../../alola-search.js\" defer></script>";
    for part in ["<div id=\"alola-search\">", "<noscript>", script] {
        assert_eq!(page.matches(part).count(), 1, "{part}: {page}");
    }
    let files = ["alola-search.js", "blog/search/alola-search.json"];
    let is_made = |file: &&str| made.report.made.iter().any(|name| name == file);
    assert!(files.iter().all(is_made), "{:?}", made.report.made);
    // Without the address of the site, the page for what isn't there can't have it.
    for file in ["404.html", "bread/index.html"] {
        assert!(!made.text(file).contains("alola-search"), "{file}");
    }
}

#[test]
fn the_list_for_the_search_has_only_what_visitors_can_see() {
    let files = [
        ("content/hidden.md", "---\nHidden: true\n---\nword"),
        ("content/_folder/draft.md", "word"),
        ("content/broken.md", "---\nTemplate: broken\n---\nword"),
        ("themes/default/broken.twig", "{{ 1 % 0 }}"),
        (
            "content/seen.md",
            "---\nTitle: <b>Seen</b>\nPassword: >\n  abc\nTags:\n- one\n- two\n# no\nPlace: x\n---\nword",
        ),
    ];
    let made = export(&folder(&[LATER, &files].concat()));
    let found = list(&made, "search");
    let words = found.iter().filter(|page| page[2].contains("word"));
    let addresses: Vec<&str> = words.map(|page| &*page[0]).collect();
    assert_eq!(addresses, ["../now/", "../seen/"]);
    // A header that themes don't show could be a secret.
    let seen = found.iter().find(|page| page[0] == "../seen/").unwrap();
    assert_eq!(seen[1], "<b>Seen</b>");
    assert_eq!(seen[2], "<b>seen</b> one tags: title: two word");
}

#[test]
fn the_script_goes_where_the_theme_wants_it() {
    let placed = |template: &str| {
        let theme = [SEARCHED[0], ("themes/default/search.twig", template)];
        let on = ("config/z.yml", "alola_plugins: PicoSearch");
        export(&folder(&[&theme[..], &[on]].concat())).text("search/index.html")
    };
    let page = placed("<body><main>x<!-- </main> --></main><footer></footer></body>");
    assert!(page.contains("--><div id=\"alola-search\">"), "{page}");
    assert!(page.contains("</script></main><footer>"), "{page}");
    let page = placed("<body>x<script>'</body>'</script></body>");
    assert!(page.contains("</script></body>"), "{page}");
    assert!(page.contains("'</body>'</script><div"), "{page}");
    let page = placed("<body><div class=a id='alola-search'>x</div></body>");
    assert_eq!(page.matches("alola-search").count(), 2, "{page}");
    assert_eq!(placed("{\"a\": 1}"), "{\"a\": 1}");
}

#[test]
fn links_and_forms_lead_to_the_search_of_an_export() {
    let form = "<form action=\"%base_url%/search\"><input name=\"q\"></form>";
    let text = format!(
        "[a](%base_url%/search/a+caf%C3%A9%26) [b](%base_url%/blog/search?q=b) \
         [c](%base_url%/search) [d](%base_url%/search?d=1)\n\n{form}"
    );
    let files = [SEARCHED, &[("content/index.md", &*text)]].concat();
    let root = folder(&files);
    let made = export(&root);
    let page = made.text("index.html");
    for link in [
        "href=\"search/?q=a%20caf%C3%A9%26\"",
        "href=\"blog/search/?q=b\"",
        "href=\"search/\"",
        "action=\"search/\"",
    ] {
        assert!(page.contains(link), "{link}: {page}");
    }
    let notes = made.notes();
    assert!(!notes.contains("a form needs a server"), "{notes}");
    assert!(notes.contains("the link search/?d=1 leads"), "{notes}");
    assert!(!notes.contains("?q="), "{notes}");

    // Then the page for what isn't there can lead old addresses on.
    let out = tempfile::tempdir().unwrap();
    let report = build(root.path(), out.path(), Some("https://x.example/a"));
    let page = Export { out, report }.text("404.html");
    let script = "<script src=\"/a/alola-search.js\" data-search=\"blog/search search\" defer>";
    assert!(page.contains(script), "{page}");
}

/// Every file of an export with what is in it.
fn all_files(made: &Export) -> Vec<(String, Vec<u8>)> {
    let mut files = Vec::new();
    let mut folders = vec![made.out.path().to_owned()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else {
                let name = path.strip_prefix(made.out.path()).unwrap();
                files.push((shown(name), fs::read(&path).unwrap()));
            }
        }
    }
    files.sort_unstable();
    files
}

#[test]
fn without_the_plugin_a_page_called_search_is_like_any_other() {
    let text = "---\nTitle: Find\n---\n<form><input name=\"q\"></form> [a](%base_url%/search?q=a)";
    let theme = ("themes/default/index.twig", "<main>{{ content }}</main>");
    let files = |name: &'static str| [(name, text), theme, ("content/index.md", "x")];
    for (more, is_on) in ways("PicoSearch") {
        let more: Vec<(&str, &str)> = more.iter().map(|(name, text)| (&**name, &**text)).collect();
        let made = export(&folder(&[&files("content/search.md")[..], &more].concat()));
        let page = made.text("search/index.html");
        assert_eq!(page.contains("alola-search"), is_on);
        assert_eq!(made.has("alola-search.js"), is_on);
        assert_eq!(made.notes().contains("a form needs a server"), !is_on);
        if is_on {
            continue;
        }
        // The same page under another name gives the same, but for that name.
        let other = export(&folder(&[&files("content/finder.md")[..], &more].concat()));
        let page = other.text("finder/index.html").replace("../search/", "./");
        assert_eq!(made.text("search/index.html"), page);
        let names = |made: &Export| all_files(made).len();
        assert_eq!(names(&made), names(&other));
    }
}

#[test]
fn a_large_list_for_the_search_gets_a_note() {
    let root = folder(SEARCHED);
    let words =
        |from: usize| -> String { (from..from + 70_000).map(|n| format!("w{n} ")).collect() };
    write(root.path(), "content/a.md", &words(100_000));
    assert!(!export(&root).notes().contains("the list for the search"));
    write(root.path(), "content/b.md", &words(200_000));
    // A picture in the text isn't a word.
    let picture = format!("![](data:image/png;base64,{})", "A".repeat(2_000_000));
    write(root.path(), "content/c.md", &picture);
    let notes = export(&root).notes();
    let wanted = "the list for the search, search/alola-search.json, has 1.1 MB";
    assert!(notes.contains(wanted), "{notes}");
}

#[test]
fn a_list_of_many_pages_takes_linear_time() {
    let theme = [SEARCHED[0], ("themes/default/search.twig", RESULTS)];
    takes_linear_time(
        |count| posts(count, "alola_plugins: [PicoSearch]", &theme),
        |root| {
            let out = tempfile::tempdir().unwrap();
            assert_eq!(build(root, out.path(), None).error, None);
        },
    );
}

#[test]
fn search_follows_the_switch() {
    let template = "{% for page in pages|apply_search %}{{ page.title }}\
                    {% else %}Nothing found for {{ search_terms }}.{% endfor %}";
    let files = [
        SEARCHED[0],
        ("content/bread.md", "---\nTitle: Bread\n---\nx"),
        ("themes/default/search.twig", template),
    ];
    follows_the_switch("PicoSearch", &files, |site| {
        get(site, "/search/cake").body == "Nothing found for cake."
            && get(site, "/search/bread").body == "Bread"
    });
}

#[test]
fn a_search_of_many_pages_takes_linear_time() {
    let theme = [SEARCHED[0], ("themes/default/search.twig", RESULTS)];
    takes_linear_time(
        |count| posts(count, "alola_plugins: [PicoSearch]", &theme),
        |root| {
            let site = Site::load(root).unwrap();
            assert!(text(&site, "/search/some%20text%20999").contains("P999"));
        },
    );
}

/// Comments of the header are for nobody, and the values are as `alola serve` finds them.
#[test]
fn the_list_for_the_search_has_no_comments_of_the_header() {
    let page = "---\nTitle: \"Heads # up\" # zzsecret\n# zzwhole\nTags: [one, two] # zztags\n\
                Date: 2020-02-03 # zzdate\nDescription: >\n  Folded\n  text\nOwn: zzown\n---\nBody # stays";
    let zone = ("config/zz.yml", "timezone: Pacific/Honolulu");
    let made = export(&folder(
        &[SEARCHED, &[("content/a.md", page), zone]].concat(),
    ));
    let found = list(&made, "search");
    let words = &*found.iter().find(|page| page[1] == "Heads # up").unwrap()[2];
    assert!(!words.contains("zz"), "{words}");
    for word in [
        "heads",
        "up",
        "one",
        "two",
        "2020-02-03",
        "folded",
        "text",
        "body",
        "stays",
    ] {
        assert!(words.split(' ').any(|own| own == word), "{word}: {words}");
    }
}

/// Anyone can ask, and as often as they like.
#[test]
fn no_question_takes_a_search_long() {
    let theme = [SEARCHED[0], ("themes/default/search.twig", RESULTS)];
    let root = posts(300, "alola_plugins: [PicoSearch]", &theme);
    let text_of_7_kb =
        "The weather is nice here on the coast, and nobody stays inside. ".repeat(110);
    for n in 0..300 {
        let page = format!("---\nTitle: P{n}\n---\n{text_of_7_kb}");
        write(root.path(), &format!("content/blog/{n}.post{n}.md"), &page);
    }
    let site = load(&root);
    let letters: Vec<String> = ('a'..='z').map(String::from).collect();
    let pairs = letters
        .iter()
        .flat_map(|a| letters.iter().map(move |b| format!("{a}{b}")));
    let pairs: Vec<String> = pairs.collect();
    for words in [
        vec!["e"; 500].join("+"),
        letters.join("+"),
        "e+t+a+o+i+n+s+r+h+l".into(),
        pairs.join("+"),
        "e".repeat(20_000),
        "e+".repeat(20_000),
    ] {
        let time = || {
            let start = Instant::now();
            assert_eq!(get(&site, &format!("/search?q={words}")).status, 200);
            start.elapsed()
        };
        let best = (0..5).map(|_| time()).min().unwrap();
        // It takes about 30 ms, but the computer can be busy.
        assert!(best < support::at_most(0.3), "{best:?} {}", &words[..19]);
    }
}

#[test]
fn a_search_takes_each_word_once_and_only_the_first_ones() {
    let root = folder(SEARCHED);
    let site = load(&root);
    let found = |words: &str| {
        let page = text(&site, &format!("/search/{words}"));
        page.split_once("</h2>").map(|(_, list)| list.to_owned())
    };
    assert_eq!(found("cup+CUP+cup+zz"), found("cup+zz"));
    assert!(found("cup+zz").is_some());
    let many = |count: usize| (0..count).map(|n| format!("zz{n}+")).collect::<String>();
    assert!(found(&(many(9) + "cup")).is_some());
    assert_eq!(found(&(many(10) + "cup")), None);
}

const EXCERPTS: &[(&str, &str)] = &[
    (
        "content/a.md",
        "---\nTitle: A\n---\nOne *two* [three](%base_url%/x) four five & six seven",
    ),
    ("content/b.md", "---\nTitle: B\n---\nOnly **this**"),
    (
        "themes/default/index.twig",
        "{% for page in pages if page.id != 'index' %}{{ page.excerpt|raw }}|{% endfor %}",
    ),
];

#[test]
fn excerpts_are_the_first_words_of_pages() {
    let plugins = [
        ("plugins/PicoExcerpt/PicoExcerpt.php", "<?php"),
        (
            "plugins/PicoParsePagesContent/PicoParsePagesContent.php",
            "<?php",
        ),
        (
            "config/z.yml",
            "PicoExcerpt.enabled: true\nexcerpt_length: 4",
        ),
    ];
    let root = folder(&[EXCERPTS, &plugins].concat());
    let site = load(&root);
    assert_eq!(text(&site, "/"), "One two three four&hellip;|Only this|");
    // This plugin brings the other one along.
    let show = (
        "themes/default/index.twig",
        "{{ pages.a.content|raw }}{{ pages['b'].content|raw }}{{ current_page.excerpt }}",
    );
    let root = folder(&[EXCERPTS, &plugins, &[show]].concat());
    assert_eq!(
        text(&load(&root), "/"),
        "<p>One <em>two</em> <a href=\"http://x/x\">three</a> four five &amp; six seven</p>\
         <p>Only <strong>this</strong></p>Welcome"
    );
    write(root.path(), "content/x.md", "x");
    let page = export(&root).text("index.html");
    assert!(page.contains("<a href=\"x/\">three</a>"), "{page}");
}

#[test]
fn excerpts_and_contents_follow_the_switch() {
    for (plugin, name) in [
        ("PicoExcerpt", "excerpt"),
        ("PicoParsePagesContent", "content"),
    ] {
        let show = format!("{{{{ pages.b.{name} is defined ? 'yes' : 'no' }}}}");
        let files = [EXCERPTS[1], ("themes/default/index.twig", &*show)];
        follows_the_switch(plugin, &files, |site| text(site, "/") == "yes");
        // Like the plugins themselves, they are off if nothing is said.
        let file = format!("plugins/{plugin}.php");
        let site = load(&folder(&[&files[..], &[(&*file, "<?php")]].concat()));
        assert_eq!(text(&site, "/"), "no");
    }
}

#[test]
fn excerpts_of_many_pages_take_linear_time() {
    takes_linear_time(
        |count| posts(count, "alola_plugins: [PicoExcerpt]", &EXCERPTS[2..]),
        |root| {
            let site = Site::load(root).unwrap();
            assert!(text(&site, "/").contains("Some text 999|"));
        },
    );
}

const PREFIXED: &[(&str, &str)] = &[
    (
        "content/blog/20160707.visit-us-on-github.md",
        "---\nTitle: Visit\n---\n[b](%base_url%/blog/20160708.next)",
    ),
    (
        "content/blog/20160708.next.md",
        "---\nTitle: Next\n---\nnext",
    ),
    // The higher one gets the address.
    (
        "content/blog/20160709.next.md",
        "---\nTitle: Newer\n---\nnewer",
    ),
    ("content/blog/sub/1.deep.md", "deep"),
    ("content/blog/1.real.md", "prefixed"),
    ("content/blog/real.md", "real"),
    ("content/misc/1.page.md", "misc"),
    ("content/misc/sub/1.page.md", "misc sub"),
    ("content/1.top.md", "top"),
    (
        "themes/default/index.twig",
        "{{ content }}{% for page in pages %}<a href=\"{{ page.url }}\">{{ page.id }}</a>{% endfor %}",
    ),
    ("plugins/PicoFilePrefixes.php", "<?php"),
];

#[test]
fn prefixes_are_left_out_of_addresses() {
    let root = folder(PREFIXED);
    let site = load(&root);
    let page = text(&site, "/blog/visit-us-on-github");
    assert!(
        page.starts_with("<p><a href=\"http://x/blog/20160708.next\">"),
        "{page}"
    );
    for (url, id) in [
        (
            "blog/visit-us-on-github",
            "blog/20160707.visit-us-on-github",
        ),
        ("blog/20160708.next", "blog/20160708.next"),
        ("blog/next", "blog/20160709.next"),
        ("blog/sub/deep", "blog/sub/1.deep"),
        ("blog/1.real", "blog/1.real"),
        ("blog/real", "blog/real"),
        ("misc/1.page", "misc/1.page"),
        ("1.top", "1.top"),
    ] {
        assert!(
            page.contains(&format!("<a href=\"http://x/{url}\">{id}</a>")),
            "{url}: {page}"
        );
        assert_eq!(get(&site, &format!("/{url}")).status, 200, "{url}");
    }
    assert!(text(&site, "/blog/next").starts_with("<p>newer</p>"));
    assert!(text(&site, "/blog/real").starts_with("<p>real</p>"));
    // The name of the file goes on working, as with the plugin.
    assert_eq!(get(&site, "/blog/20160707.visit-us-on-github").status, 200);
    assert_eq!(get(&site, "/misc/page").status, 404);

    let made = export(&root);
    let page = made.text("blog/visit-us-on-github/index.html");
    assert!(
        page.contains("<a href=\"../../blog/20160708.next/\">b</a>"),
        "{page}"
    );
    assert!(
        page.contains("<a href=\"../../blog/next/\">blog/20160709.next</a>"),
        "{page}"
    );
    assert!(!made.has("blog/20160707.visit-us-on-github"));
    assert!(made.report.skipped.is_empty(), "{}", made.notes());
    assert!(!made.notes().contains("isn't there"), "{}", made.notes());
}

#[test]
fn prefixes_have_their_settings() {
    for (setting, wanted) in [
        (
            "{recursiveDirs: [], dirs: [misc]}",
            ["blog/1.real", "misc/page", "misc/sub/1.page", "1.top"],
        ),
        (
            "{recursiveDirs: [misc]}",
            ["blog/1.real", "misc/page", "misc/sub/page", "1.top"],
        ),
        (
            "{recursiveDirs: [.]}",
            ["blog/1.real", "misc/page", "misc/sub/page", "top"],
        ),
        (
            "{recursiveDirs: [], dirs: [.]}",
            ["blog/1.real", "misc/1.page", "misc/sub/1.page", "top"],
        ),
    ] {
        let setting = format!("PicoFilePrefixes: {setting}");
        let site = load(&folder(&[PREFIXED, &[("config/z.yml", &setting)]].concat()));
        let page = text(&site, "/");
        for url in wanted {
            assert!(
                page.contains(&format!("\"http://x/{url}\"")),
                "{setting} {url}: {page}"
            );
        }
    }
}

/// What the site's own rules close stays closed at the short address too.
#[test]
fn prefixes_open_nothing_that_is_closed() {
    for rule in ["^blog/2016", "^blog/visit"] {
        let rule = format!("RewriteRule {rule} - [F]");
        let robots = ("config/z.yml", "alola_plugins: [PicoRobots]");
        // The rules are read each time, so the folder has to stay.
        let root = folder(&[PREFIXED, &[(".htaccess", &rule), robots]].concat());
        let site = load(&root);
        assert_eq!(get(&site, "/blog/visit-us-on-github").status, 404, "{rule}");
        let map = text(&site, "/sitemap.xml");
        assert!(
            !map.contains("visit") && map.contains("http://x/blog/real"),
            "{map}"
        );
        assert!(
            site.warnings.iter().any(|w| w.contains("visit-us")),
            "{:?}",
            site.warnings
        );
    }
}

/// A page with a `_` in front of its name or its folder's stays a draft, whatever makes
/// addresses and lists.
#[test]
fn drafts_have_no_address_with_any_plugin() {
    let on = "alola_plugins: [PicoRobots, RssMaker, Pagination, PicoTags, PicoSearch, PicoFilePrefixes, \
              Redirects, RelatedPosts]\nRedirects: {to-draft: blog/secret, to-file: blog/_2020.secret}\n\
              PicoFilePrefixes: {recursiveDirs: [.]}";
    let draft = "---\nTitle: SECRET\nDate: 2020-01-01\nTags: a\nAliases: old\n---\nword";
    let list = "{{ content }}{% for page in pages|apply_search %}{{ page.title }}{% endfor %}\
                {% for page in paged_pages %}{{ page.title }}{% endfor %}\
                {% for page in related_pages %}{{ page.title }}{% endfor %}";
    let files = [
        ("config/z.yml", on),
        (
            "content/a.md",
            "---\nTitle: A\nDate: 2020-01-01\nTags: a\n---\nword",
        ),
        ("content/search.md", "x"),
        ("content/blog/_2020.secret.md", draft),
        ("content/blog/_priv/2020.secret3.md", draft),
        ("content/_2020.top.md", draft),
        ("themes/default/index.twig", list),
    ];
    let root = folder(&files);
    let site = load(&root);
    for url in [
        "blog/secret",
        "blog/_2020.secret",
        "blog/_priv/secret3",
        "blog/_priv/2020.secret3",
        "top",
        "old",
        "blog/secret/page/1",
        "to-draft",
        "to-file",
    ] {
        for url in [format!("/{url}"), format!("/?{url}")] {
            let page = get(&site, &url);
            let is_shown = page.status == 200 && page.body.contains("word");
            assert!(!is_shown, "{url}");
            assert!(!page.body.contains("SECRET"), "{url}: {}", page.body);
            // The owner may name one in the settings. It leads to a 404.
            assert!(page.status != 301 || url.contains("to-"), "{url}");
        }
    }
    for url in ["/", "/a", "/search/word", "/feed", "/sitemap.xml"] {
        let page = text(&site, url);
        assert!(
            !page.contains("SECRET") && !page.contains("secret"),
            "{url}: {page}"
        );
    }
    let made = export(&root);
    assert!(!made.has("blog") && !made.has("top") && !made.has("old"));
}

#[test]
fn prefixes_follow_the_switch() {
    follows_the_switch("PicoFilePrefixes", &PREFIXED[..1], |site| {
        get(site, "/blog/visit-us-on-github").status == 200
    });
}

#[test]
fn prefixes_of_many_pages_take_linear_time() {
    takes_linear_time(
        |count| posts(count, "alola_plugins: [PicoFilePrefixes]", &[]),
        |root| {
            let site = Site::load(root).unwrap();
            for n in 0..1000 {
                assert_eq!(get(&site, &format!("/blog/post{n}")).status, 200);
            }
        },
    );
}

/// One line first of all, and everything goes on.
#[test]
fn pages_that_needed_a_sign_in_are_warned_of() {
    let warning = "open to everybody";
    for plugin in ["PicoAuth", "PicoUsers"] {
        let file = format!("plugins/{plugin}/{plugin}.php");
        let root = folder(&[(&*file, "<?php")]);
        let is_it = |text: &String| text.contains(warning) && text.contains(plugin);
        assert!(is_it(&load(&root).warnings[0]));
        assert!(is_it(&export(&root).report.notes[0].text));
        let out = tempfile::tempdir().unwrap();
        let notes = convert(root.path(), out.path()).unwrap().notes;
        assert!(is_it(&notes[0]), "{notes:?}");
        assert_eq!(notes.join("\n").matches(plugin).count(), 1, "{notes:?}");

        let off = format!("{plugin}.enabled: false");
        write(root.path(), "config/z.yml", &off);
        let site = load(&root);
        assert!(
            !site.warnings.join("\n").contains(warning),
            "{:?}",
            site.warnings
        );
    }
}

/// Checks that `is_on` holds just if the setting names the feature. A plugin of
/// Pico with the same name is another one.
fn is_only_on_if_named(name: &str, files: &[(&str, &str)], is_on: impl Fn(&TempDir) -> bool) {
    let named = format!("alola_plugins: [{name}]");
    let off = format!("{named}\n{name}.enabled: false");
    let unnamed = format!("{name}.enabled: true");
    let plugin = format!("plugins/{name}.php");
    for (more, wanted) in [
        (vec![("config/z.yml", &*named)], true),
        (vec![], false),
        (vec![("config/z.yml", &*off)], false),
        (
            vec![(&*plugin, "<?php"), ("config/z.yml", &*unnamed)],
            false,
        ),
    ] {
        let root = folder(&[files, &more].concat());
        assert_eq!(is_on(&root), wanted, "{more:?}");
        let warnings = load(&root).warnings.join("\n");
        let is_lost = more.iter().any(|(file, _)| *file == plugin);
        assert_eq!(warnings.contains("aren't run"), is_lost, "{warnings}");
        assert_eq!(warnings.contains("has no effect"), is_lost, "{warnings}");
    }
}

const MOVED: &[(&str, &str)] = &[
    (
        "config/z.yml",
        "alola_plugins: [Redirects]
Redirects:
    /old/page: /new
    shop: https://shop.example/a?b=1&c=\"2\"
    old.html: new#part
    /first: /second
    second/: /new
    /caf%C3%A9: assets/menu one.pdf
",
    ),
    ("content/new.md", "---\nAliases: 2016/hello, /hi\n---\nNew"),
    (
        "content/other.md",
        "[old](%base_url%/old/page) [gone](%base_url%/gone)",
    ),
    ("assets/menu one.pdf", "x"),
];

fn leads(site: &Site, url: &str) -> Option<String> {
    let page = get(site, url);
    assert_eq!(page.status == 301, page.location.is_some(), "{url}");
    page.location
}

#[test]
fn old_addresses_lead_to_new_ones() {
    let root = folder(MOVED);
    let site = load(&root);
    assert_eq!(site.warnings, [] as [&str; 0]);
    for (old, new) in [
        ("/old/page", "http://x/new"),
        ("/old/page/?utm=1", "http://x/new"),
        ("/shop", "https://shop.example/a?b=1&c=%222%22"),
        ("/old.html", "http://x/new#part"),
        // Straight to the end.
        ("/first", "http://x/new"),
        ("/second", "http://x/new"),
        ("/caf%C3%A9", "http://x/assets/menu%20one.pdf"),
        ("/2016/hello", "http://x/new"),
        ("/hi", "http://x/new"),
    ] {
        assert_eq!(leads(&site, old).as_deref(), Some(new), "{old}");
    }
    assert!(
        get(&site, "/shop")
            .body
            .contains("href=\"https://shop.example/a?b=1&amp;c=%222%22\"")
    );
    assert_eq!(leads(&site, "/new"), None);
    assert_eq!(get(&site, "/gone").status, 404);

    let made = export(&root);
    let page = made.text("old/page/index.html");
    assert!(page.contains("content=\"0; url=../../new/\""), "{page}");
    assert!(
        page.contains("rel=\"canonical\"") && !page.contains("<script"),
        "{page}"
    );
    assert!(made.text("old.html").contains("url=new/#part"));
    assert!(made.text("hi/index.html").contains("url=../new/"));
    assert!(
        made.text("shop/index.html")
            .contains("url=https://shop.example/a?b=1&amp;c=%222%22")
    );
    let page = made.text("other/index.html");
    assert!(page.contains("<a href=\"../old/page/\">old</a>"), "{page}");
    let notes = made.notes();
    assert!(
        notes.contains("gone") && !notes.contains("old/page"),
        "{notes}"
    );

    let out = tempfile::tempdir().unwrap();
    let report = build(root.path(), out.path(), Some("https://y.example/z/"));
    let page = fs::read_to_string(out.path().join("hi/index.html")).unwrap();
    assert!(
        page.contains("rel=\"canonical\" href=\"https://y.example/z/new/\""),
        "{page}"
    );
    assert!(report.made.contains(&"hi/index.html".to_owned()));
}

/// What is there comes first, nothing goes round in circles, and only addresses of
/// the web count.
#[test]
fn redirects_that_make_no_sense_are_left_out() {
    let root = folder(&[
        (
            "config/z.yml",
            "alola_plugins: [Redirects, PicoRobots]
Redirects:
    /there: /new
    cv.pdf: /new
    assets/gone.png: /new
    a: b
    b: /a
    c: c
    q: /?q
    r: /new?r&x=1
    s: /?t
    t: /s
    script: javascript:alert(1)
    host: //evil.example
    ../up: /new
    what?x=1: /new
    robots.txt: /new
    list: [x]
",
        ),
        ("content/there.md", "There"),
        ("content/new.md", "---\nAliases: [twice]\n---\nNew"),
        ("content/newer.md", "---\nAliases: [twice]\n---\nNewer"),
        ("content/_draft.md", "---\nAliases: [draft]\n---\nx"),
        ("cv.pdf", "x"),
        ("assets/a.png", "x"),
    ]);
    let site = load(&root);
    for url in [
        "there",
        "cv.pdf",
        "assets/gone.png",
        "a",
        "b",
        "c",
        "q",
        "r",
        "s",
        "t",
        "script",
        "host",
        "robots.txt",
        "list",
        "draft",
    ] {
        assert_eq!(leads(&site, &format!("/{url}")), None, "{url}");
    }
    assert_eq!(leads(&site, "/twice").as_deref(), Some("http://x/new"));
    let warnings = site.warnings.join("\n");
    for old in [
        "/there",
        "/cv.pdf",
        "/assets/gone.png",
        "/a",
        "/b",
        "/c",
        "/script",
        "/host",
        "../up",
        "what?x=1",
        "/robots.txt",
        "/list",
        "/twice",
    ] {
        assert!(
            warnings.contains(&format!("redirect from {old},")),
            "{old}: {warnings}"
        );
    }
    let made = export(&root);
    assert!(made.text("there/index.html").contains("There") && made.has("cv.pdf"));
    assert!(!made.has("a") && !made.has("script") && made.has("twice/index.html"));
    assert!(
        made.notes().contains("redirect from /there,"),
        "{}",
        made.notes()
    );
}

/// A whole address of the site itself is known once a visitor asks, or an export is
/// told where it will be.
#[test]
fn redirects_know_the_address_of_the_site() {
    let settings = "alola_plugins: [Redirects]\nRedirects: {a: 'http://x/b', b: 'https://x/a', c: 'http://x/'}";
    let root = folder(&[("config/z.yml", settings)]);
    let site = load(&root);
    assert_eq!(get(&site, "/a").status, 404);
    assert_eq!(get(&site, "/b").status, 404);
    assert_eq!(leads(&site, "/c").as_deref(), Some("http://x/"));
    let out = tempfile::tempdir().unwrap();
    build(root.path(), out.path(), Some("http://x"));
    assert!(!out.path().join("a").exists() && out.path().join("c/index.html").exists());
}

#[test]
fn redirects_open_nothing_that_is_closed() {
    let rule = (".htaccess", "RewriteRule ^(hi|private) - [F]");
    let private = ("content/private.md", "---\nAliases: [known]\n---\nx");
    let root = folder(&[MOVED, &[rule, private]].concat());
    let site = load(&root);
    assert_eq!(leads(&site, "/hi"), None);
    assert_eq!(leads(&site, "/known"), None);
    assert!(leads(&site, "/2016/hello").is_some());
}

#[test]
fn redirects_are_only_there_if_named() {
    is_only_on_if_named("Redirects", &MOVED[1..2], |root| {
        let made = export(root).has("hi/index.html");
        assert_eq!(leads(&load(root), "/hi").is_some(), made);
        made
    });
}

#[test]
fn redirects_of_many_pages_take_linear_time() {
    takes_linear_time(
        |count| {
            let lines: String = (0..count)
                .map(|n| format!("    old{n}: old{}\n", n + 1))
                .collect();
            let settings =
                format!("alola_plugins: [Redirects]\nRedirects:\n{lines}    x: /blog/post1\n");
            posts(count, &settings, &[])
        },
        |root| {
            let site = Site::load(root).unwrap();
            assert!(leads(&site, "/x").is_some());
        },
    );
}

const LATER: &[(&str, &str)] = &[
    (
        "config/z.yml",
        "alola_plugins: [ScheduledPosts, PicoRobots, RssMaker, PicoSearch, PicoTags, Redirects, Pagination]",
    ),
    (
        "content/now.md",
        "---\nTitle: Now\nDate: 2016-07-07\nTags: a\n---\nword",
    ),
    (
        "content/later.md",
        "---\nTitle: Later\nDate: 2999-07-07 09:30\nTags: b\nAliases: soon\n---\nword",
    ),
    (
        "content/last.md",
        "---\nTitle: Last\nDate: 3000-01-01\n---\nword",
    ),
    // Nobody would ever see this one.
    ("content/_draft.md", "---\nDate: 2998-01-01\n---\nword"),
    ("content/link.md", "[later](%base_url%/later)"),
    ("content/404.md", "Our own"),
    ("content/search.md", "---\nTemplate: search\n---\n"),
    (
        "themes/default/search.twig",
        "{% for page in pages|apply_search %}{{ page.title }} {% endfor %}",
    ),
    (
        "themes/default/index.twig",
        "{{ content }}|{% for page in pages %}{{ page.title }} {% endfor %}|{{ get_all_tags()|join }}\
         |{% for page in paged_pages %}{{ page.title }}{% endfor %}|{{ next_page.title }}",
    ),
];

#[test]
fn scheduled_posts_are_nowhere_until_their_date() {
    let root = folder(LATER);
    let site = load(&root);
    assert_eq!(site.warnings, [] as [&str; 0]);
    for url in ["/later", "/last", "/soon"] {
        let page = get(&site, url);
        assert_eq!(page.status, 404, "{url}");
        assert!(page.body.contains("Our own"), "{url}: {}", page.body);
    }
    assert_eq!(text(&site, "/search/word").trim(), "Now");
    for url in ["/", "/now", "/sitemap.xml", "/feed", "/link"] {
        let page = text(&site, url);
        assert!(
            !page.contains("Later") && !page.contains("Last"),
            "{url}: {page}"
        );
        assert!(
            !page.contains("|b") && !page.contains("ab"),
            "{url}: {page}"
        );
    }

    let out = tempfile::tempdir().unwrap();
    let report = build(root.path(), out.path(), Some("https://x.example"));
    let made = Export { out, report };
    assert!(made.has("now/index.html") && !made.has("later") && !made.has("soon"));
    assert!(!made.text("sitemap.xml").contains("later"));
    let notes = made.notes();
    let wanted = "2 pages are left out, as their date is still to come. The next one is due on \
                  2999-07-07 at 09:30 (UTC)";
    assert!(notes.contains(wanted), "{notes}");
    assert!(notes.contains("later isn't there"), "{notes}");
    // Not the title or the file, as nobody asked for those.
    assert!(!notes.contains("content/later.md"), "{notes}");
}

/// The time zone of the site counts, not that of the server.
#[test]
fn scheduled_posts_follow_the_clock_of_the_site() {
    let hour = 3600;
    let now = jiff::Timestamp::now().as_second();
    let local = |seconds: i64| {
        let time = jiff::Timestamp::from_second(now + seconds).unwrap();
        time.to_zoned_datetime(jiff::tz::TimeZone::UTC)
            .strftime("%Y-%m-%d %H:%M:%S")
            .to_string()
    };
    // Auckland is 12 or 13 hours ahead of UTC, and Honolulu 10 behind.
    for (zone, seconds, end, wanted) in [
        ("Pacific/Auckland", 11 * hour, "", 200),
        ("Pacific/Auckland", 14 * hour, "", 404),
        ("Pacific/Honolulu", -11 * hour, "", 200),
        ("Pacific/Honolulu", -9 * hour, "", 404),
        // A zone in the date itself comes first.
        ("Pacific/Auckland", hour, " +00:00", 404),
        ("Pacific/Honolulu", -hour, " +00:00", 200),
    ] {
        let settings = format!("alola_plugins: [ScheduledPosts]\ntimezone: {zone}");
        let page = format!("---\nDate: {}{end} # when\n---\nx", local(seconds));
        let root = folder(&[("config/z.yml", &settings), ("content/a.md", &page)]);
        assert_eq!(get(&load(&root), "/a").status, wanted, "{zone} {seconds}");
    }
}

/// Whatever else is in the header, and however the date is written.
#[test]
fn scheduled_posts_never_come_early() {
    let on = "alola_plugins: [ScheduledPosts, PicoRobots, RssMaker]\ntimezone: Pacific/Honolulu";
    for header in [
        "Event:\n  date: 2020-01-01\nDate: 2099-01-05",
        "Description: >\n  When\n  date: 2020-01-01\nDate: 2099-01-05",
        "Date: 2099-01-05\nEvent:\n  date: 2020-01-01",
        "\"Date\": 2099-01-05",
        "Date:\n  2099-01-05",
        "Date: \"2099-01-05\"",
        "Date: 2099-01-05 10:00",
        "Date: 5 January, 2099",
        "date: 2099-01-05",
        // Nobody can tell when these are due.
        "Date: soonish",
        "Date: 2099-13-45",
        "Date: [2099-01-05]",
        "Date: 20990105",
        "Date: 2099",
        "Date: 2099 # a year",
        "Date: \"2030\"",
        "Date:\n  20990105",
        "\"Date\": 4070908800",
        "DATE: 2099-01-05",
        "dAte: 2099",
    ] {
        let page = format!("---\nTitle: Later\n{header}\n---\nx");
        let files = [
            ("config/z.yml", on),
            ("content/a.md", &page),
            (
                "themes/default/index.twig",
                "{% for page in pages %}{{ page.title }}{% endfor %}",
            ),
        ];
        let root = folder(&files);
        let site = load(&root);
        assert_eq!(get(&site, "/a").status, 404, "{header}");
        for url in ["/", "/feed", "/sitemap.xml"] {
            let page = text(&site, url);
            assert!(
                !page.contains("Later") && !page.contains("x/a"),
                "{header}: {page}"
            );
        }
        assert!(!export(&root).has("a"), "{header}");
        let is_unclear = site
            .warnings
            .join("\n")
            .contains("content/a.md: left out, as");
        let is_number = ["20990105", "2099 #", "\"2030", "4070908800"];
        let is_number =
            is_number.iter().any(|part| header.contains(part)) || header == "Date: 2099";
        let is_named = header.starts_with("DATE") || header.starts_with("dAte");
        let is_lost = ["soon", "-13-", "["]
            .iter()
            .any(|part| header.contains(part));
        let wanted = is_number || is_named || is_lost;
        assert_eq!(is_unclear, wanted, "{header}: {:?}", site.warnings);
        let warnings = site.warnings.join("\n");
        assert_eq!(
            warnings.contains("is only a number"),
            is_number,
            "{header}: {warnings}"
        );
        assert_eq!(
            warnings.contains("only `Date` counts"),
            is_named,
            "{header}: {warnings}"
        );
        assert_eq!(
            warnings.contains("write it like 2027-01-05"),
            wanted,
            "{warnings}"
        );
    }
    // A clock that is hours behind that of UTC, and a date that YAML reads as UTC.
    let hour_ago = (jiff::Timestamp::now().as_second() - 3600).to_string();
    let at = jiff::Timestamp::now() - jiff::SignedDuration::from_hours(1);
    let at = at.strftime("%Y-%m-%d %H:%M:%S").to_string();
    for (header, wanted) in [
        (format!("\"Date\": {at}"), 404),
        (format!("Time: {hour_ago}"), 200),
        ("Date: 2020-01-01\nDATE: 2099-01-01".into(), 200),
        ("DATE:".into(), 200),
        ("Date:\n  2020-01-01".into(), 200),
        (format!("Date: {at} +00:00"), 200),
        ("Date: 1970-01-01 00:00 +00:00".into(), 200),
        ("Event:\n  date: 2099-01-01\nDate: 2020-01-01".into(), 200),
        ("Date: now".into(), 200),
        ("Title: x".into(), 200),
    ] {
        let page = format!("---\n{header}\n---\nx");
        let site = load(&folder(&[("config/z.yml", on), ("content/a.md", &page)]));
        assert_eq!(get(&site, "/a").status, wanted, "{header}");
    }
}

#[test]
fn posts_are_only_scheduled_if_named() {
    is_only_on_if_named("ScheduledPosts", &LATER[2..3], |root| {
        let has_page = export(root).has("later/index.html");
        assert_eq!(get(&load(root), "/later").status == 200, has_page);
        !has_page
    });
}

#[test]
fn many_scheduled_posts_take_linear_time() {
    takes_linear_time(
        |count| {
            let root = posts(count, "alola_plugins: [ScheduledPosts]", &[]);
            for n in 0..count / 2 {
                write(
                    root.path(),
                    &format!("content/later/{n}.md"),
                    "---\nDate: 2999-01-01\n---\nx",
                );
            }
            root
        },
        |root| assert_eq!(get(&Site::load(root).unwrap(), "/later/1").status, 404),
    );
}

const IMAGES: &[(&str, &str)] = &[
    (
        "themes/default/index.twig",
        "{% for image in images %}[{{ image.url }} {{ image.path }} {{ image.name }} {{ image.ext }} \
         {{ image.width }}x{{ image.height }} {{ image.size|raw }} {{ image.meta.title }}]\
         <img src=\"{{ image.url }}\">{% endfor %}",
    ),
    ("content/index.md", "x"),
    ("content/trip/index.md", "x"),
    ("content/trip/garden.md", "x"),
    ("content/none.md", "x"),
];

/// A site with pictures, and `above` is the folder that they are in.
fn images(settings: &str, above: &str) -> TempDir {
    let root = folder(IMAGES);
    write(root.path(), "config/z.yml", settings);
    let gif = b"GIF89a\x2c\x01\x05\x00rest";
    for (name, bytes) in [
        ("top.png", picture(30, 20, ImageFormat::Png)),
        ("trip/b.JPG", turned(picture(40, 20, ImageFormat::Jpeg))),
        ("trip/a.gif", gif.to_vec()),
        ("trip/c.jpg", b"no picture".to_vec()),
        ("trip/.hidden.jpg", b"x".to_vec()),
        ("trip/d.webp", b"x".to_vec()),
        ("trip/garden/e.png", picture(5, 6, ImageFormat::Png)),
    ] {
        write_bytes(&root, &format!("{above}/{name}"), &bytes);
    }
    write(
        root.path(),
        &format!("{above}/trip/b.JPG.meta.yml"),
        "title: Beach",
    );
    root
}

#[test]
fn a_page_has_the_pictures_of_its_folder() {
    let named = "alola_plugins: [PicoPagesImages]";
    for (settings, above) in [
        (named.to_owned(), "images"),
        (
            format!("{named}\nimages_path: assets//photos"),
            "assets/photos",
        ),
    ] {
        let root = images(&settings, above);
        let site = load(&root);
        let shown = |folder: &str, rest: &str| {
            let name = rest.split_once(' ').unwrap();
            let file = format!("{}.{}", name.0, name.1.split(' ').next().unwrap());
            let url = format!("http://x/{above}/{folder}{file}");
            format!("[{url} {above}/{folder} {rest}]<img src=\"{url}\">")
        };
        // By kind, and then by name, as in the plugin.
        let trip = [
            "b JPG 40x20 width=\"40\" height=\"20\" Beach",
            "c jpg x  ",
            "a gif 300x5 width=\"300\" height=\"5\" ",
        ];
        assert_eq!(
            text(&site, "/trip"),
            trip.map(|rest| shown("trip/", rest)).concat()
        );
        let top = shown("", "top png 30x20 width=\"30\" height=\"20\" ");
        assert_eq!(text(&site, "/"), top);
        let garden = shown("trip/garden/", "e png 5x6 width=\"5\" height=\"6\" ");
        assert_eq!(text(&site, "/trip/garden"), garden);
        assert_eq!(text(&site, "/none"), "");
        // The plugin cuts too much from this name.
        let place = root.path().join(above).join("trip");
        fs::rename(place.join("garden"), place.join("gar")).unwrap();
        let cut = garden.replace("garden", "gar");
        assert_eq!(text(&site, "/trip/garden"), cut);
        fs::rename(place.join("gar"), place.join("garden")).unwrap();
        let made = export(&root);
        let link = format!("src=\"../{above}/trip/b.JPG\"");
        assert!(made.text("trip/index.html").contains(&link));
        assert!(made.has(&format!("{above}/trip/b.JPG")));
    }
}

#[test]
fn pictures_are_only_looked_for_in_the_site() {
    let root = images(
        "alola_plugins: [PicoPagesImages]\nimages_path: assets/../images",
        "images",
    );
    assert_eq!(text(&load(&root), "/"), "");
}

#[test]
#[cfg(unix)]
fn pictures_are_not_read_through_links_out_of_the_site() {
    use std::os::unix::fs::symlink;

    let other = tempfile::tempdir().unwrap();
    write(other.path(), "secret.yml", "title: hunter2");
    write(other.path(), "folder/holiday.jpg", "x");
    write_bytes(&other, "far.png", &picture(7, 8, ImageFormat::Png));
    let root = images("alola_plugins: [PicoPagesImages]", "images");
    let pictures = root.path().join("images");
    let link = |to: &Path, name: &str| symlink(to, pictures.join(name)).unwrap();
    link(&other.path().join("secret.yml"), "top.png.meta.yml");
    link(&other.path().join("far.png"), "far.png");
    link(&other.path().join("folder"), "none");
    // These stay in the site.
    link(Path::new("trip/garden/e.png"), "near.png");
    link(Path::new("trip/b.JPG.meta.yml"), "near.png.meta.yml");
    let site = load(&root);

    let page = get(&site, "/");
    for part in ["near png 5x6", "Beach]", "top png 30x20"] {
        assert!(page.body.contains(part), "{part}: {}", page.body);
    }
    for part in ["far", "hunter2"] {
        assert!(!page.body.contains(part), "{part}: {}", page.body);
    }
    let named = |warnings: &[String], name: &str| {
        let start = format!("{name}: ");
        warnings.iter().filter(|w| w.starts_with(&start)).count()
    };
    assert_eq!(page.warnings.len(), 2, "{:?}", page.warnings);
    for name in ["images/far.png", "images/top.png.meta.yml"] {
        assert_eq!(named(&page.warnings, name), 1, "{:?}", page.warnings);
    }
    let page = get(&site, "/none");
    assert_eq!(page.body, "");
    assert_eq!(
        named(&page.warnings, "images/none"),
        1,
        "{:?}",
        page.warnings
    );
    // Once is enough.
    for url in ["/", "/none"] {
        assert_eq!(get(&site, url).warnings, [] as [&str; 0]);
    }
}

/// Opening a named pipe would wait for its other end, and so would the server.
#[test]
#[cfg(unix)]
fn only_ordinary_files_are_opened_as_pictures() {
    let root = images("alola_plugins: [PicoPagesImages]", "images");
    for name in ["images/pipe.jpg", "images/top.png.meta.yml"] {
        let path = root.path().join(name);
        let made = std::process::Command::new("mkfifo").arg(&path).status();
        assert!(made.unwrap().success());
    }
    let (done, page) = std::sync::mpsc::channel();
    std::thread::spawn(move || done.send(text(&load(&root), "/")));
    let page = page.recv_timeout(Duration::from_secs(20)).unwrap();
    assert!(page.contains("top png") && !page.contains("pipe"), "{page}");
}

#[test]
fn a_fault_in_what_is_said_of_a_picture_is_named() {
    let root = images("alola_plugins: [PicoPagesImages]", "images");
    write(root.path(), "images/top.png.meta.yml", "a: [");
    let error = get(&load(&root), "/").error.unwrap_or_default();
    assert!(error.contains("images/top.png.meta.yml"), "{error}");
}

#[test]
fn the_pictures_of_pages_follow_the_switch() {
    for (more, wanted) in ways("PicoPagesImages") {
        let root = folder(IMAGES);
        write(root.path(), "images/a.jpg", "x");
        for (name, text) in more {
            write(root.path(), &name, &text);
        }
        let site = load(&root);
        assert_eq!(text(&site, "/").contains("http://x/images/a.jpg"), wanted);
        let warnings = site.warnings.join("\n");
        assert!(!warnings.contains("unknown setting"), "{warnings}");
    }
}

#[test]
fn the_pictures_of_many_pages_take_linear_time() {
    takes_linear_time(
        |count| {
            let root = posts(count, "alola_plugins: [PicoPagesImages]", &IMAGES[..1]);
            for n in 0..count {
                write(root.path(), &format!("images/blog/{n}.post{n}/a.jpg"), "x");
            }
            root
        },
        |root| {
            let out = tempfile::tempdir().unwrap();
            let report = build(root, out.path(), None);
            assert_eq!(report.error, None);
        },
    );
}

/// The template is the plugin's own example.
const CATEGORIES: &[(&str, &str)] = &[
    (
        "themes/default/index.twig",
        "{% if meta.purpose == \"pico_categories_page\" %}<ul>
         {% for cat, cated_pages in pico_categories_page %}<li><h4>{{ cat }}</h4><ul>
         {% for cated_page_title, cated_page_link in cated_pages %}
         <li><a href=\"{{ cated_page_link }}\">{{ cated_page_title }}</a></li>
         {% endfor %}</ul></li>{% endfor %}</ul>
         {% else %}{{ meta.category }}{% endif %}",
    ),
    (
        "content/index.md",
        "---\nPurpose: pico_categories_page\n---\n",
    ),
    ("content/one.md", "---\nTitle: One\nCategory: Story\n---\n"),
    ("content/two.md", "---\nTitle: Two\nCategory: Story\n---\n"),
    (
        "content/sub/a.md",
        "---\nTitle: 9 lives\nCategory: Cats & more\n---\n",
    ),
    ("content/sub/b.md", "---\nTitle: 10\nCategory: 2026\n---\n"),
    ("content/sub/c.md", "---\nTitle: 9\nCategory: 2026\n---\n"),
    ("content/plain.md", "---\nTitle: Plain\n---\n"),
    (
        "content/hid.md",
        "---\nTitle: Hid\nHidden: true\nCategory: Story\n---\n",
    ),
    (
        "content/_draft.md",
        "---\nTitle: Draft\nCategory: Story\n---\n",
    ),
];

#[test]
fn pages_are_listed_by_category() {
    let named = ("config/z.yml", "alola_plugins: [pico_categories_page]");
    let root = folder(&[CATEGORIES, &[named]].concat());
    let link = |url: &str, title: &str| format!("<li><a href=\"http://x/{url}\">{title}</a></li>");
    let category = |name: &str, links: String| format!("<li><h4>{name}</h4><ul>{links}</ul></li>");
    let list = [
        category("2026", link("sub/c", "9") + &link("sub/b", "10")),
        category("Cats &amp; more", link("sub/a", "9 lives")),
        category("Story", link("one", "One") + &link("two", "Two")),
    ];
    let site = load(&root);
    assert_eq!(text(&site, "/"), format!("<ul>{}</ul>", list.concat()));
    assert_eq!(text(&site, "/one"), "Story");
    let made = export(&root).text("index.html");
    assert!(made.contains("<a href=\"one/\">One</a>"), "{made}");
}

#[test]
fn categories_follow_the_switch() {
    follows_the_switch("pico_categories_page", CATEGORIES, |site| {
        text(site, "/").contains(">Two</a>")
    });
}

#[test]
fn many_categories_take_linear_time() {
    takes_linear_time(
        |count| {
            let root = folder(CATEGORIES);
            write(
                root.path(),
                "config/z.yml",
                "alola_plugins: pico_categories_page",
            );
            for n in 0..count {
                let page = format!("---\nTitle: P{n}\nCategory: C{}\n---\nx", n / 2);
                write(root.path(), &format!("content/more/{n}.md"), &page);
            }
            root
        },
        |root| {
            let out = tempfile::tempdir().unwrap();
            assert_eq!(build(root, out.path(), None).error, None);
        },
    );
}

const MENU: &[(&str, &str)] = &[
    ("content/index.md", "---\nTitle: Home\n---\n"),
    ("content/sub/index.md", "---\nTitle: Sub & more\n---\n"),
    ("content/sub/deep/x.md", "no title"),
    ("content/sub/one.md", "---\nTitle: One\n---\n"),
    ("content/sub/secret.md", "---\nHidden: true\n---\n"),
    ("content/subway.md", "---\nTitle: Subway\n---\n"),
];

/// What the front page shows of this template, on the site above.
fn shows(plugin: &str, template: &str, url: &str) -> String {
    let settings = format!("alola_plugins: [{plugin}]");
    let theme = ("themes/default/index.twig", template);
    let own: &[(&str, &str)] = &[theme, ("config/z.yml", &settings)];
    let page = get(&load(&folder(&[MENU, own].concat())), url);
    page.error.unwrap_or(page.body)
}

#[test]
fn pages_make_a_nested_list() {
    const ALL: &str = "{{ nested_pages|navigation }}";
    let list = |current: [&str; 3]| {
        let [home, sub, one] = current;
        format!(
            "<ul><li class=\"index is-page{home}\"><a href=\"http://x/\">Home</a></li>\
             <li class=\"sub is-page has-childs{sub}\"><a href=\"http://x/sub\">Sub & more</a><ul>\
             <li class=\"deep is-directory has-childs\"><span>deep</span><ul>\
             <li class=\"x is-page\"><a href=\"http://x/sub/deep/x\">x</a></li></ul></li>\
             <li class=\"one is-page{one}\"><a href=\"http://x/sub/one\">One</a></li></ul></li>\
             <li class=\"subway is-page\"><a href=\"http://x/subway\">Subway</a></li></ul>"
        )
    };
    let (here, above) = (" is-current is-active", " is-active");
    let at = |url: &str| shows("PicoPagesList", ALL, url);
    assert_eq!(at("/"), list([here, "", ""]));
    assert_eq!(at("/sub"), list(["", here, ""]));
    assert_eq!(at("/sub/one"), list(["", above, here]));
    assert_eq!(at("/nowhere"), list(["", "", ""]));
}

#[test]
fn lists_of_pages_can_be_filtered_by_path() {
    let names = |template: &str| {
        let loops = format!(
            "{{% for name, page in {template} %}}{{{{ name }}}}:{{{{ page.id }}}} {{% endfor %}}"
        );
        shows("PicoPagesList", &loops, "/")
    };
    for (list, wanted) in [
        ("nested_pages", "index:index sub:sub/index subway:subway "),
        (
            "nested_pages.sub._childs",
            "deep:sub/deep one:sub/one secret:sub/secret ",
        ),
        ("nested_pages|exclude('sub')", "index:index "),
        ("nested_pages|exclude('subway', 'index')", "sub:sub/index "),
        (
            "(nested_pages|exclude('sub/deep', 'sub/s')).sub._childs",
            "one:sub/one ",
        ),
        (
            "nested_pages|only('sub/')",
            "deep:sub/deep one:sub/one secret:sub/secret ",
        ),
        (
            "nested_pages|only('sub/deep/x', 'subway')",
            "x:sub/deep/x subway:subway ",
        ),
        (
            "pages|only('sub/')",
            "sub/deep/x:sub/deep/x sub/one:sub/one sub/secret:sub/secret ",
        ),
        ("pages|exclude('sub')", "index:index "),
        (
            "pages|exclude('sub/')|exclude('index')",
            "sub/index:sub/index subway:subway ",
        ),
        ("pages|only('nothing')", ""),
    ] {
        assert_eq!(names(list), wanted, "{list}");
    }
    let flat = shows(
        "PicoPagesList",
        "{{ pages|only('sub/one')|navigation }}",
        "/",
    );
    let item = "<li class=\"sub/one is-page\"><a href=\"http://x/sub/one\">One</a></li>";
    assert_eq!(flat, format!("<ul>{item}</ul>"));
    for (wrong, why) in [
        ("{{ 'a'|navigation }}", "only works with lists of pages"),
        ("{{ pages|exclude(['a'])|length }}", "paths"),
    ] {
        let error = shows("PicoPagesList", wrong, "/");
        assert!(error.contains(why), "{error}");
    }
    let error = shows("PicoTags", "{{ pages|navigation }}", "/");
    assert!(error.contains("alola_plugins: [PicoPagesList]"), "{error}");
}

/// The example of the plugin's own guide.
#[test]
fn a_macro_can_go_through_nested_pages() {
    let menu = "{% macro menu(items) %}<ul>{% for name,item in items %}<li>\
                {% if item.url %}<a href=\"{{ item.url }}\">{{ item.title }}</a>{% else %}{{ name }}{% endif %}\
                {% if item._childs %}{% import _self as macros %}{{ macros.menu(item._childs) }}{% endif %}\
                </li>{% endfor %}</ul>{% endmacro %}\
                {% import _self as macros %}{{ macros.menu(nested_pages|exclude('sub/secret', 'sub/one', 'subway')) }}";
    assert_eq!(
        shows("PicoPagesList", menu, "/"),
        "<ul><li><a href=\"http://x/\">Home</a></li><li><a href=\"http://x/sub\">Sub &amp; more</a><ul>\
         <li>deep<ul><li><a href=\"http://x/sub/deep/x\"></a></li></ul></li></ul></li></ul>"
    );
}

#[test]
fn the_list_of_pages_follows_the_switch() {
    let theme = ("themes/default/index.twig", "{{ nested_pages|length }}");
    follows_the_switch("PicoPagesList", &[MENU, &[theme]].concat(), |site| {
        text(site, "/") == "3"
    });
}

#[test]
fn a_long_list_of_pages_takes_linear_time() {
    let menu = "{{ nested_pages|navigation }}{{ pages|exclude('blog/1')|navigation }}{{ (nested_pages|only('blog/'))|length }}";
    let theme = ("themes/default/index.twig", menu);
    takes_linear_time(
        |count| {
            posts(
                count,
                "alola_plugins: [PicoPagesList]",
                &[MENU, &[theme]].concat(),
            )
        },
        |root| assert_eq!(get(&Site::load(root).unwrap(), "/").status, 200),
    );
}

const OLD_MENU: &str = "{{ at_navigation.navigation }}";

#[test]
fn an_old_theme_has_its_nested_menu() {
    let item = |url: &str, title: &str, below: &str| {
        let is_active = if url == "sub/one" { "is-active" } else { "" };
        format!(
            "<li class=\"{is_active} li-item\"><a href=\"http://x/{url}\" class=\"{is_active} a-item\" \
             title=\"{title}\">{title}</a>{below}</li>"
        )
    };
    // Folders without a page come first, then pages, and then those with others below.
    let deep = format!("<ul>{}</ul>", item("sub/deep/x", "", ""));
    let sub = format!("<ul>{deep}{}</ul>", item("sub/one", "One", ""));
    let all =
        item("", "Home", "") + &item("subway", "Subway", "") + &item("sub", "Sub & more", &sub);
    assert_eq!(
        shows("at_navigation", OLD_MENU, "/sub/one"),
        format!("<ul id=\"at-navigation\" class=\"at-navigation\">{all}</ul>")
    );
}

#[test]
fn a_nested_menu_reads_its_settings() {
    let menu = |settings: &str| {
        let settings = format!("alola_plugins: [at_navigation]\nat_navigation: {{{settings}}}");
        let theme = ("themes/default/index.twig", OLD_MENU);
        text(
            &load(&folder(
                &[MENU, &[theme, ("config/z.yml", &settings)]].concat(),
            )),
            "/",
        )
    };
    let shown = menu(
        "id: a, class: b, class_li: c, class_a: d, activeClass: e, \
         exclude: {single: [sub/index, subway], folder: [sub/deep]}",
    );
    assert_eq!(
        shown,
        "<ul id=\"a\" class=\"b\"><ul><li class=\" c\"><a href=\"http://x/sub/one\" class=\" d\" title=\"One\">One</a>\
         </li></ul><li class=\"e c\"><a href=\"http://x/\" class=\"e d\" title=\"Home\">Home</a></li></ul>"
    );
    assert!(!menu("exclude: {single: index}").contains("Home"));
    assert_eq!(menu("exclude: {folder: [/]}"), "");
}

#[test]
fn a_nested_menu_follows_the_switch() {
    let theme = ("themes/default/index.twig", OLD_MENU);
    follows_the_switch("at_navigation", &[MENU, &[theme]].concat(), |site| {
        text(site, "/").contains(">Subway</a>")
    });
}

#[test]
fn a_long_nested_menu_takes_linear_time() {
    let theme = ("themes/default/index.twig", OLD_MENU);
    takes_linear_time(
        |count| {
            posts(
                count,
                "alola_plugins: [at_navigation]",
                &[MENU, &[theme]].concat(),
            )
        },
        |root| assert_eq!(get(&Site::load(root).unwrap(), "/").status, 200),
    );
}

/// The copy has no plugins, and shows the same all the same.
#[test]
fn a_copy_has_its_lists_too() {
    let template = "{{ toc }}{{ nested_pages|navigation }}{{ at_navigation.navigation }}\
                    {% for image in images %}{{ image.url }}{% endfor %}{{ pico_categories_page.A|keys|join }}\
                    {{ plugins_url }}/TableOfContents/style.css";
    let root = folder(&[
        ("themes/default/index.twig", template),
        (
            "content/index.md",
            "---\nTitle: Front\nCategory: A\n---\n# One\n\n## Two",
        ),
        ("images/a.png", "x"),
        ("plugins/TableOfContents/TableOfContents.php", "<?php"),
        ("plugins/PicoPagesImages/PicoPagesImages.php", "<?php"),
        ("plugins/PicoPagesList.php", "<?php"),
        (
            "plugins/pico_categories_page/pico_categories_page.php",
            "<?php",
        ),
        ("plugins/at_navigation.php", "<?php"),
    ]);
    let out = tempfile::tempdir().unwrap();
    let notes = convert(root.path(), out.path()).unwrap().notes.join("\n");
    assert!(!notes.contains("lost"), "{notes}");
    let shown = text(&load(&root), "/");
    for part in [
        "id=\"toc\"",
        "index is-page",
        "at-navigation",
        "/images/a.png",
        "Front",
    ] {
        assert!(shown.contains(part), "{part}: {shown}");
    }
    assert_eq!(shown, text(&load(&out), "/"));
}

const TOC: &[(&str, &str)] = &[
    (
        "themes/default/index.twig",
        "<link href=\"{{ plugins_url }}/TableOfContents/style.css\">{{ content }}|{{ toc }}|",
    ),
    (
        "content/index.md",
        "---\nTOC:\n  max_level: 3\n  style: numbers\n  heading: Q & A\n---\n\
         \n[toc]\n\n# Über *uns* & Co\n\n### Deep\n\n#### Too deep\n\n## `a < b` {#own}\n\n# Last\n\n[toc]",
    ),
    ("content/one.md", "[toc]\n\n# Only one"),
    ("content/none.md", "Nothing"),
];

#[test]
fn a_page_gets_a_table_of_contents() {
    let named = ("config/z.yml", "alola_plugins: [TableOfContents]");
    let root = folder(&[TOC, &[named]].concat());
    let list = "<div id=\"toc\"><div class=\"toc-heading\">Q &amp; A</div><ol class=\"toc-numbers\">\
                <li><a href=\"#uber-uns-co\">Über uns &amp; Co</a><ol class=\"toc-numbers\">\
                <li><a href=\"#deep\">Deep</a></li></ol></li>\
                <li><a href=\"#own\">a &lt; b</a></li></ol></div>";
    // As with the plugin, a list ends where a heading is above the one before.
    let page = text(&load(&root), "/");
    assert!(
        page.contains(&format!("{list}<h1 id=\"uber-uns-co\">Über <em>uns</em>")),
        "{page}"
    );
    assert!(
        page.ends_with(&format!("<h1>Last</h1><p>[toc]</p>|{list}|")),
        "{page}"
    );
    // Too few headings.
    let page = text(&load(&root), "/one");
    assert!(page.ends_with("<p>[toc]</p><h1>Only one</h1>||"), "{page}");
    assert!(text(&load(&root), "/none").ends_with("<p>Nothing</p>||"));
}

#[test]
fn a_table_of_contents_reads_its_settings() {
    let page = |settings: &str| {
        let settings = format!("alola_plugins: [TableOfContents]\nTOC: {{{settings}}}");
        let root = folder(&[
            TOC[0],
            ("config/z.yml", &settings),
            ("content/index.md", "[toc]\n\n# One\n\n## Two\n\n## &\n"),
        ]);
        get(&load(&root), "/")
    };
    let all = "<div id=\"toc\"><ul><li><a href=\"#two\">Two</a></li><li><a href=\"#n-a\">&amp;</a></li></ul></div>";
    let shown = page("tag: ul, style: default, min_level: 2").body;
    assert!(shown.contains(all), "{shown}");
    assert!(shown.contains("<h1>One</h1>"), "{shown}");
    assert!(page("min_headers: 4").body.contains("<p>[toc]</p>"));
    assert!(
        page("min_level: 3, max_level: 2")
            .body
            .contains("<p>[toc]</p>")
    );
    for wrong in ["tag: li", "style: red"] {
        let page = page(wrong);
        assert_eq!(page.status, 500);
        let error = page.error.unwrap_or_default();
        assert!(error.contains("content/index.md: `TOC`"), "{error}");
    }
}

#[test]
fn a_table_of_contents_has_its_style_sheet() {
    const STYLE: &str = "/plugins/TableOfContents/style.css";
    for more in ["", "\nrewrite_url: false"] {
        let settings = format!("alola_plugins: [TableOfContents]{more}");
        let root = folder(&[TOC, &[("config/z.yml", &settings)]].concat());
        let style = get(&load(&root), STYLE);
        assert_eq!(
            (style.status, style.content_type),
            (200, "text/css; charset=utf-8")
        );
        assert!(style.body.contains(".toc-numbers"));
        let made = export(&root);
        assert_eq!(made.text(&STYLE[1..]), text(&load(&root), STYLE));
        assert!(
            made.text("one/index.html")
                .contains("\"../plugins/TableOfContents/style.css\"")
        );
        assert!(!made.notes().contains("style.css"), "{}", made.notes());
    }
}

#[test]
fn a_table_of_contents_follows_the_switch() {
    follows_the_switch("TableOfContents", TOC, |site| {
        let has_list = text(site, "/").contains("<div id=\"toc\">");
        let style = get(site, "/plugins/TableOfContents/style.css");
        assert_eq!(style.status == 200, has_list);
        has_list
    });
}

#[test]
fn a_long_table_of_contents_takes_linear_time() {
    takes_linear_time(
        |count| {
            let page = "[toc]\n\n## a\n\n### b\n\n<p><h2>\n\n".repeat(count);
            let settings = "alola_plugins: [TableOfContents]";
            folder(&[
                TOC[0],
                ("config/z.yml", settings),
                ("content/index.md", &page),
            ])
        },
        |root| assert_eq!(get(&Site::load(root).unwrap(), "/").status, 200),
    );
}

/// A picture that is red on its left half and blue on the right.
fn picture(width: u32, height: u32, format: ImageFormat) -> Vec<u8> {
    let color = |x: u32, y: u32| {
        // Some noise, so that a smaller one needs fewer bytes.
        let noise = (x * 7919 + y * 104_729) % 60;
        match x < width / 2 {
            true => image::Rgb([255 - noise as u8, 0, 0]),
            false => image::Rgb([0, 0, 255 - noise as u8]),
        }
    };
    let mut out = std::io::Cursor::new(Vec::new());
    let picture = image::RgbImage::from_fn(width, height, color);
    picture.write_to(&mut out, format).unwrap();
    out.into_inner()
}

/// The same JPEG, but a camera says that it was held on its side.
fn turned(mut jpeg: Vec<u8>) -> Vec<u8> {
    let exif =
        b"\xff\xe1\x00\x22Exif\0\0MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\0\0\0\0";
    jpeg.splice(2..2, exif.iter().copied());
    jpeg
}

fn write_bytes(root: &TempDir, name: &str, bytes: &[u8]) {
    write(root.path(), name, "");
    fs::write(root.path().join(name), bytes).unwrap();
}

const PICTURES: &[(&str, &str)] = &[
    (
        "config/z.yml",
        "alola_plugins: [SmallerPictures]\nSmallerPictures: {width: 100}",
    ),
    (
        "content/a.md",
        "![one](%assets_url%/photo.jpg) [all](%assets_url%/photo.jpg) ![two](%assets_url%/a%20b.png)
![small](%assets_url%/small.jpg) ![turned](%assets_url%/turned.jpg?v=1) ![taken](%assets_url%/taken.jpg)
<img src=\"%assets_url%/own.jpg\" srcset=\"%assets_url%/own.jpg 2x\">",
    ),
    ("content/b.md", "![again](%assets_url%/photo.jpg)"),
];

fn pictures(settings: &str) -> TempDir {
    let root = folder(PICTURES);
    if !settings.is_empty() {
        write(root.path(), "config/z.yml", settings);
    }
    let photo = picture(400, 200, ImageFormat::Jpeg);
    for name in ["photo", "taken", "own", "unused"] {
        write_bytes(&root, &format!("assets/{name}.jpg"), &photo);
    }
    write_bytes(&root, "assets/taken-100.jpg", b"x");
    write_bytes(&root, "assets/turned.jpg", &turned(photo));
    write_bytes(&root, "assets/a b.png", &picture(300, 90, ImageFormat::Png));
    write_bytes(
        &root,
        "assets/small.jpg",
        &picture(100, 300, ImageFormat::Jpeg),
    );
    root
}

#[test]
fn pictures_get_a_smaller_version_for_pages() {
    let root = pictures("");
    let made = export(&root);
    let page = made.text("a/index.html");
    for shown in [
        "<img src=\"../assets/photo-100.jpg\"",
        "<a href=\"../assets/photo.jpg\">",
        "<img src=\"../assets/a%20b-100.png\"",
        "<img src=\"../assets/small.jpg\"",
        "<img src=\"../assets/turned-100.jpg\"",
        "<img src=\"../assets/taken.jpg\"",
        "<img src=\"../assets/own.jpg\"",
    ] {
        assert!(page.contains(shown), "{shown}: {page}");
    }
    assert!(made.text("b/index.html").contains("photo-100.jpg"));
    let open = |name: &str| image::open(made.out.path().join("assets").join(name)).unwrap();
    let size = |name: &str| (open(name).width(), open(name).height());
    assert_eq!(size("photo-100.jpg"), (100, 50));
    assert_eq!(size("a b-100.png"), (100, 30));
    // It stands upright now, with its left side on top.
    assert_eq!(size("turned-100.jpg"), (100, 200));
    let upright = open("turned-100.jpg").to_rgb8();
    assert!(upright.get_pixel(50, 20)[0] > 150 && upright.get_pixel(50, 180)[2] > 150);
    for name in ["photo.jpg", "turned.jpg", "taken-100.jpg"] {
        let read = |root: &Path| fs::read(root.join("assets").join(name)).unwrap();
        assert_eq!(read(made.out.path()), read(root.path()), "{name}");
    }
    assert!(!made.has("assets/unused-100.jpg") && !made.has("assets/own-100.jpg"));
    assert_eq!(
        made.report.made,
        [
            "assets/photo-100.jpg",
            "assets/a b-100.png",
            "assets/turned-100.jpg"
        ]
    );
    let notes = made.notes();
    assert!(
        notes.contains("3 pictures have a smaller version"),
        "{notes}"
    );
    // The server sends the pictures as they are.
    assert!(text(&load(&root), "/a").contains("http://x/assets/photo.jpg\" alt"));
}

#[test]
fn a_picture_that_cannot_be_read_is_only_a_note() {
    let root = pictures("");
    let mut huge = picture(400, 200, ImageFormat::Jpeg);
    let size = huge.windows(2).position(|two| two == [0xff, 0xc0]).unwrap() + 5;
    huge[size..size + 4].copy_from_slice(&[0xea, 0x60, 0xea, 0x60]);
    write_bytes(&root, "assets/photo.jpg", &huge);
    write_bytes(
        &root,
        "assets/a b.png",
        &picture(300, 90, ImageFormat::Png)[..200],
    );
    write_bytes(&root, "assets/small.jpg", b"no picture");
    let made = export(&root);
    let page = made.text("a/index.html");
    assert!(
        page.contains("assets/photo.jpg\" alt") && page.contains("a%20b.png"),
        "{page}"
    );
    assert!(made.has("assets/turned-100.jpg"));
    let files: Vec<&str> = made
        .report
        .notes
        .iter()
        .filter_map(|note| note.file.as_deref())
        .collect();
    assert_eq!(
        files,
        ["assets/photo.jpg", "assets/a b.png", "assets/small.jpg"]
    );
    assert!(
        made.notes().contains("100 million pixels"),
        "{}",
        made.notes()
    );
}

/// Half of one would do, but making it smaller takes more memory than the picture.
#[test]
fn a_picture_that_would_take_much_memory_stays_as_it_is() {
    let root = pictures("");
    let size = |width: u16, height: u16| {
        let mut jpeg = picture(400, 200, ImageFormat::Jpeg);
        let at = jpeg.windows(2).position(|two| two == [0xff, 0xc0]).unwrap() + 5;
        jpeg[at..at + 2].copy_from_slice(&height.to_be_bytes());
        jpeg[at + 2..at + 4].copy_from_slice(&width.to_be_bytes());
        jpeg
    };
    write_bytes(&root, "assets/photo.jpg", &size(1501, 60000));
    write(
        root.path(),
        "config/zz.yml",
        "SmallerPictures: {width: 1000}",
    );
    write(
        root.path(),
        "config/z.yml",
        "alola_plugins: [SmallerPictures]",
    );
    write_bytes(
        &root,
        "assets/small.jpg",
        &picture(1200, 40, ImageFormat::Jpeg),
    );
    let made = export(&root);
    let notes = made.notes();
    assert!(
        notes.contains("it is too long to be made smaller"),
        "{notes}"
    );
    assert!(
        notes.contains(
            "a little wider than 1000 pixels, so they stay as they are: assets/small.jpg"
        ),
        "{notes}"
    );
    assert!(!made.has("assets/photo-1000.jpg") && !made.has("assets/small-1000.jpg"));
}

#[test]
fn pictures_are_only_made_smaller_if_named() {
    // The width is the one that counts if nothing is set.
    let photo = picture(2000, 100, ImageFormat::Jpeg);
    is_only_on_if_named("SmallerPictures", &PICTURES[2..], |site| {
        write_bytes(site, "assets/photo.jpg", &photo);
        export(site).has("assets/photo-1600.jpg")
    });
}

const RELATED: &[(&str, &str)] = &[
    (
        "content/a.md",
        "---\nTitle: A\nTags: x, y, z, z\nDate: 2016-01-01\n---\n",
    ),
    (
        "content/one.md",
        "---\nTitle: One\nTags: x\nDate: 2016-01-05\n---\n",
    ),
    (
        "content/two.md",
        "---\nTitle: Two\nTags: [z, y]\nDate: 2016-01-02\n---\n",
    ),
    (
        "content/newer.md",
        "---\nTitle: Newer\nTags: x, y, q\nDate: 2016-01-03\n---\n",
    ),
    ("content/undated.md", "---\nTitle: Undated\nTags: y\n---\n"),
    ("content/none.md", "---\nTitle: None\nTags: other\n---\n"),
    (
        "content/hid.md",
        "---\nTitle: Hid\nTags: x, y, z\nHidden: true\n---\n",
    ),
    (
        "content/_draft.md",
        "---\nTitle: Draft\nTags: x, y, z\n---\n",
    ),
    (
        "content/later.md",
        "---\nTitle: Later\nTags: x, y, z\nDate: 2999-01-01\n---\n",
    ),
    (
        "themes/default/index.twig",
        "{% for page in related_pages %}{{ page.title }} {% endfor %}",
    ),
];

#[test]
fn related_posts_share_the_most_tags() {
    let settings = (
        "config/z.yml",
        "alola_plugins: [RelatedPosts, ScheduledPosts]",
    );
    let root = folder(&[RELATED, &[settings]].concat());
    let site = load(&root);
    assert_eq!(text(&site, "/a"), "Newer Two One Undated");
    assert_eq!(text(&site, "/none"), "");
    assert_eq!(text(&site, "/"), "");
    assert_eq!(get(&site, "/nothing").body, "");
    assert_eq!(export(&root).text("a/index.html"), "Newer Two One Undated");
    let fewer = "alola_plugins: [RelatedPosts, ScheduledPosts]\nRelatedPosts: {limit: 2}";
    let site = load(&folder(&[RELATED, &[("config/z.yml", fewer)]].concat()));
    assert_eq!(text(&site, "/a"), "Newer Two");
}

#[test]
fn related_posts_are_only_there_if_named() {
    let theme = "{{ related_pages is defined ? 'yes' : 'no' }}";
    let files = [RELATED[0], ("themes/default/index.twig", theme)];
    is_only_on_if_named("RelatedPosts", &files, |root| {
        text(&load(root), "/a") == "yes"
    });
}

#[test]
fn related_posts_of_many_pages_take_linear_time() {
    takes_linear_time(
        |count| posts(count, "alola_plugins: [RelatedPosts]", &RELATED[9..]),
        |root| {
            let site = Site::load(root).unwrap();
            for n in 0..50 {
                assert!(text(&site, &format!("/blog/{n}.post{n}")).contains('P'));
            }
        },
    );
}

#[test]
fn reading_time_is_in_whole_minutes() {
    let words = |count: usize| format!("---\nTitle: x\n---\n# {}", "word ".repeat(count));
    let show = "{{ current_page.reading_time }}:{% for page in pages %}{{ page.reading_time }} {% endfor %}";
    let root = folder(&[
        ("config/z.yml", "alola_plugins: [ReadingTime]"),
        ("content/a.md", &words(0)),
        ("content/b.md", &words(200)),
        ("content/c.md", &words(201)),
        ("content/d.md", &words(2000)),
        ("themes/default/index.twig", show),
    ]);
    assert_eq!(text(&load(&root), "/c"), "2:1 1 1 2 10");
    assert_eq!(export(&root).text("d/index.html"), "10:1 1 1 2 10");
}

#[test]
fn reading_time_is_only_there_if_named() {
    let theme = "{{ current_page.reading_time is defined ? 'yes' : 'no' }}";
    let files = [("themes/default/index.twig", theme)];
    is_only_on_if_named("ReadingTime", &files, |root| {
        text(&load(root), "/") == "yes"
    });
}

#[test]
fn reading_time_of_many_pages_takes_linear_time() {
    let show = "{% for page in pages %}{{ page.reading_time }}{% endfor %}";
    takes_linear_time(
        |count| {
            posts(
                count,
                "alola_plugins: [ReadingTime]",
                &[("themes/default/index.twig", show)],
            )
        },
        |root| assert!(text(&Site::load(root).unwrap(), "/").contains("111")),
    );
}

/// They are asked for in the site's own settings, and those go along.
#[test]
fn a_copy_keeps_what_only_alola_has() {
    let settings =
        "alola_plugins: [Redirects, ScheduledPosts, SmallerPictures, RelatedPosts, ReadingTime]
Redirects: {old: hello}
SmallerPictures: {width: 100}";
    let root = folder(&[
        ("config/z.yml", settings),
        (
            "content/hello.md",
            "---\nTags: a\n---\n![x](%assets_url%/photo.jpg) [old](%base_url%/old)",
        ),
        ("content/more.md", "---\nTags: a\nTitle: More\n---\nx"),
        ("content/later.md", "---\nDate: 2999-01-01\n---\nx"),
        (
            "themes/default/index.twig",
            "{{ content }}{{ current_page.reading_time }}{% for page in related_pages %}{{ page.title }}{% endfor %}",
        ),
    ]);
    write_bytes(
        &root,
        "assets/photo.jpg",
        &picture(400, 200, ImageFormat::Jpeg),
    );
    let out = tempfile::tempdir().unwrap();
    let converted = convert(root.path(), out.path()).unwrap();
    let notes = converted.notes.join("\n");
    assert!(
        !notes.contains("isn't there") && !notes.contains("lost"),
        "{notes}"
    );
    for root in [&root, &out] {
        assert_eq!(
            leads(&load(root), "/old").as_deref(),
            Some("http://x/hello")
        );
        let made = export(root);
        assert!(made.report.skipped.is_empty(), "{}", made.notes());
        assert!(made.has("old/index.html") && !made.has("later"));
        let page = made.text("hello/index.html");
        assert!(
            page.contains("photo-100.jpg") && page.ends_with("1More"),
            "{page}"
        );
    }
}
