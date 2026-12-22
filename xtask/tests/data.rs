//! The files in `corpus/` fit together and fit Alola.

use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

use alola::site::{PageRequest, Site};
use tempfile::TempDir;
use xtask::corpus::{Corpus, Status, ThemeFiles};
use xtask::known::parse_known;
use xtask::markdown::{self, Case};
use xtask::pico::{Answer, HOST, PicoPages};
use xtask::report::Report;
use xtask::site::SampleSite;
use xtask::themes::{check_default, parse_themes};
use xtask::twig_cases;

fn root() -> PathBuf {
    let own = Path::new(env!("CARGO_MANIFEST_DIR"));
    own.parent().unwrap().to_owned()
}

/// Raise these when the Markdown gets better. Never lower them.
#[test]
fn markdown_gets_no_worse() {
    let cases = markdown::load(&root()).unwrap();
    println!("Markdown: {}", markdown::score(&cases));
    let count = |is: fn(&Case) -> bool| cases.iter().filter(|case| is(case)).count();
    let (same, exact) = (count(Case::is_same_page), count(Case::is_exact));
    assert_eq!(cases.len(), 104);
    assert!(same >= 69, "{same} are the same, and it was 69");
    assert!(exact >= 67, "{exact} are exactly the same, and it was 67");
}

#[test]
fn the_twig_cases_are_those_of_the_tests() {
    let file = fs::read_to_string(root().join(twig_cases::FILE)).unwrap_or_default();
    assert!(
        file == twig_cases::export().unwrap(),
        "{} is old; run `cargo xtask twig-cases`",
        twig_cases::FILE
    );
}

/// What the real Twig printed was recorded, so this needs no PHP. Alola's own
/// tests check that it prints the same.
#[test]
fn the_twig_cases_want_what_twig_prints() {
    let read = |name: &str| -> serde_json::Value {
        let text = fs::read_to_string(root().join("corpus/twig").join(name)).unwrap();
        serde_json::from_str(&text).unwrap()
    };
    let (cases, twig) = (read("cases.json"), read("twig.json"));
    let cases = cases["cases"].as_array().unwrap();
    let answers = twig["answers"].as_array().unwrap();
    assert_eq!(
        cases.len(),
        answers.len(),
        "make twig.json anew with run.php"
    );
    for (case, answer) in cases.iter().zip(answers) {
        let files = &case["files"];
        let is_same = files == &answer["files"] && case["autoescape"] == answer["autoescape"];
        assert!(is_same, "make twig.json anew with run.php: {files}");
        assert_eq!(case["wanted"], answer["twig"], "{files}");
    }
}

#[test]
fn the_lists_can_be_read() {
    let corpus = root().join("corpus");
    let read = |name: &str| fs::read_to_string(corpus.join(name)).unwrap();
    let themes = parse_themes(&read("themes.txt")).unwrap();
    check_default(&themes).unwrap();
    let known = parse_known(&read("known-differences.json")).unwrap();
    let site = SampleSite::load(&corpus.join("sites/demo")).unwrap();
    for known in known {
        let is_there = site.pages.iter().any(|page| page.url == known.page);
        assert!(is_there, "pages.txt has no {}", known.page);
    }
}

/// The files of the sample site as pages are named, such as `guides/first`.
fn page_files(dir: &Path, before: &str, out: &mut BTreeSet<String>) {
    for entry in fs::read_dir(dir).unwrap() {
        let entry = entry.unwrap();
        let name = format!("{before}{}", entry.file_name().to_str().unwrap());
        if entry.path().is_dir() {
            page_files(&entry.path(), &format!("{name}/"), out);
        } else {
            out.insert(name.strip_suffix(".md").unwrap().to_owned());
        }
    }
}

