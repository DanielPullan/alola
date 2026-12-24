//! `alola check`: what a visitor would find wrong.

mod support;

use std::path::Path;
use std::process::{Command, Output};

use support::folder;

fn alola(dir: &Path, args: &[&str]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_alola"));
    command.current_dir(dir).args(args).output().unwrap()
}

/// The status, and what it prints.
fn check(root: &Path) -> (i32, String) {
    let output = alola(root, &["check"]);
    assert!(output.stderr.is_empty(), "{output:?}");
    let said = String::from_utf8(output.stdout).unwrap();
    (output.status.code().unwrap(), said)
}

/// The pages and their lines, without the last line.
fn faults(files: &[(&str, &str)]) -> String {
    let root = folder(files);
    let (status, said) = check(root.path());
    assert_eq!(status, 1, "{said}");
    let (faults, last) = said.trim_end().rsplit_once("\n\n").unwrap();
    let count = faults.lines().filter(|line| line.starts_with("  ")).count();
    let things = if count == 1 {
        "1 thing"
    } else {
        &format!("{count} things")
    };
    assert!(
        last.starts_with(&format!("{things} to look at in ")),
        "{said}"
    );
    faults.to_owned()
}

fn has(said: &str, parts: &[&str]) {
    for part in parts {
        assert!(said.contains(part), "no {part} in:\n{said}");
    }
}

#[test]
fn the_sites_that_come_with_alola_are_clean() {
    let top = Path::new(env!("CARGO_MANIFEST_DIR"));
    let examples = std::fs::read_dir(top.join("examples")).unwrap();
    let examples = examples.map(|entry| entry.unwrap().path());
    let sites: Vec<_> = examples.filter(|path| path.is_dir()).collect();
    assert!(!sites.is_empty());
    for root in sites.into_iter().chain([top.join("starter")]) {
        let wanted = (0, "Nothing wrong found in 10 pages.\n".to_owned());
        assert_eq!(check(&root), wanted, "{}", root.display());
    }
}

#[test]
fn links_that_lead_nowhere() {
    let said = faults(&[
        ("config/config.yml", "base_url: https://example.com/notes/"),
        ("files/real.pdf", "x"),
        ("files/Photo.jpg", "x"),
        ("content/_later.md", "---\nTitle: Later\n---\n"),
        ("content/about.md", "---\nTitle: About\n---\nHi"),
        (
            "content/blog/index.md",
            "---\nTitle: Blog\n---\n[next](post) [bad](pots)",
        ),
        (
            "content/blog/post.md",
            "---\nTitle: Post\n---\n[md](%base_url%/about.md)",
        ),
        (
            "content/links.md",
            "---\nTitle: Links\n---\n\
             [good](%base_url%?about) [good](%base_url%/about) [good](%base_url%/files/real.pdf)\n\
             [good](https://example.org/nowhere) [good](mailto:a@example.org) [good](about?page=2)\n\
             [a](%base_url%?abuot) [b](%base_url%/gone) [c](/notes/files/gone.pdf)\n\
             [d](https://example.com/notes/lost) [e](%base_url%/later) [f](%base_url%/_later)\n\
             [g](%base_url%/contact.php) [h](%base_url%/?no/such&a=b) [i](%base_url%/files/)\n\n\
             ![good](%base_url%/files/Photo.jpg) ![x](%base_url%/files/photo.jpg)\n\
             ![x](%assets_url%/boat.png) ![x](%asset_url%/typo.png)\n",
        ),
    ]);
    has(
        &said,
        &[
            "/links (content/links.md)\n",
            "  the link to /abuot leads nowhere: change it, or make the page content/abuot.md",
            "  the link to /gone leads nowhere",
            "  the link to /files/gone.pdf leads nowhere: change it, or put the file there",
            "  the link to /lost leads nowhere",
            "  the link to /later leads nowhere",
            "  the link to /_later leads nowhere: content/_later.md is a draft",
            "  the link to /contact.php can't work: Alola doesn't run PHP",
            "  the link to /no/such leads nowhere",
            "  the link to /files leads nowhere: that folder has no page of its own",
            "  the picture /files/photo.jpg isn't there, but /files/Photo.jpg is",
            "  the picture /assets/boat.png isn't there",
            "  nothing fills in %asset_url% in the address %asset_url%/typo.png: write %base_url%",
            "/blog (content/blog/index.md)\n  the link to /pots leads nowhere",
            "/blog/post (content/blog/post.md)\n  the link to /about.md leads nowhere: take off the .md",
        ],
    );
    assert!(
        !said.contains("example.org") && !said.contains("real.pdf"),
        "{said}"
    );
    assert_eq!(said.matches("\n  ").count(), 14, "{said}");
}

