//! Who gets an answer, over real connections.

mod support;

use std::fs;
use std::io::{Read, Write};
use std::net::TcpStream;

use alola_admin::api::Servers;
use alola_admin::state::State;
use serde_json::{Value, json};
use support::{THEME, all_in, text_of, write};
use tempfile::TempDir;

struct Admin {
    folder: TempDir,
    app: String,
    preview: String,
    secret: String,
    preview_secret: String,
    site: String,
    _runtime: tokio::runtime::Runtime,
}

struct Answer {
    status: u16,
    head: String,
    body: Vec<u8>,
}

impl Answer {
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap()
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    fn header(&self, name: &str) -> Option<String> {
        let mut lines = self
            .head
            .lines()
            .skip(1)
            .filter_map(|line| line.split_once(": "));
        let found = lines.find(|(own, _)| own.eq_ignore_ascii_case(name));
        found.map(|(_, value)| value.to_owned())
    }
}

/// Sends just these headers.
fn send(to: &str, method: &str, path: &str, headers: &[(&str, &str)], body: &[u8]) -> Answer {
    let mut stream = TcpStream::connect(to).unwrap();
    let mut head = format!("{method} {path} HTTP/1.1\r\nConnection: close\r\n");
    for (name, value) in headers {
        head += &format!("{name}: {value}\r\n");
    }
    if !body.is_empty() {
        head += &format!("Content-Length: {}\r\n", body.len());
    }
    head += "\r\n";
    stream.write_all(head.as_bytes()).unwrap();
    // One that is refused early may not take all of it.
    let _ = stream.write_all(body);
    let mut all = Vec::new();
    let _ = stream.read_to_end(&mut all);
    let end = all.windows(4).position(|four| four == b"\r\n\r\n");
    let end = end.unwrap_or_else(|| panic!("no answer to {method} {path}"));
    let head = String::from_utf8_lossy(&all[..end]).into_owned();
    let is_in_parts = head.to_lowercase().contains("transfer-encoding: chunked");
    let body = match is_in_parts {
        true => join(&all[end + 4..]),
        false => all[end + 4..].to_vec(),
    };
    Answer {
        status: head.split(' ').nth(1).unwrap().parse().unwrap(),
        head,
        body,
    }
}

fn join(mut parts: &[u8]) -> Vec<u8> {
    let mut all = Vec::new();
    while let Some(at) = parts.windows(2).position(|two| two == b"\r\n") {
        let size = std::str::from_utf8(&parts[..at]).unwrap();
        let size = usize::from_str_radix(size, 16).unwrap();
        if size == 0 {
            break;
        }
        all.extend(&parts[at + 2..at + 2 + size]);
        parts = &parts[at + 4 + size..];
    }
    all
}

impl Admin {
    fn new(files: &[(&str, &str)]) -> Admin {
        let folder = tempfile::tempdir().unwrap();
        for (name, text) in THEME.iter().chain(files) {
            write(&folder.path().join("site"), name, text);
        }
        let state = State::at(folder.path().join("state")).unwrap();
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let servers = runtime.block_on(Servers::new(state)).unwrap();
        let app = servers.app.clone();
        runtime.spawn(servers.run());
        let mut admin = Admin {
            app: app.guard.host.clone(),
            preview: app.previews.host.clone(),
            secret: app.guard.secret.text().to_owned(),
            preview_secret: app.previews.secret.text().to_owned(),
            site: String::new(),
            folder,
            _runtime: runtime,
        };
        let root = admin.folder.path().join("site");
        let open = admin.ok("POST", "/api/open", json!({ "folder": root }));
        admin.site = text_of(&open["site"]["id"]);
        admin
    }

    /// As the page of the app sends it.
    fn call(&self, method: &str, path: &str, body: &[u8]) -> Answer {
        let origin = format!("http://{}", self.app);
        let headers = [
            ("Host", &*self.app),
            ("Origin", &origin),
            ("X-Alola-Admin", &self.secret),
            ("X-Alola-Site", &self.site),
        ];
        send(&self.app, method, path, &headers, body)
    }

    fn json(&self, method: &str, path: &str, body: Value) -> Answer {
        let body = if body.is_null() {
            String::new()
        } else {
            body.to_string()
        };
        self.call(method, path, body.as_bytes())
    }

    #[track_caller]
    fn ok(&self, method: &str, path: &str, body: Value) -> Value {
        let answer = self.json(method, path, body);
        assert_eq!(answer.status, 200, "{method} {path}: {}", answer.text());
        answer.json()
    }

    fn look(&self, url: &str) -> Answer {
        let path = url
            .strip_prefix(&format!("http://{}", self.preview))
            .unwrap();
        send(&self.preview, "GET", path, &[("Host", &self.preview)], b"")
    }
}

#[test]
fn the_app_has_the_version_of_alola() {
    let version = |text: &str| {
        let line = text.lines().find(|line| line.starts_with("version = "));
        line.unwrap().to_owned()
    };
    assert_eq!(
        version(include_str!("../Cargo.toml")),
        version(include_str!("../../Cargo.toml"))
    );
}

