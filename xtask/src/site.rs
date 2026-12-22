//! The sample site, and the copy of it that each theme gets.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

/// One line of `pages.txt`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SamplePage {
    /// With its query, percent-encoded.
    pub url: String,
    /// What Alola should answer.
    pub status: u16,
    /// The only theme that has the template for it.
    pub only: Option<String>,
}

#[derive(Debug)]
pub struct SampleSite {
    pub dir: PathBuf,
    pub pages: Vec<SamplePage>,
}

impl SampleSite {
    pub fn load(dir: &Path) -> Result<SampleSite> {
        let list = dir.join("pages.txt");
        let text = fs::read_to_string(&list);
        let text = text.with_context(|| format!("cannot read {}", list.display()))?;
        Ok(SampleSite {
            dir: dir.to_owned(),
            pages: parse_pages(&text)?,
        })
    }

    /// Makes the site with this theme in the folder `stage`. Pico and Alola
    /// both read this copy, and neither may write to it.
    pub fn stage(&self, stage: &Path, theme: &str, files: &Path) -> Result<PathBuf> {
        let root = stage.join(theme);
        if root.exists() {
            fs::remove_dir_all(&root)?;
        }
        for name in ["config", "content", "assets"] {
            let from = self.dir.join(name);
            if from.exists() {
                copy(&from, &root.join(name))?;
            }
        }
        copy(files, &root.join("themes").join(theme))?;
        // Pico wants to look into it.
        fs::create_dir(root.join("plugins"))?;
        // The sample site itself names no theme. The first file to do so wins.
        let setting = format!("theme: \"{theme}\"\n");
        fs::write(root.join("config/zz-corpus-theme.yml"), setting)?;
        Ok(root)
    }
}

/// Copies plain files and folders. A link could lead anywhere.
fn copy(from: &Path, to: &Path) -> Result<()> {
    fs::create_dir_all(to)?;
    let entries = fs::read_dir(from).with_context(|| format!("cannot read {}", from.display()))?;
    for entry in entries {
        let entry = entry?;
        let (from, to) = (entry.path(), to.join(entry.file_name()));
        let kind = entry.file_type()?;
        if kind.is_dir() {
            copy(&from, &to)?;
        } else if kind.is_file() {
            fs::copy(&from, &to)?;
        } else {
            bail!("{} is not a plain file", from.display());
        }
    }
    Ok(())
}

/// Reads lines such as `200 /about` or `200 /landing demo`.
pub fn parse_pages(list: &str) -> Result<Vec<SamplePage>> {
    let mut pages = Vec::new();
    for (at, line) in list.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let words: Vec<&str> = line.split_whitespace().collect();
        let (status, url, only) = match words[..] {
            [status, url] => (status, url, None),
            [status, url, only] => (status, url, Some(only.to_owned())),
            _ => bail!("pages.txt:{}: a line must be STATUS URL [THEME]", at + 1),
        };
        let is_url = url.starts_with('/')
            && !url.starts_with("//")
            && url.bytes().all(|b| b.is_ascii_graphic());
        let status = status.parse().ok().filter(|_| is_url);
        pages.push(SamplePage {
            url: url.into(),
            status: status
                .with_context(|| format!("pages.txt:{}: can't read this line", at + 1))?,
            only,
        });
    }
    Ok(pages)
}
