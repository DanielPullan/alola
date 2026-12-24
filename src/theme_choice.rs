//! Whether a theme which was read again may take the place of the running one.
//! Someone may be halfway through copying it.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use crate::content::Page;
use crate::site::{INDEX, Site};
use crate::theme::{never_loaded, no_template, normal_name};

/// How long to try out pages.
const LIMIT: Duration = Duration::from_secs(5);

/// The running theme, which a new site keeps.
pub(crate) struct Kept<'a> {
    pub(crate) running: &'a Site,
    /// What to tell the owner.
    pub(crate) warnings: Vec<String>,
    /// Whether to read the new theme again soon, as something failed that may
    /// be over by then.
    pub(crate) needs_retry: bool,
}

/// Decides whether `new` should keep the theme of `running`.
pub(crate) fn choose<'a>(new: &Site, running: &'a Site) -> Option<Kept<'a>> {
    choose_within(LIMIT, new, running)
}

fn choose_within<'a>(limit: Duration, new: &Site, running: &'a Site) -> Option<Kept<'a>> {
    let pages = templates_of_pages(new);
    let missing = newly_missing(new, running, &pages);
    if missing.is_empty() && !has_newly_broken(new, running, &pages) {
        return None;
    }
    let result = compare(limit, new, running);
    if let Ok(Comparison::Better) = result {
        return None;
    }

    let (name, old) = (&new.cfg.theme, &running.cfg.theme);
    let mut warnings = new.theme.warnings.clone();
    warnings.extend(new.theme.errors.iter().map(ToString::to_string));
    warnings.extend(missing);
    match result {
        Err(Unsure::Slow) => warnings.push(format!(
            "trying out pages with the theme \"{name}\" took longer than {} s, so it may be better \
             than the running one",
            limit.as_secs()
        )),
        Err(Unsure::Busy) => warnings.push(format!(
            "the server is too busy to try out the theme \"{name}\", so this is done again later"
        )),
        Ok(_) => {}
    }
    let what = if name == old {
        "its version from before".to_owned()
    } else {
        format!("the theme \"{old}\"")
    };
    warnings.push(format!(
        "the theme \"{name}\" has broken or missing templates, so {what} stays in use (hint: a \
         restart takes the new theme as it is)"
    ));
    Some(Kept {
        running,
        warnings,
        needs_retry: new.theme.has_unread || matches!(result, Err(Unsure::Busy)),
    })
}

enum Comparison {
    /// It mends a page, and breaks none.
    Better,
    NotBetter,
}

/// Why two themes can't be compared.
enum Unsure {
    Slow,
    Busy,
}

/// Makes the same pages with both sites.
fn compare(limit: Duration, new: &Site, running: &Site) -> Result<Comparison, Unsure> {
    let start = Instant::now();
    let works = |site: &Site, page: Option<&str>| {
        if start.elapsed() >= limit {
            return Err(Unsure::Slow);
        }
        site.can_show(page).ok_or(Unsure::Busy)
    };
    let (mut working, mut failing) = (Vec::new(), Vec::new());
    for page in pages_to_try(new, running) {
        if works(running, page)? {
            working.push(page);
        } else {
            failing.push(page);
        }
    }
    // With nothing to mend, there is no need to look for what breaks.
    let mut is_better = false;
    for page in failing {
        is_better = is_better || works(new, page)?;
    }
    if !is_better {
        return Ok(Comparison::NotBetter);
    }
    for page in working {
        if !works(new, page)? {
            return Ok(Comparison::NotBetter);
        }
    }
    Ok(Comparison::Better)
}

/// The page for what isn't there, as `None`, and for each template one page and
/// one `404` file which use it. A page which is new, has an error of its own or
/// now names another template says nothing about the theme.
fn pages_to_try<'a>(new: &'a Site, running: &Site) -> Vec<Option<&'a str>> {
    let is_fit = |id: Option<&str>| match (new.page(id), running.page(id)) {
        (Some(page), Some(old)) => {
            page.id == old.id
                && page.error.is_none()
                && old.error.is_none()
                && template_name(page) == template_name(old)
        }
        _ => false,
    };
    let mut ids: Vec<Option<&str>> = Vec::new();
    if is_fit(None) {
        ids.push(None);
    }
    let pages = new.pages.iter().map(|page| (false, page));
    let error_pages = new.error_pages.iter().map(|page| (true, page));
    let mut seen = BTreeSet::new();
    for (is_error_page, page) in pages.chain(error_pages) {
        let key = (is_error_page, template_name(page));
        if !seen.contains(&key) && is_fit(Some(&page.id)) {
            seen.insert(key);
            ids.push(Some(&page.id));
        }
    }
    ids
}

/// The template which a page uses. `None` if what it names is no name.
fn template_name(page: &Page) -> Option<String> {
    let name = Site::template_of(page).unwrap_or_else(|| Some(INDEX.to_owned()))?;
    Some(normal_name(&name).unwrap_or(name))
}

/// The templates that pages ask for by name, with those pages.
type PageTemplates<'a> = BTreeMap<String, Vec<&'a Page>>;

fn templates_of_pages(site: &Site) -> PageTemplates<'_> {
    let mut templates = PageTemplates::new();
    for page in site.pages.iter().chain(&site.error_pages) {
        // A page with an error of its own needs no template.
        if page.error.is_none()
            && let Some(Some(template)) = Site::template_of(page)
        {
            templates.entry(template).or_default().push(page);
        }
    }
    templates
}