/// So that no page is written and then forgotten in `pages.txt`.
#[test]
fn each_page_of_the_sample_site_is_asked_for() {
    let site = SampleSite::load(&root().join("corpus/sites/demo")).unwrap();
    let mut files = BTreeSet::new();
    page_files(&site.dir.join("content"), "", &mut files);
    let tree = alola::content::ContentTree::scan(&site.dir.join("content"), ".md").unwrap();
    for page in &site.pages {
        if let alola::content::Resolution::Page(file) = tree.resolve(&page.url) {
            files.remove(&file.id);
        }
    }
    // These are never pages by themselves.
    let rest: Vec<&str> = files.iter().map(String::as_str).collect();
    assert_eq!(
        rest,
        [
            "404",
            "_drafts/plan",
            "_meta",
            "_private",
            "both",
            "guides/404"
        ]
    );
}

/// Alola can make every page of the sample site, with Pico's default theme and
/// with ours.
#[test]
fn the_sample_site_works() {
    let site = SampleSite::load(&root().join("corpus/sites/demo")).unwrap();
    let stage = tempfile::tempdir().unwrap();
    let theme = |name: &str, dir: PathBuf| ThemeFiles {
        name: name.into(),
        dir,
        commit: None,
        is_own: true,
        by_name: false,
        notes: Vec::new(),
    };
    let themes = [
        theme(
            "default",
            root().join("tests/fixtures/site_basic/themes/default"),
        ),
        theme("demo", site.dir.join("themes/demo")),
    ];
    let corpus = Corpus {
        site,
        cache: stage.path().to_owned(),
        known: Vec::new(),
    };
    let (text, is_fine) = corpus.alola_only(&themes).unwrap();
    assert!(is_fine, "{text}");
    // Ours uses all of its templates, so it can pass.
    assert!(!text.contains("no page uses"), "{text}");
}

/// The real sample site with themes made here.
struct World {
    dir: TempDir,
}

/// Alola in the place of Pico, with what Pico does on purpose in another way.
struct AsPico {
    sites: HashMap<String, Site>,
    has_its_ways: bool,
}

/// What Alola says about the page that can't be read, and what Pico says.
const OWN_WORDS: &str = "invalid YAML: invalid indentation in quoted scalar";
const PICO_WORDS: &str = "Malformed inline YAML string: \"No end\".";

impl PicoPages for AsPico {
    fn about(&self) -> anyhow::Result<serde_json::Value> {
        Ok(serde_json::Value::Null)
    }

    fn page(&self, theme: &str, url: &str) -> anyhow::Result<Answer> {
        let (path, query) = url
            .split_once('?')
            .map_or((url, None), |(p, q)| (p, Some(q)));
        let got = self.sites[theme].handle(&PageRequest {
            path: path.into(),
            query: query.map(str::to_owned),
            host: HOST.into(),
            https: false,
        });
        let mut answer = Answer {
            status: got.status,
            body: got.body,
        };
        if self.has_its_ways && url == "/broken" {
            answer.body = format!("Symfony\\Component\\Yaml\\ParseException: {PICO_WORDS}");
        } else if self.has_its_ways {
            let escaped = PICO_WORDS.replace('"', "&quot;");
            answer.body = answer.body.replace(OWN_WORDS, &escaped);
        }
        if self.has_its_ways && url == "/404" {
            answer.status = 200;
        } else if self.has_its_ways && url.contains("/_") {
            let link = format!("<link rel=\"canonical\" href=\"http://{HOST}{url}\" />");
            answer.body = answer.body.replacen("<link", &format!("{link}\n<link"), 1);
        }
        Ok(answer)
    }
}

impl World {
    fn new() -> World {
        let dir = tempfile::tempdir().unwrap();
        World { dir }
    }

