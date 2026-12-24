use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use super::*;

/// The listed themes that are in this repository.
fn own(name: &str) -> Option<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    [
        "",
        "examples/journal",
        "examples/portfolio",
        "examples/techblog",
    ]
    .iter()
    .map(|folder| root.join(folder).join("themes").join(name))
    .find(|folder| folder.is_dir())
}

fn files(folder: &Path, into: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(folder).unwrap().flatten() {
        match entry.file_type().unwrap() {
            kind if kind.is_dir() => files(&entry.path(), into),
            _ => into.push(entry.path()),
        }
    }
}

/// The text of all templates of a theme.
fn templates(theme: &Path) -> String {
    let mut all = Vec::new();
    files(theme, &mut all);
    all.iter()
        .filter(|path| {
            path.extension()
                .is_some_and(|end| end == "twig" || end == "html")
        })
        .map(|path| String::from_utf8_lossy(&fs::read(path).unwrap()).into_owned() + "\n")
        .collect()
}

/// Whether `.name` or `['name']` is in the text, or also `"name"` with `bare`.
fn is_read(text: &str, name: &str) -> bool {
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let dotted = text
        .match_indices(&format!(".{name}"))
        .any(|(at, found)| !text[at + found.len()..].starts_with(word));
    dotted
        || [format!("['{name}']"), format!("[\"{name}\"]")]
            .iter()
            .any(|quoted| text.contains(quoted))
}

fn check_names(theme: &str, field: &Field, text: &str) {
    for part in field.name.split('.') {
        assert!(is_read(text, part), "{theme}: {} isn't read", field.name);
    }
    if let Kind::List { shape, fields } = &field.kind {
        // The keys and values of a map, and a plain list, have no names of their own.
        let named = match shape {
            Shape::Rows => &fields[..],
            Shape::Map if fields.len() > 2 => &fields[1..],
            _ => &[],
        };
        for field in named {
            check_names(theme, field, text);
        }
    }
}

/// The headers that the theme registers, as (label, name).
fn registered(theme: &Path) -> Vec<(String, String)> {
    let yml = fs::read_to_string(theme.join("pico-theme.yml")).unwrap_or_default();
    let mut lines = yml.lines().skip_while(|line| !line.starts_with("meta:"));
    lines.next();
    lines
        .take_while(|line| line.is_empty() || line.starts_with([' ', '#']))
        .filter_map(|line| {
            let line = line.split(" #").next()?.trim();
            let (label, name) = line.split_once(':')?;
            (!line.starts_with('#')).then(|| (label.trim().to_owned(), name.trim().to_owned()))
        })
        .collect()
}

fn check_against(name: &str, folder: &Path) {
    let text = templates(folder);
    let registered = registered(folder);
    assert_eq!(offers(name, folder), listed(name).unwrap(), "{name}");
    for offer in listed(name).unwrap().options {
        check_names(name, &offer.field, &text);
        let header = matches!(offer.store, Store::Header | Store::HeaderOf(_));
        let wanted: HashSet<&str> = registered
            .iter()
            .filter(|(label, key)| header && *key == offer.field.name && label != key)
            .map(|(label, _)| label.as_str())
            .collect();
        let also: HashSet<&str> = offer.also.iter().map(String::as_str).collect();
        assert_eq!(also, wanted, "{name}: other names of {}", offer.field.name);
    }
}

/// The name of each theme in a list, and its other lines.
fn blocks(text: &str) -> Vec<(&str, Vec<&str>)> {
    let mut blocks: Vec<(&str, Vec<&str>)> = Vec::new();
    for line in text
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
    {
        match line.strip_prefix("theme ").filter(|l| !l.starts_with('|')) {
            Some(name) => blocks.push((name, Vec::new())),
            None => blocks.last_mut().unwrap().1.push(line),
        }
    }
    blocks
}

#[test]
fn every_listed_theme_is_described() {
    let described = parse(LIST).unwrap();
    let names: Vec<&str> = described.iter().map(|(name, _)| name.as_str()).collect();
    let listed: Vec<&str> = alola::themes::all()
        .iter()
        .map(|theme| theme.name)
        .collect();
    let described: HashSet<&str> = names.iter().copied().collect();
    assert_eq!(names.len(), described.len(), "a theme is there twice");
    assert_eq!(described, listed.into_iter().collect());
}

#[test]
fn nothing_is_said_of_exactly_the_themes_without_options() {
    for (name, lines) in blocks(LIST) {
        let says_nothing = lines == ["nothing"];
        assert_eq!(
            listed(name).unwrap().options.is_empty(),
            says_nothing,
            "{name}"
        );
    }
}