#[test]
fn links_to_a_part_of_a_page() {
    let said = faults(&[
        (
            "content/a.md",
            "---\nTitle: A\n---\n## One {#one}\n\n<a name=\"old\"></a>\n\n\
             [good](#one) [good](#old) [good](#) [good](#top) [good](#!/x) [bad](#two)\n\
             <a href=\"#menu\" onclick=\"x()\">good</a>",
        ),
        (
            "content/b.md",
            "---\nTitle: B\n---\n[good](%base_url%?a#one) [bad](%base_url%/a#three)",
        ),
    ]);
    has(
        &said,
        &[
            "/a (content/a.md)\n  the link to #two",
            "/b (content/b.md)\n  the link to /a#three",
        ],
    );
    assert_eq!(said.matches("\n  ").count(), 2, "{said}");
}

#[test]
fn pictures_titles_and_dates() {
    let said = faults(&[
        ("assets/a.png", "x"),
        (
            "content/pictures.md",
            "---\nTitle: Pictures\n---\n![](%assets_url%/a.png)\n\
             <img src=\"%assets_url%/a.png\" alt=\"\"> <img src=\"%assets_url%/a.png\" alt>\n\
             <img src=\"%assets_url%/a.png\">",
        ),
        ("content/untitled.md", "Just text"),
        ("content/date.md", "---\nTitle: Date\nDate: some day\n---\n"),
        (
            "content/comma.md",
            "---\nTitle: Comma\nDate: 7 July, 2016\n---\n",
        ),
        (
            "content/number.md",
            "---\nTitle: Number\nDate: 20260107\n---\n",
        ),
        (
            "content/fine.md",
            "---\nTitle: Fine\nDate: 2026-01-07\n---\n",
        ),
    ]);
    has(
        &said,
        &[
            "/pictures (content/pictures.md)\n  the picture /assets/a.png has no description",
            "alt=\"\"",
            "/untitled (content/untitled.md)\n  it has no title",
            "/date (content/date.md)\n  line 3: cannot read the date \"some day\"",
            "/comma (content/comma.md)\n  line 3: to Pico the date",
            "/number (content/number.md)\n  its date is only a number",
        ],
    );
    assert_eq!(said.matches("\n  ").count(), 5, "{said}");
}

/// Links that name a page after a `?`, as sites without short addresses have them.
#[test]
fn links_with_the_page_after_a_question_mark() {
    let said = faults(&[
        (
            "config/config.yml",
            "rewrite_url: false\nalola_plugins: [Redirects, RssMaker]\nRedirects: {/old: /a}",
        ),
        (
            "themes/default/link.twig",
            "<a href=\"{{ meta.link }}\">x</a>{{ content }}",
        ),
        (
            "themes/default/pico-theme.yml",
            "api_version: 3\nmeta: {Link: link}",
        ),
        (
            "content/a.md",
            "---\nTitle: A\n---\n[good](%base_url%?a) [good](?a&print) [good](?page=2) [good](?old)\n\
             [good](?feed) [bad](%base_url%?gone) [bad](?lost)",
        ),
        (
            "content/b.md",
            "---\nTitle: B\nTemplate: link\nLink: '%base_url%?a'\n---\n",
        ),
    ]);
    has(
        &said,
        &[
            "  the link to /gone leads nowhere",
            "  the link to /lost leads nowhere",
            "  nothing fills in %base_url% in the address %base_url%?a: the template needs",
        ],
    );
    assert_eq!(said.matches("\n  ").count(), 3, "{said}");
}

/// A post that waits for a date which nobody can read never comes.
#[test]
fn posts_that_wait_for_their_date() {
    let said = faults(&[
        ("config/config.yml", "alola_plugins: [ScheduledPosts]"),
        ("content/bad.md", "---\nTitle: Bad\nDate: some day\n---\n"),
        (
            "content/later.md",
            "---\nTitle: Later\nDate: 2199-01-01\n---\n",
        ),
        ("content/a.md", "---\nTitle: A\n---\n[x](later)"),
    ]);
    has(
        &said,
        &[
            "content/bad.md\n  left out, as its date can't be read",
            "that page waits for its date",
        ],
    );
}

