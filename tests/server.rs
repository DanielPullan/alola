//! What visitors get over HTTP, and what they never get.

mod support;

use std::fs;
use std::path::Path;
use std::sync::Arc;

use alola::server::router;
use alola::site::Site;
use arc_swap::ArcSwap;
use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{HeaderMap, Method, Request, Response, StatusCode};
use support::{folder, write};
use tempfile::TempDir;
use tower::ServiceExt;

struct Got {
    status: StatusCode,
    headers: HeaderMap,
    body: Vec<u8>,
}

impl Got {
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    fn header(&self, name: &str) -> &str {
        let value = self.headers.get(name);
        value.map_or("", |value| value.to_str().unwrap())
    }
}

fn open(root: &Path) -> Router {
    let site = Site::load(root).unwrap_or_else(|e| panic!("{e:#}"));
    router(Arc::new(ArcSwap::from_pointee(site)))
}

fn fixture() -> Router {
    open(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/site_basic"))
}

async fn get(path: &str) -> Response<Body> {
    let request = Request::get(path).header("host", "x").body(Body::empty());
    fixture().oneshot(request.unwrap()).await.unwrap()
}

async fn send(app: &Router, method: Method, url: &str, headers: &[(&str, &str)]) -> Got {
    let mut request = Request::builder().method(method).uri(url);
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let request = request.body(Body::empty()).unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let (parts, body) = response.into_parts();
    Got {
        status: parts.status,
        headers: parts.headers,
        body: to_bytes(body, usize::MAX).await.unwrap().to_vec(),
    }
}

async fn fetch(app: &Router, url: &str) -> Got {
    send(app, Method::GET, url, &[("host", "x")]).await
}

#[tokio::test]
async fn page_ok() {
    assert_eq!(get("/about").await.status(), 200);
}

#[tokio::test]
async fn theme_asset() {
    let r = get("/themes/default/css/style.css").await;
    assert_eq!(r.status(), 200);
    assert_eq!(r.headers()["content-type"], "text/css");
}

#[tokio::test]
async fn assets_dir() {
    assert_eq!(get("/assets/logo.png").await.status(), 200);
}

#[tokio::test]
async fn no_raw_content() {
    assert_eq!(get("/content/about.md").await.status(), 404);
}

#[tokio::test]
async fn no_config_leak() {
    assert_eq!(get("/config/config.yml").await.status(), 404);
}

#[tokio::test]
async fn no_twig_source() {
    assert_eq!(get("/themes/default/index.twig").await.status(), 404);
}

#[tokio::test]
async fn traversal_404() {
    for p in [
        "/themes/../config/config.yml",
        "/assets/%2e%2e/config/config.yml",
    ] {
        assert_eq!(get(p).await.status(), 404, "{p}");
    }
}

#[tokio::test]
async fn a_file_is_sent_whole_with_its_headers() {
    let app = fixture();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/site_basic");
    for (path, kind) in [
        ("themes/default/css/style.css", "text/css"),
        ("themes/default/js/pico.js", "text/javascript"),
        ("themes/default/img/pico.svg", "image/svg+xml"),
        ("themes/default/font/DroidSans-Bold.svg", "image/svg+xml"),
        ("themes/default/font/DroidSans-Bold.woff2", "font/woff2"),
        ("themes/default/LICENSE", "application/octet-stream"),
        ("assets/logo.png", "image/png"),
    ] {
        let file = fs::read(root.join(path)).unwrap();
        // Themes add a query, so that browsers fetch a new version.
        for url in [format!("/{path}"), format!("/{path}?1516549146")] {
            let got = fetch(&app, &url).await;
            assert_eq!(got.status, 200, "{url}");
            assert!(got.body == file, "{url}: {} bytes", got.body.len());
            assert_eq!(got.header("content-length"), file.len().to_string());
            assert_eq!(got.header("content-type"), kind, "{url}");
            assert_eq!(got.header("x-content-type-options"), "nosniff", "{url}");
            assert!(got.header("last-modified").ends_with(" GMT"), "{url}");
        }
    }
}

#[tokio::test]
async fn head_is_get_without_the_body() {
    let app = fixture();
    for url in [
        "/",
        "/about",
        "/none",
        "/assets/logo.png",
        "/assets/none.png",
        "/themes/default/css/style.css",
    ] {
        let get = fetch(&app, url).await;
        let head = send(&app, Method::HEAD, url, &[("host", "x")]).await;
        assert_eq!(head.status, get.status, "{url}");
        assert_eq!(head.headers, get.headers, "{url}");
        assert!(head.body.is_empty(), "{url}");
        let length = get.body.len().to_string();
        assert_eq!(get.header("content-length"), length, "{url}");
    }
}

#[tokio::test]
async fn only_get_and_head() {
    let app = fixture();
    for method in ["POST", "PUT", "DELETE", "OPTIONS", "PATCH", "TRACE", "ODD"] {
        for url in ["/", "/none", "/assets/logo.png"] {
            let method = Method::from_bytes(method.as_bytes()).unwrap();
            let got = send(&app, method.clone(), url, &[]).await;
            assert_eq!(got.status, 405, "{method} {url}");
            assert_eq!(got.header("allow"), "GET, HEAD", "{method} {url}");
        }
    }
}

#[tokio::test]
async fn a_file_which_has_not_changed_is_a_304() {
    let app = fixture();
    let url = "/assets/logo.png";
    let date = fetch(&app, url).await.header("last-modified").to_owned();
    for (headers, status) in [
        (vec![("if-modified-since", &*date)], 304),
        (
            vec![("if-modified-since", "Fri, 01 Jan 2100 00:00:00 GMT")],
            304,
        ),
        (
            vec![("if-modified-since", "Sat, 01 Jan 2000 00:00:00 GMT")],
            200,
        ),
        (vec![("if-modified-since", "yesterday")], 200),
        // From another server. It decides, and nothing here can match it.
        (
            vec![("if-modified-since", &*date), ("if-none-match", "\"a\"")],
            200,
        ),
    ] {
        let got = send(&app, Method::GET, url, &headers).await;
        assert_eq!(got.status, status, "{headers:?}");
        assert_eq!(got.header("last-modified"), date);
        assert_eq!(got.body.is_empty(), status == 304, "{headers:?}");
    }
    let headers = [("if-modified-since", &*date)];
    let page = send(&app, Method::GET, "/about", &headers).await;
    assert_eq!(page.status, 200);
}

/// A site under a path, with a proxy which may have removed that path.
#[tokio::test]
async fn the_path_of_the_base_url_is_taken_off() {
    let root = folder(&[
        ("config/config.yml", "base_url: https://e.com/pi%20co/a"),
        ("themes/default/a.css", "css"),
        ("assets/a.txt", "asset"),
        ("content/index.md", "HOME"),
        ("content/about.md", "ABOUT"),
        ("content/404.md", "NONE"),
    ]);
    let app = open(root.path());
    for (url, wanted) in [
        ("/pi%20co/a", "<p>HOME</p>"),
        ("/pi%20co/a/", "<p>HOME</p>"),
        ("/pi%20co/a/?about", "<p>ABOUT</p>"),
        ("/pi%20co/a/about", "<p>ABOUT</p>"),
        ("/pi%20c%6f/a/about", "<p>ABOUT</p>"),
        ("/pi%20co/a/themes/default/a.css", "css"),
        ("/pi%20co/a/assets/a.txt", "asset"),
        ("/", "<p>HOME</p>"),
        ("/about", "<p>ABOUT</p>"),
        ("/assets/a.txt", "asset"),
        ("/pi%20co/abc/about", "<p>NONE</p>"),
        ("/pi%20co/aabout", "<p>NONE</p>"),
        ("/pi%20co/about", "<p>NONE</p>"),
        ("/pi%20co/a/pi%20co/a/about", "<p>NONE</p>"),
        ("/pi%20co/a/../a/about", "<p>NONE</p>"),
        ("/pi%20co/a/assets/none", "<p>NONE</p>"),
    ] {
        assert_eq!(fetch(&app, url).await.text(), wanted, "{url}");
    }
}

/// Files are under the URLs which the site puts into its pages.
#[tokio::test]
async fn files_follow_the_url_settings() {
    let theme = "{{ theme_url }} {{ assets_url }}";
    for (config, pages, theme_file, asset) in [
        (
            "",
            "http://x/themes/default http://x/assets",
            "/themes/default/a.css",
            "/assets/a.txt",
        ),
        (
            "assets_dir: files/my public",
            "http://x/themes/default http://x/files/my public",
            "/themes/default/a.css",
            "/files/my%20public/a.txt",
        ),
        (
            "themes_url: /t\nassets_url: static/a",
            "/t/default http://x/static/a",
            "/t/default/a.css",
            "/static/a/a.txt",
        ),
        (
            "base_url: https://e.com/pico\nthemes_url: https://E.com/pico/t\nassets_url: //e.com/s",
            "https://E.com/pico/t/default //e.com/s",
            "/pico/t/default/a.css",
            "/s/a.txt",
        ),
    ] {
        let root = folder(&[
            ("config/config.yml", config),
            ("themes/default/index.twig", theme),
            ("themes/default/a.css", "css"),
            ("assets/a.txt", "asset"),
            ("files/my public/a.txt", "asset"),
        ]);
        let app = open(root.path());
        assert_eq!(fetch(&app, "/").await.text(), pages, "{config}");
        assert_eq!(fetch(&app, theme_file).await.text(), "css", "{config}");
        assert_eq!(fetch(&app, asset).await.text(), "asset", "{config}");
        if config.contains("assets") {
            let usual = fetch(&app, "/assets/a.txt").await;
            assert_eq!(usual.status, 404, "{config}");
        }
    }
}

#[tokio::test]
async fn an_unusual_assets_folder_is_not_served() {
    let outer = tempfile::tempdir().unwrap();
    write(outer.path(), "elsewhere/a.txt", "SECRET");
    let elsewhere = outer.path().join("elsewhere");
    let absolute = format!("assets_dir: {}", elsewhere.display());
    for (config, urls, warning) in [
        (&*absolute, ["/elsewhere/a.txt", "/a.txt"], "outside"),
        (
            "assets_dir: ../elsewhere",
            ["/elsewhere/a.txt", "/a.txt"],
            "outside",
        ),
        ("assets_dir: .", ["/a.txt", "/./a.txt"], "assets_dir"),
        (
            "assets_dir: assets/..",
            ["/a.txt", "/assets/../a.txt"],
            "assets_dir",
        ),
        (
            "assets_dir: config",
            ["/config/a.txt", "/a.txt"],
            "assets_dir",
        ),
        (
            "assets_dir: .git",
            ["/.git/config", "/.git/a.txt"],
            "assets_dir",
        ),
        (
            "assets_dir: pub/.own",
            ["/pub/.own/a.txt", "/.own/a.txt"],
            "assets_dir",
        ),
        (
            "assets_dir: themes",
            ["/themes/other/a.txt", "/themes/a.txt"],
            "assets_dir",
        ),
        (
            "assets_dir: config/sub",
            ["/config/sub/a.txt", "/a.txt"],
            "assets_dir",
        ),
        ("assets_url: /", ["/a.txt", "/assets/a.txt"], "assets_url"),
        (
            "assets_url: http://cdn.com/a",
            ["/a/a.txt", "/assets/a.txt"],
            "assets_url",
        ),
        (
            "themes_url: http://cdn.com/themes",
            ["/themes/default/a.txt", "/default/a.txt"],
            "themes_url",
        ),
    ] {
        let root = outer.path().join("site");
        let _ = fs::remove_dir_all(&root);
        for (name, text) in [
            ("config/config.yml", config),
            ("config/a.txt", "SECRET"),
            ("config/sub/a.txt", "SECRET"),
            (".git/config", "SECRET"),
            (".git/a.txt", "SECRET"),
            ("pub/.own/a.txt", "SECRET"),
            ("themes/other/a.txt", "SECRET"),
            ("a.txt", "SECRET"),
            ("assets/a.txt", "SECRET"),
            ("content/index.md", "Home"),
            ("themes/default/index.twig", "{{ content }}"),
            ("themes/default/a.txt", "SECRET"),
            ("themes/default/pico-theme.yml", "api_version: 3"),
        ] {
            write(&root, name, text);
        }
        let site = Site::load(&root).unwrap();
        let warned = site.warnings.iter().any(|w| w.contains(warning));
        assert!(warned, "{config}: {:?}", site.warnings);
        let app = router(Arc::new(ArcSwap::from_pointee(site)));
        assert_eq!(fetch(&app, "/").await.text(), "<p>Home</p>", "{config}");
        for url in urls {
            assert_eq!(fetch(&app, url).await.status, 404, "{config}: {url}");
        }
    }
    // A site without assets is fine.
    let root = folder(&[
        ("content/assets.md", "PAGE"),
        ("content/assets/sub.md", "SUB"),
    ]);
    let site = Site::load(root.path()).unwrap();
    assert!(site.warnings.is_empty(), "{:?}", site.warnings);
    // Then pages can have these names, as with Pico.
    let app = router(Arc::new(ArcSwap::from_pointee(site)));
    assert_eq!(fetch(&app, "/assets").await.text(), "<p>PAGE</p>");
    assert_eq!(fetch(&app, "/assets/sub").await.text(), "<p>SUB</p>");
}

/// Links may put the settings or the themes into the folder with assets.
#[cfg(unix)]
#[tokio::test]
async fn assets_may_not_hold_the_settings_or_the_themes() {
    use std::os::unix::fs::symlink;
    for (name, file) in [("config", "config.yml"), ("themes", "default/a.txt")] {
        let root = folder(&[
            ("config/config.yml", "assets_dir: pub"),
            ("themes/default/a.txt", "SECRET"),
            ("pub/a.txt", "SECRET"),
        ]);
        let moved = root.path().join("pub").join(name);
        fs::rename(root.path().join(name), &moved).unwrap();
        symlink(moved, root.path().join(name)).unwrap();
        let site = Site::load(root.path()).unwrap_or_else(|e| panic!("{e:#}"));
        let warned = site.warnings.iter().any(|w| w.contains("assets_dir"));
        assert!(warned, "{name}: {:?}", site.warnings);
        let app = router(Arc::new(ArcSwap::from_pointee(site)));
        for url in ["/pub/a.txt".to_owned(), format!("/pub/{name}/{file}")] {
            assert_eq!(fetch(&app, &url).await.status, 404, "{url}");
        }
    }
}

/// An accented letter can be one character or two.
#[tokio::test]
async fn the_ending_of_content_is_known_in_both_forms_of_unicode() {
    let forms = ["\u{e9}", "e\u{301}"];
    for ext in forms {
        for name in forms {
            let config = format!("content_ext: .pag{ext}");
            let file = format!("assets/a.pag{name}");
            let root = folder(&[("config/config.yml", &config), (&file, "SECRET")]);
            let encoded = name
                .replace('\u{e9}', "%C3%A9")
                .replace('\u{301}', "%CC%81");
            let got = fetch(&open(root.path()), &format!("/assets/a.pag{encoded}")).await;
            assert_eq!(got.status, 404, "{ext:?} {name:?}");
        }
    }
}

#[tokio::test]
async fn a_large_file_is_sent_whole() {
    let text = "0123456789abcde\n".repeat(200_000);
    let root = folder(&[("assets/a.txt", &text)]);
    let got = fetch(&open(root.path()), "/assets/a.txt").await;
    assert!(got.text() == text, "{} bytes", got.body.len());
}

/// A site in which every file that must stay private holds `SECRET`.
fn private_site() -> TempDir {
    let mut files: Vec<(String, &str)> = Vec::new();
    for name in [
        "config/config.yml",
        "content/note.md",
        "content/assets/page.md",
    ] {
        files.push((name.into(), "# SECRET\nsite_title: a"));
    }
    for folder in ["themes/default", "assets"] {
        for name in [
            "a.twig",
            "a.TWIG",
            "b.twig~",
            "c.twig.bak",
            "d.twig.2",
            "e.twig_old",
            "f.yml",
            "g.YmL",
            "h.yml.bak",
            "i.yaml",
            "j.md",
            "k.md.orig",
            "l.php",
            "m.PHP",
            "n.php~",
            "o.php5",
            "p.phtml",
            "q.phar",
            "composer.json",
            "Composer.JSON",
            "composer.lock",
            "composer.lock.bak",
            "auth.json",
            ".env",
            ".git/config",
            "sub/.htaccess",
            "sub/a.twig",
            "r.page",
            "s.page.bak",
            "#t.twig#",
            "u.twig 2",
            "v.twig1",
            "v.twig20261222",
            "v.twigbak",
            "v.yml1",
            "v.yml20261222",
            "v.ymlold",
            "v.yamlsave",
            "v.md1",
            "v.md20261222",
            "v.md52",
            "v.mdbak",
            "v.mdorig",
            "v.mdsave.txt",
            "v.mdbackup",
            "v.mdcopy",
            "v.mdtmp",
            "v.MDBackup2",
            "v.pagebackup",
            "v.md5.md",
            "v.page2",
            "v.pageold",
            "v.php56",
            "v.php74",
            "v.phps",
            "v.phtml1",
            "v.phar2",
            "composer.json1",
            "composer.lockold",
            "auth.jsonbak",
        ] {
            files.push((format!("{folder}/{name}"), "SECRET"));
        }
        for name in [
            "data.json",
            "a.md5",
            "a.mdx",
            "ok.css",
            // Only pages are hidden like this.
            "_style.css",
            "_sub/a.css",
            "sub/ok.css",
            "my.min.js",
            "a b\u{e9}.txt",
        ] {
            files.push((format!("{folder}/{name}"), "OPEN"));
        }
    }
    let mut files: Vec<(&str, &str)> = files.iter().map(|(a, b)| (&**a, *b)).collect();
    files.push((
        "themes/default/index.twig",
        "{# SECRET #}{{ meta.title }}:{{ content }}",
    ));
    files.push(("themes/default/pico-theme.yml", "api_version: 3 # SECRET"));
    files.push(("themes/other/a.css", "SECRET"));
    files.push(("themes/other/index.twig", "SECRET"));
    files.push(("content/404.page", "---\nTitle: None\nx: SECRET\n---\nNONE"));
    files.push((
        "content/about.page",
        "---\nTitle: About\nx: SECRET\n---\nABOUT",
    ));
    files.push(("content/assets/page.page", "SECRET"));
    let root = folder(&files);
    write(
        root.path(),
        "config/config.yml",
        "content_ext: .page # SECRET",
    );
    root
}

#[tokio::test]
async fn private_files_are_never_sent() {
    let root = private_site();
    let app = open(root.path());
    let mut urls: Vec<String> = Vec::new();
    for folder in ["/themes/default/", "/assets/"] {
        for name in [
            "data.json",
            "a.md5",
            "a.mdx",
            "ok.css",
            "sub/ok.css",
            "my.min.js",
            "a%20b%C3%A9.txt",
        ] {
            let url = format!("{folder}{name}");
            assert_eq!(fetch(&app, &url).await.text(), "OPEN", "{url}");
        }
        let dir = root.path().join(&folder[1..]);
        for entry in walk(&dir) {
            if !fs::read_to_string(&entry).unwrap().contains("OPEN") {
                let name = entry.strip_prefix(&dir).unwrap().to_str().unwrap();
                let name = name.replace('\\', "/");
                let name = name.replace(' ', "%20").replace('#', "%23");
                urls.push(format!("{folder}{name}"));
                urls.push(format!("{folder}{}", name.to_uppercase()));
                urls.push(format!("{folder}{}", name.to_lowercase()));
                // To macOS this letter is the same as an `s`.
                urls.push(format!("{folder}{}", name.replace('s', "%C5%BF")));
                urls.push(format!("{folder}./{name}"));
                urls.push(format!("{folder}ok.css/../{name}"));
                urls.push(format!("{folder}{name}/"));
                urls.push(format!("{folder}{name}?about"));
                urls.push(format!("{folder}{name}%00.css"));
                urls.push(format!("{folder}{}", name.replace('.', "%2e")));
                urls.push(format!("{folder}{}", name.replace('.', "%252e")));
            }
        }
        for up in [
            "..",
            "%2e%2e",
            "%2E.",
            ".%2e",
            "%252e%252e",
            "..%2f..",
            "..%5c..",
        ] {
            for sign in [
                "/", "%2f", "%2F", "\\", "%5c", "%5C", "//", "%00/", "%c0%af",
            ] {
                for name in ["config/config.yml", "content/about.page", "about"] {
                    // The parser of URLs refuses a bare `\` itself.
                    if sign != "\\" {
                        urls.push(format!("{folder}{up}{sign}{name}"));
                        urls.push(format!("{folder}sub{sign}{up}{sign}{up}{sign}{name}"));
                    }
                }
            }
        }
        for name in [
            "",
            "none",
            "sub",
            "sub/",
            ".",
            "..",
            "ok.css/",
            "ok.css/none",
            "ok.css%00",
            "%00",
            "%FF",
            "none?about",
            "sub?about",
            "?about",
            "page",
            "page?about",
            "../about",
            "ok.css%2f",
            "%2fetc/passwd",
            "/etc/passwd",
            "C:/a",
            "ok%2ecss%2e%2e",
        ] {
            urls.push(format!("{folder}{name}"));
        }
        urls.push(format!("{folder}{}", "a".repeat(3000)));
        urls.push(format!("{folder}{}", "a/".repeat(3000)));
        urls.push(folder.trim_end_matches('/').to_owned());
    }
    for url in [
        "/themes",
        "/themes/",
        "/themes/other/a.css",
        "/themes/other/index.twig",
        "/themes/default/../other/a.css",
        "/config/",
        "/content/",
        "/content/about.page",
        "/CONFIG/config.yml",
        "/.git/config",
        "/%2e%2e/config/config.yml",
        "//config/config.yml",
        "/../config/config.yml",
        "/..?about",
        "/%2e%2e?about",
    ] {
        urls.push(url.to_owned());
    }
    for url in urls {
        let got = fetch(&app, &url).await;
        assert_eq!(got.status, 404, "{url:.200}: {:.200}", got.text());
        assert_eq!(got.text(), "None:<p>NONE</p>", "{url:.200}");
    }
    // Pages, and the errors that have a text of their own.
    for url in [
        "/",
        "/about",
        "/?about",
        "/?config/config",
        "/?..%2Fconfig%2Fconfig",
    ] {
        let got = fetch(&app, url).await;
        assert!(!got.text().contains("SECRET"), "{url}: {}", got.text());
    }
}

fn walk(dir: &Path) -> Vec<std::path::PathBuf> {
    let mut files = Vec::new();
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            files.extend(walk(&path));
        } else {
            files.push(path);
        }
    }
    files
}

