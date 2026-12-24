//! The whole way from a site to a score, with recorded answers for Pico.

use std::cell::Cell;
use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::Path;

use tempfile::TempDir;
use xtask::corpus::{Corpus, Status, ThemeFiles, status_name};
use xtask::known::parse_known;
use xtask::pico::{Answer, HttpPico, PicoPages, RecordedPico, Versions};
use xtask::site::{SampleSite, parse_pages};

fn write(root: &Path, name: &str, text: &str) {
    let path = root.join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

/// A small site and themes in a folder of their own.
struct World {
    root: TempDir,
}

const PAGES: &str = "200 /\n200 /a\n404 /nowhere\n";

impl World {
    fn new() -> World {
        let root = tempfile::tempdir().unwrap();
        write(root.path(), "site/config/config.yml", "site_title: T");
        write(root.path(), "site/content/index.md", "# Home");
        write(root.path(), "site/content/a.md", "---\nTitle: A\n---\nText");
        write(root.path(), "site/content/404.md", "Gone");
        World { root }
    }

    fn theme(&self, name: &str, template: &str) -> ThemeFiles {
        let dir = format!("themes/{name}");
        write(self.root.path(), &format!("{dir}/index.twig"), template);
        write(
            self.root.path(),
            &format!("{dir}/pico-theme.yml"),
            "api_version: 3",
        );
        ThemeFiles {
            name: name.into(),
            dir: self.root.path().join(dir),
            commit: Some("c0".into()),
            is_own: false,
            by_name: false,
            notes: Vec::new(),
        }
    }

    fn corpus(&self) -> Corpus {
        Corpus {
            site: SampleSite {
                dir: self.root.path().join("site"),
                pages: parse_pages(PAGES).unwrap(),
            },
            cache: self.root.path().join("cache"),
            known: Vec::new(),
        }
    }

    fn recorded(&self, name: &str, pages: &[(&str, u16, &str)]) -> RecordedPico {
        let dir = self.root.path().join("recorded");
        let pages: serde_json::Map<String, serde_json::Value> = pages
            .iter()
            .map(|(url, status, body)| {
                let answer = serde_json::json!({"status": status, "body": body});
                ((*url).to_owned(), answer)
            })
            .collect();
        write(&dir, "about.json", "{\"pico\": \"2.1.4\"}");
        let pages = serde_json::to_string(&pages).unwrap();
        write(&dir, &format!("{name}.json"), &pages);
        RecordedPico { dir }
    }
}

const TEMPLATE: &str = "<title>{{ meta.title }}</title><main>\n{{ content }}\n</main>";

fn good() -> [(&'static str, u16, &'static str); 3] {
    [
        ("/", 200, "<title></title><main> <h1>Home</h1> </main>"),
        ("/a", 200, "<title>A</title><main>\n<p>Text</p>\n</main>"),
        (
            "/nowhere",
            404,
            "<title></title><main>\n<p>Gone</p>\n</main>",
        ),
    ]
}

#[test]
fn a_theme_with_the_same_pages_passes() {
    let world = World::new();
    let theme = world.theme("t", TEMPLATE);
    let pico = world.recorded("t", &good());
    let report = world.corpus().run(&[theme], &pico).unwrap();
    assert_eq!(report.themes[0].status, Status::Pass, "{}", report.table());
    let json = report.json();
    assert_eq!(json["core"]["pass"], 1);
    assert_eq!(json["core"]["total"], 1);
    assert_eq!(json["themes"][0]["name"], "t");
    assert_eq!(json["themes"][0]["status"], "pass");
    assert_eq!(json["themes"][0]["commit"], "c0");
    assert!(json["themes"][0]["detail"].is_string());
    assert_eq!(json["pico"]["pico"], "2.1.4");
    assert!(report.table().contains("1 of 1"), "{}", report.table());
}

#[test]
fn the_files_of_a_page_are_compared_too() {
    let world = World::new();
    let template = "<link rel=\"stylesheet\" href=\"{{ theme_url }}/a.css\"><a href=\"{{ theme_url }}\">t</a>\
                    <iframe src=\"/a\"></iframe><main>\n{{ content }}\n</main>";
    let theme = world.theme("t", template);
    write(world.root.path(), "themes/t/a.css", "a { b: url(c.png) }");
    let page = |text: &str| {
        let page = template.replace("{{ theme_url }}", "http://127.0.0.1:8421/themes/t");
        page.replace("{{ content }}", text)
    };
    let [home, a, gone] = ["<h1>Home</h1>", "<p>Text</p>", "<p>Gone</p>"].map(page);
    let run = |status| {
        let pages = [
            ("/", 200, &*home),
            ("/a", 200, &a),
            ("/nowhere", 404, &gone),
            // Pico answers for what is no file.
            ("/themes/t/c.png", status, "x"),
        ];
        let pico = world.recorded("t", &pages);
        world
            .corpus()
            .run(std::slice::from_ref(&theme), &pico)
            .unwrap()
    };
    let report = run(404);
    assert_eq!(report.themes[0].status, Status::Pass, "{}", report.table());
    let files = &report.json()["themes"][0]["files"];
    assert_eq!(files["there"], 1);
    assert_eq!(files["missing_in_both"][0], "/themes/t/c.png");

    // The home page links to the theme's folder too. A web server refuses to list
    // it, and Alola says that there is nothing.
    assert_eq!(files["folders"][0], "/themes/t");
    assert_eq!(files["linked"], 4);
    // Pico answers for a page, and so does Alola. The page is compared elsewhere.
    assert_eq!(files["pages"], 1);
    let core = &report.json()["core"];
    assert_eq!(core["files_there"], 1);
    assert_eq!(core["files_pages"], 1);
    assert_eq!(core["files_missing_in_both"], 1);
    assert_eq!(core["files_folders"], 1);
    assert!(
        report.table().contains("1 is a folder"),
        "{}",
        report.table()
    );

    // The same pages, but Alola lacks a file.
    let report = run(200);
    let line = "t: /themes/t/c.png, named in /themes/t/a.css: Pico status 200, Alola status 404";
    assert!(report.table().contains(line), "{}", report.table());
    assert_eq!(report.json()["core"]["files_different"], 1);
}

#[test]
fn says_which_themes_show_no_text_of_the_pages() {
    let world = World::new();
    let theme = world.theme("t", "<b>{{ meta.title }}</b>");
    let pages = [
        ("/", 200, "<b></b>"),
        ("/a", 200, "<b>A</b>"),
        ("/nowhere", 404, "<b></b>"),
    ];
    let report = world.corpus().run(&[theme], &world.recorded("t", &pages));
    let report = report.unwrap();
    assert_eq!(report.themes[0].status, Status::Pass, "{}", report.table());
    assert_eq!(report.json()["core"]["without_own_text"][0], "t");
    assert!(
        report
            .table()
            .contains("shows the whole of its own text in: t\n")
    );
}

#[test]
fn a_difference_is_counted_and_shown() {
    let world = World::new();
    let theme = world.theme("t", TEMPLATE);
    let mut pages = good();
    pages[1].2 = "<title>B</title><main>\n<p><b>Text</b></p>\n</main>";
    pages[2].1 = 200;
    let pico = world.recorded("t", &pages);
    let report = world.corpus().run(&[theme], &pico).unwrap();
    let json = report.json();
    let theme = &json["themes"][0];
    assert_eq!(
        (&json["core"]["pass"], &json["core"]["total"]),
        (&0.into(), &1.into())
    );
    assert_eq!(theme["status"], "diff");
    assert_eq!(
        theme["detail"],
        "/a (other): in html > head > title: Pico \"B\", Alola \"A\""
    );
    assert_eq!(theme["kinds"]["other"], 1);
    assert_eq!(theme["kinds"]["markdown"], 2);
    assert_eq!(theme["kinds"]["status"], 1);
    assert_eq!(theme["pages"]["same"], 1);
    assert_eq!(theme["pages"]["different"], 2);
    // In the form that known-differences.json takes.
    assert_eq!(theme["differences"][0]["page"], "/a");
    assert_eq!(theme["differences"][0]["pico"][0], "\"B\"");
}

#[test]
fn a_theme_can_not_steer_the_terminal() {
    let world = World::new();
    let theme = world.theme("t", "<p id='\u{1b}[2J'>a</p>");
    let pages = good().map(|(url, status, _)| (url, status, "<p id='\u{1b}[2J'>b</p>"));
    let pico = world.recorded("t", &pages);
    let report = world.corpus().run(&[theme], &pico).unwrap();
    assert!(report.themes[0].detail.contains('\u{1b}'));
    assert!(!report.table().contains('\u{1b}'), "{}", report.table());
}

#[test]
fn a_known_difference_needs_a_page_and_a_reason() {
    let good = r#"{"page": "/", "pico": [], "alola": ["x"], "reason": "x"}"#;
    assert_eq!(parse_known(&format!("[{good}]")).unwrap()[0].page, "/");
    for text in [
        good.replace(r#""x"}"#, r#"" "}"#),
        good.replace(r#", "reason": "x""#, ""),
        good.replace(r#""page": "/", "#, ""),
        good.replace(r#"["x"]"#, "[]"),
        good.replace('}', r#", "pages": 1}"#),
        format!("{good}, {good}"),
    ] {
        assert!(parse_known(&format!("[{text}]")).is_err(), "{text}");
    }
}

#[test]
fn a_theme_that_alola_refuses() {
    let world = World::new();
    let theme = world.theme("t", "{{ a");
    let pico = world.recorded("t", &good());
    let report = world.corpus().run(&[theme], &pico).unwrap();
    let theme = &report.json()["themes"][0];
    assert_eq!(theme["status"], "translate_error");
    let detail = theme["detail"].as_str().unwrap();
    assert!(detail.contains("index.twig:1"), "{detail}");
}

#[test]
fn a_page_that_only_alola_cannot_make() {
    let world = World::new();
    let theme = world.theme(
        "t",
        "{% if meta.title %}{{ [1]|upper }}{% endif %}{{ content }}",
    );
    let mut pages = good();
    (pages[0].2, pages[2].2) = ("<h1>Home</h1>", "<p>Gone</p>");
    let pico = world.recorded("t", &pages);
    let report = world.corpus().run(&[theme], &pico).unwrap();
    let json = report.json();
    assert_eq!(json["themes"][0]["status"], "translate_error");
    assert_eq!(json["themes"][0]["kinds"]["alola_error"], 1);
}

#[test]
fn a_theme_that_pico_cannot_show_has_no_score() {
    let world = World::new();
    let theme = world.theme("t", TEMPLATE);
    let pages = [("/", 500, "x"), ("/a", 500, "x"), ("/nowhere", 500, "x")];
    let pico = world.recorded("t", &pages);
    let report = world.corpus().run(&[theme], &pico).unwrap();
    let json = report.json();
    assert_eq!(json["themes"][0]["status"], "not_scored");
    assert_eq!(json["core"]["total"], 0);
    assert_eq!(json["core"]["not_scored"], 1);
}

#[test]
fn a_page_that_pico_cannot_make_is_no_pass() {
    let world = World::new();
    let theme = world.theme("t", TEMPLATE);
    let mut pages = good();
    pages[1] = ("/a", 500, "Twig_Error: x");
    let pico = world.recorded("t", &pages);
    let report = world.corpus().run(&[theme], &pico).unwrap();
    let json = report.json();
    assert_eq!(json["themes"][0]["status"], "diff");
    assert_eq!(json["themes"][0]["kinds"]["pico_error"], 1);
}

#[test]
fn our_own_theme_is_shown_but_not_scored() {
    let world = World::new();
    let mut theme = world.theme("t", TEMPLATE);
    theme.is_own = true;
    let pico = world.recorded("t", &good());
    let report = world.corpus().run(&[theme], &pico).unwrap();
    let json = report.json();
    assert_eq!(json["core"]["total"], 0);
    assert_eq!(json["themes"][0]["status"], "pass");
    assert_eq!(json["themes"][0]["own"], true);
}

#[test]
fn an_answer_that_was_not_recorded_is_an_error() {
    let world = World::new();
    let theme = world.theme("t", TEMPLATE);
    let pico = world.recorded("t", &good()[..1]);
    let error = world.corpus().run(&[theme], &pico).unwrap_err();
    assert!(format!("{error:#}").contains("/a"), "{error:#}");
}

#[test]
fn without_pico_there_is_no_score() {
    let world = World::new();
    let good = world.theme("t", TEMPLATE);
    let bad = world.theme("bad", "{{ [1]|upper }}");
    let corpus = world.corpus();
    let (text, is_fine) = corpus.alola_only(&[good]).unwrap();
    assert!(is_fine, "{text}");
    assert!(text.contains("not a compatibility score"), "{text}");
    assert!(text.contains("404  /nowhere"), "{text}");
    let (text, is_fine) = corpus.alola_only(&[bad]).unwrap();
    assert!(!is_fine && text.contains("bad/index.twig:1"), "{text}");
}

#[test]
fn a_page_with_the_wrong_status_is_pointed_out() {
    let world = World::new();
    let theme = world.theme("t", TEMPLATE);
    let mut corpus = world.corpus();
    corpus.site.pages = parse_pages("404 /a\n200 / other").unwrap();
    let (text, is_fine) = corpus.alola_only(&[theme]).unwrap();
    assert!(!is_fine && text.contains("expected 404"), "{text}");
    assert!(text.contains("only for the theme other"), "{text}");
}

#[test]
fn reads_the_list_of_pages() {
    for line in [
        "/",
        "200",
        "200 a",
        "x /",
        "200 /a b c",
        "200 /a\u{e9}",
        "200 //x",
    ] {
        assert!(parse_pages(line).is_err(), "{line}");
    }
    let pages = parse_pages("# x\n\n200 /a?b=%20 demo\n").unwrap();
    assert_eq!(pages[0].url, "/a?b=%20");
    assert_eq!(pages[0].only.as_deref(), Some("demo"));
}

#[test]
fn status_names_are_those_of_the_report() {
    assert_eq!(status_name(Status::TranslateError), "translate_error");
}

/// Answers each request with the next text, and gives back what was asked.
fn server(answers: Vec<String>) -> (std::net::SocketAddr, std::thread::JoinHandle<Vec<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let thread = std::thread::spawn(move || {
        let mut asked = Vec::new();
        for answer in answers {
            let (mut stream, _) = listener.accept().unwrap();
            let (mut request, mut byte) = (Vec::new(), [0]);
            while !request.ends_with(b"\r\n\r\n") && stream.read(&mut byte).unwrap() > 0 {
                request.push(byte[0]);
            }
            asked.push(String::from_utf8(request).unwrap());
            stream.write_all(answer.as_bytes()).unwrap();
        }
        asked
    });
    (addr, thread)
}

fn reply(head: &str, body: &str) -> String {
    let len = body.len();
    format!("HTTP/1.1 {head}\r\nContent-Length: {len}\r\nConnection: close\r\n\r\n{body}")
}

#[test]
fn asks_the_container_over_http() {
    let (addr, thread) = server(vec![
        reply("200 OK\r\nX-Corpus: about", ABOUT),
        reply("404 Not Found\r\nX-Corpus: page", "<p>é"),
        reply(
            "302 Found\r\nX-Corpus: page\r\nLocation: http://example.com/",
            "",
        ),
    ]);
    let pico = HttpPico::new(addr, Versions::default()).unwrap();
    assert_eq!(pico.about().unwrap()["pico"], "2.1.4");
    assert_eq!(
        pico.page("t", "/caf%C3%A9?sub/page&a=1").unwrap(),
        Answer {
            status: 404,
            body: "<p>é".into()
        }
    );
    // It never goes anywhere else.
    assert_eq!(pico.page("t", "/").unwrap().status, 302);
    let asked = thread.join().unwrap();
    assert!(
        asked[1].starts_with("GET /caf%C3%A9?sub/page&a=1 HTTP/1.1\r\n"),
        "{}",
        asked[1]
    );
    let headers = asked[1].to_lowercase();
    assert!(
        headers.contains("\r\nhost: 127.0.0.1:8421\r\n"),
        "{headers}"
    );
    assert!(headers.contains("\r\nx-corpus-theme: t\r\n"), "{headers}");
}

#[test]
fn an_answer_from_something_else_is_an_error() {
    let (addr, thread) = server(vec![reply("502 Bad Gateway", "nginx")]);
    let error = HttpPico::new(addr, Versions::default())
        .unwrap()
        .page("t", "/")
        .unwrap_err();
    assert!(format!("{error:#}").contains("502"), "{error:#}");
    thread.join().unwrap();
}

const ABOUT: &str = r#"{"pico": "2.1.4", "php": "7.4.33", "twig": "1.44.8",
    "pico_deprecated": "2.1.4", "url_rewriting": true, "timezone": "UTC"}"#;

#[test]
fn another_set_up_of_pico_is_an_error() {
    let about = |old: &str, new: &str, versions: Versions| {
        assert!(ABOUT.contains(old));
        let body = ABOUT.replace(old, new);
        let (addr, thread) = server(vec![reply("200 OK\r\nX-Corpus: about", &body)]);
        let about = HttpPico::new(addr, versions).unwrap().about();
        thread.join().unwrap();
        about.map_err(|e| format!("{e:#}"))
    };
    for (old, new, name) in [
        (r#""pico": "2.1.4""#, r#""pico": "2.1.3""#, "pico"),
        ("7.4.33", "8.1.0", "php"),
        ("1.44.8", "1.44.7", "twig"),
        ("true", "false", "url_rewriting"),
        ("UTC", "Europe/London", "timezone"),
        (
            r#"deprecated": "2.1.4""#,
            r#"deprecated": null"#,
            "pico_deprecated",
        ),
        (
            r#"deprecated": "2.1.4""#,
            r#"deprecated": "2.1.3""#,
            "pico_deprecated",
        ),
    ] {
        let error = about(old, new, Versions::default()).unwrap_err();
        assert!(error.contains(name), "{new} gave {error}");
    }
    // They can be meant to be others.
    let versions = || Versions {
        php: "7.3.33".into(),
        pico_deprecated: None,
    };
    let none = ABOUT.replace("7.4.33", "7.3.33");
    assert!(about(ABOUT, &none, versions()).is_err());
    let none = none.replace(r#"deprecated": "2.1.4""#, r#"deprecated": null"#);
    assert!(about(ABOUT, &none, versions()).is_ok());
}

/// The router's own failures say nothing about the theme.
#[test]
fn a_fault_of_the_router_stops_the_run() {
    let world = World::new();
    let theme = world.theme("t", TEMPLATE);
    let (addr, thread) = server(vec![
        reply("200 OK\r\nX-Corpus: about", ABOUT),
        reply(
            "500 Internal Server Error\r\nX-Corpus: fault",
            "There is no site",
        ),
    ]);
    let pico = HttpPico::new(addr, Versions::default()).unwrap();
    let error = world.corpus().run(&[theme], &pico).unwrap_err();
    let error = format!("{error:#}");
    assert!(error.contains("There is no site"), "{error}");
    assert!(error.contains("router"), "{error}");
    thread.join().unwrap();
}

#[test]
fn only_talks_to_this_machine() {
    assert!(HttpPico::new("192.0.2.1:80".parse().unwrap(), Versions::default()).is_err());
}

#[test]
fn two_themes_can_not_share_a_name() {
    let world = World::new();
    let own = ThemeFiles {
        is_own: true,
        ..world.theme("Demo", TEMPLATE)
    };
    let themes = [world.theme("demo", TEMPLATE), own];
    let error = world.corpus().prepare(&themes).unwrap_err();
    assert!(error.to_string().contains("twice"), "{error}");
    assert!(!world.root.path().join("cache/stage/demo").exists());
}

#[test]
fn a_run_without_a_score_is_a_fault() {
    let world = World::new();
    let broken = [("/", 500, "x"), ("/a", 500, "x"), ("/nowhere", 500, "x")];
    let run = |name: &str, pages: &[(&str, u16, &str)], is_own| {
        let mut theme = world.theme(name, TEMPLATE);
        theme.is_own = is_own;
        let pico = world.recorded(name, pages);
        world.corpus().run(&[theme], &pico).unwrap()
    };
    assert_eq!(run("t", &good(), false).fault(), None);
    let fault = run("t", &broken, false).fault().unwrap();
    assert!(fault.contains("no theme"), "{fault}");
    let mut report = run("t", &good(), true);
    assert!(report.fault().is_some());
    // Our own theme can be looked at alone.
    report.only_theme = Some("t".into());
    assert_eq!(report.fault(), None);
    // Pico's own theme has to work on every page.
    let mut pages = good();
    pages[1] = ("/a", 500, "Twig_Error: x");
    let fault = run("default", &pages, false).fault().unwrap();
    assert!(fault.contains("own default theme"), "{fault}");
    assert!(fault.contains("Twig_Error"), "{fault}");
}

#[test]
fn a_run_with_one_theme_says_so() {
    let world = World::new();
    let theme = world.theme("t", TEMPLATE);
    let pico = world.recorded("t", &good());
    let mut report = world.corpus().run(&[theme], &pico).unwrap();
    assert_eq!(report.json()["only_theme"], serde_json::Value::Null);
    report.only_theme = Some("t".into());
    assert_eq!(report.json()["only_theme"], "t");
    let table = report.table();
    assert!(table.contains("only the theme t"), "{table}");
}

/// Gives another page each time, for one address.
struct Lottery {
    pico: RecordedPico,
    url: &'static str,
    asked: Cell<usize>,
    /// That of every third answer.
    status: u16,
}

impl PicoPages for Lottery {
    fn about(&self) -> anyhow::Result<serde_json::Value> {
        self.pico.about()
    }

    fn page(&self, theme: &str, url: &str) -> anyhow::Result<Answer> {
        let mut answer = self.pico.page(theme, url)?;
        if url == self.url {
            self.asked.set(self.asked.get() + 1);
            // As a die does, it can give the same a few times.
            let number = self.asked.get() / 3;
            answer.body = answer.body.replace("<main>", &format!("<main>{number}"));
            if number % 3 == 2 {
                answer.status = self.status;
            }
        }
        Ok(answer)
    }
}

/// Such a page is neither the same nor different. All others count.
#[test]
fn a_random_page_is_counted_apart() {
    let world = World::new();
    let run = |template: &str, pages: &[(&str, u16, &str)]| {
        let theme = world.theme("t", template);
        let pico = world.recorded("t", pages);
        let (url, asked) = ("/a", Cell::new(0));
        let lottery = Lottery {
            pico,
            url,
            asked,
            status: 200,
        };
        world.corpus().run(&[theme], &lottery).unwrap()
    };
    let random = TEMPLATE.to_owned() + "{% if false %}{{ random (['a']) }}{% endif %}";
    let report = run(&random, &good());
    let json = report.json();
    let pages = &json["themes"][0]["pages"];
    assert_eq!(pages["total"], 3);
    assert_eq!(pages["same"], 2, "{}", report.table());
    assert_eq!(
        (&pages["different"], &pages["random"]),
        (&0.into(), &1.into())
    );
    assert_eq!(json["themes"][0]["status"], "partly_tested");
    let core = &json["core"];
    assert_eq!(
        (&core["pages_same"], &core["pages_total"]),
        (&2.into(), &2.into())
    );
    assert_eq!(core["pages_random"], 1);
    let table = report.table();
    assert!(table.contains("1 more page can't be compared"), "{table}");

    // The other pages of the theme are compared as ever.
    let mut pages = good();
    pages[0].2 = "<title>B</title>";
    let json = run(&random, &pages).json();
    assert_eq!(json["themes"][0]["status"], "diff");
    assert_eq!(json["themes"][0]["pages"]["different"], 1);
    // So is what Pico gives each time in the random page.
    let mut pages = good();
    pages[1].2 = "<title>B</title><main>\n<p>Text</p>\n</main>";
    let report = run(&random, &pages);
    let json = report.json();
    let counts = &json["themes"][0]["pages"];
    assert_eq!(
        (&counts["different"], &counts["random"]),
        (&1.into(), &0.into())
    );
    assert_eq!(json["core"]["pages_total"], 3);
    let table = report.table();
    assert!(table.contains("Pico \"B\""), "{table}");
    // One of the other answers has another status.
    let theme = world.theme("t", &random);
    let pico = Lottery {
        pico: world.recorded("t", &good()),
        url: "/a",
        asked: Cell::new(0),
        status: 404,
    };
    let report = world.corpus().run(&[theme], &pico).unwrap();
    let json = report.json();
    let counts = &json["themes"][0]["pages"];
    assert_eq!(
        (&counts["different"], &counts["random"]),
        (&1.into(), &0.into())
    );
    let table = report.table();
    assert!(
        table.contains("status 200, and 404 at other times"),
        "{table}"
    );
    // An error stays one.
    let json = run(&(random + "{{ [1]|upper }}"), &good()).json();
    assert_eq!(json["themes"][0]["status"], "translate_error");
    assert_eq!(json["themes"][0]["pages"]["random"], 0);
    // Without `random` it is a difference like any other.
    let json = run(TEMPLATE, &good()).json();
    assert_eq!(json["themes"][0]["status"], "diff");
}

/// With a choice of two, eight equal answers come up now and then. The score mustn't
/// hang on that.
#[test]
fn equal_answers_of_a_random_page_are_no_proof() {
    struct Late(RecordedPico, Cell<usize>);
    impl PicoPages for Late {
        fn page(&self, theme: &str, url: &str) -> anyhow::Result<Answer> {
            let mut answer = self.0.page(theme, url)?;
            if url == "/a" {
                self.1.set(self.1.get() + 1);
                if self.1.get() > 12 {
                    answer.body = answer.body.replace("Text", "Other");
                }
            }
            Ok(answer)
        }

        fn about(&self) -> anyhow::Result<serde_json::Value> {
            self.0.about()
        }
    }
    let world = World::new();
    let random = TEMPLATE.to_owned() + "{% if false %}{{ random(['a']) }}{% endif %}";
    let theme = world.theme("t", &random);
    let pico = Late(world.recorded("t", &good()), Cell::new(0));
    let json = world.corpus().run(&[theme], &pico).unwrap().json();
    assert_eq!(json["core"]["pages_random"], 1);
    assert_eq!(json["core"]["pages_same"], 2);
}

/// Pico takes this setting, and Alola doesn't.
#[test]
fn a_theme_that_alola_refuses_counts_as_a_failure() {
    let world = World::new();
    let strict = world.theme("strict", TEMPLATE);
    write(
        world.root.path(),
        "themes/strict/pico-theme.yml",
        "api_version: 3\ntwig_config: {strict_variables: true}",
    );
    let pico = world.recorded("strict", &good());
    let report = world.corpus().run(&[strict], &pico).unwrap();
    let json = report.json();
    assert_eq!(json["themes"][0]["status"], "translate_error");
    assert_eq!(json["core"]["total"], 1);
    assert_eq!(json["core"]["refused"][0], "strict");
    assert!(
        report.table().contains("Alola can't use: strict"),
        "{}",
        report.table()
    );
}

fn put(world: &World, name: &str, text: &str) {
    write(world.root.path(), &format!("themes/t/{name}"), text);
}

/// Each template at the top of the theme gets a page. Those with `_` or a dot
/// are parts of others.
#[test]
fn templates_get_a_page_of_their_own() {
    let world = World::new();
    let theme = world.theme("t", TEMPLATE);
    put(
        &world,
        "blog post.twig",
        "<i>{{ meta.title }}</i>{% include '_foot.twig' %}",
    );
    put(&world, "_foot.twig", "<b>foot</b>");
    put(&world, "_lost.twig", "<b>lost</b>");
    put(&world, ".hidden.twig", "x");
    put(&world, "parts/never.twig", "x");
    let url = "/corpus-templates/template-blog%20post";
    let mut pages = good().to_vec();
    pages.push((url, 200, "<i>Template blog post</i><b>foot</b>"));
    let pico = world.recorded("t", &pages);
    let corpus = world.corpus();
    let report = corpus.run(std::slice::from_ref(&theme), &pico).unwrap();
    let json = report.json();
    assert_eq!(json["themes"][0]["pages"]["total"], 4, "{}", report.table());
    assert_eq!(json["themes"][0]["pages"]["same"], 4, "{}", report.table());
    // Nothing used two of them, so it isn't a plain pass.
    let unused = serde_json::json!(["_lost.twig", "parts/never.twig"]);
    assert_eq!(json["themes"][0]["unused_templates"], unused);
    assert_eq!(json["themes"][0]["status"], "partly_tested");
    assert_eq!(json["core"]["pass"], 0);
    assert_eq!(json["core"]["partly_tested"], 1);
    let table = report.table();
    assert!(table.contains("t: _lost.twig, parts/never.twig"), "{table}");
    let (text, is_fine) = corpus.alola_only(&[theme]).unwrap();
    assert!(is_fine && text.contains(url), "{text}");
    assert!(text.contains("_lost.twig"), "{text}");
    // Only the stage is left.
    assert!(!world.root.path().join("cache/probe").exists());
}

/// In an old theme they can be `.html` files.
#[test]
fn html_templates_get_a_page_too() {
    let world = World::new();
    let theme = world.theme("t", TEMPLATE);
    let dir = world.root.path().join("themes/t");
    fs::remove_file(dir.join("pico-theme.yml")).unwrap();
    fs::rename(dir.join("index.twig"), dir.join("index.html")).unwrap();
    put(&world, "wide.html", "<i>{{ meta.title }}</i>");
    put(&world, "_lost.html", "x");
    let mut pages = good().to_vec();
    let url = "/corpus-templates/template-wide";
    pages.push((url, 200, "<i>Template wide</i>"));
    let pico = world.recorded("t", &pages);
    let report = world.corpus().run(&[theme], &pico).unwrap();
    let json = report.json();
    assert_eq!(json["themes"][0]["pages"]["same"], 4, "{}", report.table());
    let unused = serde_json::json!(["_lost.html"]);
    assert_eq!(json["themes"][0]["unused_templates"], unused);
}

/// An include that is never reached is no use of a template.
#[test]
fn knows_which_templates_were_really_used() {
    let world = World::new();
    let theme = world.theme(
        "t",
        "{% extends '_base.twig' %}{% block a %}{% import '_m.twig' as m %}{{ m.x() }}\
         {% if meta.nothing %}{% include '_never.twig' %}{% endif %}\
         {% include '_gone.twig' ignore missing %}{% endblock %}",
    );
    put(&world, "_base.twig", "<p>{% block a %}{% endblock %}</p>");
    put(&world, "_m.twig", "{% macro x() %}x{% endmacro %}");
    put(&world, "_never.twig", "never");
    put(&world, "_gone.twig", "there");
    let pico = world.recorded(
        "t",
        &good().map(|(url, status, _)| (url, status, "<p>xthere</p>")),
    );
    let report = world.corpus().run(&[theme], &pico).unwrap();
    assert_eq!(
        report.themes[0].unused,
        ["_never.twig"],
        "{}",
        report.table()
    );
}

#[test]
fn counts_pages_and_themes_that_differ_in_markdown_only() {
    let world = World::new();
    let themes = ["m", "n", "own", "gone"].map(|name| world.theme(name, TEMPLATE));
    let [m, n, mut own, gone] = themes;
    own.is_own = true;
    let mut pages = good();
    pages[1].2 = "<title>A</title><main>\n<p><b>Text</b></p>\n</main>";
    world.recorded("m", &pages);
    pages[0].2 = "<title>B</title><main> <h1>Home</h1> </main>";
    world.recorded("n", &pages);
    world.recorded("own", &good());
    let broken = [("/", 500, "x"), ("/a", 500, "x"), ("/nowhere", 500, "x")];
    let pico = world.recorded("gone", &broken);
    let report = world.corpus().run(&[m, n, own, gone], &pico).unwrap();
    let core = &report.json()["core"];
    assert_eq!((&core["pass"], &core["total"]), (&0.into(), &2.into()));
    assert_eq!(core["pages_same"], 3);
    assert_eq!(core["pages_total"], 6);
    assert_eq!(core["markdown_only"], 1);
    let table = report.table();
    let last = table.lines().last().unwrap();
    assert!(last.contains("3 of 6 pages"), "{last}");
    assert!(last.contains("1 theme differs only in Markdown"), "{last}");
}

#[test]
fn an_empty_page_from_pico_is_an_error() {
    let world = World::new();
    let theme = world.theme("t", "{% if meta.title %}<title>a</title>{% endif %}");
    for empty in ["", " \n", "<html><body></body></html>", "<title>a</title>"] {
        let pages = good().map(|(url, status, _)| (url, status, empty));
        let pico = world.recorded("t", &pages);
        let report = world.corpus().run(std::slice::from_ref(&theme), &pico);
        let report = report.unwrap();
        assert_eq!(report.themes[0].status, Status::NotScored, "{empty:?}");
        assert!(report.themes[0].detail.contains("empty"), "{empty:?}");
    }
}

#[test]
fn an_empty_page_is_not_to_blame_if_alola_fails() {
    let world = World::new();
    let theme = world.theme("t", "{{ [1]|upper }}");
    let pages = good().map(|(url, status, _)| (url, status, ""));
    let pico = world.recorded("t", &pages);
    let report = world.corpus().run(&[theme], &pico).unwrap();
    let kinds = &report.json()["themes"][0]["kinds"];
    assert_eq!(*kinds, serde_json::json!({"alola_error": 3}));
}

#[test]
fn an_empty_template_page_with_another_status_differs() {
    let world = World::new();
    let theme = world.theme("t", TEMPLATE);
    put(&world, "post.twig", "");
    let mut pages = good().to_vec();
    pages.push(("/corpus-templates/template-post", 404, ""));
    let pico = world.recorded("t", &pages);
    let report = world.corpus().run(&[theme], &pico).unwrap();
    assert_eq!(report.themes[0].status, Status::Diff);
    let kinds = &report.json()["themes"][0]["kinds"];
    assert_eq!(*kinds, serde_json::json!({"status": 1}));
}

/// `pages.txt` says 500 for a page which can't be made. Then it is the same if
/// both fail. Their messages are not compared.
#[test]
fn a_broken_page_is_broken_on_both_sides() {
    let world = World::new();
    write(
        world.root.path(),
        "site/content/bad.md",
        "---\nTitle: [\n---\nx",
    );
    let theme = world.theme("t", TEMPLATE);
    let mut corpus = world.corpus();
    let run = |corpus: &Corpus, answer: (&'static str, u16, &'static str)| {
        let mut pages = good().to_vec();
        pages.push(answer);
        let pico = world.recorded("t", &pages);
        let report = corpus.run(std::slice::from_ref(&theme), &pico).unwrap();
        report.json()["themes"][0].clone()
    };
    corpus.site.pages = parse_pages(&format!("{PAGES}500 /bad")).unwrap();
    assert_eq!(
        run(&corpus, ("/bad", 500, "ParseException"))["status"],
        "pass"
    );
    // Only Pico can show it.
    let got = run(&corpus, ("/bad", 200, "<p>x</p>"));
    assert_eq!(got["kinds"]["alola_error"], 1, "{got}");
    // Without the 500 nobody expects it to fail.
    corpus.site.pages = parse_pages(&format!("{PAGES}200 /bad")).unwrap();
    let got = run(&corpus, ("/bad", 500, "ParseException"));
    assert_eq!(got["kinds"]["pico_error"], 1, "{got}");
    // Only Alola can show it.
    corpus.site.pages = parse_pages("200 /\n500 /a\n404 /nowhere").unwrap();
    let got = run(&corpus, ("/a", 500, "x"));
    assert_eq!(got["kinds"]["pico_error"], 1, "{got}");
}

/// Some themes show what is wrong with the broken page on others too. The words
/// differ, and aren't counted, so the report has to say where that was done.
#[test]
fn the_report_says_where_the_words_about_a_broken_page_were_left_out() {
    let world = World::new();
    let bad = "---\nTitle: [\n---\nx";
    write(world.root.path(), "site/content/bad.md", bad);
    let shows = "<title>{{ meta.title }}</title><p>{{ pages.bad.meta.YAML_ParseError }}</p>";
    let mut corpus = world.corpus();
    corpus.site.pages = parse_pages("200 /\n200 /a\n500 /bad").unwrap();
    let bad = ("/bad", 500, "Some\\ParseException: Pico's words");
    let run = |template: &str, body: [&'static str; 2]| {
        let theme = world.theme("t", template);
        let pages = [("/", 200, body[0]), ("/a", 200, body[1]), bad];
        let report = corpus.run(&[theme], &world.recorded("t", &pages)).unwrap();
        let theme = report.json()["themes"][0].clone();
        assert_eq!(theme["status"], "pass", "{theme}");
        (theme["notes"].clone(), report.table())
    };
    let (notes, table) = run(
        shows,
        [
            "<title></title><p>Pico's words</p>",
            "<title>A</title><p>Pico's words</p>",
        ],
    );
    let note = "2 pages show the error of the broken sample page, whose wording is not compared";
    assert_eq!(notes, serde_json::json!([note]));
    assert!(table.contains(&format!("\n  t: {note}\n")), "{table}");
    // Nothing was left out here.
    let (notes, table) = run(
        "<title>{{ meta.title }}</title><p>x</p>",
        ["<title></title><p>x</p>", "<title>A</title><p>x</p>"],
    );
    assert_eq!(notes, serde_json::json!([]));
    assert!(!table.contains("Notes"), "{table}");
}

/// If Pico fails everywhere, a page that is meant to fail is no match.
#[test]
fn a_broken_page_does_not_bring_a_theme_into_the_score() {
    let world = World::new();
    write(
        world.root.path(),
        "site/content/bad.md",
        "---\nTitle: [\n---\nx",
    );
    let theme = world.theme("t", TEMPLATE);
    let mut corpus = world.corpus();
    corpus.site.pages = parse_pages("200 /\n500 /bad").unwrap();
    let pico = world.recorded("t", &[("/", 500, "x"), ("/bad", 500, "x")]);
    let report = corpus.run(&[theme], &pico).unwrap();
    assert_eq!(report.themes[0].status, Status::NotScored);
}

/// iCloud makes copies such as `content 2`. Pico and Alola would read them.
#[test]
fn a_file_that_nobody_wrote_is_an_error() {
    let world = World::new();
    let themes = [world.theme("t", TEMPLATE)];
    let corpus = world.corpus();
    let stage = world.root.path().join("cache/stage");
    let staged = corpus.prepare(&themes).unwrap();
    staged[0].check().unwrap();
    for name in ["content/a 2.md", "content 2/a.md"] {
        write(&stage, &format!("t/{name}"), "x");
        let error = staged[0].check().unwrap_err().to_string();
        assert!(error.contains(" 2"), "{error}");
        corpus.prepare(&themes).unwrap()[0].check().unwrap();
    }
    fs::remove_file(stage.join("t/content/a.md")).unwrap();
    assert!(staged[0].check().is_err());
    // Next to the sites as well.
    write(&stage, "t 2/x", "x");
    let error = corpus.prepare(&themes).unwrap_err();
    assert!(format!("{error:#}").contains("t 2"), "{error:#}");
}

#[test]
fn a_site_can_be_in_the_order_of_names() {
    let world = World::new();
    let files = |name: &str, date: &str| {
        let text = format!("---\nTitle: {name}\nDate: {date}\n---\n");
        write(world.root.path(), &format!("site/content/{name}.md"), &text);
    };
    files("x", "2020-01-01");
    files("y", "2022-01-01");
    let mut theme = world.theme(
        "t",
        "{% for page in pages if page.title in ['x', 'y'] %}{{ page.title }}{% endfor %}",
    );
    let mut corpus = world.corpus();
    corpus.site.pages = parse_pages("200 /").unwrap();
    for (by_name, wanted) in [(false, "yx"), (true, "xy")] {
        theme.by_name = by_name;
        let pico = world.recorded("t", &[("/", 200, wanted)]);
        let report = corpus.run(std::slice::from_ref(&theme), &pico).unwrap();
        assert_eq!(report.themes[0].status, Status::Pass, "{}", report.table());
    }
}
