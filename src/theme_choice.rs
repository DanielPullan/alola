//! Whether a theme which was read again may take the place of the running one.
//! Someone may be halfway through copying it.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use crate::content::Page;
use crate::site::Site;
use crate::theme::translate::TranslateError;
use crate::theme::{ThemeEnv, Use, normal_name};

/// The template of a page which names none.
const INDEX: &str = "index.twig";

/// How long to try out pages.
const LIMIT: Duration = Duration::from_secs(5);

/// The running theme, which a new site keeps.
pub(crate) struct Kept<'a> {
    pub(crate) running: &'a Site,
    /// What to tell the owner.
    pub(crate) warnings: Vec<String>,
    /// Whether a file of the new theme could not be read.
    pub(crate) has_unread: bool,
}

/// Decides whether `new` should keep the theme of `running`.
pub(crate) fn choose<'a>(new: &Site, running: &'a Site) -> Option<Kept<'a>> {
    let pages = templates_of_pages(new);
    let missing = newly_missing(new, running, &pages);
    let renamed = renamed(new, running);
    if missing.is_empty() && !has_newly_broken(new, running, &pages, &renamed) {
        return None;
    }
    // The running one may have been bad from the start.
    let (own, others) = (faults(&running.theme, &pages), faults(&new.theme, &pages));
    let count = |faults: &BTreeSet<(String, String)>| {
        let templates: BTreeSet<&String> = faults.iter().map(|(template, _)| template).collect();
        templates.len()
    };
    let is_still_there = |fault: &(String, String)| {
        others.contains(fault) || renamed.iter().any(|(old, _)| *old == fault.0)
    };
    if !own.iter().all(is_still_there)
        && count(&own) >= count(&others)
        && !breaks_a_page(new, running)
    {
        return None;
    }

    let (name, old) = (&new.cfg.theme, &running.cfg.theme);
    let what = if name != old {
        format!("the theme \"{old}\"")
    } else if own.is_empty() {
        "its last working version".to_owned()
    } else {
        "its version from before".to_owned()
    };
    let mut warnings = new.theme.warnings.clone();
    warnings.extend(new.theme.errors.iter().map(ToString::to_string));
    warnings.extend(missing);
    warnings.push(format!(
        "the theme \"{name}\" has broken or missing templates, so {what} stays in use"
    ));
    Some(Kept {
        running,
        warnings,
        has_unread: new.theme.has_unread,
    })
}

/// Whether a page works in the running site, and not in the new one. The faults
/// alone don't tell, as one may be in a part of the theme that nothing shows.
fn breaks_a_page(new: &Site, running: &Site) -> bool {
    let start = Instant::now();
    let pages = new.pages.iter().chain(&new.error_pages);
    for page in pages.filter(|page| page.error.is_none()) {
        // With no time to try them all, the running theme is the safe choice.
        if start.elapsed() > LIMIT || (!new.can_show(&page.id) && running.can_show(&page.id)) {
            return true;
        }
    }
    false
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

/// Broken templates with another name than before. Each has the old and the new
/// name, and the same mistake in the same place.
fn renamed<'a>(new: &'a Site, running: &'a Site) -> Vec<(&'a str, &'a str)> {
    if new.cfg.theme != running.cfg.theme {
        return Vec::new();
    }
    let mistake = |error: &TranslateError| (error.line, error.col, error.msg.clone());
    let gone = running
        .theme
        .broken()
        .filter(|(name, _)| !new.theme.has(name));
    gone.flat_map(|(old_name, old)| {
        let same = new
            .theme
            .broken()
            .filter(move |(_, error)| mistake(error) == mistake(old));
        same.map(move |(name, _)| (old_name, name))
    })
    .collect()
}

/// Whether a template is broken now which works in the running theme. Those of
/// another theme have other files, so each of them counts.
fn has_newly_broken(
    new: &Site,
    running: &Site,
    pages: &PageTemplates,
    renamed: &[(&str, &str)],
) -> bool {
    let is_used = |name: &str| {
        let is_it = |other: &String| is_same(other, name);
        name == INDEX
            || pages.keys().any(is_it)
            || new
                .theme
                .uses
                .iter()
                .any(|tag| tag.named.files.iter().any(is_it))
    };
    new.theme.broken().any(|(name, error)| {
        let is_old = running
            .theme
            .errors
            .iter()
            .any(|old| old.file == error.file);
        let is_renamed = renamed.iter().any(|(_, new_name)| *new_name == name);
        !is_old && (is_used(name) || !is_renamed)
    })
}

/// The tags for which no file is there.
fn lost(theme: &ThemeEnv) -> impl Iterator<Item = &Use> {
    let is_lost =
        |tag: &&Use| tag.named.is_needed && !tag.named.files.iter().any(|name| theme.has(name));
    theme.uses.iter().filter(is_lost)
}

/// Whether two names mean the same template.
fn is_same(a: &str, b: &str) -> bool {
    a == b || normal_name(a).is_some_and(|a| normal_name(b) == Some(a))
}

/// What needs a template which isn't there, and is no old fault. The index and
/// those of pages only count if they work in the running theme.
fn newly_missing(new: &Site, running: &Site, pages: &PageTemplates) -> Vec<String> {
    let is_gone = |name: &str| !new.theme.has(name) && running.theme.has_working(name);
    let mut missing = Vec::new();
    if is_gone(INDEX) {
        missing.push(format!("themes/{}: {INDEX} is missing", new.cfg.theme));
    }
    for tag in lost(&new.theme) {
        // One which the running theme lacks in the same place is no news.
        let is_old = |name: &String| {
            let mut old = lost(&running.theme).filter(|old| old.template == tag.template);
            old.any(|old| old.named.files.iter().any(|old| is_same(old, name)))
        };
        if !tag.named.files.iter().all(is_old) {
            missing.push(format!(
                "{}: the theme has no template \"{}\" (hint: the running theme stays in use \
                 until the file is there or this tag is gone; a restart takes the new theme as it \
                 is)",
                tag.place,
                tag.named.files.join("\" or \"")
            ));
        }
    }
    for (name, pages) in pages.iter().filter(|(name, _)| is_gone(name)) {
        // One which changed is up to its author.
        if let Some(page) = pages.iter().find(|page| is_in(page, running)) {
            missing.push(format!(
                "{}: the theme has no template \"{name}\"",
                new.file_name(page)
            ));
        }
    }
    missing
}

/// Whether the site has the same page.
fn is_in(page: &Page, site: &Site) -> bool {
    let old = site.page(&page.id);
    old.is_some_and(|old| old.raw_content == page.raw_content)
}

/// Each template that is broken or missing, or needs a missing one, and why.
fn faults(theme: &ThemeEnv, pages: &PageTemplates) -> BTreeSet<(String, String)> {
    let broken = theme
        .broken()
        .map(|(name, _)| (name.to_owned(), "broken".to_owned()));
    let lost = lost(theme).map(|tag| (tag.template.clone(), tag.named.files.join("\n")));
    let index = INDEX.to_owned();
    let missing = pages.keys().chain([&index]).filter(|name| !theme.has(name));
    let missing = missing.map(|name| (name.clone(), "missing".to_owned()));
    broken.chain(lost).chain(missing).collect()
}