/// Real Pico only hides pages with such names.
#[tokio::test]
async fn a_linked_style_sheet_may_start_with_an_underscore() {
    let root = folder(&[
        (
            "themes/default/index.twig",
            "{{ theme_url }}/css/_style.css",
        ),
        ("themes/default/css/_style.css", "a {}"),
        ("content/_plan.md", "x"),
    ]);
    let app = open(root.path());
    let page = fetch(&app, "/").await.text().to_owned();
    let path = page.strip_prefix("http://x").unwrap();
    let style = fetch(&app, path).await;
    assert_eq!((style.status.as_u16(), &*style.text()), (200, "a {}"));
    assert_eq!(fetch(&app, "/_plan").await.status, 404);
}

#[tokio::test]
async fn a_very_long_url_is_refused() {
    let app = fixture();
    for url in [
        format!("/{}", "a".repeat(9000)),
        format!("/assets/{}", "a/".repeat(5000)),
        format!("/?{}", "a".repeat(60_000)),
    ] {
        assert_eq!(fetch(&app, &url).await.status, 414);
    }
}

#[cfg(unix)]
#[tokio::test]
async fn links_are_not_followed() {
    use std::os::unix::fs::symlink;
    let root = folder(&[
        ("outside/secret.css", "SECRET"),
        ("outside/sub/secret.css", "SECRET"),
        ("content/404.md", "NONE"),
    ]);
    for folder in ["themes/default", "assets"] {
        let dir = root.path().join(folder);
        write(&dir, "real/ok.css", "OPEN");
        write(&dir, "real/deep/ok.css", "OPEN");
        let outside = root.path().join("outside");
        symlink(outside.join("secret.css"), dir.join("file.css")).unwrap();
        symlink("../../outside/secret.css", dir.join("relative.css")).unwrap();
        symlink(&outside, dir.join("folder")).unwrap();
        symlink(&outside, dir.join("real/folder")).unwrap();
        symlink(outside.join("secret.css"), dir.join("real/deep/file.css")).unwrap();
        // Links which stay inside aren't followed either.
        symlink("ok.css", dir.join("real/inside.css")).unwrap();
        symlink("real", dir.join("inside")).unwrap();
        symlink("nowhere", dir.join("broken.css")).unwrap();
        symlink("loop.css", dir.join("loop.css")).unwrap();
        // Opening this would wait for ever.
        let made = std::process::Command::new("mkfifo")
            .arg(dir.join("pipe.css"))
            .status();
        assert!(made.unwrap().success());
    }
    let app = open(root.path());
    for folder in ["themes/default", "assets"] {
        for name in ["real/ok.css", "real/deep/ok.css"] {
            assert_eq!(
                fetch(&app, &format!("/{folder}/{name}")).await.text(),
                "OPEN"
            );
        }
        for name in [
            "file.css",
            "relative.css",
            "folder/secret.css",
            "folder/sub/secret.css",
            "real/folder/secret.css",
            "real/deep/file.css",
            "real/inside.css",
            "inside/ok.css",
            "inside/deep/ok.css",
            "broken.css",
            "loop.css",
            "pipe.css",
        ] {
            let got = fetch(&app, &format!("/{folder}/{name}")).await;
            assert_eq!(got.status, 404, "{folder}/{name}");
            assert_eq!(got.text(), "<p>NONE</p>", "{folder}/{name}");
        }
    }

    // The folder itself.
    let assets = root.path().join("assets");
    fs::remove_dir_all(&assets).unwrap();
    symlink(root.path().join("outside"), &assets).unwrap();
    assert_eq!(fetch(&app, "/assets/secret.css").await.status, 404);
}

