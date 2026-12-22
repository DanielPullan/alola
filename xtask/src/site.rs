//! The sample site, and the copy of it that each theme gets.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use crate::corpus::ThemeFiles;

/// One line of `pages.txt`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SamplePage {
    /// With its query, percent-encoded.
    pub url: String,
    /// What Alola should answer. With 500 the page can't be made, and Pico has
    /// to fail as well.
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
    pub fn stage(&self, stage: &Path, theme: &ThemeFiles) -> Result<Staged> {
        let name = &theme.name;
        let root = stage.join(name);
        if root.exists() {
            fs::remove_dir_all(&root)?;
        }
        fs::create_dir_all(&root)?;
        let mut staged = Staged {
            root,
            written: BTreeSet::new(),
            templates: Vec::new(),
        };
        for folder in ["config", "content", "assets"] {
            let from = self.dir.join(folder);
            if from.exists() {
                staged.copy(&from, Path::new(folder))?;
            }
        }
        staged.folder(Path::new("themes"))?;
        staged.copy(&theme.dir, &Path::new("themes").join(name))?;
        // Pico wants to look into it.
        staged.folder(Path::new("plugins"))?;
        // The sample site names neither. The first file to do so wins.
        let order = if theme.by_name {
            "pages_order_by: alpha\npages_order: asc\n"
        } else {
            "pages_order_by: date\npages_order: desc\n"
        };
        staged.folder(Path::new("config"))?;
        let settings = format!("theme: \"{name}\"\n{order}");
        staged.file("config/zz-corpus.yml", &settings)?;
        staged.add_template_pages(name)?;
        Ok(staged)
    }
}

/// The copy of the site for one theme.
#[derive(Debug)]
pub struct Staged {
    pub root: PathBuf,
    /// Every file and folder in it.
    written: BTreeSet<PathBuf>,
    /// A page for each template at the top of the theme.
    pub templates: Vec<SamplePage>,
}

/// Where the pages for the templates are. The sample site has no such folder.
const TEMPLATE_PAGES: &str = "corpus-templates";

impl Staged {
    fn folder(&mut self, path: &Path) -> Result<()> {
        fs::create_dir_all(self.root.join(path))?;
        self.written.insert(path.to_owned());
        Ok(())
    }

    fn file(&mut self, path: &str, text: &str) -> Result<()> {
        fs::write(self.root.join(path), text)?;
        self.written.insert(path.into());
        Ok(())
    }

    /// Copies plain files and folders. A link could lead anywhere.
    fn copy(&mut self, from: &Path, to: &Path) -> Result<()> {
        self.folder(to)?;
        let entries =
            fs::read_dir(from).with_context(|| format!("cannot read {}", from.display()))?;
        for entry in entries {
            let entry = entry?;
            let (from, to) = (entry.path(), to.join(entry.file_name()));
            let kind = entry.file_type()?;
            if kind.is_dir() {
                self.copy(&from, &to)?;
            } else if kind.is_file() {
                fs::copy(&from, self.root.join(&to))?;
                self.written.insert(to);
            } else {
                bail!("{} is not a plain file", from.display());
            }
        }
        Ok(())
    }

    /// Whether there is a file with exactly this name, from the site's folder.
    pub fn has_file(&self, name: &str) -> bool {
        self.written.contains(Path::new(name)) && self.root.join(name).is_file()
    }

    pub fn has_folder(&self, name: &str) -> bool {
        self.written.contains(Path::new(name)) && self.root.join(name).is_dir()
    }

    /// The theme's templates, such as `parts/menu.twig`. Hidden ones are none,
    /// as neither side needs them. An old theme can have an `index.html` as its
    /// index. Then its `.html` files are its templates.
    pub fn theme_templates(&self, theme: &str) -> Vec<String> {
        let folder = Path::new("themes").join(theme);
        let has = |name: &str| self.written.contains(&folder.join(name));
        let ending = if !has("index.twig") && has("index.html") {
            ".html"
        } else {
            ".twig"
        };
        let names = self.written.iter().filter_map(|path| {
            let name = path.strip_prefix(&folder).ok()?.to_str()?;
            let is_hidden = name.split('/').any(|part| part.starts_with('.'));
            let is_template = name.ends_with(ending) && self.root.join(path).is_file();
            (is_template && !is_hidden).then(|| name.to_owned())
        });
        names.collect()
    }

    /// Whether a template of the theme calls Twig's `random`. It only has to be
    /// right if it says no.
    pub fn uses_random(&self, theme: &str) -> Result<bool> {
        let folder = Path::new("themes").join(theme);
        for path in &self.written {
            let is_text = [".twig", ".html"]
                .iter()
                .any(|ending| path.to_string_lossy().ends_with(ending));
            let file = self.root.join(path);
            if !is_text || !path.starts_with(&folder) || !file.is_file() {
                continue;
            }
            let text = fs::read(&file)?;
            let text = String::from_utf8_lossy(&text);
            let mut after = text.split("random").skip(1);
            if after.any(|after| after.trim_start().starts_with('(')) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// The sample site can't know the names of a theme's templates. `index` is
    /// what all its pages use.
    fn add_template_pages(&mut self, theme: &str) -> Result<()> {
        for file in self.theme_templates(theme) {
            let name = file.rsplit_once('.').map_or(&*file, |(name, _)| name);
            if name.contains('/') || name.starts_with('_') || name == "index" {
                continue;
            }
            if self.templates.is_empty() {
                self.folder(&Path::new("content").join(TEMPLATE_PAGES))?;
            }
            // With a word before it, as a page can't be called `404`.
            let page = format!("{TEMPLATE_PAGES}/template-{name}");
            // Older than all pages of the sample site, so that it pushes none
            // of them out of a list of the newest. YAML reads JSON's texts.
            let quoted = serde_json::to_string(name)?;
            let title = serde_json::to_string(&format!("Template {name}"))?;
            let text = format!(
                "---\nTitle: {title}\nDescription: A page for one template\nDate: 2000-01-01\n\
                 Template: {quoted}\n---\n\n# One template\n\nThis page shows a *template* of \
                 the theme.\n"
            );
            self.file(&format!("content/{page}.md"), &text)?;
            self.templates.push(SamplePage {
                url: format!("/{}", encode(&page)),
                status: 200,
                only: None,
            });
        }
        Ok(())
    }

    /// Fails if something else changed the copy. iCloud does, for example: it
    /// makes files such as `about 2.md`, and both sides would read them.
    pub fn check(&self) -> Result<()> {
        let mut found = BTreeSet::new();
        list(&self.root, Path::new(""), &mut found)?;
        if let Some(path) = found.difference(&self.written).next() {
            bail!(
                "{} is not from this harness; remove it and find out what made it",
                self.root.join(path).display()
            );
        }
        if let Some(path) = self.written.difference(&found).next() {
            bail!("{} is gone", self.root.join(path).display());
        }
        Ok(())
    }
}

/// Everything in the folder `at` of `root`.
fn list(root: &Path, at: &Path, out: &mut BTreeSet<PathBuf>) -> Result<()> {
    for entry in fs::read_dir(root.join(at))? {
        let entry = entry?;
        let path = at.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            list(root, &path, out)?;
        }
        out.insert(path);
    }
    Ok(())
}

/// A page's name as a browser sends it.
fn encode(name: &str) -> String {
    let mut out = String::new();
    for byte in name.bytes() {
        if byte.is_ascii_alphanumeric() || b"/-_.~".contains(&byte) {
            out.push(byte.into());
        } else {
            out += &format!("%{byte:02X}");
        }
    }
    out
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