#[test]
fn only_the_page_of_the_app_gets_an_answer() {
    let admin = Admin::new(&[]);
    let own = format!("http://{}", admin.app);
    let preview = format!("http://{}", admin.preview);
    let port = admin.app.rsplit(':').next().unwrap();
    let named = format!("localhost:{port}");
    let rebound = format!("evil.example:{port}");
    let (host, secret) = (("Host", &*admin.app), ("X-Alola-Admin", &*admin.secret));
    let last = if admin.secret.ends_with('0') {
        "1"
    } else {
        "0"
    };
    let wrong = format!("{}{last}", &admin.secret[..63]);
    let refused: &[(&str, &[(&str, &str)])] = &[
        ("no secret", &[host]),
        ("a wrong secret", &[host, ("X-Alola-Admin", &wrong)]),
        (
            "the secret of the preview",
            &[host, ("X-Alola-Admin", &admin.preview_secret)],
        ),
        ("two secrets", &[host, secret, secret]),
        ("a name that leads here", &[("Host", &rebound), secret]),
        ("a name of this computer", &[("Host", &named), secret]),
        ("no port", &[("Host", "127.0.0.1"), secret]),
        (
            "the host of the preview",
            &[("Host", &admin.preview), secret],
        ),
        ("two hosts", &[host, ("Host", &rebound), secret]),
        (
            "another site",
            &[host, secret, ("Origin", "https://evil.example")],
        ),
        ("the preview", &[host, secret, ("Origin", &preview)]),
        (
            "a page without an origin",
            &[host, secret, ("Origin", "null")],
        ),
        (
            "two origins",
            &[host, secret, ("Origin", &own), ("Origin", &preview)],
        ),
        (
            "https",
            &[host, secret, ("Origin", &own.replace("http", "https"))],
        ),
    ];
    let before = all_in(admin.folder.path());
    for (what, headers) in refused {
        for (method, path) in [("GET", "/api/start"), ("PUT", "/api/page"), ("GET", "/api")] {
            let body = json!({"file": "index.md", "text": "x", "seen": null}).to_string();
            let body = if method == "PUT" { body } else { String::new() };
            let answer = send(&admin.app, method, path, headers, body.as_bytes());
            assert_eq!(answer.status, 403, "{what}: {method} {path}");
            assert!(!answer.text().contains(&admin.secret), "{what}");
            assert!(
                !answer.head.to_lowercase().contains("access-control"),
                "{what}"
            );
        }
    }
    assert_eq!(all_in(admin.folder.path()), before);
    // Without a name of any kind, HTTP itself says no.
    let none = send(&admin.app, "GET", "/api/start", &[secret], b"");
    assert!([400, 403].contains(&none.status));
    // The question that a browser asks before a call from another site.
    let ask = [
        host,
        ("Origin", "https://evil.example"),
        ("Access-Control-Request-Method", "PUT"),
    ];
    let answer = send(&admin.app, "OPTIONS", "/api/page", &ask, b"");
    assert_eq!(answer.status, 403);
    assert!(!answer.head.to_lowercase().contains("access-control"));
    // And this is how it works.
    for headers in [&[host, secret][..], &[host, secret, ("Origin", &own)]] {
        let answer = send(&admin.app, "GET", "/api/start", headers, b"");
        assert_eq!(
            (answer.status, &answer.json()["name"]),
            (200, &json!("Alola Admin"))
        );
    }
}

#[test]
fn the_page_holds_nothing_private_and_runs_only_its_own_scripts() {
    let admin = Admin::new(&[]);
    let ui = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("ui");
    let mut paths: Vec<String> = vec!["/".into(), "/nope".into(), "/api/start".into()];
    for (name, bytes) in all_in(&ui) {
        let kind = match name.rsplit_once('.').unwrap().1 {
            "html" => continue,
            "css" => "text/css; charset=utf-8",
            _ => "text/javascript; charset=utf-8",
        };
        let path = format!("/{name}");
        let answer = send(&admin.app, "GET", &path, &[("Host", &admin.app)], b"");
        assert_eq!((answer.status, &answer.body), (200, &bytes), "{name}");
        assert_eq!(answer.header("Content-Type").unwrap(), kind);
        paths.push(path);
    }
    assert!(paths.len() > 10);
    for path in &paths {
        let answer = send(&admin.app, "GET", path, &[("Host", &admin.app)], b"");
        let policy = answer.header("Content-Security-Policy").unwrap();
        for part in [
            "default-src 'none'",
            "script-src 'self';",
            "form-action 'none'",
            "frame-ancestors 'none'",
            &format!("frame-src http://{};", admin.preview),
        ] {
            assert!(policy.contains(part), "{path}: {policy}");
        }
        assert!(!policy.contains("unsafe"));
        assert_eq!(answer.header("Cache-Control").unwrap(), "no-store");
        assert_eq!(answer.header("X-Content-Type-Options").unwrap(), "nosniff");
        assert_eq!(answer.header("Referrer-Policy").unwrap(), "no-referrer");
        for secret in [&admin.secret, &admin.preview_secret, &admin.site] {
            assert!(!answer.text().contains(secret.as_str()), "{path}");
        }
    }
    let page = send(&admin.app, "GET", "/", &[("Host", "evil.example")], b"");
    assert_eq!(page.status, 403);
}

#[test]
fn what_is_too_large_is_refused() {
    let admin = Admin::new(&[]);
    let text = "x".repeat(25 * 1024 * 1024);
    let page = json!({"file": "index.md", "text": text, "seen": null});
    let answer = admin.json("PUT", "/api/page", page);
    assert_eq!(answer.status, 413);
    // Also if nobody says how much it is.
    let head = format!(
        "PUT /api/page HTTP/1.1\r\nHost: {}\r\nX-Alola-Admin: {}\r\nConnection: close\r\n\
         Transfer-Encoding: chunked\r\n\r\n1a00000\r\n",
        admin.app, admin.secret
    );
    let mut stream = TcpStream::connect(&admin.app).unwrap();
    stream.write_all(head.as_bytes()).unwrap();
    let _ = stream.write_all(&vec![b'x'; 0x1a00000]);
    let mut start = [0; 12];
    stream.read_exact(&mut start).unwrap();
    assert_eq!(&start, b"HTTP/1.1 413");
    // A picture may be larger, but not that large.
    let head = format!(
        "POST /api/pictures?name=x HTTP/1.1\r\nHost: {}\r\nX-Alola-Admin: {}\r\n\
         Content-Length: 52428801\r\n\r\n",
        admin.app, admin.secret
    );
    let mut stream = TcpStream::connect(&admin.app).unwrap();
    stream.write_all(head.as_bytes()).unwrap();
    stream.read_exact(&mut start).unwrap();
    assert_eq!(&start, b"HTTP/1.1 413");
}