#[cfg(unix)]
#[tokio::test]
async fn a_file_which_cannot_be_read_is_not_shown() {
    use std::os::unix::fs::PermissionsExt;
    let root = folder(&[("assets/a.css", "SECRET"), ("content/404.md", "NONE")]);
    let file = root.path().join("assets/a.css");
    fs::set_permissions(&file, fs::Permissions::from_mode(0o000)).unwrap();
    if fs::read(&file).is_ok() {
        return; // This user can read everything.
    }
    let got = fetch(&open(root.path()), "/assets/a.css").await;
    assert_eq!((got.status.as_u16(), &*got.text()), (404, "<p>NONE</p>"));
}

#[tokio::test]
async fn pages_get_the_host_and_the_query() {
    let root = folder(&[
        (
            "themes/default/index.twig",
            "{{ base_url }} {{ url_param('a', 'string') }}",
        ),
        ("content/sub.md", "a"),
    ]);
    let app = open(root.path());
    for (url, headers, wanted) in [
        (
            "/sub?a=1%2F",
            vec![("host", "e.com:81")],
            "http://e.com:81 1/",
        ),
        ("http://e.com/sub?a=b", vec![], "http://e.com b"),
        ("/sub", vec![("host", "<script>")], "http://localhost "),
        ("/sub", vec![], "http://localhost "),
        // These mean something only behind a proxy which sets them.
        (
            "/sub",
            vec![
                ("host", "e.com"),
                ("x-forwarded-host", "evil.com"),
                ("x-forwarded-proto", "https"),
                ("forwarded", "host=evil.com;proto=https"),
            ],
            "http://e.com ",
        ),
    ] {
        let got = send(&app, Method::GET, url, &headers).await;
        assert_eq!(got.text(), wanted, "{url} {headers:?}");
        assert_eq!(got.header("content-type"), "text/html; charset=utf-8");
    }
}