    /// Pico's default theme with these files added or replaced. `side` is for
    /// whom it is.
    fn theme(&self, side: &str, name: &str, files: &[(&str, &str)]) -> ThemeFiles {
        let dir = self.dir.path().join(side).join(name);
        fs::create_dir_all(&dir).unwrap();
        let from = root().join("tests/fixtures/site_basic/themes/default");
        for file in ["index.twig", "pico-theme.yml"] {
            fs::copy(from.join(file), dir.join(file)).unwrap();
        }
        for (file, text) in files {
            fs::write(dir.join(file), text).unwrap();
        }
        ThemeFiles {
            name: name.into(),
            dir,
            commit: None,
            is_own: false,
            by_name: false,
            notes: Vec::new(),
        }
    }

    fn corpus(&self, side: &str) -> Corpus {
        let known = fs::read_to_string(root().join("corpus/known-differences.json")).unwrap();
        Corpus {
            site: SampleSite::load(&root().join("corpus/sites/demo")).unwrap(),
            cache: self.dir.path().join(format!("{side}-cache")),
            known: parse_known(&known).unwrap(),
        }
    }

    fn pico(&self, themes: &[ThemeFiles]) -> AsPico {
        let staged = self.corpus("pico").prepare(themes).unwrap();
        let site = |staged: &xtask::site::Staged| Site::load(&staged.root).unwrap();
        let names = themes.iter().map(|theme| theme.name.clone());
        AsPico {
            sites: names.zip(staged.iter().map(site)).collect(),
            has_its_ways: true,
        }
    }

    /// One theme, which Pico has with other files than Alola.
    fn run(&self, name: &str, pico: &[(&str, &str)], alola: &[(&str, &str)]) -> Report {
        let pico = self.pico(&[self.theme("pico", name, pico)]);
        let theme = self.theme("alola", name, alola);
        self.corpus("alola").run(&[theme], &pico).unwrap()
    }
}

#[test]
fn a_perfect_theme_passes() {
    let world = World::new();
    for name in ["default", "other"] {
        let report = world.run(name, &[], &[]);
        assert_eq!(report.themes[0].status, Status::Pass, "{}", report.table());
        assert_eq!(report.fault(), None);
        let json = report.json();
        assert_eq!(json["core"]["pass"], 1);
        // Where Alola differs on purpose is no page of the themes.
        for page in ["/404", "/_private", "/_drafts/plan"] {
            assert!(report.themes[0].pages.iter().all(|p| p.url != page));
        }
        // Only Pico's own theme shows it.
        let checked = json["on_purpose"].as_array().unwrap();
        assert_eq!(checked.len(), if name == "default" { 3 } else { 0 });
        assert!(checked.iter().all(|page| page["as_expected"] == true));
    }
    let table = world.run("default", &[], &[]).table();
    let (score, purpose) = (table.find("Core score"), table.find("/_drafts/plan"));
    assert!(score.is_some() && score < purpose, "{table}");
    assert!(!table.contains("UNEXPECTED"), "{table}");
}

#[test]
fn an_unused_template_is_no_plain_pass() {
    let world = World::new();
    let files = [("_never.twig", "x")];
    let report = world.run("t", &files, &files);
    assert_eq!(
        report.themes[0].status,
        Status::PartlyTested,
        "{}",
        report.table()
    );
    assert_eq!(report.themes[0].unused, ["_never.twig"]);
}

/// On both sides it has nothing to show, so there is nothing to compare.
#[test]
fn a_template_with_macros_only_is_unused() {
    let world = World::new();
    let files = [("macros.twig", "{% macro a() %}x{% endmacro %}\n")];
    let report = world.run("t", &files, &files);
    assert_eq!(
        report.themes[0].status,
        Status::PartlyTested,
        "{}",
        report.table()
    );
    assert_eq!(report.themes[0].unused, ["macros.twig"]);
    // If only one of them shows nothing, they differ.
    let report = world.run("t", &files, &[("macros.twig", "<p>x</p>")]);
    assert_eq!(report.themes[0].status, Status::Diff);
    let report = world.run("t", &[("macros.twig", "<p>x</p>")], &files);
    assert_eq!(report.themes[0].status, Status::Diff);
}

