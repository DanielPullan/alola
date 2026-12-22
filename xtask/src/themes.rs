//! Reads `corpus/themes.txt`.

use anyhow::{Result, bail};

/// A public theme. The commit keeps it the same, so that scores can be
/// compared.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Theme {
    pub name: String,
    pub url: String,
    pub commit: String,
    /// Where the theme is in the repository, if it isn't at the top.
    pub folder: Option<String>,
}

pub fn parse_themes(list: &str) -> Result<Vec<Theme>> {
    let mut themes: Vec<Theme> = Vec::new();
    for (at, line) in list.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let place = format!("themes.txt:{}", at + 1);
        let words: Vec<&str> = line.split_whitespace().collect();
        let (name, url, commit, folder) = match words[..] {
            [name, url, commit] => (name, url, commit, None),
            [name, url, commit, folder] => (name, url, commit, Some(folder)),
            _ => bail!("{place}: a line must be NAME URL COMMIT [FOLDER]"),
        };
        if !is_name(name) {
            bail!("{place}: \"{name}\" can't be the name of a theme");
        }
        if !is_url(url) {
            bail!("{place}: the address must be a plain https:// one");
        }
        if commit.len() != 40 || !commit.bytes().all(|b| b"0123456789abcdef".contains(&b)) {
            bail!("{place}: the commit must be written in full, as 40 characters");
        }
        if folder.is_some_and(|folder| !folder.split('/').all(is_name)) {
            bail!("{place}: the folder must be plain names with / between them");
        }
        // Some file systems take `A` and `a` for the same folder.
        if themes.iter().any(|t| t.name.eq_ignore_ascii_case(name)) {
            bail!("{place}: \"{name}\" is there twice");
        }
        themes.push(Theme {
            name: name.into(),
            url: url.into(),
            commit: commit.into(),
            folder: folder.map(str::to_owned),
        });
    }
    Ok(themes)
}

/// Whether this is safe as a folder and in a header.
pub fn is_name(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_alphanumeric())
        && name.len() <= 64
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

fn is_url(url: &str) -> bool {
    url.strip_prefix("https://").is_some_and(|rest| {
        rest.starts_with(|c: char| c.is_ascii_alphanumeric())
            && rest
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-/~".contains(&b))
    })
}

/// Where Pico's default theme comes from.
const DEFAULT_URL: &str = "https://github.com/picocms/pico-theme.git";

/// The run checks Pico itself with its default theme, so that has to be there.
pub fn check_default(themes: &[Theme]) -> Result<()> {
    let is_default = |theme: &Theme| theme.name == "default" && theme.url == DEFAULT_URL;
    if !themes.iter().any(is_default) {
        bail!(
            "themes.txt must have Pico's default theme, {DEFAULT_URL}, with the name \"default\""
        );
    }
    Ok(())
}