#[tokio::test]
async fn a_broken_page_is_a_500_and_others_work() {
    let root = folder(&[("content/bad.md", "---\na: [\n---\n")]);
    let app = open(root.path());
    let bad = fetch(&app, "/bad").await;
    assert_eq!(bad.status, 500);
    // Why is in the log, and not for the public.
    assert!(!bad.text().contains("bad.md"), "{}", bad.text());
    assert_eq!(fetch(&app, "/").await.status, 200);
}

/// Pico on Apache doesn't send them either.
#[tokio::test]
async fn folders_that_their_htaccess_closes_are_not_served() {
    let site = folder(&[
        ("assets/a.png", "x"),
        ("assets/closed/.htaccess", "Require all denied"),
        ("assets/closed/deep/a.csv", "SECRET"),
        ("assets/odd/.htaccess", "RewriteRule .* - [F]"),
        ("assets/odd/a.png", "x"),
        ("themes/default/docs/.htaccess", "Deny from all"),
        ("themes/default/docs/a.png", "SECRET"),
    ]);
    let app = open(site.path());
    for (url, status) in [
        ("/assets/a.png", 200),
        ("/assets/closed/deep/a.csv", 404),
        ("/themes/default/docs/a.png", 404),
        // Alola doesn't know what these lines do.
        ("/assets/odd/a.png", 200),
    ] {
        assert_eq!(fetch(&app, url).await.status, status, "{url}");
    }
    let warnings = Site::load(site.path()).unwrap().warnings.join("\n");
    let closed = "not served, as an .htaccess closes them: themes/default/docs/, assets/closed/";
    assert!(warnings.contains(closed), "{warnings}");
    assert!(warnings.contains("assets/odd/.htaccess"), "{warnings}");
    // It counts at once, without a restart.
    write(site.path(), "assets/.htaccess", "Deny from all");
    assert_eq!(fetch(&app, "/assets/a.png").await.status, 404);
}