#[test]
fn what_is_on_purpose_is_checked_with_the_default_theme() {
    let world = World::new();
    let theme = || world.theme("pico", "default", &[]);
    let mut pico = world.pico(&[theme()]);
    // Then Alola says something about Pico that isn't true.
    pico.has_its_ways = false;
    let report = world.corpus("alola").run(&[theme()], &pico).unwrap();
    assert_eq!(report.themes[0].status, Status::Pass);
    let fault = report.fault().unwrap();
    assert!(
        fault.contains("/404") && fault.contains("/_private"),
        "{fault}"
    );
    let table = report.table();
    assert_eq!(table.matches("UNEXPECTED").count(), 3, "{table}");

    // Something more than what is known is as wrong.
    let nav = "{{ content }}<p>{% if not current_page %}lost{% endif %}</p>";
    let index = fs::read_to_string(theme().dir.join("index.twig")).unwrap();
    let index = index.replace("{{ content }}", nav);
    let report = world.run("default", &[("index.twig", &index)], &[]);
    assert_eq!(report.table().matches("UNEXPECTED").count(), 3);
}

/// Alola lacks a part of the theme which is next to the page's text.
#[test]
fn a_theme_with_a_missing_part_does_not_differ_in_markdown_only() {
    let page = |main: &str| {
        format!("<!DOCTYPE html><html><head><title>t</title></head><body>{main}</body></html>")
    };
    let world = World::new();
    for (pico, alola) in [
        (
            "<main><nav>N</nav>{{ content }}</main>",
            "<main>{{ content }}</main>",
        ),
        (
            "<main>\n<nav>N</nav>\n{{ content }}\n</main>",
            "<main>\n{{ content }}\n</main>",
        ),
        (
            "<main>{{ content }}<footer>F</footer></main>",
            "<main>{{ content }}</main>",
        ),
        (
            "<main><p>N</p>{{ content }}</main>",
            "<main>{{ content }}</main>",
        ),
    ] {
        let report = world.run(
            "t",
            &[("index.twig", &page(pico))],
            &[("index.twig", &page(alola))],
        );
        let json = report.json();
        assert_eq!(
            json["core"]["markdown_only"],
            0,
            "{pico}: {}",
            report.table()
        );
        assert!(json["themes"][0]["kinds"]["markdown"].is_null(), "{pico}");
    }
}

/// Pico can make the page of one template, but none of the site.
#[test]
fn a_theme_that_pico_only_shows_a_template_of_has_no_score() {
    let world = World::new();
    let files = [("index.twig", "{{ [1] }}"), ("feed.twig", "<p>x</p>")];
    let report = world.run("t", &files, &files);
    let json = report.json();
    let status = &json["themes"][0]["status"];
    assert_eq!(status, "not_scored", "{}", report.table());
}

/// The messages about the broken page are not compared, also where a theme shows
/// them. But both have to show one.
#[test]
fn the_words_about_a_broken_page_are_no_difference() {
    let world = World::new();
    let index = |shown: &str| {
        format!(
            "<!DOCTYPE html><title>t</title><body>{{% for page in pages %}}\
             {{% if page.meta.YAML_ParseError %}}<p title=\"{shown}\">In {{{{ page.id }}}}, {shown}</p>\
             {{% endif %}}{{% endfor %}}{{{{ content }}}}"
        )
    };
    let words = index("{{ page.meta.YAML_ParseError }}");
    let report = world.run("t", &[("index.twig", &words)], &[("index.twig", &words)]);
    assert_eq!(report.themes[0].status, Status::Pass, "{}", report.table());
    for (pico, alola) in [
        (&words, &index("")),
        (&index(""), &words),
        (&words, &index("no")),
    ] {
        let report = world.run("t", &[("index.twig", pico)], &[("index.twig", alola)]);
        assert_eq!(report.themes[0].status, Status::Diff, "{}", report.table());
    }
}