#[test]
fn half_a_picture_does_not_go_in() {
    let admin = Admin::new(&[]);
    let before = all_in(&admin.folder.path().join("site"));
    let half = &picture()[..200];
    let head = format!(
        "POST /api/pictures?name=x.jpg HTTP/1.1\r\nHost: {}\r\nX-Alola-Admin: {}\r\nX-Alola-Site: {}\r\nContent-Length: {}\r\n\r\n",
        admin.app,
        admin.secret,
        admin.site,
        picture().len()
    );
    let mut stream = TcpStream::connect(&admin.app).unwrap();
    stream.write_all(head.as_bytes()).unwrap();
    stream.write_all(half).unwrap();
    stream.shutdown(std::net::Shutdown::Write).unwrap();
    let mut answer = Vec::new();
    let _ = stream.read_to_end(&mut answer);
    assert!(!answer.starts_with(b"HTTP/1.1 200"));
    assert_eq!(all_in(&admin.folder.path().join("site")), before);
}

/// If the app closed while the browser still sends, the browser would lose the answer, and
/// the page would say that the app has ended.
#[test]
fn a_refusal_for_size_is_heard_after_all_is_sent() {
    let admin = Admin::new(&[]);
    let much = vec![b'x'; 80 * 1024 * 1024];
    for (method, path) in [("PUT", "/api/page"), ("POST", "/api/pictures?name=x.jpg")] {
        for is_said in [true, false] {
            let how = match is_said {
                true => format!("Content-Length: {}\r\n\r\n", much.len()),
                false => format!("Transfer-Encoding: chunked\r\n\r\n{:x}\r\n", much.len()),
            };
            let head = format!(
                "{method} {path} HTTP/1.1\r\nHost: {}\r\nX-Alola-Admin: {}\r\nConnection: close\r\n{how}",
                admin.app, admin.secret
            );
            let mut stream = TcpStream::connect(&admin.app).unwrap();
            stream.write_all(head.as_bytes()).unwrap();
            let sent = stream.write_all(&much);
            sent.unwrap_or_else(|e| panic!("{method} {path} {is_said}: {e}"));
            if !is_said {
                stream.write_all(b"\r\n0\r\n\r\n").unwrap();
            }
            let mut answer = String::new();
            stream.read_to_string(&mut answer).unwrap();
            assert!(answer.starts_with("HTTP/1.1 413 "), "{answer}");
            assert!(answer.contains("This is larger than"), "{answer}");
        }
    }
}