#[tokio::test]
async fn rules_for_some_files_close_only_those() {
    let rules = "<FilesMatch \"\\.(csv|log)$\">\nDeny from all\n</FilesMatch>\n<Files *.twig>\nDeny from all\n</Files>";
    let site = folder(&[
        ("assets/.htaccess", rules),
        ("assets/deep/a.csv", "SECRET"),
        ("assets/deep/a.png", "x"),
        (
            "themes/default/.htaccess",
            "<FilesMatch \"(a)\\1$\">\nDeny from all\n</FilesMatch>",
        ),
        ("themes/default/a.png", "x"),
    ]);
    let app = open(site.path());
    for (url, status) in [
        ("/assets/deep/a.csv", 404),
        ("/assets/deep/a.png", 200),
        ("/themes/default/a.png", 200),
    ] {
        assert_eq!(fetch(&app, url).await.status, status, "{url}");
    }
    let warnings = Site::load(site.path()).unwrap().warnings.join("\n");
    let closed = "not served, as an .htaccess closes them: assets/deep/a.csv";
    assert!(warnings.contains(closed), "{warnings}");
    assert!(warnings.contains("themes/default/.htaccess"), "{warnings}");
}

/// Web servers follow a link, and close the folder if they can't read the file.
#[cfg(unix)]
#[tokio::test]
async fn an_htaccess_that_cannot_be_read_closes_its_folder() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let site = folder(&[
        ("rules/closed", "Require all denied"),
        ("rules/open", "Options -Indexes"),
        ("assets/a.png", "x"),
        ("assets/large/.htaccess", ""),
        ("assets/rights/.htaccess", "Options -Indexes"),
        ("content/404.md", "NONE"),
    ]);
    let assets = site.path().join("assets");
    for name in [
        "closed", "open", "broken", "loop", "folder", "pipe", "large", "rights",
    ] {
        write(&assets, &format!("{name}/a.png"), "SECRET");
    }
    let file = |name: &str| assets.join(name).join(".htaccess");
    symlink("../../rules/closed", file("closed")).unwrap();
    symlink("../../rules/open", file("open")).unwrap();
    symlink("nowhere", file("broken")).unwrap();
    symlink(".htaccess", file("loop")).unwrap();
    fs::create_dir(file("folder")).unwrap();
    let made = std::process::Command::new("mkfifo")
        .arg(file("pipe"))
        .status();
    assert!(made.unwrap().success());
    let large = fs::File::options().write(true).open(file("large"));
    large.unwrap().set_len(4 * 1024 * 1024 + 1).unwrap();
    fs::set_permissions(file("rights"), fs::Permissions::from_mode(0o000)).unwrap();
    // Root can read everything.
    let has_rights = fs::read(file("rights")).is_ok();

    let app = open(site.path());
    let warnings = Site::load(site.path()).unwrap().warnings;
    for (name, status, is_unread) in [
        ("closed", 404, false),
        ("open", 200, false),
        ("broken", 404, true),
        ("loop", 404, true),
        ("folder", 404, true),
        ("pipe", 404, true),
        ("large", 404, true),
        ("rights", if has_rights { 200 } else { 404 }, !has_rights),
    ] {
        let got = fetch(&app, &format!("/assets/{name}/a.png")).await;
        assert_eq!(got.status, status, "{name}");
        let start = format!("assets/{name}/.htaccess: it can't be read, so everything in");
        let count = warnings.iter().filter(|line| line.starts_with(&start));
        assert_eq!(count.count(), usize::from(is_unread), "{warnings:?}");
    }
    assert_eq!(fetch(&app, "/assets/a.png").await.status, 200);

    // The site's own closes the pages too, as in Pico.
    symlink("rules/closed-by-name", site.path().join(".htaccess")).unwrap();
    for url in ["/", "/assets/a.png"] {
        assert_eq!(fetch(&app, url).await.status, 404, "{url}");
    }
    let rules = "RewriteRule ^assets/a - [F]";
    write(site.path(), "rules/closed-by-name", rules);
    assert_eq!(fetch(&app, "/").await.status, 200);
    assert_eq!(fetch(&app, "/assets/a.png").await.status, 404);
}

