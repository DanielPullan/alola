//! Writes `src/themes/list.txt`, the themes that `alola theme` offers.

use std::fmt::Write;
use std::fs::{self, File};
use std::path::Path;

use alola::fetch::sha256;
use anyhow::{Context, Result, anyhow, bail};

use crate::fetch::{Fetcher, Limits};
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
    let mut themes = Vec::new();
    for list in ["themes.txt", "more-themes.txt"] {
        themes.extend(parse_themes(&fs::read_to_string(
            root.join("corpus").join(list),
        )?)?);
    }
    let fetcher = Fetcher {
        cache: cache.to_owned(),
        protocol: "https",
        limits: Limits::default(),
    };
    let mut credits = credits(&page)?;
    credits.sort_by_key(|credit| credit.name.to_lowercase());
    let mut out = HEAD.to_owned();
    for credit in &credits {
        let theme = themes.iter().find(|theme| theme.name == credit.name);
        let theme = theme.with_context(|| {
            format!(
                "{} is in docs/themes.md, and in no list of corpus/",
                credit.name
            )
        })?;
        let files = fetcher.fetch(theme)?.dir;
        add(&mut out, theme, credit, &files)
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

fn add(out: &mut String, theme: &Theme, credit: &Credit, files: &Path) -> Result<()> {
    let repository = theme.url.strip_prefix("https://github.com/");
    let repository = repository.context("it isn't on GitHub")?;
    writeln!(out, "\ntheme {}", theme.name)?;
    writeln!(out, "author {}", credit.author)?;
    for (key, value) in [("original", &credit.original), ("licence", &credit.licence)] {
        if let Some(value) = value {
            writeln!(out, "{key} {value}")?;
        }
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
    for path in paths {
        let file = files.join(&path);
        let size = file.metadata()?.len();
        writeln!(
            out,
            "file {} {size} {path}",
            sha256(&mut File::open(file)?)?
        )?;
    }
    Ok(())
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
    let ending = name.rsplit_once('.').map(|(_, ending)| ending);
    // These stay with the work whatever their ending is.
    ["licence", "license", "copying", "notice", "readme"].contains(&stem)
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
        ] {
            assert!(!is_wanted(path), "{path}");
        }
    }
}
