//! The themes that `alola theme` offers. Their names, credits and the hash of each
//! file are in the program, and the files are on GitHub.

use crate::fetch::THEMES;

/// `cargo xtask theme-list` writes it.
const LIST: &str = include_str!("list.txt");

/// A theme at the commit that was tried with Alola.
#[derive(Debug, Default)]
pub struct Theme {
    pub name: &'static str,
    pub author: &'static str,
    pub original: Option<&'static str>,
    /// `None` if the author states none.
    pub licence: Option<&'static str>,
    /// It has all that a blog from `alola new` needs, and wants no settings.
    pub is_made_for_alola: bool,
    /// Its owner and name on GitHub.
    repository: &'static str,
    commit: &'static str,
    /// Where the theme is in there, if it isn't at the top.
    folder: Option<&'static str>,
    pub files: Vec<ThemeFile>,
}

#[derive(Debug)]
pub struct ThemeFile {
    pub path: &'static str,
    pub size: u64,
    pub sha256: &'static str,
    /// Its name at the top of the repository, for a licence that isn't in the theme's
    /// own folder.
    from_top: Option<&'static str>,
}

impl Theme {
    /// Where people can read about it.
    pub fn page(&self) -> String {
        let (repository, commit) = (self.repository, self.commit);
        match self.folder {
            Some(folder) => format!("https://github.com/{repository}/tree/{commit}/{folder}"),
            None => format!("https://github.com/{repository}/tree/{commit}"),
        }
    }

    pub(super) fn url(&self, file: &ThemeFile) -> String {
        if let Some(name) = file.from_top {
            return format!("{THEMES}{}/{}/{name}", self.repository, self.commit);
        }
        let folder = self
            .folder
            .map_or(String::new(), |folder| format!("{folder}/"));
        format!(
            "{THEMES}{}/{}/{folder}{}",
            self.repository, self.commit, file.path
        )
    }
}

/// All of them, by name.
pub fn all() -> Vec<Theme> {
    read(LIST)
}

/// The themes in a text such as `list.txt`.
pub fn read(list: &'static str) -> Vec<Theme> {
    let mut themes: Vec<Theme> = Vec::new();
    for line in list.lines().filter(|line| !line.starts_with('#')) {
        let Some((key, value)) = line.split_once(' ') else {
            continue;
        };
        if key == "theme" {
            themes.push(Theme {
                name: value,
                ..Theme::default()
            });
            continue;
        }
        let Some(theme) = themes.last_mut() else {
            continue;
        };
        match key {
            "author" => theme.author = value,
            "original" => theme.original = Some(value),
            "licence" => theme.licence = Some(value),
            "made-for-alola" => theme.is_made_for_alola = true,
            "repository" => theme.repository = value,
            "commit" => theme.commit = value,
            "folder" => theme.folder = Some(value),
            "file" => theme.files.extend(file(value)),
            "top" => theme.files.extend(top(value)),
            _ => {}
        }
    }
    themes
}

fn file(line: &'static str) -> Option<ThemeFile> {
    let (sha256, rest) = line.split_once(' ')?;
    let (size, path) = rest.split_once(' ')?;
    let size = size.parse().ok()?;
    Some(ThemeFile {
        path,
        size,
        sha256,
        from_top: None,
    })
}

/// The same with one more name: that at the top of the repository.
fn top(line: &'static str) -> Option<ThemeFile> {
    let (line, name) = line.rsplit_once(' ')?;
    Some(ThemeFile {
        from_top: Some(name),
        ..file(line)?
    })
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;
    use crate::windows;

    /// What is in the list is written to somebody's disk, so nothing in it may be odd.
    #[test]
    fn the_list_is_safe() {
        let is_hex = |text: &str, length: usize| {
            text.len() == length && text.bytes().all(|b| b"0123456789abcdef".contains(&b))
        };
        let is_path = |path: &str| {
            path.split('/').all(|name| {
                !name.is_empty()
                    && !name.starts_with('.')
                    && name
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"._-+@".contains(&b))
                    && windows::is_plain_name(name)
            })
        };
        let themes = all();
        let mut names = HashSet::new();
        for theme in &themes {
            let name = theme.name;
            assert!(is_path(name) && !name.contains('/'), "{name}");
            assert!(names.insert(name.to_lowercase()), "{name} is there twice");
            assert!(!theme.author.is_empty(), "{name}");
            assert!(is_path(theme.repository), "{name}");
            assert_eq!(theme.repository.matches('/').count(), 1, "{name}");
            assert!(is_hex(theme.commit, 40), "{name}");
            assert!(theme.folder.is_none_or(is_path), "{name}");
            for text in [Some(theme.author), theme.original, theme.licence] {
                assert!(!text.unwrap_or("").contains(['<', '&', '\u{1b}']), "{name}");
            }
            assert!((1..=150).contains(&theme.files.len()), "{name}");
            let size: u64 = theme.files.iter().map(|file| file.size).sum();
            assert!(size < 10_000_000, "{name}: {size}");
            // No two files that some system takes for the same, and no file that is a
            // folder too.
            let mut taken = HashSet::new();
            let mut folders = HashSet::new();
            for file in &theme.files {
                let path = file.path;
                assert!(is_path(path), "{name}: {path}");
                assert!(file.from_top.is_none_or(is_path), "{name}: {path}");
                assert!(is_hex(file.sha256, 64), "{name}: {path}");
                let path = path.to_lowercase();
                folders.extend(path.match_indices('/').map(|(at, _)| path[..at].to_owned()));
                assert!(taken.insert(path), "{name}: {}", file.path);
            }
            assert!(taken.is_disjoint(&folders), "{name}");
            let has_index = |ending: &str| taken.contains(&format!("index.{ending}"));
            assert!(has_index("twig") || has_index("html"), "{name}");
        }
        let lines = LIST.lines();
        let lines = lines.filter(|line| line.starts_with("file ") || line.starts_with("top "));
        let files: usize = themes.iter().map(|theme| theme.files.len()).sum();
        assert_eq!(lines.count(), files);
    }

    #[test]
    fn a_file_can_be_from_the_top_of_the_repository() {
        let themes = read(
            "theme a\nrepository b/c\ncommit 12\nfolder d/e\nfile 34 5 x.css\n\
             top 56 7 LICENSE.md License.md",
        );
        let urls = themes[0]
            .files
            .iter()
            .map(|file| (file.path, themes[0].url(file)));
        let wanted = [
            ("x.css", format!("{THEMES}b/c/12/d/e/x.css")),
            ("LICENSE.md", format!("{THEMES}b/c/12/License.md")),
        ];
        assert_eq!(urls.collect::<Vec<_>>(), wanted);
    }

    #[test]
    fn each_theme_of_the_page_is_there() {
        let page = include_str!("../../docs/themes.md");
        let names = page.lines().filter_map(|line| {
            let name = line.strip_prefix("<b><a href=")?.split_once('>')?.1;
            Some(name.split_once('<')?.0)
        });
        let on_page: HashSet<&str> = names.collect();
        let in_list: HashSet<&str> = all().iter().map(|theme| theme.name).collect();
        assert!(on_page.len() > 60);
        assert_eq!(on_page, in_list);
    }
}