/// An export doesn't read any `.htaccess`.
#[test]
fn an_htaccess_that_cannot_be_read_changes_no_export() {
    let site = folder(&[
        ("content/a.md", "Page"),
        ("assets/a.png", "x"),
        (
            "config/a.yml",
            "alola_plugins: Redirects\nalola_redirects: { old: a }",
        ),
        ("plugins/PicoRobots/PicoRobots.php", ""),
    ]);
    let list = || {
        let out = tempfile::tempdir().unwrap();
        let report = alola::export::build(site.path(), out.path(), None);
        assert_eq!(report.error, None);
        let mut files: Vec<_> = walk(out.path())
            .iter()
            .map(|path| path.strip_prefix(out.path()).unwrap().to_owned())
            .collect();
        files.sort();
        files
    };
    let before = list();
    fs::create_dir(site.path().join(".htaccess")).unwrap();
    assert_eq!(list(), before);
}

/// Only some disks find a file under both names, such as those of a Mac.
#[tokio::test]
async fn a_rule_counts_however_the_name_is_written() {
    let site = folder(&[
        (
            ".htaccess",
            "RewriteRule ^assets/private/ - [F]\nRedirect 403 /assets/caf\u{e9}.png",
        ),
        ("assets/private/a.png", "SECRET"),
        ("assets/cafe\u{301}.png", "SECRET"),
        ("assets/Open/a.png", "x"),
    ]);
    let app = open(site.path());
    for url in [
        "/assets/private/a.png",
        "/assets/PRIVATE/a.png",
        "/assets/Private/A.PNG",
        "/assets/caf%C3%A9.png",
        "/assets/cafe%CC%81.png",
        "/assets/CAFE%CC%81.png",
    ] {
        assert_eq!(fetch(&app, url).await.status, 404, "{url}");
    }
    // Nothing closes this one, so any name that leads to it does.
    let is_found = !cfg!(windows) && site.path().join("assets/open/a.png").exists();
    let status = if is_found { 200 } else { 404 };
    assert_eq!(fetch(&app, "/assets/open/a.png").await.status, status);
}

#[tokio::test]
async fn an_htaccess_above_a_served_folder_counts() {
    let site = folder(&[
        ("config/a.yml", "assets_dir: static/files"),
        ("static/files/a.png", "x"),
        ("static/files/a.csv", "SECRET"),
        ("themes/default/style.css", "a {}"),
    ]);
    let app = open(site.path());
    let rules = "<Files *.csv>\nDeny from all\n</Files>";
    write(site.path(), "static/.htaccess", rules);
    assert_eq!(fetch(&app, "/static/files/a.png").await.status, 200);
    assert_eq!(fetch(&app, "/static/files/a.csv").await.status, 404);
    write(site.path(), "static/.htaccess", "Require all denied");
    assert_eq!(fetch(&app, "/static/files/a.png").await.status, 404);
    assert_eq!(fetch(&app, "/themes/default/style.css").await.status, 200);
    write(site.path(), "themes/.htaccess", "RewriteRule .* - [F]");
    // Alola doesn't know what this line does.
    assert_eq!(fetch(&app, "/themes/default/style.css").await.status, 200);
    let warnings = Site::load(site.path()).unwrap().warnings.join("\n");
    for wanted in [
        "an .htaccess closes them: static/",
        "to be private: themes/.htaccess",
    ] {
        assert!(warnings.contains(wanted), "{warnings}");
    }
}

