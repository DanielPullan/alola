//! The whole way from a site to a score, with recorded answers for Pico.

use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};

use tempfile::TempDir;
use xtask::corpus::{Corpus, Status, ThemeFiles, status_name};
use xtask::known::{Known, parse_known};
use xtask::pico::{Answer, HttpPico, PicoPages, RecordedPico, Recorder};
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
            notes: Vec::new(),
        }
    }

    fn corpus(&self, known: Vec<Known>) -> Corpus {
        Corpus {
            site: SampleSite {
                dir: self.root.path().join("site"),
                pages: parse_pages(PAGES).unwrap(),
            },
            stage: self.root.path().join("stage"),
            known,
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
    let report = world.corpus(Vec::new()).run(&[theme], &pico).unwrap();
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
fn a_difference_is_counted_and_shown() {
    let world = World::new();
    let theme = world.theme("t", TEMPLATE);
    let mut pages = good();
    pages[1].2 = "<title>B</title><main>\n<p><b>Text</b></p>\n</main>";
    pages[2].1 = 200;
    let pico = world.recorded("t", &pages);
    let report = world.corpus(Vec::new()).run(&[theme], &pico).unwrap();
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
    let report = world.corpus(Vec::new()).run(&[theme], &pico).unwrap();
    assert!(report.themes[0].detail.contains('\u{1b}'));
    assert!(!report.table().contains('\u{1b}'), "{}", report.table());
}

#[test]
fn a_known_difference_is_neither_a_pass_nor_new() {
    let world = World::new();
    let themes = [world.theme("t", TEMPLATE)];
    let mut pages = good();
    pages[1].2 = "<title>B</title><main>\n<p>Text</p>\n</main>";
    let pico = world.recorded("t", &pages);
    let known = |page: &str, alola: &str| {
        let text = format!(
            "[{{\"id\": \"k\", \"theme\": \"*\", \"page\": {page:?}, \"pico\": [\"\\\"B\\\"\"], \
             \"alola\": [{alola:?}], \"reason\": \"We say so\"}}]"
        );
        parse_known(&text).unwrap()
    };
    let report = world
        .corpus(known("/a", "\"A\""))
        .run(&themes, &pico)
        .unwrap();
    let json = report.json();
    assert_eq!(json["themes"][0]["status"], "known_diff");
    assert_eq!(json["core"]["pass"], 0);
    assert_eq!(json["core"]["known"], 1);
    assert_eq!(json["core"]["total"], 1);
    assert_eq!(json["known"][0]["id"], "k");
    assert_eq!(json["known"][0]["seen"], 1);
    assert!(report.table().contains("We say so"), "{}", report.table());

    // Another page, or another text, is not what was agreed to.
    for (page, alola) in [("/", "\"A\""), ("/a", "\"C\"")] {
        let report = world
            .corpus(known(page, alola))
            .run(&themes, &pico)
            .unwrap();
        assert_eq!(report.themes[0].status, Status::Diff);
        assert_eq!(report.json()["known"][0]["seen"], 0);
        assert!(report.table().contains("not seen"), "{}", report.table());
    }
}

#[test]
fn a_known_difference_needs_a_reason() {
    for text in [
        r#"[{"id": "k", "theme": "*", "page": "/", "pico": [], "alola": ["x"]}]"#,
        r#"[{"id": "k", "theme": "*", "page": "/", "pico": [], "alola": ["x"], "reason": " "}]"#,
        r#"[{"id": "k", "theme": "*", "page": "/", "pico": [], "alola": [], "reason": "x"}]"#,
        r#"[{"id": "k", "theme": "*", "page": "/", "pico": [], "alola": ["x"], "reason": "x", "pages": 1}]"#,
    ] {
        assert!(parse_known(text).is_err(), "{text}");
    }
}

#[test]
fn a_theme_that_alola_refuses() {
    let world = World::new();
    let theme = world.theme("t", "{{ a");
    let pico = world.recorded("t", &good());
    let report = world.corpus(Vec::new()).run(&[theme], &pico).unwrap();
    let theme = &report.json()["themes"][0];
    assert_eq!(theme["status"], "translate_error");
    let detail = theme["detail"].as_str().unwrap();
    assert!(detail.contains("index.twig:1"), "{detail}");
}

#[test]
fn a_page_that_only_alola_cannot_make() {
    let world = World::new();
    let theme = world.theme("t", "{% if meta.title %}{{ [1] }}{% endif %}{{ content }}");
    let mut pages = good();
    (pages[0].2, pages[2].2) = ("<h1>Home</h1>", "<p>Gone</p>");
    let pico = world.recorded("t", &pages);
    let report = world.corpus(Vec::new()).run(&[theme], &pico).unwrap();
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
    let report = world.corpus(Vec::new()).run(&[theme], &pico).unwrap();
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
    let report = world.corpus(Vec::new()).run(&[theme], &pico).unwrap();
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
    let report = world.corpus(Vec::new()).run(&[theme], &pico).unwrap();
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
    let error = world.corpus(Vec::new()).run(&[theme], &pico).unwrap_err();
    assert!(format!("{error:#}").contains("/a"), "{error:#}");
}

#[test]
fn without_pico_there_is_no_score() {
    let world = World::new();
    let good = world.theme("t", TEMPLATE);
    let bad = world.theme("bad", "{{ [1] }}");
    let corpus = world.corpus(Vec::new());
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
    let mut corpus = world.corpus(Vec::new());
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
        reply("200 OK\r\nX-Corpus: about", r#"{"pico": "2.1.4"}"#),
        reply("404 Not Found\r\nX-Corpus: page", "<p>é"),
        reply(
            "302 Found\r\nX-Corpus: page\r\nLocation: http://example.com/",
            "",
        ),
    ]);
    let pico = HttpPico::new(addr).unwrap();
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
    let error = HttpPico::new(addr).unwrap().page("t", "/").unwrap_err();
    assert!(format!("{error:#}").contains("502"), "{error:#}");
    thread.join().unwrap();
}

#[test]
fn another_version_of_pico_is_an_error() {
    let (addr, thread) = server(vec![reply(
        "200 OK\r\nX-Corpus: about",
        r#"{"pico": "2.1.3"}"#,
    )]);
    let error = HttpPico::new(addr).unwrap().about().unwrap_err();
    assert!(format!("{error:#}").contains("2.1.3"), "{error:#}");
    thread.join().unwrap();
}

#[test]
fn only_talks_to_this_machine() {
    assert!(HttpPico::new("192.0.2.1:80".parse().unwrap()).is_err());
}

#[test]
fn records_answers_to_use_again() {
    let world = World::new();
    let theme = world.theme("t", TEMPLATE);
    let pico = world.recorded("t", &good());
    let dir: PathBuf = world.root.path().join("again");
    let recorder = Recorder::new(&pico, &dir);
    let corpus = world.corpus(Vec::new());
    let first = corpus.run(std::slice::from_ref(&theme), &recorder).unwrap();
    recorder.save().unwrap();
    let second = corpus.run(&[theme], &RecordedPico { dir }).unwrap();
    assert_eq!(first.json(), second.json());
}