/// Whether a template is broken now which works in the running theme. Those of
/// another theme have other files, so each of them counts.
fn has_newly_broken(new: &Site, running: &Site, pages: &PageTemplates) -> bool {
    let is_used = |name: &str| {
        let is_it = |other: &String| is_same(other, name);
        let of_page = |page: &str| new.template_file(page).is_some_and(|file| is_it(&file));
        let mut tags = new.theme.uses.iter();
        of_page(INDEX)
            || pages.keys().any(|page| of_page(page))
            || tags.any(|tag| tag.named.files.iter().any(is_it))
    };
    let is_same_theme = new.cfg.theme == running.cfg.theme;
    new.theme.broken().any(|(name, error)| {
        let mut old = running.theme.broken();
        let is_old = old.any(|(old_name, old)| {
            // One with another name has the same mistake in the same place.
            let is_renamed = || {
                is_same_theme
                    && !new.theme.has(old_name)
                    && (old.line, old.col, &old.msg) == (error.line, error.col, &error.msg)
                    && !is_used(name)
            };
            old.file == error.file || is_renamed()
        });
        !is_old
    })
}

/// Whether two names mean the same template.
fn is_same(a: &str, b: &str) -> bool {
    a == b || normal_name(a).is_some_and(|a| normal_name(b) == Some(a))
}

/// What needs a template which isn't there, and is no old fault. The index and
/// those of pages only count if they work in the running theme.
fn newly_missing(new: &Site, running: &Site, pages: &PageTemplates) -> Vec<String> {
    let is_gone = |name: &str| {
        let old = running.template_file(name);
        new.template_file(name).is_none() && old.is_some_and(|old| running.theme.has_working(&old))
    };
    let mut missing = Vec::new();
    if is_gone(INDEX) {
        missing.push(format!("themes/{}: {INDEX} is missing", new.cfg.theme));
    }
    for tag in new.theme.lost() {
        // One which the running theme lacks in the same place is no news.
        let is_old = |name: &String| {
            let mut old = running
                .theme
                .lost()
                .filter(|old| old.template == tag.template);
            old.any(|old| old.named.files.iter().any(|old| is_same(old, name)))
        };
        if !tag.named.files.iter().all(is_old) {
            let files = &tag.named.files;
            // For some names no file can help.
            let until = if files.iter().all(|name| never_loaded(name).is_some()) {
                "this tag is gone"
            } else {
                "the file is there or this tag is gone"
            };
            missing.push(format!(
                "{}: {} (hint: the running theme stays in use until {until})",
                tag.place,
                no_template(files)
            ));
        }
    }
    // Another theme needn't have them, as its index does. In the same one, it is most likely
    // that somebody is still copying.
    let is_other = new.cfg.theme != running.cfg.theme && new.has_index();
    let gone = pages.iter().filter(|(name, _)| !is_other && is_gone(name));
    for (name, pages) in gone {
        // One which changed is up to its author.
        if let Some(page) = pages.iter().find(|page| is_in(page, running)) {
            missing.push(format!("{}: {}", new.file_name(page), no_template(&[name])));
        }
    }
    missing
}

/// Whether the site has the same page.
fn is_in(page: &Page, site: &Site) -> bool {
    let old = site.page(Some(&page.id));
    old.is_some_and(|old| old.raw_content == page.raw_content)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    /// A site whose index was broken, and the same one with that mended and
    /// another template broken.
    fn sites() -> (tempfile::TempDir, Site, Site) {
        let root = tempfile::tempdir().unwrap();
        let theme = root.path().join("themes/default");
        fs::create_dir_all(&theme).unwrap();
        fs::create_dir(root.path().join("content")).unwrap();
        fs::write(root.path().join("content/index.md"), "a").unwrap();
        fs::write(theme.join("pico-theme.yml"), "api_version: 3").unwrap();
        fs::write(theme.join("index.twig"), "{{ a matches 'x' }}").unwrap();
        let running = Site::load(root.path()).unwrap();
        fs::write(theme.join("index.twig"), "{{ content }}").unwrap();
        fs::write(theme.join("unused.twig"), "{{ a matches 'x' }}").unwrap();
        let new = Site::load(root.path()).unwrap();
        (root, running, new)
    }

    #[test]
    fn with_no_time_left_the_running_theme_stays_and_the_log_says_why() {
        let (_root, running, new) = sites();
        assert!(choose(&new, &running).is_none());
        let kept = choose_within(Duration::ZERO, &new, &running).unwrap();
        let warnings = kept.warnings.join("\n");
        assert!(warnings.contains("took longer than"), "{warnings}");
        assert!(!kept.needs_retry);
    }

    #[test]
    fn a_busy_server_says_nothing_about_a_theme() {
        let (_root, mut running, mut new) = sites();
        let stack = running.theme.stack;
        for (old_stack, new_stack) in [(1 << 60, stack), (stack, 1 << 60)] {
            running.theme.stack = old_stack;
            new.theme.stack = new_stack;
            let kept = choose(&new, &running).unwrap();
            let warnings = kept.warnings.join("\n");
            assert!(warnings.contains("too busy"), "{warnings}");
            assert!(kept.needs_retry);
        }
        // So the site is read again soon.
        running.theme.stack = 1 << 60;
        let site = running.reload().unwrap();
        assert!(site.keeps_theme() && site.needs_retry());
    }
}