#[test]
fn pages_that_fail_say_why() {
    let said = faults(&[
        ("content/yaml.md", "---\nTitle: [\n---\n"),
        (
            "content/lost.md",
            "---\nTitle: Lost\nTemplate: nowhere\n---\n",
        ),
        (
            "themes/default/loop.twig",
            "{% for a in 1..99999 %}{% for b in 1..99999 %}{% endfor %}{% endfor %}",
        ),
        ("content/loop.md", "---\nTitle: Loop\nTemplate: loop\n---\n"),
    ]);
    has(
        &said,
        &[
            "/yaml (content/yaml.md)\n  it can't be shown: line 2: invalid YAML",
            "themes/default\n  the theme has no template \"nowhere.twig\", so this page is shown with \
             index.twig, where Pico shows an error: content/lost.md",
            "/loop (content/loop.md)\n  it can't be shown: themes/default/loop.twig:1",
        ],
    );
}

#[test]
fn a_fault_of_the_theme_is_said_once() {
    let page = "---\nTitle: A\n---\nx";
    let theme = "<img src=\"{{ theme_url }}/logo.png\"><a href=\"{{ base_url }}/imprint\">x</a>{{ content }}";
    let said = faults(&[
        ("themes/default/index.twig", theme),
        (
            "themes/default/style.css",
            "a { background: url(gone.png) }",
        ),
        ("content/a.md", page),
        ("content/b.md", page),
        ("content/404.md", page),
    ]);
    assert!(said.starts_with("On several pages\n"), "{said}");
    assert_eq!(said.matches("/imprint leads").count(), 1, "{said}");
    has(
        &said,
        &[
            "(on 4 pages, such as /a)",
            "  the picture /themes/default/logo.png isn't there",
            "  the picture /themes/default/logo.png has no description",
            "themes/default/style.css\n  the picture /themes/default/gone.png isn't there",
        ],
    );
}

#[test]
fn it_writes_nothing_and_says_nothing_odd() {
    let root = folder(&[(
        "content/a.md",
        "---\nTitle: A\n---\n<a href=\"%base_url%/x%1b[31m%0Ay\">x</a>",
    )]);
    let list = |dir: &Path| {
        let entries = std::fs::read_dir(dir).unwrap();
        entries
            .map(|entry| entry.unwrap().file_name())
            .collect::<Vec<_>>()
    };
    let before = list(root.path());
    let (status, said) = check(root.path());
    assert_eq!(status, 1);
    assert!(!said.contains('\u{1b}'), "{said}");
    assert!(
        said.ends_with("\n\n1 thing to look at in 2 pages.\n"),
        "{said}"
    );
    assert_eq!(list(root.path()), before);
}

#[test]
fn a_clean_site_and_wrong_commands() {
    let root = folder(&[]);
    assert_eq!(
        check(root.path()),
        (0, "Nothing wrong found in 1 page.\n".into())
    );
    let wrong = alola(root.path(), &["check", "my site"]);
    assert_eq!(wrong.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&wrong.stderr).contains("--root"));
    let empty = tempfile::tempdir().unwrap();
    let error = alola(empty.path(), &["check"]);
    assert_eq!(error.status.code(), Some(1));
    assert!(error.stdout.is_empty());
    assert!(String::from_utf8_lossy(&error.stderr).starts_with("alola: "));
}

