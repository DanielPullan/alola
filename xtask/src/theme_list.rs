//! Writes `src/themes/list.txt`, the themes that `alola theme` offers.

use std::fmt::Write;
use std::fs::{self, File};
use std::path::Path;

use alola::fetch::sha256;
use anyhow::{Context, Result, anyhow, bail};

use crate::fetch::{Fetcher, Limits, is_licence};
use crate::themes::{Theme, parse_themes};

/// The endings of files that a page can need, and of texts about the theme. All
/// others stay behind: sources of style sheets, build files, PHP and so on.
const WANTED: [&str; 21] = [
    "css", "eot", "gif", "htc", "htm", "html", "ico", "jpeg", "jpg", "js", "otf", "png", "svg",
    "ttf", "twig", "txt", "webp", "woff", "woff2", "yaml", "yml",
];

/// Scripts that only build the theme.
const BUILD: [&str; 2] = ["gruntfile.js", "gulpfile.js"];

/// Folders at the top of a theme with pages to try it.
const DEMO: [&str; 4] = ["content", "content-sample", "docs", "node_modules"];

const HEAD: &str = "\
# The themes that `alola theme` offers, with the files that were tried.
# `cargo xtask theme-list` writes this from corpus/themes.txt,
# corpus/more-themes.txt and docs/themes.md. Don't change it by hand.
";

/// `cache` has the themes that were fetched before.
pub fn write(root: &Path, cache: &Path) -> Result<()> {
    let page = fs::read_to_string(root.join("docs/themes.md"))?;
    let read = |list: &str| {
        let text = fs::read_to_string(root.join("corpus").join(list))?;
        parse_themes(&text).with_context(|| format!("corpus/{list}"))
    };
    let (public, ours) = (read("themes.txt")?, read("more-themes.txt")?);
    let fetcher = Fetcher {
        cache: cache.to_owned(),
        protocol: "https",
        limits: Limits::default(),
    };
    let mut credits = credits(&page)?;
    credits.sort_by_key(|credit| credit.name.to_lowercase());
    let mut out = HEAD.to_owned();
    for credit in &credits {
        let mut themes = public.iter().chain(&ours);
        let theme = themes.find(|theme| theme.name == credit.name);
        let theme = theme.with_context(|| {
            format!(
                "{} is in docs/themes.md, and in no list of corpus/",
                credit.name
            )
        })?;
        let files = fetcher.fetch(theme)?.dir;
        let is_ours = ours.contains(theme);
        add(&mut out, theme, credit, is_ours, &files, &fetcher)
            .with_context(|| format!("the theme \"{}\"", theme.name))?;
    }
    fs::write(root.join("src/themes/list.txt"), out)?;
    println!("{} themes are in src/themes/list.txt", credits.len());
    Ok(())
}

/// What the page of themes says about one.
#[derive(Debug, Default, PartialEq)]
struct Credit {
    name: String,
    author: String,
    original: Option<String>,
    licence: Option<String>,
}

fn credits(page: &str) -> Result<Vec<Credit>> {
    let cells = page.split("<td ").skip(1);
    let read = |cell: &str| {
        let line = |start: &str| cell.split(['\n']).find_map(|line| line.strip_prefix(start));
        let (author, original) = {
            let line = line("By ")?;
            match line.split_once("<br>Original design: ") {
                Some((author, original)) => (author, Some(without_tags(original))),
                None => (line, None),
            }
        };
        let licence = line("Licence: ")?.split("<br>").next()?;
        Some(Credit {
            name: without_tags(line("<b>")?),
            author: without_tags(author),
            original,
            licence: (!licence.starts_with("none stated")).then(|| without_tags(licence)),
        })
    };
    let read = |cell| read(cell).ok_or_else(|| anyhow!("docs/themes.md: can't read <td {cell}"));
    cells.map(read).collect()
}

fn without_tags(html: &str) -> String {
    let mut parts = html.split('<');
    let mut text = parts.next().unwrap_or("").to_owned();
    for part in parts {
        text += part.split_once('>').map_or("", |(_, after)| after);
    }
    text.trim().to_owned()
}

fn add(
    out: &mut String,
    theme: &Theme,
    credit: &Credit,
    is_ours: bool,
    files: &Path,
    fetcher: &Fetcher,
) -> Result<()> {
    let repository = theme.url.strip_prefix("https://github.com/");
    let repository = repository.context("it isn't on GitHub")?;
    writeln!(out, "\ntheme {}", theme.name)?;
    writeln!(out, "author {}", credit.author)?;
    for (key, value) in [("original", &credit.original), ("licence", &credit.licence)] {
        if let Some(value) = value {
            writeln!(out, "{key} {value}")?;
        }
    }
    if is_ours {
        writeln!(out, "made-for-alola yes")?;
    }
    let repository = repository.strip_suffix(".git").unwrap_or(repository);
    writeln!(out, "repository {repository}")?;
    writeln!(out, "commit {}", theme.commit)?;
    if let Some(folder) = &theme.folder {
        writeln!(out, "folder {folder}")?;
    }
    let mut paths = Vec::new();
    look(files, "", &mut paths)?;
    paths.retain(|path| is_wanted(path));
    paths.sort();
    if paths.is_empty() {
        bail!("it has no files");
    }
    let about = |file: &Path| -> Result<String> {
        let hash = sha256(&mut File::open(file)?)?;
        Ok(format!("{hash} {}", file.metadata()?.len()))
    };
    for path in &paths {
        writeln!(out, "file {} {path}", about(&files.join(path))?)?;
    }
    if theme.folder.is_some() && !has_licence(&paths) {
        let folder = fetcher.licences(theme)?;
        let mut names = Vec::new();
        look(&folder, "", &mut names)?;
        names.sort();
        if let [name, others @ ..] = &names[..] {
            if !others.is_empty() {
                println!("{}: of {names:?}, the first is taken", theme.name);
            }
            let about = about(&folder.join(name))?;
            writeln!(out, "top {about} {} {name}", saved_as(name))?;
            if credit.licence.is_none() {
                println!("{} has {name}, and docs/themes.md states none", theme.name);
            }
        }
    }
    Ok(())
}