/// Looking for an `.htaccess` at each level takes time.
#[tokio::test]
async fn a_file_can_only_be_so_deep() {
    let file = |levels: usize| format!("assets/{}a.png", "a/".repeat(levels - 1));
    let page = format!("{}page", "b/".repeat(70));
    let site = folder(&[
        (&file(64), "x"),
        (&file(65), "x"),
        (&format!("content/{page}.md"), "Page"),
        ("content/404.md", "NONE"),
    ]);
    let app = open(site.path());
    assert_eq!(fetch(&app, &format!("/{}", file(64))).await.status, 200);
    for url in [file(65), format!("assets/{}", "a".repeat(256))] {
        let got = fetch(&app, &format!("/{url}")).await;
        assert_eq!((got.status.as_u16(), &*got.text()), (404, "<p>NONE</p>"));
    }
    assert_eq!(fetch(&app, &format!("/{page}")).await.status, 200);
}

/// `alola build` leaves out the same files.
#[tokio::test]
async fn what_the_top_htaccess_closes_is_not_served() {
    let site = folder(&[
        (
            ".htaccess",
            "RewriteRule ^(config|assets/members)(/|$) index.php [L]\nRedirect 404 /assets/old\n\
             <Files *.csv>\nDeny from all\n</Files>",
        ),
        ("assets/members/a.png", "SECRET"),
        ("assets/old/a.png", "SECRET"),
        ("assets/a.csv", "SECRET"),
        ("assets/a.png", "x"),
        ("themes/default/style.css", "a {}"),
    ]);
    let app = open(site.path());
    for (url, status) in [
        ("/assets/members/a.png", 404),
        ("/assets/members/%61.png", 404),
        ("/assets/old/a.png", 404),
        ("/assets/a.csv", 404),
        ("/assets/a.png", 200),
        ("/themes/default/style.css", 200),
    ] {
        assert_eq!(fetch(&app, url).await.status, status, "{url}");
    }
    let warnings = Site::load(site.path()).unwrap().warnings.join("\n");
    let closed =
        "not served, as an .htaccess closes them: assets/a.csv, assets/members/, assets/old/";
    assert!(warnings.contains(closed), "{warnings}");

    // It counts at once. A rule that isn't clear closes nothing here.
    let unclear = "RewriteCond %{HTTPS} on\nRewriteRule ^assets/ - [F]";
    write(site.path(), ".htaccess", unclear);
    assert_eq!(fetch(&app, "/assets/members/a.png").await.status, 200);
    let warnings = Site::load(site.path()).unwrap().warnings.join("\n");
    let unclear = "Check whether these are to be private: .htaccess";
    assert!(warnings.contains(unclear), "{warnings}");
}

/// An export has all of them, and more: nobody looks whether it may be public.
#[tokio::test]
async fn build_takes_every_file_that_serve_sends() {
    let served = [
        "assets/_a.png",
        "assets/dump.sql",
        "assets/private/a.png",
        "themes/default/nav.html",
        "themes/default/style.css",
    ];
    let only_built = [
        "assets/a.md",
        "assets/closed/a.png",
        "assets/top/a.png",
        "themes/other/style.css",
    ];
    let neither = [
        "assets/.hidden",
        "assets/a.php",
        "themes/default/index.twig",
    ];
    let all = served.iter().chain(&only_built).chain(&neither);
    let mut files: Vec<(&str, &str)> = all.clone().map(|name| (*name, "x")).collect();
    files.extend([
        (".htaccess", "RewriteRule ^assets/top/ - [F]"),
        ("assets/closed/.htaccess", "Require all denied"),
    ]);
    let site = folder(&files);
    let out = tempfile::tempdir().unwrap();
    let report = alola::export::build(site.path(), out.path(), None);
    assert_eq!(report.error, None);
    let app = open(site.path());
    for name in all {
        let is_served = fetch(&app, &format!("/{name}")).await.status == 200;
        assert_eq!(is_served, served.contains(name), "{name}");
        let is_built = out.path().join(name).exists();
        assert_eq!(is_built, !neither.contains(name), "{name}");
    }
}

/// `alola build` leaves out the same pages.
#[tokio::test]
async fn pages_that_the_top_htaccess_closes_are_not_served() {
    let site = folder(&[
        (".htaccess", "RewriteRule ^intern(/|$) - [F]"),
        ("content/index.md", "Front"),
        ("content/intern/index.md", "SECRET"),
        ("content/intern/a b.md", "SECRET"),
    ]);
    let app = open(site.path());
    for (url, status) in [
        ("/", 200),
        ("/intern", 404),
        ("/intern/", 404),
        ("/intern/index", 404),
        ("/%69ntern/a%20b", 404),
        ("/?intern", 404),
        ("/intern/none", 404),
    ] {
        let got = fetch(&app, url).await;
        assert_eq!(got.status, status, "{url}");
        assert!(!got.text().contains("SECRET"), "{url}");
    }
    let warnings = Site::load(site.path()).unwrap().warnings.join("\n");
    let closed = "content/intern/index.md: not served, as the site's .htaccess closes this page with RewriteRule ^intern(/|$) - [F]";
    assert!(warnings.contains(closed), "{warnings}");
    // Pico makes these pages, so only files are closed.
    write(
        site.path(),
        ".htaccess",
        "RewriteRule ^intern(/|$) index.php [L]",
    );
    assert_eq!(fetch(&app, "/intern").await.status, 200);
    write(site.path(), ".htaccess", "RewriteRule ^intern /login [R]");
    assert_eq!(fetch(&app, "/intern").await.status, 200);
    let warnings = Site::load(site.path()).unwrap().warnings.join("\n");
    assert!(
        warnings.contains("are to be private: .htaccess"),
        "{warnings}"
    );
}