/// Pages, a template, a style sheet and a page of the owner's, with one of each thing that the
/// strict setting stops, and with what it lets through.
const LOADED: &[(&str, &str)] = &[
    (
        "themes/default/index.twig",
        "<!doctype html>\n<html><head><title>{{ meta.title }}</title>\n\
         <link rel=\"stylesheet\" href=\"https://fonts.googleapis.com/css?family=A;B\">\n\
         <link rel=\"stylesheet\" href=\"{{ theme_url }}/a.css\">\n\
         <script>var home = \"{{ base_url }}\";</script>\n\
         <script src=\"{{ theme_url }}/a.js\"></script>\n\
         <script type=\"application/ld+json\">{\"a\": 1}</script></head>\n\
         <body>{{ content }}<img src=\"https://pictures.example/a.png\" alt=\"\"></body></html>",
    ),
    ("themes/default/a.js", "let a;"),
    (
        "themes/default/a.css",
        "/* @import 'https://no.example/a.css'; */\n@import \"//css.example/b.css\";\n\
         @font-face {\n  src: url(data:font/woff2;base64,AA==), url('https://type.example/a.woff2') format('woff2');\n}\n\
         a { background: url(https://pictures.example/b.png) }",
    ),
    (
        "content/index.md",
        "---\nTitle: Home\n---\nSee [the page](%base_url%?own).",
    ),
    (
        "content/film.md",
        "---\nTitle: Film\n---\n\n<iframe src=\"https://www.video.example/1\"></iframe>\n\n\
         <button onclick=\"go()\">Go</button>\n\n| a |\n|--:|\n| 1 |\n",
    ),
    (
        "content/own.md",
        "---\nTitle: Own\n---\n<iframe src=\"%assets_url%/own.html\"></iframe>",
    ),
    (
        "assets/own.html",
        "<!doctype html>\n<meta charset=\"utf-8\"><title>Own</title>\n<style>p { color: red }</style><p>x",
    ),
];

#[test]
fn check_says_what_the_strict_setting_would_stop() {
    let root = folder(LOADED);
    // Without the setting, nothing is wrong.
    assert_eq!(check(root.path()).0, 0, "{}", check(root.path()).1);
    let output = alola(root.path(), &["check", "--strict"]);
    let said = String::from_utf8(output.stdout).unwrap();
    assert_eq!(output.status.code(), Some(1), "{said}");
    let wanted = "\
/film (content/film.md)
  line 5: the strict setting stops the frame from www.video.example: allow it with `frames: www.video.example`, or link to it instead
  line 7: the strict setting stops the script in an attribute onclick: do it in a script file with addEventListener

assets/own.html
  line 3: the strict setting stops the style in the page itself that starts with \"p { color: red }\": put it into a style sheet

themes/default/a.css
  line 2: the strict setting stops the style sheet from css.example: allow it with `styles: css.example` and `fonts: css.example`, or take the file into the site
  line 3: the strict setting stops the font from type.example: allow it with `fonts: type.example`, or take the file into the site

themes/default/index.twig
  line 3: the strict setting stops the style sheet from fonts.googleapis.com: allow it with `styles: fonts.googleapis.com` and `fonts: fonts.gstatic.com`, or take the file into the site (on 4 pages, such as /film)
  line 5: the strict setting stops the script in the page itself that starts with \"var home = ";
    has(&said, &[wanted]);
    assert!(said.contains("7 things to look at in 3 pages."), "{said}");

    // Once it is on, there is no need to ask, and what it allows is left out.
    let setting = "alola_security:\n    strict: true\n    frames: www.video.example\n    \
                   styles: [fonts.googleapis.com, css.example]\n    fonts: [css.example, type.example]\n";
    support::write(root.path(), "config/z.yml", setting);
    let (status, said) = check(root.path());
    assert_eq!(status, 1);
    has(&said, &["3 things to look at in 3 pages."]);
    assert!(!said.contains("allow it"), "{said}");
}

/// The first level isn't a choice, so this is said each time.
#[test]
fn check_names_what_browsers_never_show() {
    let page = "---\nTitle: A\n---\n<embed src=\"%assets_url%/a.pdf\">\n\n<object>Text</object>";
    let said = faults(&[("content/a.md", page), ("assets/a.pdf", "x")]);
    let line = "line 4: browsers refuse the <object> or <embed>: `alola serve` allows none";
    has(&said, &["/a (content/a.md)", line]);
    let base = "<html><head><base href=\"https://old.example/\"></head>{{ content }}</html>";
    let index = ("themes/default/index.twig", base);
    let said = faults(&[index, ("content/a.md", "---\nTitle: A\n---\nx")]);
    has(&said, &["browsers refuse the <base> from old.example"]);
    let own = ("config/z.yml", "base_url: https://old.example/");
    let page = ("content/index.md", "---\nTitle: A\n---\nx");
    assert_eq!(check(folder(&[index, own, page]).path()).0, 0);
}