/// Otherwise they push pages of the sample site out of a list of the newest.
#[test]
fn pages_for_templates_come_after_all_with_a_date() {
    let world = World::new();
    let theme = world.theme("alola", "t", &[("post.twig", "x")]);
    let staged = world.corpus("alola").prepare(&[theme]).unwrap();
    let site = Site::load(&staged[0].root).unwrap();
    let is_added = |page: &alola::content::Page| page.id.starts_with("corpus-templates/");
    let added = site.pages.iter().position(is_added).unwrap();
    let dated = site
        .pages
        .iter()
        .rposition(|p| p.time.is_some() && !is_added(p));
    assert!(added > dated.unwrap(), "{added} {dated:?}");
}

/// With an empty `body`, pages can still differ elsewhere.
#[test]
fn an_empty_template_page_is_compared_all_the_same() {
    let world = World::new();
    let layout =
        |title: &str| format!("<title>{title}</title><body>{{% block a %}}{{% endblock %}}");
    let redirect = |to: &str| format!("<meta http-equiv='refresh' content='0; url={to}'>");
    for (pico, alola) in [
        (layout("PICO"), layout("ALOLA")),
        (redirect("/a"), redirect("/b")),
        ("<body class='a'>".into(), "<body class='b'>".into()),
    ] {
        let report = world.run("t", &[("post.twig", &pico)], &[("post.twig", &alola)]);
        assert_eq!(report.themes[0].status, Status::Diff, "{}", report.table());
        assert!(report.themes[0].detail.contains("template-post"), "{pico}");
        // The same on both sides is no use of the template.
        let report = world.run("t", &[("post.twig", &pico)], &[("post.twig", &pico)]);
        assert_eq!(report.themes[0].status, Status::PartlyTested, "{pico}");
        assert_eq!(report.themes[0].unused, ["post.twig"]);
    }
}

/// Also if Pico has a page that it can't make.
#[test]
fn a_page_that_pico_can_not_make_hides_no_broken_theme() {
    let world = World::new();
    let bad = ("bad.twig", "{{ [1] }}");
    let report = world.run("t", &[bad], &[bad, ("index.twig", "{{ a")]);
    let json = report.json();
    assert_eq!(json["themes"][0]["kinds"]["pico_error"], 1);
    assert_eq!(json["themes"][0]["pages"]["same"], 0, "{}", report.table());
}

/// A page that is meant to fail says nothing if the theme fails.
#[test]
fn a_theme_that_alola_can_not_use_has_no_page_that_is_the_same() {
    let world = World::new();
    let strict = "api_version: 3\ntwig_config: {strict_variables: true}";
    for bad in [("pico-theme.yml", strict), ("index.twig", "{{ a")] {
        let report = world.run("default", &[], &[bad]);
        let json = report.json();
        let theme = &json["themes"][0];
        assert_eq!(theme["status"], "translate_error");
        assert_eq!(theme["pages"]["same"], 0, "{}", report.table());
        assert_eq!(theme["kinds"]["alola_error"], theme["pages"]["total"]);
        // It isn't Pico's fault.
        let fault = report.fault().unwrap_or_default();
        assert!(!fault.contains("Pico can't"), "{fault}");
    }
}

#[test]
fn the_default_theme_has_to_be_there() {
    let list = fs::read_to_string(root().join("corpus/themes.txt")).unwrap();
    let error = |list: &str| {
        check_default(&parse_themes(list).unwrap())
            .unwrap_err()
            .to_string()
    };
    let renamed = list.replace("\ndefault ", "\npico ");
    assert_ne!(renamed, list);
    let other = list.replace("picocms/pico-theme", "someone/else");
    for list in ["", &renamed, &other] {
        let error = error(list);
        assert!(
            error.contains("\"default\"") && error.contains("pico-theme"),
            "{error}"
        );
    }
}
