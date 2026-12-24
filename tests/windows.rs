//! What is different on Windows. What can be told from names alone is tested on every
//! system, in `src/windows.rs`.
#![cfg(windows)]

mod support;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::Arc;

use alola::export::{build, convert};
use alola::server::router;
use alola::site::Site;
use arc_swap::ArcSwap;
use axum::body::{Body, to_bytes};
use axum::http::Request;
use support::{folder, get, shown, write};
use tower::ServiceExt;

/// The status and the text of each address.
async fn fetch(root: &Path, urls: &[&str]) -> Vec<(u16, String)> {
    let site = Site::load(root).unwrap_or_else(|e| panic!("{e:#}"));
    let app = router(Arc::new(ArcSwap::from_pointee(site)));
    let mut all = Vec::new();
    for url in urls {
        let request = Request::get(*url).header("host", "x").body(Body::empty());
        let response = app.clone().oneshot(request.unwrap()).await.unwrap();
        let status = response.status().as_u16();
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        all.push((status, String::from_utf8_lossy(&body).into_owned()));
    }
    all
}

/// Makes a junction, which needs no special rights.
fn junction(link: &Path, target: &Path) {
    let mut command = Command::new("cmd");
    // It takes a `/` for the start of a switch.
    let plain = |path: &Path| path.to_str().unwrap().replace('/', r"\");
    let command = command.args(["/C", "mklink", "/J", &plain(link), &plain(target)]);
    let made = command.output().unwrap();
    assert!(made.status.success(), "{made:?}");
}

fn alola(dir: &Path, arguments: &[&str]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_alola"));
    command.current_dir(dir).args(arguments).output().unwrap()
}

#[tokio::test]
async fn a_file_has_one_address_only() {
    let root = folder(&[
        ("assets/ok.css", "OPEN"),
        ("assets/sub/A long name.css", "OPEN"),
        ("assets/a long name.yml", "SECRET"),
        ("assets/.hidden long name", "SECRET"),
        ("assets/page.md", "SECRET"),
        ("config/config.yml", "site_title: SECRET"),
        ("content/about.md", "ABOUT"),
    ]);
    for (status, text) in fetch(
        root.path(),
        &["/assets/ok.css", "/assets/sub/A%20long%20name.css"],
    )
    .await
    {
        assert_eq!((status, &*text), (200, "OPEN"));
    }
    let urls = [
        "/assets/ok.css::$DATA",
        "/assets/ok.css:x",
        "/assets/ok.css.",
        "/assets/ok.css%20",
        "/assets/OK.CSS",
        "/ASSETS/ok.css",
        "/assets/SUB/A%20long%20name.css",
        "/assets/sub/a%20long%20name.css",
        "/assets/sub%5CA%20long%20name.css",
        "/assets/sub./A%20long%20name.css",
        "/assets/sub/ALONGN~1.CSS",
        "/assets/ALONGN~1.YML",
        "/assets/HIDDEN~1",
        "/assets/a%20long%20name.yml::$DATA",
        "/assets/PAGE.MD.",
        "/assets/page.md::$DATA",
        "/assets/..%5Cconfig%5Cconfig.yml",
        "/assets/C:%5CWindows%5Cwin.ini",
        "/assets/C:",
        "/assets/nul",
        "/assets/con.css",
        "/assets/COM1",
        "/assets/%5C%5Clocalhost%5Cc$%5CWindows%5Cwin.ini",
        "/CONFIG/config.yml",
        "/config/config.yml",
        "/content/about.md::$DATA",
        "/ABOUT",
        "/about.",
        "/about::$DATA",
        "/?about.",
        "/con",
    ];
    for (url, (status, text)) in urls.iter().zip(fetch(root.path(), &urls).await) {
        assert_eq!(status, 404, "{url}: {text}");
        assert!(!text.contains("SECRET") && !text.contains("OPEN"), "{url}");
    }
}

#[tokio::test]
async fn a_junction_is_a_link() {
    let root = folder(&[
        ("assets/ok.css", "OPEN"),
        ("private/a.css", "SECRET"),
        ("private/index.md", "SECRET"),
    ]);
    let at = |name: &str| root.path().join(name);
    junction(&at("assets/away"), &at("private"));
    junction(&at("content/away"), &at("private"));
    for (status, text) in fetch(root.path(), &["/assets/away/a.css", "/away"]).await {
        assert_eq!(status, 404);
        assert!(!text.contains("SECRET"));
    }
    let site = Site::load(root.path()).unwrap();
    let warnings = site.warnings.join("\n");
    assert!(
        warnings.contains("content/away: left out, as links"),
        "{warnings}"
    );

    let out = tempfile::tempdir().unwrap();
    let report = build(root.path(), out.path(), None);
    assert_eq!(report.error, None);
    assert!(out.path().join("assets/ok.css").is_file());
    assert!(!out.path().join("assets/away").exists());
    let said = |name: &str| report.notes.iter().any(|note| note.text.contains(name));
    assert!(said("assets/away"));

    let copy = tempfile::tempdir().unwrap();
    convert(root.path(), copy.path()).unwrap();
    assert!(!copy.path().join("assets/away").exists());
}

/// Neither `\` nor `\\?\` is in what people read.
#[test]
fn paths_have_slashes() {
    let root = folder(&[
        ("themes/default/pico-theme.yml", "api_version: 1"),
        (
            "themes/default/index.twig",
            "{{ base_dir }} {{ theme_dir }} {{ current_page.id }}",
        ),
        ("config/config.yml", "odd: 1"),
        ("content/sub/deep/a.md", "---\nx: [\n---\n"),
        ("content/sub/index.md", "x"),
        ("sub/a.txt", "x"),
    ]);
    let site = Site::load(root.path()).unwrap();
    assert!(site.pages.iter().any(|page| page.id == "sub/deep/a"));
    assert_eq!(get(&site, "/sub").status, 200);
    let real = shown(&root.path().canonicalize().unwrap());
    let real = real.trim_start_matches("//?/");
    let body = get(&site, "/").body;
    assert_eq!(body, format!("{real} {real}/themes/default index"));
    let warnings = site.warnings.join("\n");
    assert!(
        warnings.contains("config/config.yml: unknown setting"),
        "{warnings}"
    );
    assert!(!warnings.contains('\\'), "{warnings}");

    let out = tempfile::tempdir().unwrap();
    let report = build(root.path(), out.path(), None);
    assert_eq!(report.error, None);
    let skipped = report.skipped.iter().find(|page| page.what == "sub/deep/a");
    let file = skipped.and_then(|page| page.file.as_deref());
    assert_eq!(file, Some("content/sub/deep/a.md"));
    let json = report.to_json();
    assert!(!json.contains("\\\\") && !json.contains(real), "{json}");
}

/// Other ways to write the path of a folder: its real one, one in capitals and one with
/// `/`. The folder for temporary files on GitHub has a short name in its path, such as
/// `RUNNER~1`, so the real one is another there.
fn spellings(folder: &Path) -> Vec<PathBuf> {
    let given = folder.to_str().unwrap();
    let real = folder.canonicalize().unwrap();
    let real = real.to_str().unwrap().trim_start_matches(r"\\?\");
    [
        given,
        real,
        &given.to_uppercase(),
        &real.to_lowercase(),
        &given.replace('\\', "/"),
    ]
    .map(PathBuf::from)
    .to_vec()
}

/// Whatever way the folder is written, visitors and reports don't learn where it is.
#[test]
fn no_way_to_write_the_folder_is_in_a_page_or_a_report() {
    let list = "{% for p in pages %}[{{ p.id }}]{% endfor %}{{ content }}";
    let root = folder(&[
        ("themes/default/index.twig", list),
        ("themes/default/bad.twig", "\n{{ a matches 'x' }}"),
        ("config/config.yml", "odd: 1\ncontent_dir: content"),
        ("content/yaml.md", "---\nx: [\n---\n"),
        ("content/bad.md", "---\nTemplate: bad\n---\n"),
        ("content/none.md", "---\nTemplate: [none]\n---\n"),
        ("content/sub/deep.md", &">".repeat(2000)),
        ("content/fine.md", "[a](/nowhere) ![b](assets/none.png)"),
        ("plugins/Own.php", "<?php"),
        ("assets/a.png", "x"),
    ]);
    fs::write(root.path().join("content/latin.md"), b"a\n\xe9").unwrap();
    // It is in every spelling, in one case or another.
    let name = root.path().file_name().unwrap().to_str().unwrap();
    let is_named = |text: &str| text.to_lowercase().contains(&name.to_lowercase());
    for place in spellings(root.path()) {
        let site = Site::load(&place).unwrap_or_else(|e| panic!("{}: {e:#}", place.display()));
        let warnings = site.warnings.join("\n");
        assert!(!warnings.contains('\\'), "{warnings}");
        for (url, file) in [
            ("/yaml", "content/yaml.md:2"),
            ("/latin", "content/latin.md:2"),
            ("/sub/deep", "content/sub/deep.md:1"),
            ("/bad", "themes/default/bad.twig:2"),
            ("/none", "content/none.md"),
        ] {
            let page = get(&site, url);
            let error = page.error.unwrap_or_default();
            assert_eq!(page.status, 500, "{url}");
            assert!(error.contains(file), "{url}: {error}");
            for text in [&error, &page.body] {
                assert!(!is_named(text) && !text.contains('\\'), "{url}: {text}");
            }
        }

        let out = tempfile::tempdir().unwrap();
        let report = build(&place, out.path(), None);
        assert_eq!(report.error, None);
        assert_eq!(report.skipped.len(), 5, "{:?}", report.skipped);
        assert!(!is_named(&report.to_json()), "{}", report.to_json());

        let copy = tempfile::tempdir().unwrap();
        let copied = convert(&place, copy.path()).unwrap();
        let notes = copied.notes.join("\n");
        assert!(!notes.is_empty() && !is_named(&notes), "{notes}");

        // The site's own folder, by each of its names.
        for other in spellings(root.path()) {
            let out = other.join("out");
            let error = build(&place, &out, None).error.unwrap();
            assert!(error.contains("in the site's own folder"), "{error}");
            let error = format!("{:#}", convert(&place, &out).unwrap_err());
            assert!(error.contains("in the site's own folder"), "{error}");
            assert!(!out.exists());
        }
    }
}

/// Windows finds the settings there too.
#[test]
fn a_private_folder_in_another_case_stays_out_of_an_export() {
    let root = folder(&[("Config/a.yml", "site_title: Named"), ("Vendor/a.txt", "x")]);
    let out = tempfile::tempdir().unwrap();
    let report = build(root.path(), out.path(), None);
    assert_eq!(report.error, None);
    assert_eq!(report.title.as_deref(), Some("Named"));
    for name in ["Config", "Vendor", "Content", "Themes/default/index.twig"] {
        assert!(!out.path().join(name).exists(), "{name}");
    }
}

#[test]
fn an_address_that_can_be_no_file_is_noted() {
    let root = folder(&[(
        "config/a.yml",
        "alola_plugins: Redirects\nRedirects: {'old:page': /, old/con: /, fine: /}",
    )]);
    let out = tempfile::tempdir().unwrap();
    let report = build(root.path(), out.path(), None);
    assert_eq!(report.error, None);
    assert!(out.path().join("fine/index.html").is_file());
    assert!(!out.path().join("old").exists());
    let notes: String = report.notes.iter().map(|note| &*note.text).collect();
    for name in ["old:page", "old/con"] {
        assert!(
            notes.contains(&format!("no redirect from /{name}, as Windows")),
            "{notes}"
        );
    }
}

#[test]
fn the_commands_work_with_folders_of_windows() {
    let dir = tempfile::tempdir().unwrap();
    // Cargo puts the program's folder into PATH, where `alola` alone would do.
    let mut command = Command::new(env!("CARGO_BIN_EXE_alola"));
    let command = command.current_dir(dir.path()).env("PATH", "");
    let made = command.args(["new", r"a\my blog"]).output().unwrap();
    assert!(made.status.success(), "{made:?}");
    let said = String::from_utf8_lossy(&made.stdout);
    let program = env!("CARGO_BIN_EXE_alola");
    let command = format!(r#"    {program} serve --root "a\my blog""#);
    assert!(said.contains(&command), "{said}");
    for arguments in [
        &["convert", "--root", r"a\my blog", "--out", "copy"][..],
        &["build", "--root", "a/my blog", "--out", r".\one"],
        &["build", "--root", "copy", "--out", "two"],
    ] {
        let run = alola(dir.path(), arguments);
        assert!(run.status.success(), "{run:?}");
    }
    let page = |name: &str| fs::read(dir.path().join(name).join("blog/index.html")).unwrap();
    assert_eq!(page("one"), page("two"));

    for name in ["con", "a:b", "blog.", r"new\aux.txt"] {
        for arguments in [
            &["new", name][..],
            &["build", "--root", "copy", "--out", name],
            &["convert", "--root", "copy", "--out", name],
        ] {
            let run = alola(dir.path(), arguments);
            let said = String::from_utf8_lossy(&run.stderr);
            assert_eq!(run.status.code(), Some(1), "{name}: {said}");
            assert!(
                // Some versions of Windows refuse `con` before Alola does.
                said.contains("Windows can't have a folder")
                    || said.contains("cannot use con:")
                    // The drive `a:`, which isn't there.
                    || (name == "a:b" && said.contains("a:b")),
                "{name}: {said}"
            );
        }
    }
    assert!(!dir.path().join("new").exists());
    // The site's own folder, with another spelling.
    write(dir.path(), "copy/content/new.md", "x");
    let run = alola(
        dir.path(),
        &["build", "--root", "copy", "--out", r"COPY\out"],
    );
    let said = String::from_utf8_lossy(&run.stderr);
    assert!(said.contains("in the site's own folder"), "{said}");
}