#[tokio::test]
async fn files_that_alola_makes_have_their_types() {
    let root = folder(&[
        ("config/a.yml", "alola_plugins: [PicoRobots, RssMaker]"),
        ("config/config.yml", "base_url: https://e.example/pico/"),
        ("content/a.md", "---\nDate: 2020-01-01\n---\nx"),
    ]);
    let app = open(root.path());
    for (url, kind, part) in [
        (
            "/pico/robots.txt",
            "text/plain",
            "Sitemap: https://e.example/pico/sitemap.xml\n",
        ),
        (
            "/pico/sitemap.xml",
            "application/xml",
            "<loc>https://e.example/pico/a</loc>",
        ),
        (
            "/pico/feed",
            "application/rss+xml",
            "<link>https://e.example/pico/a</link>",
        ),
    ] {
        let got = fetch(&app, url).await;
        assert_eq!(got.status, 200, "{url}");
        assert_eq!(got.header("content-type"), format!("{kind}; charset=utf-8"));
        assert!(got.text().contains(part), "{}", got.text());
        let head = send(&app, Method::HEAD, url, &[("host", "x")]).await;
        assert_eq!(head.header("content-length"), got.body.len().to_string());
    }
    // A page that has the site's folder in its own address once more.
    write(
        root.path(),
        "content/pico/a.md",
        "---\nDate: 2020-01-01\n---\nx",
    );
    let xml = fetch(&open(root.path()), "/pico/sitemap.xml").await.text();
    assert!(
        xml.contains("<loc>https://e.example/pico/pico/a</loc>"),
        "{xml}"
    );
}

/// They would take all places for pages, and each would make the whole site.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn many_who_ask_for_a_sitemap_leave_room_for_pages() {
    let menu = "{% for p in pages %}<a href=\"{{ p.url }}\">{{ p.title }}</a>{% endfor %}";
    let root = folder(&[
        ("config/a.yml", "alola_plugins: [PicoRobots, RssMaker]"),
        ("themes/default/index.twig", menu),
    ]);
    for n in 0..600 {
        write(root.path(), &format!("content/p{n}.md"), "x");
    }
    let app = open(root.path());
    let asked: Vec<_> = (0..40)
        .map(|n| {
            let app = app.clone();
            let url = ["/sitemap.xml", "/feed"][n % 2];
            tokio::spawn(async move { fetch(&app, url).await })
        })
        .collect();
    let pages = async {
        for n in 0..20 {
            assert_eq!(fetch(&app, &format!("/p{n}")).await.status, 200);
        }
    };
    pages.await;
    let mut made = 0;
    for asked in asked {
        let got = asked.await.unwrap();
        if got.status == 200 {
            made += 1;
        } else {
            assert_eq!(got.status, 503);
            assert_eq!(got.header("retry-after"), "5");
        }
    }
    assert!((1..40).contains(&made), "{made}");
    // Once it is known, everybody gets it.
    assert_eq!(fetch(&app, "/sitemap.xml").await.status, 200);
    assert_eq!(fetch(&app, "/feed").await.status, 200);
}

/// Also without rewriting, and for a site in a folder.
#[tokio::test]
async fn a_redirect_is_a_301() {
    for (setting, old, new) in [
        ("", "/old", "http://x/new"),
        ("rewrite_url: false", "/?old", "http://x/?new"),
        ("base_url: https://y/z/", "/z/old", "https://y/z/new"),
    ] {
        let settings = format!("alola_plugins: [Redirects]\nRedirects: {{old: new}}\n{setting}");
        let root = folder(&[("config/z.yml", &settings), ("content/new.md", "x")]);
        let got = fetch(&open(root.path()), old).await;
        assert_eq!(got.status, StatusCode::MOVED_PERMANENTLY, "{setting}");
        assert_eq!(got.header("location"), new);
        assert!(got.text().contains(&format!("href=\"{new}\"")));
    }
}

const FIRST_LEVEL: &str = "object-src 'none'; base-uri 'self'; frame-ancestors 'self'";

#[tokio::test]
async fn every_answer_has_the_first_level() {
    let app = fixture();
    let date = fetch(&app, "/assets/logo.png").await;
    let date = date.header("last-modified").to_owned();
    for (method, url, headers) in [
        ("GET", "/", vec![]),
        ("HEAD", "/", vec![]),
        ("GET", "/none", vec![]),
        ("GET", "/config/config.yml", vec![]),
        ("GET", "/assets/logo.png", vec![]),
        (
            "GET",
            "/assets/logo.png",
            vec![("if-modified-since", &*date)],
        ),
        ("GET", "/themes/default/img/pico.svg", vec![]),
        ("GET", &format!("/{}", "a".repeat(9000)), vec![]),
        ("POST", "/", vec![]),
    ] {
        let method = Method::from_bytes(method.as_bytes()).unwrap();
        let got = send(&app, method, url, &headers).await;
        assert_eq!(got.header("content-security-policy"), FIRST_LEVEL);
        let policy = got.header("referrer-policy");
        assert_eq!(policy, "strict-origin-when-cross-origin");
        assert_eq!(got.header("x-content-type-options"), "nosniff");
        // Only one of the two says who may frame the site, as they could contradict.
        assert!(!got.headers.contains_key("x-frame-options"));
        for name in ["content-security-policy", "referrer-policy"] {
            assert_eq!(got.headers.get_all(name).iter().count(), 1);
        }
    }
}

#[tokio::test]
async fn the_strict_setting_counts_for_every_answer() {
    let setting = "alola_security:\n    strict: true\n    frames: www.video.example\n";
    let svg = "<svg xmlns='http://www.w3.org/2000/svg'/>";
    let root = folder(&[
        ("config/config.yml", setting),
        ("config/z.yml", "base_url: https://example.com/notes/"),
        ("assets/a.svg", svg),
        ("assets/a.css", "a {}"),
    ]);
    let app = open(root.path());
    let own = "'self' https://example.com";
    let policy = |styles: &str| {
        format!(
            "script-src {own}; style-src {own}{styles}; font-src {own} data:; \
             frame-src {own} www.video.example; style-src-attr 'unsafe-inline'; \
             object-src 'none'; base-uri {own}; frame-ancestors 'self'"
        )
    };
    for url in ["/notes/", "/notes/none", "/notes/assets/a.css"] {
        let got = fetch(&app, url).await;
        assert_eq!(got.header("content-security-policy"), policy(""), "{url}");
        assert!(!got.text().contains("http-equiv"));
    }
    let got = fetch(&app, "/notes/assets/a.svg").await;
    let with_styles = policy(" 'unsafe-inline'");
    assert_eq!(got.header("content-security-policy"), with_styles);
    let date = got.header("last-modified").to_owned();
    let headers = [("if-modified-since", &*date)];
    let known = send(&app, Method::GET, "/notes/assets/a.svg", &headers).await;
    assert_eq!(known.status, 304);
    assert_eq!(known.header("content-security-policy"), with_styles);
}