fn check_field(theme: &str, field: &Field) {
    let what = format!("{theme}: {}", field.name);
    for text in [&field.name, &field.label, &field.help] {
        assert!(!text.is_empty() && text.trim() == text, "{what}");
    }
    assert!(
        !field.help.contains('!') && !field.label.contains('!'),
        "{what}"
    );
    assert!(field.help.ends_with('.'), "{what}");
    match &field.kind {
        Kind::Number {
            min: Some(min),
            max: Some(max),
        } => assert!(min < max, "{what}"),
        Kind::Choice(choices) => {
            let different: HashSet<_> = choices.iter().collect();
            assert_eq!(different.len(), choices.len(), "{what}");
            assert!(
                choices.iter().all(|c| !c.is_empty() && c.trim() == c),
                "{what}"
            );
        }
        Kind::List { shape, fields } => {
            let enough = match shape {
                Shape::Values => fields.len() == 1,
                Shape::Map => fields.len() >= 2,
                Shape::Rows | Shape::Table => !fields.is_empty(),
            };
            assert!(enough, "{what}: fields");
            let names: HashSet<_> = fields.iter().map(|field| &field.name).collect();
            assert_eq!(names.len(), fields.len(), "{what}");
            for field in fields {
                check_field(theme, field);
            }
        }
        _ => {}
    }
}

#[test]
fn kinds_and_limits_are_sound() {
    for (theme, offers) in parse(LIST).unwrap() {
        assert!(!offers.guessed);
        let mut names = HashSet::new();
        for offer in &offers.options {
            check_field(&theme, &offer.field);
            assert!(!offer.places.is_empty(), "{theme}");
            if let Store::HeaderOf(file) = &offer.store {
                assert!(!file.is_empty(), "{theme}");
            }
            // The same name may differ between a page and a post, but not twice in one.
            for place in &offer.places {
                assert!(
                    names.insert((offer.field.name.clone(), *place)),
                    "{theme}: {} twice",
                    offer.field.name
                );
            }
        }
    }
}

#[test]
fn a_wrong_line_is_refused() {
    for text in [
        "page | a | text | A | A.",
        "theme x\npage | a | shape | A | A.",
        "theme x\nwhere | a | text | A | A.",
        "theme x\npage | a | text | A",
        "theme x\n. a | text | A | A.",
        "theme x\npage | a | text | A | A.\n. b | text | B | B.",
        "theme x\npage | a | number 1 | A | A.",
    ] {
        assert!(parse(text).is_err(), "{text}");
    }
}

#[test]
fn our_themes_read_what_is_described() {
    let mut checked = 0;
    for theme in alola::themes::all() {
        if let Some(folder) = own(theme.name) {
            check_against(theme.name, &folder);
            checked += 1;
        }
    }
    assert_eq!(checked, 12);
}

/// The other themes aren't in the repository. Run this with the cache of `cargo xtask`:
///
///     ALOLA_THEME_CACHE=…/corpus/cache.nosync cargo test -p alola-admin -- --ignored
#[test]
#[ignore = "needs the themes, in ALOLA_THEME_CACHE"]
fn pico_themes_read_what_is_described() {
    let cache = std::env::var_os("ALOLA_THEME_CACHE").expect("ALOLA_THEME_CACHE");
    let folders: Vec<PathBuf> = fs::read_dir(Path::new(&cache).join("themes"))
        .unwrap()
        .flatten()
        .map(|entry| entry.path())
        .collect();
    let list = include_str!("../../../src/themes/list.txt");
    let mut checked = 0;
    for (name, lines) in blocks(list) {
        if own(name).is_some() {
            continue;
        }
        let commit = lines.iter().find_map(|line| line.strip_prefix("commit "));
        let start = format!("{name}-{}", commit.unwrap());
        let folder = folders
            .iter()
            .find(|folder| {
                let of = folder.file_name().unwrap().to_string_lossy();
                of.starts_with(&start)
            })
            .unwrap_or_else(|| panic!("{name} isn't in the cache"));
        check_against(name, &folder.join("files"));
        checked += 1;
    }
    assert_eq!(checked, 68);
}

fn theme(files: &[(&str, &[u8])]) -> tempfile::TempDir {
    let folder = tempfile::tempdir().unwrap();
    for (name, bytes) in files {
        let path = folder.path().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }
    folder
}

fn found(offers: &Offers) -> Vec<(&str, Store)> {
    offers
        .options
        .iter()
        .map(|offer| (offer.field.name.as_str(), offer.store.clone()))
        .collect()
}