/// Whether the theme's own folder has one. That of a font is another matter.
fn has_licence(paths: &[String]) -> bool {
    paths.iter().any(|path| is_licence(path))
}

/// The name in the theme's folder of a licence from the top of the repository.
fn saved_as(name: &str) -> String {
    match name.split_once('.') {
        Some((_, ending)) => format!("LICENSE.{ending}"),
        None => "LICENSE".to_owned(),
    }
}

fn look(folder: &Path, above: &str, paths: &mut Vec<String>) -> Result<()> {
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let name = entry.file_name();
        let name = name.to_str().context("a name isn't UTF-8")?;
        let path = format!("{above}{name}");
        match entry.file_type()?.is_dir() {
            true => look(&entry.path(), &format!("{path}/"), paths)?,
            false => paths.push(path),
        }
    }
    Ok(())
}

fn is_wanted(path: &str) -> bool {
    let path = path.to_lowercase();
    let (top, name) = (path.split('/').next(), path.rsplit('/').next());
    let (top, name) = (top.unwrap_or(""), name.unwrap_or(""));
    if path.split('/').any(|name| name.starts_with('.'))
        || path.contains('/') && DEMO.contains(&top)
        || path.contains("node_modules/")
        || BUILD.contains(&name)
    {
        return false;
    }
    let stem = name.split('.').next().unwrap_or("");
    // At the top, it is the theme's own picture.
    if stem == "screenshot" && !path.contains('/') {
        return false;
    }
    let ending = name.rsplit_once('.').map(|(_, ending)| ending);
    // These stay with the work whatever their ending is.
    ["notice", "readme"].contains(&stem)
        || is_licence(name)
        || ending.is_some_and(|ending| WANTED.contains(&ending))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn credits_are_read_from_the_page() {
        let page = "text\n<td width=\"33%\">\n<a href=\"x\"><img></a><br>\n\
            <b><a href=\"https://github.com/a/b\">b</a></b><br>\n\
            By <a href=\"x\">Ann O’Tate</a><br>Original design: by <a href=\"y\">C</a>, for D<br>\n\
            Licence: MIT<br><i>A note.</i>\n</td>\n<td width=\"33%\">\n<b><a>e</a></b><br>\nBy <a>F</a><br>\n\
            Licence: none stated, so ask the author\n</td>";
        let made = credits(page).unwrap();
        let wanted = [
            Credit {
                name: "b".into(),
                author: "Ann O’Tate".into(),
                original: Some("by C, for D".into()),
                licence: Some("MIT".into()),
            },
            Credit {
                name: "e".into(),
                author: "F".into(),
                ..Credit::default()
            },
        ];
        assert_eq!(made, wanted);
        assert!(credits("<td >\n<b>x</b>\n</td>").is_err());
    }

    #[test]
    fn a_licence_of_the_top_is_called_license() {
        for (name, wanted) in [
            ("LICENSE", "LICENSE"),
            ("License.md", "LICENSE.md"),
            ("COPYING", "LICENSE"),
            ("licence.txt", "LICENSE.txt"),
        ] {
            assert_eq!(saved_as(name), wanted);
        }
        for (paths, has_one) in [
            (&["a.css", "License.md"][..], true),
            (&["copying"], true),
            (&["fonts/LICENSE.txt", "README.md"], false),
        ] {
            let paths: Vec<String> = paths.iter().map(|path| (*path).to_owned()).collect();
            assert_eq!(has_licence(&paths), has_one, "{paths:?}");
        }
    }

    #[test]
    fn only_what_a_site_can_use_is_wanted() {
        for path in [
            "index.twig",
            "css/a.min.css",
            "LICENSE",
            "License.md",
            "README.md",
            "readme.txt",
            "a/content/x.css",
            "pico-theme.yml",
            "img/screenshot.jpg",
        ] {
            assert!(is_wanted(path), "{path}");
        }
        for path in [
            ".gitignore",
            "a/.git/x.css",
            "a.php",
            "package.json",
            "Gruntfile.js",
            "sass/a.scss",
            "content/a.png",
            "a/node_modules/b/c.js",
            "CHANGELOG.md",
            "run.sh",
            "a.exe",
            "style.css.map",
            "screenshot.jpg",
        ] {
            assert!(!is_wanted(path), "{path}");
        }
    }
}