#[test]
fn a_page_from_the_first_word_to_the_bin() {
    let admin = Admin::new(&[]);
    let made = admin.ok(
        "POST",
        "/api/page/new",
        json!({"folder": "", "title": "My first", "template": "page"}),
    );
    let file = text_of(&made["file"]);
    let page = admin.ok("GET", &format!("/api/page?file={file}"), Value::Null);
    assert_eq!(page["fields"]["title"], "My first");
    let text = text_of(&page["text"]) + "Words";
    let safety = json!({"file": file, "text": "Wor", "seen": page["seen"]});
    admin.ok("PUT", "/api/safety", safety);
    let save = json!({"file": file, "text": text, "seen": page["seen"]});
    let saved = admin.ok("PUT", "/api/page", save.clone());
    let again = admin.json("PUT", "/api/page", save);
    assert_eq!((again.status, &again.json()["text"]), (409, &json!(text)));
    let state = json!({"file": file, "seen": saved["seen"], "to": "ready"});
    let ready = admin.ok("POST", "/api/page/state", state);
    let found = admin.ok("GET", "/api/find?words=word", Value::Null);
    assert_eq!(found["found"][0]["file"], "my-first.md");
    let other = json!({"file": "my-first.md", "text": "not chosen"});
    let kept = admin.ok("POST", "/api/bin/keep", other);
    admin.ok("POST", "/api/bin/back", json!({"id": kept["id"]}));
    let root = admin.folder.path().join("site/content");
    assert_eq!(
        fs::read_to_string(root.join("my-first-2.md")).unwrap(),
        "not chosen"
    );
    fs::remove_file(root.join("my-first-2.md")).unwrap();
    assert_eq!(ready["file"], "my-first.md");
    let name = json!({"file": "my-first.md", "seen": ready["seen"], "name": "Second"});
    let renamed = admin.ok("POST", "/api/page/rename", name);
    assert_eq!(renamed["address"], "/second");
    let thrown = json!({"file": "second.md", "seen": renamed["seen"]});
    let thrown = admin.ok("POST", "/api/page/bin", thrown);
    assert_eq!(
        admin.ok("GET", "/api/bin", Value::Null)["files"][0]["file"],
        "second.md"
    );
    admin.ok("POST", "/api/bin/back", json!({"id": thrown["id"]}));
    let all = admin.ok("GET", "/api/pages", Value::Null);
    let files: Vec<String> = all["pages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| text_of(&p["file"]))
        .collect();
    assert_eq!(files, ["index.md", "second.md"]);
    let fields = json!({"text": "Body", "set": {"Title": "T"}});
    assert_eq!(
        admin.ok("POST", "/api/page/fields", fields)["fields"]["title"],
        "T"
    );
    // Paths of the address are decoded once, and then they are names.
    for file in ["..%2fconfig%2fconfig.yml", "%252e%252e/x.md", "..%5cx.md"] {
        let answer = admin.call("GET", &format!("/api/page?file={file}"), b"");
        assert!([404, 422].contains(&answer.status), "{file}");
    }
}

#[test]
fn all_other_calls_answer() {
    let admin = Admin::new(&[("assets/x.txt", "x")]);
    for path in [
        "/api/start",
        "/api/folders",
        "/api/themes",
        "/api/theme/offers?name=default",
        "/api/theme/headers",
        "/api/settings",
        "/api/pictures",
        "/api/check",
        "/api/publish",
        "/api/publish/progress",
    ] {
        admin.ok("GET", path, Value::Null);
    }
    let folder = admin.folder.path().to_str().unwrap();
    let inside = admin.ok("GET", &format!("/api/folders?in={folder}"), Value::Null);
    let site = &inside["folders"][0];
    assert_eq!(
        (&site["name"], &site["site"]),
        (&json!("site"), &json!(true))
    );
    assert_eq!(inside["site"], Value::Null);
    let site = text_of(&site["folder"]);
    let itself = admin.ok("GET", &format!("/api/folders?in={site}"), Value::Null);
    assert_eq!(
        (&itself["site"]["pages"], &itself["site"]["posts"]),
        (&json!(1), &json!(0))
    );
    // The colours of the app outlast it.
    admin.ok("PUT", "/api/app", json!({"mode": "dark"}));
    let start = admin.ok("GET", "/api/start", Value::Null);
    assert_eq!(start["mode"], "dark");
    assert!(start["takes_heic"].is_boolean() && start["home"].is_string());
    assert_eq!(start["open"]["id"], admin.site);
    assert_eq!(start["recent"][0]["folder"], start["open"]["folder"]);
    let themes = admin.ok("GET", "/api/themes", Value::Null)["themes"].clone();
    let themes = themes.as_array().unwrap();
    let moonlight = themes
        .iter()
        .find(|theme| theme["name"] == "moonlight")
        .unwrap();
    assert_eq!(
        (&moonlight["pico"], &moonlight["here"]),
        (&json!(false), &json!(false))
    );
    let picture = admin.call("GET", moonlight["picture"].as_str().unwrap(), b"");
    assert_eq!(picture.header("Content-Type").unwrap(), "image/jpeg");
    assert!(picture.body.starts_with(b"\xff\xd8"));
    for (method, path, body, status) in [
        ("GET", "/api/nope", "", 404),
        ("DELETE", "/api/page?file=index.md", "", 404),
        ("PUT", "/api/page", "{", 400),
        ("PUT", "/api/page", "[]", 400),
        ("GET", "/api/page", "", 400),
        ("GET", "/api/folders?in=relative", "", 422),
        ("GET", "/api/theme/offers?name=../../x", "", 404),
        ("POST", "/api/theme", r#"{"name": "../x"}"#, 422),
        ("GET", "/api/theme/picture?name=../x", "", 404),
        ("PUT", "/api/app", r#"{"mode": "pink"}"#, 400),
        ("GET", "/api/pictures/file?name=x.txt", "", 404),
        ("GET", "/api/publish/before?file=index.md", "", 404),
        (
            "POST",
            "/api/bin/keep",
            r#"{"file": "../x.md", "text": "x"}"#,
            422,
        ),
        (
            "POST",
            "/api/reveal",
            r#"{"what": "page", "file": "../x.md"}"#,
            422,
        ),
        ("POST", "/api/reveal", r#"{"what": "/etc"}"#, 400),
    ] {
        let answer = admin.call(method, path, body.as_bytes());
        assert_eq!(answer.status, status, "{method} {path}: {}", answer.text());
        assert!(answer.json()["error"].is_string());
    }
    // A site has to be open.
    let headers = [("Host", &*admin.app), ("X-Alola-Admin", &admin.secret)];
    assert_eq!(
        send(&admin.app, "GET", "/api/pages", &headers, b"").status,
        410
    );
}

#[test]
fn a_new_blog() {
    let mut admin = Admin::new(&[]);
    let place = admin.folder.path().join("new");
    let made = admin.ok(
        "POST",
        "/api/new",
        json!({"folder": place, "title": "Mine: \"new\""}),
    )["site"]
        .clone();
    assert_eq!(
        (&made["title"], &made["problem"]),
        (&json!("Mine: \"new\""), &Value::Null)
    );
    admin.site = text_of(&made["id"]);
    let pages = admin.ok("GET", "/api/pages", Value::Null);
    assert!(pages["pages"].as_array().unwrap().len() > 1);
    // Never into a folder that has something.
    let taken = admin.json("POST", "/api/new", json!({"folder": place, "title": "x"}));
    assert_eq!(taken.status, 422);
}

#[test]
fn a_preview_shows_what_is_not_saved_and_writes_nothing() {
    let admin = Admin::new(&[
        ("content/_draft.md", "---\nTitle: Old\n---\nOld"),
        ("content/_other.md", "---\nTitle: Secret\n---\n"),
        ("themes/default/style.css", "a{}"),
        (
            "themes/default/index.twig",
            "{{ meta.title }}|{{ content }}|{{ theme_url }}/style.css|{{ site_title }}|{% for p in pages if not p.hidden %}[{{ p.title }}]{% endfor %}",
        ),
        ("themes/second/index.twig", "second"),
        ("themes/second/pico-theme.yml", "api_version: 3"),
        ("config/config.yml", "site_title: Now\n"),
    ]);
    let root = admin.folder.path().join("site");
    let before = all_in(&root);
    let text = "---\nTitle: New\n---\nNot *saved*";
    let wanted = json!({"file": "_draft.md", "text": text});
    let shown = admin.ok("PUT", "/api/preview", wanted);
    assert_eq!(
        (&shown["address"], &shown["problem"]),
        (&json!("/draft"), &Value::Null)
    );
    let url = text_of(&shown["url"]);
    let page = admin.look(&url);
    assert_eq!(page.status, 200, "{}", page.text());
    let text = page.text();
    assert!(text.starts_with("New|<p>Not <em>saved</em></p>"), "{text}");
    assert!(text.contains("|Now|") && !text.contains("Secret"), "{text}");
    // Its files are below the same address.
    let style = text.split('|').nth(2).unwrap();
    assert_eq!(admin.look(style).text(), "a{}", "{style}");
    for (name, part) in [
        ("Cache-Control", "no-store"),
        ("Referrer-Policy", "same-origin"),
        (
            "Content-Security-Policy",
            &*format!(
                "object-src 'none'; base-uri 'self' http://{}; frame-ancestors http://{}",
                admin.preview, admin.app
            ),
        ),
    ] {
        assert_eq!(page.header(name).unwrap(), part);
    }
    // Neither the page nor a file has the secret of the app.
    assert!(!text.contains(&admin.secret) && !page.head.contains(&admin.secret));

    let settings = json!({"file": "index.md", "settings": {"title": "Later"}});
    let shown = admin.ok("PUT", "/api/preview", settings);
    assert!(
        admin
            .look(&text_of(&shown["url"]))
            .text()
            .contains("|Later|")
    );
    let theme = json!({"file": "index.md", "theme": "second"});
    let shown = admin.ok("PUT", "/api/preview", theme);
    let page = admin.look(&text_of(&shown["url"]));
    // A script of the app is after the page, and has nothing but the app's address.
    let text = page.text();
    let script = text.strip_prefix("second").unwrap();
    assert!(
        script.starts_with("<script>") && script.contains(&format!("\"http://{}\"", admin.app))
    );
    for secret in [&admin.secret, &admin.preview_secret, &admin.site] {
        assert!(!script.contains(secret.as_str()));
    }
    let length = page.header("Content-Length").unwrap();
    assert_eq!(length, page.body.len().to_string());
    let other = json!({"file": "index.md", "theme": "../x"});
    assert_eq!(admin.json("PUT", "/api/preview", other).status, 404);
    assert_eq!(all_in(&root), before);
}

/// The app's own script needs a place in the rules of the site, and nothing else gets one.
#[test]
fn a_preview_has_the_strict_rules_of_the_site() {
    let admin = Admin::new(&[("config/config.yml", "base_url: https://example.com/\n")]);
    let security = json!({"strict": true, "frames": ["video.example"]});
    let wanted = json!({"file": "index.md", "settings": {"security": security}});
    let shown = admin.ok("PUT", "/api/preview", wanted);
    let page = admin.look(&text_of(&shown["url"]));
    let policy = page.header("Content-Security-Policy").unwrap();
    let rules: Vec<&str> = policy.split("; ").collect();
    let own = format!("'self' https://example.com http://{}", admin.preview);
    let rule = |name: &str| *rules.iter().find(|rule| rule.starts_with(name)).unwrap();
    assert!(
        rule("script-src ").starts_with(&format!("script-src {own} 'sha256-")),
        "{policy}"
    );
    assert_eq!(rule("script-src ").matches("'sha256-").count(), 1);
    assert_eq!(rule("style-src "), format!("style-src {own}"));
    assert_eq!(rule("frame-src "), format!("frame-src {own} video.example"));
    assert_eq!(rule("object-src "), "object-src 'none'");
    assert_eq!(
        rule("frame-ancestors "),
        format!("frame-ancestors http://{}", admin.app)
    );
    assert!(!policy.contains("script-src-attr") && !policy.contains("'unsafe-hashes'"));
    assert_eq!(policy.matches("frame-ancestors").count(), 1);
    assert!(!page.text().contains("http-equiv"), "{}", page.text());
}

#[test]
fn the_app_says_what_the_strict_setting_would_stop() {
    let text = "---\nTitle: Film\n---\n\n<iframe src=\"https://www.video.example/1\"></iframe>\n";
    let admin = Admin::new(&[("content/film.md", text), ("config/config.yml", "")]);
    let root = admin.folder.path().join("site");
    let before = all_in(&root);
    let found = admin.ok("POST", "/api/security", json!({}));
    let wanted = json!([{
        "file": "content/film.md",
        "line": 5,
        "kind": "frames",
        "what": "the frame from www.video.example",
        "hint": "allow it with `frames: www.video.example`, or link to it instead",
        "allow": {"frames": "www.video.example"},
        "pages": ["/film"],
    }]);
    assert_eq!(found, json!({"pages": 2, "blocked": wanted}));
    let set = json!({"security": {"frames": ["www.video.example"]}});
    let found = admin.ok("POST", "/api/security", json!({ "set": set }));
    assert_eq!(found["blocked"], json!([]));
    assert_eq!(all_in(&root), before);
}

/// It is refused as long as a site is on its way out, unless that can be stopped.
#[test]
fn the_end_waits_for_a_site_on_its_way() {
    let pages: Vec<(String, String)> = (0..400)
        .map(|at| {
            (
                format!("content/p{at}.md"),
                format!("---\nTitle: {at}\n---\n{at}"),
            )
        })
        .collect();
    let pages: Vec<(&str, &str)> = pages
        .iter()
        .map(|(name, text)| (&**name, &**text))
        .collect();
    let admin = Admin::new(&pages);
    let out = admin.folder.path().join("out");
    fs::create_dir(&out).unwrap();
    let way = json!({"way": "folder", "folder": out});
    admin.ok("PUT", "/api/publish", way);
    let plan = admin.ok("POST", "/api/publish/plan", json!({}));
    let wanted = json!({"id": plan["id"], "hand": "stop"});
    admin.ok("POST", "/api/publish/go", wanted);
    let state = || admin.ok("GET", "/api/publish/progress", Value::Null)["state"].clone();
    let answer = admin.json("POST", "/api/quit", json!({}));
    assert_eq!(answer.status, 409, "{}", answer.text());
    assert_eq!(answer.json()["code"], "publishing");
    // Nothing else is refused by that.
    assert!(["running", "done"].contains(&state().as_str().unwrap()));
    let answer = admin.json("POST", "/api/quit", json!({"stop": true}));
    match answer.status {
        200 => {
            assert!(fs::read_dir(&out).unwrap().next().is_none());
            assert_eq!(admin.json("GET", "/api/start", Value::Null).status, 503);
        }
        status => {
            assert_eq!((status, &answer.json()["code"]), (409, &json!("too_late")));
        }
    }
}

#[test]
fn a_preview_is_only_for_the_app() {
    let admin = Admin::new(&[("config/config.yml", "site_title: Private\n")]);
    let shown = admin.ok("PUT", "/api/preview", json!({"file": "index.md"}));
    let url = text_of(&shown["url"]);
    let path = url
        .strip_prefix(&format!("http://{}", admin.preview))
        .unwrap();
    let host = ("Host", &*admin.preview);
    let site = &*admin.site;
    let port = admin.preview.rsplit(':').next().unwrap();
    let rebound = format!("evil.example:{port}");
    for (method, path, headers, status) in [
        ("GET", "/", &[host][..], 403),
        ("GET", &*format!("/{}/", admin.secret), &[host], 403),
        ("GET", &format!("/{}/{site}/", admin.secret), &[host], 403),
        ("GET", &format!("/{}/", admin.preview_secret), &[host], 403),
        (
            "GET",
            &format!("/{}/other/", admin.preview_secret),
            &[host],
            403,
        ),
        ("GET", path, &[("Host", &rebound)], 403),
        ("GET", path, &[("Host", &admin.app)], 403),
        ("GET", path, &[host, ("Service-Worker", "script")], 403),
        ("POST", path, &[host], 405),
        ("PUT", path, &[host], 405),
        ("GET", path, &[host], 200),
    ] {
        let answer = send(&admin.preview, method, path, headers, b"");
        assert_eq!(answer.status, status, "{method} {path} {headers:?}");
        assert!(!answer.head.to_lowercase().contains("access-control"));
    }
    for out in [
        "../../config/config.yml",
        "%2e%2e/config/config.yml",
        "config/config.yml",
        "content/index.md",
    ] {
        let answer = send(&admin.preview, "GET", &format!("{path}{out}"), &[host], b"");
        assert!(!answer.text().contains("site_title"), "{out}");
    }
}

/// A JPEG with a comment in it.
fn picture() -> Vec<u8> {
    let mut bytes = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgb8(40, 30)
        .write_to(&mut bytes, image::ImageFormat::Jpeg)
        .unwrap();
    let mut bytes = bytes.into_inner();
    let comment = b"\xff\xfe\x00\x0bmy house!";
    bytes.splice(2..2, comment.iter().copied());
    bytes
}

#[test]
fn pictures_go_in_clean() {
    let admin = Admin::new(&[]);
    let root = admin.folder.path().join("site");
    let answer = admin.call(
        "POST",
        "/api/pictures?name=My%20house.JPG&keep_size=true",
        &picture(),
    );
    assert_eq!(answer.status, 200, "{}", answer.text());
    let done = answer.json();
    assert_eq!(done["name"], "my-house.jpg");
    assert_eq!(done["removed"], json!(["comment"]));
    let before = json!({"width": 40, "height": 30, "bytes": picture().len()});
    assert_eq!(
        (&done["before"], &done["converted"]),
        (&before, &json!(false))
    );
    let has_it = |bytes: &[u8]| bytes.windows(8).any(|part| part == b"my house");
    assert!(!has_it(
        &fs::read(root.join("assets/my-house.jpg")).unwrap()
    ));

    fs::write(root.join("assets/old.jpg"), picture()).unwrap();
    let found = admin.ok("GET", "/api/pictures", Value::Null)["pictures"].clone();
    let old = |found: &Value| {
        let mut all = found.as_array().unwrap().iter();
        all.find(|picture| picture["name"] == "old.jpg")
            .unwrap()
            .clone()
    };
    assert_eq!(found.as_array().unwrap().len(), 2);
    let one = old(&found);
    assert_eq!(
        [
            &one["width"],
            &one["height"],
            &one["place"],
            &one["details"],
            &one["not_shown"]
        ],
        [
            &json!(40),
            &json!(30),
            &json!(false),
            &json!(true),
            &json!(false)
        ]
    );
    let file = admin.call("GET", "/api/pictures/file?name=old.jpg", b"");
    assert_eq!(file.header("Content-Type").unwrap(), "image/jpeg");
    assert_eq!(file.body, picture());
    fs::write(root.join("x.jpg"), picture()).unwrap();
    for out in ["../x.jpg", "..%5cx.jpg", "%2e%2e/x.jpg", "/x.jpg", ""] {
        let file = admin.call("GET", &format!("/api/pictures/file?name={out}"), b"");
        assert_eq!(file.status, 404, "{out}");
    }
    let files = json!({"files": ["old.jpg", "../x.jpg"]});
    let cleaned = admin.ok("POST", "/api/pictures/clean", files);
    assert_eq!(cleaned["cleaned"], json!(["old.jpg"]));
    assert_eq!(cleaned["failed"][0]["name"], "../x.jpg");
    assert_eq!(fs::read(root.join("x.jpg")).unwrap(), picture());
    assert!(!has_it(&fs::read(root.join("assets/old.jpg")).unwrap()));
    let found = admin.ok("GET", "/api/pictures", Value::Null)["pictures"].clone();
    assert_eq!(old(&found)["details"], false);
    // The original is in the app's own folder.
    let kept = all_in(&admin.folder.path().join("state"));
    let kept: Vec<_> = kept
        .iter()
        .filter(|(name, _)| name.contains("originals"))
        .collect();
    assert_eq!(kept.len(), 1);
    assert_eq!(*kept[0].1, picture());
    // One can take the place of another, which is kept too.
    let before = fs::read(root.join("assets/old.jpg")).unwrap();
    let path = "/api/pictures?name=new.jpg&keep_size=1&instead=";
    let answer = admin.call("POST", &format!("{path}old.jpg"), &picture());
    assert_eq!(answer.json()["name"], "old.jpg");
    let kept = all_in(&admin.folder.path().join("state"));
    assert!(
        kept.iter()
            .any(|(name, bytes)| name.contains("replaced") && *bytes == before)
    );
    for (out, status) in [("../x.jpg", 404), ("none.jpg", 404)] {
        let answer = admin.call("POST", &format!("{path}{out}"), &picture());
        assert_eq!(answer.status, status, "{out}");
    }
    fs::write(root.join("assets/p.png"), "x").unwrap();
    let answer = admin.call("POST", &format!("{path}p.png"), &picture());
    assert_eq!(answer.status, 422);
    // What is no picture is refused.
    let answer = admin.call("POST", "/api/pictures?name=x.jpg", b"<script>");
    assert_eq!(answer.status, 422, "{}", answer.text());
}

#[test]
fn publishing_over_the_calls() {
    let admin = Admin::new(&[]);
    let target = admin.folder.path().join("online");
    fs::create_dir(&target).unwrap();
    let way = json!({"way": "folder", "folder": target});
    admin.ok("PUT", "/api/publish", way);
    admin.ok("POST", "/api/publish/test", Value::Null);
    let plan = admin.ok("POST", "/api/publish/plan", Value::Null);
    admin.ok(
        "POST",
        "/api/publish/go",
        json!({"id": plan["id"], "hand": "stop"}),
    );
    let done = loop {
        let now = admin.ok("GET", "/api/publish/progress", Value::Null);
        if now["state"] != "running" {
            break now;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    };
    assert_eq!(done["state"], "done", "{done}");
    assert!(target.join("index.html").is_file());
    let page = admin.ok("GET", "/api/page?file=index.md", Value::Null);
    assert_eq!(page["state"], "online");
    let before = admin.ok("GET", "/api/publish/before?file=index.md", Value::Null);
    assert_eq!(before["text"], page["text"]);
}

#[test]
fn a_theme_from_a_folder_goes_into_the_site() {
    let admin = Admin::new(&[]);
    let own = admin.folder.path().join("Mine");
    write(&own, "index.twig", "mine {{ content }}");
    write(&own, "css/a.css", "a{}");
    write(&own, ".git/config", "x");
    let root = admin.folder.path().join("site");
    let add =
        |folder: &std::path::Path| admin.json("POST", "/api/theme/add", json!({"folder": folder}));
    let added = add(&own);
    assert_eq!((added.status, &added.json()["name"]), (200, &json!("Mine")));
    let theme: Vec<String> = all_in(&root.join("themes/Mine")).into_keys().collect();
    assert_eq!(theme, ["css/a.css", "index.twig"]);
    // It isn't used by that, and never goes over another one.
    let settings = admin.ok("GET", "/api/settings", Value::Null);
    assert_eq!(settings["theme"], "default");
    assert_eq!(add(&own).status, 409);
    let before = all_in(&root);
    let broken = admin.folder.path().join("broken");
    write(&broken, "index.twig", "{% if %}");
    write(&admin.folder.path().join("none"), "x.txt", "");
    write(admin.folder.path(), "index.twig", "above the site");
    for folder in [
        &broken,
        &admin.folder.path().join("none"),
        admin.folder.path(),
    ] {
        assert_eq!(add(folder).status, 422, "{folder:?}");
    }
    assert_eq!(all_in(&root), before);
    assert_eq!(fs::read_dir(root.join("themes")).unwrap().count(), 2);
}

#[test]
fn faults_have_a_page_and_a_line() {
    let one = "---\nTitle: One\nDate: 2026-01-01\n---\n\n\nText\n\n![Fog](%assets_url%/my%20fog.png)\n\n[x](%base_url%/nowhere)";
    let admin = Admin::new(&[
        ("content/one.md", one),
        ("content/_draft.md", "![Fog](%assets_url%/other.png)"),
    ]);
    let found = admin.ok("GET", "/api/check", Value::Null)["problems"].clone();
    let of = |kind: &str| {
        let all = found.as_array().unwrap().iter();
        all.filter(|one| one["kind"] == kind)
            .cloned()
            .collect::<Vec<_>>()
    };
    let picture = &of("picture");
    assert_eq!(picture.len(), 1, "{found:#}");
    let picture = &picture[0];
    assert_eq!(
        (
            &picture["file"],
            &picture["line"],
            &picture["name"],
            &picture["grave"]
        ),
        (
            &json!("one.md"),
            &json!(2),
            &json!("my fog.png"),
            &json!(true)
        )
    );
    assert_eq!(of("description")[0]["file"], "one.md");
    let link = of("other")
        .into_iter()
        .find(|one| one["text"].to_string().contains("nowhere"));
    let link = link.unwrap();
    assert_eq!(
        (&link["file"], &link["grave"]),
        (&json!("one.md"), &json!(true))
    );
    assert!(link["hint"].is_string());
    assert!(!found.to_string().contains("other.png"));
}

#[test]
fn a_look_at_another_theme_changes_no_site() {
    let admin = Admin::new(&[]);
    // One that was fetched before. The network isn't asked again.
    let kept = admin.folder.path().join("state/themes/moonlight");
    write(&kept, "index.twig", "moon {{ content }}");
    write(&kept, "a.css", "a{}");
    let root = admin.folder.path().join("site");
    let before = all_in(&root);
    let wanted = json!({"file": "index.md", "theme": "moonlight"});
    let shown = admin.ok("PUT", "/api/preview", wanted);
    let page = admin.look(&text_of(&shown["url"]));
    assert!(page.text().starts_with("moon "), "{}", page.text());
    assert_eq!(all_in(&root), before);
}

#[test]
fn many_cookies_keep_nobody_out() {
    let admin = Admin::new(&[]);
    // As a theme can set them, for all ports of this computer.
    let cookies: Vec<String> = (0..180)
        .map(|n| format!("{n}={}", "x".repeat(4090)))
        .collect();
    let cookies = cookies.join("; ");
    let shown = admin.ok("PUT", "/api/preview", json!({"file": "index.md"}));
    let shown = text_of(&shown["url"]);
    let path = shown.split_once(&admin.preview).unwrap().1;
    for (host, path) in [(&admin.app, "/"), (&admin.preview, path)] {
        let headers = [("Host", &**host), ("Cookie", &*cookies)];
        let answer = send(host, "GET", path, &headers, b"");
        assert_eq!(answer.status, 200, "{path}");
        assert_eq!(answer.header("Origin-Agent-Cluster").unwrap(), "?1");
    }
}

#[test]
fn the_page_can_tell_whether_it_is_the_app() {
    let admin = Admin::new(&[]);
    let host = [("Host", &*admin.app)];
    let ask = |n: &str| send(&admin.app, "GET", &format!("/proof?n={n}"), &host, b"").text();
    let secret = alola_admin::guard::Secret::new().unwrap();
    assert_eq!(ask("5").len(), 64);
    assert_ne!(ask("5"), ask("6"));
    assert_ne!(ask("5"), secret.proof(&admin.app, "5"));
    assert!(!ask("5").contains(&admin.secret));
    for headers in [
        [("Host", "evil.example"), ("Accept", "*/*")],
        [("Host", &admin.app), ("Origin", "http://evil.example")],
    ] {
        let answer = send(&admin.app, "GET", "/proof?n=5", &headers, b"");
        assert_eq!(answer.status, 403);
    }
}

#[test]
fn the_browser_gets_a_code_that_works_once() {
    let folder = tempfile::tempdir().unwrap();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let state = State::at(folder.path().join("state")).unwrap();
    let servers = runtime.block_on(Servers::new(state)).unwrap();
    let app = servers.app.clone();
    runtime.spawn(servers.run());
    let (host, secret) = (app.guard.host.clone(), app.guard.secret.text());
    let swap = |code: &str, origin: &str| {
        let headers = [("Host", &*host), ("Origin", origin), ("X-Alola-Code", code)];
        send(&host, "POST", "/code", &headers, b"")
    };
    let own = format!("http://{host}");
    // Without a code there is nothing to get.
    assert_eq!(swap("", &own).status, 403);
    let address = app.address_once().unwrap();
    assert!(!address.contains(secret));
    let code = address.split_once("#once-").unwrap().1;
    assert_eq!(swap("x", &own).status, 403);
    assert_eq!(swap(code, "http://evil.example").status, 403);
    let answer = swap(code, &own);
    assert_eq!((answer.status, &*answer.text()), (200, secret));
    assert_eq!(swap(code, &own).status, 403);
}

#[test]
fn a_page_that_opens_can_be_saved() {
    let most = 4 * 1024 * 1024;
    // Each of these needs six letters in JSON.
    let text = "\u{1}".repeat(most - 1);
    let admin = Admin::new(&[("content/big.md", &text)]);
    let page = admin.ok("GET", "/api/page?file=big.md", Value::Null);
    let new = format!("{}!", text_of(&page["text"]));
    let body = json!({"file": "big.md", "text": new, "seen": page["seen"]});
    admin.ok("PUT", "/api/safety", body.clone());
    let saved = admin.ok("PUT", "/api/page", body);
    let again = admin.ok("GET", "/api/page?file=big.md", Value::Null);
    assert_eq!(text_of(&again["text"]), new);
    // One that couldn't be opened again isn't written.
    let body = json!({"file": "big.md", "text": format!("{new}!"), "seen": saved["seen"]});
    assert_eq!(admin.json("PUT", "/api/page", body.clone()).status, 413);
    assert_eq!(admin.json("PUT", "/api/safety", body).status, 413);
}

/// Nothing here asks the network: the tests run a program that was built from its sources.
#[test]
fn only_the_page_can_ask_for_an_update() {
    let admin = Admin::new(&[]);
    let start = admin.ok("GET", "/api/start", Value::Null);
    assert_eq!(start["update"]["looks"], true);
    assert_eq!(start["update"]["newest"], Value::Null);
    admin.ok("PUT", "/api/app", json!({ "mode": "dark" }));
    admin.ok("PUT", "/api/app", json!({ "looks": false }));
    let start = admin.ok("GET", "/api/start", Value::Null);
    assert_eq!(
        (&start["mode"], &start["update"]["looks"]),
        (&json!("dark"), &json!(false))
    );

    let preview = format!("http://{}", admin.preview);
    for path in ["/api/update", "/api/update/go", "/api/update/look"] {
        for headers in [
            // A theme in the preview, also if it knew the secret of the app.
            vec![
                ("Host", &*admin.app),
                ("Origin", &preview),
                ("X-Alola-Admin", &admin.secret),
            ],
            vec![
                ("Host", &admin.app),
                ("X-Alola-Admin", &admin.preview_secret),
            ],
        ] {
            assert_eq!(send(&admin.app, "POST", path, &headers, b"{}").status, 403);
        }
        let headers = [("Host", &*admin.preview)];
        assert_ne!(
            send(&admin.preview, "POST", path, &headers, b"{}").status,
            200
        );
    }
    let refused = admin.json("POST", "/api/update", json!({}));
    assert_eq!(refused.status, 422);
    assert!(refused.text().contains("can't update itself"));
    // Nothing was got before, so there is nothing to put into its place, and it goes on.
    let refused = admin.json("POST", "/api/update/go", json!({}));
    assert_eq!(refused.status, 409);
    admin.ok("GET", "/api/start", Value::Null);
}