#[test]
fn an_unlisted_theme_is_read() {
    let index = br#"
        {% set own = config.theme_config|default({}) %}
        {% set one = config.theme_config.accent %}
        {{ meta.Subtitle }} {{ meta['OG Image'] }} {{ meta.title }} {{ meta.Template }}
        {{ page.meta.summary|upper }} {{ pages["_meta"].meta.logo }}
        {{ pages.index.meta.banner }} {{ own.motto }} {{ one.not_a_setting }}
        {{ config.theme_config['accent-colour'] }} {{ own.motto }}
        {# {{ meta.in_a_comment }} #}
        <script>meta.in_a_script = 1;</script> {{ meta.method() }} {{ metadata.x }}
    "#;
    let folder = theme(&[
        ("index.twig", index),
        ("parts/a/side.html", b"{% if meta.mood %}{% endif %}"),
        ("style.css", b"{{ meta.from_css }}"),
    ]);
    let offers = offers("mine", folder.path());
    assert!(offers.guessed);
    let of = |file: &str| Store::HeaderOf(file.to_owned());
    let mut names = found(&offers);
    names.sort_by_key(|(name, _)| *name);
    assert_eq!(
        names,
        [
            ("OG Image", Store::Header),
            ("Subtitle", Store::Header),
            ("accent", Store::ThemeConfig),
            ("accent-colour", Store::ThemeConfig),
            ("banner", of("index")),
            ("logo", of("_meta")),
            ("mood", Store::Header),
            ("motto", Store::ThemeConfig),
            ("summary", Store::Header),
        ]
    );
    assert!(offers.options.iter().all(|o| o.field.kind == Kind::Text));
    assert_eq!(offers.at(Place::Site).count(), 5);
    assert_eq!(offers.at(Place::Post).count(), 4);
}

#[test]
fn a_version_of_its_own_offers_only_what_it_reads() {
    let all = listed("silt").unwrap().options.len();
    let index = br#"<style>.footer { color: red }</style> {# {{ meta.wind }} #}
        {{ {"a": {"b": "}}"}}|x ~ meta.tide }} {{ config.theme_config['author'] }}"#;
    let folder = theme(&[("index.twig", index)]);
    let offers = offers("silt", folder.path());
    assert!(!offers.guessed && all > 2);
    assert_eq!(
        found(&offers),
        [("author", Store::ThemeConfig), ("tide", Store::Header)]
    );
    // One that isn't there yet, or can't be read, has all.
    assert_eq!(
        super::offers("silt", Path::new("/nowhere")).options.len(),
        all
    );
}

#[test]
fn a_listed_theme_is_not_read() {
    let folder = theme(&[("index.twig", b"{{ meta.other }}")]);
    let offers = offers("boney", folder.path());
    assert_eq!(offers, Offers::default());
}

#[test]
fn odd_files_do_no_harm() {
    let many: String = (0..500).map(|n| format!("{{{{ meta.n{n} }}}}")).collect();
    let large = "{{ meta.too_large }}".repeat(20_000);
    let long = format!("{{{{ meta.{} }}}}", "a".repeat(1000));
    let folder = theme(&[
        (
            "a.twig",
            b"{{ meta. }} {{ meta[ }} {{ meta[' }} {{ meta['']}} {% {{ {# {",
        ),
        (
            "b.twig",
            b"\xff\xfe{{ meta.\xc3 }} {{ meta.\xc3\xa9 }} {{ meta.0 }} \0",
        ),
        (
            "c.twig",
            "{{ é.meta.é }} {{ ]meta.x_y }} {{ meta[é] }}".as_bytes(),
        ),
        ("d.twig", large.as_bytes()),
        ("e.twig", long.as_bytes()),
        ("f.twig", many.as_bytes()),
        ("1/2/3/4/5/deep.twig", b"{{ meta.too_deep }}"),
        (".git/x.twig", b"{{ meta.hidden_folder }}"),
    ]);
    let offers = read(folder.path());
    assert_eq!(offers.options.len(), 100);
    assert_eq!(offers.options[0].field.name, "x_y");
    for name in ["too_large", "too_deep", "hidden_folder"] {
        assert!(offers.options.iter().all(|o| o.field.name != name));
    }
    assert!(read(&folder.path().join("not there")).options.is_empty());
    assert!(read(&folder.path().join("a.twig")).options.is_empty());
}

#[cfg(unix)]
#[test]
fn links_are_not_followed() {
    use std::os::unix::fs::symlink;

    let outside = theme(&[("secret.twig", b"{{ meta.secret }}")]);
    let folder = theme(&[("index.twig", b"{{ meta.own }}")]);
    symlink(outside.path(), folder.path().join("folder")).unwrap();
    symlink(
        outside.path().join("secret.twig"),
        folder.path().join("file.twig"),
    )
    .unwrap();
    symlink(folder.path(), folder.path().join("round")).unwrap();
    assert_eq!(found(&read(folder.path())), [("own", Store::Header)]);
}

#[test]
fn the_page_gets_all_of_it() {
    let value = to_json(&listed("freelancer-pico").unwrap());
    let options = value["options"].as_array().unwrap();
    let named = |name: &str| options.iter().find(|o| o["name"] == name).unwrap();
    assert_eq!(named("header.avatar")["file"], "index.md");
    assert_eq!(named("about.actions")["fields"][4]["kind"], "choice");
    let noir = to_json(&listed("pico-theme-noir").unwrap());
    assert_eq!(noir["options"][1]["default"], true);
    assert_eq!(noir["options"][0]["store"], "theme_config");
}
