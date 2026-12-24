//! A site: its settings, pages and theme, and how it answers a request.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::io::ErrorKind;
use std::net::{IpAddr, Ipv6Addr};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use anyhow::{Context, Result, anyhow, bail};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use minijinja::value::Value;
use percent_encoding::percent_decode_str;
use serde_json::{Map, Value as Json};

use crate::config::{Config, is_truthy, leads_out, read_yaml_map, refuse_link_out, url_path};
use crate::content::{
    ContentError, ContentTree, Converter, MarkdownOptions, MetaOptions, Page, PageFile, Refused,
    Resolution, YamlCount, build_pages, encoded_url, line_ends, page_url, safe_segments,
    safe_url_segments, without_index,
};
use crate::date::{self, Basis};
use crate::export::made_files::{self, Listing};
use crate::htaccess::{Access, Top, Verdict};
use crate::left_out;
use crate::php;
use crate::real_path::{link_targets, real_path, shown};
#[cfg(feature = "server")]
use crate::security;
use crate::stand_ins::pagination::Pagination;
use crate::stand_ins::redirects::{Redirects, To, asked, inside};
use crate::stand_ins::search::{self, Search, Wanted};
use crate::stand_ins::{MadeFile, PAGES_IMAGES, REDIRECTS, ROBOTS, SCHEDULED_POSTS, StandIns};
use crate::stand_ins::{images, toc};
use crate::static_files::{StaticFiles, Target};
use crate::theme::pico_api;
use crate::theme::request::{Request, SiteData};
use crate::theme::version::{ThemeVersion, is_unreadable};
use crate::theme::{
    Content, RenderError, ThemeEnv, escape, from_json, html_name, no_template, normal_name,
};
use crate::theme_choice::{self, Kept};
use crate::windows;

/// What a page is always sent as.
const HTML: &str = "text/html; charset=utf-8";

/// The template of a page which names none.
pub(crate) const INDEX: &str = "index.twig";

/// How many pages are named in the warnings for the same thing.
const NAMED: usize = 5;

/// `line_ends` finds the pages for this.
const CHANGING_END: &str = "in a list of pages, Pico can end this text with one line end more or less than \
     Alola, as it depends on the page that is shown (hint: write `|-` or `>-`, which has none)";

/// Pico's own page for a site without a `404.md`.
const NOT_FOUND: &str = "---\nTitle: Error 404\nRobots: noindex,nofollow\n---\n\n\
                         # Error 404\n\nWoops. Looks like this page doesn't exist.\n";

/// A site, ready to answer requests from many threads at once.
#[derive(Debug)]
pub struct Site {
    pub cfg: Config,
    pub tree: ContentTree,
    /// Every page, in the order of the site. Their `url` is only right if the
    /// site sets `base_url`. Templates get one for each request.
    pub pages: Arc<Vec<Page>>,
    pub theme: ThemeEnv,
    pub root: PathBuf,
    /// Things that are wrong but don't stop the site.
    pub warnings: Vec<String>,
    /// The files which the server sends as they are.
    pub(crate) files: StaticFiles,
    /// Where `theme` comes from.
    theme_source: ThemeSource,
    /// Whether templates escape what they print.
    escapes: bool,
    /// Files of the theme on the disk which it uses, or would if they were
    /// there. Those which always count are left out.
    theme_files: HashSet<PathBuf>,
    keeps_theme: bool,
    needs_retry: bool,
    /// When the date of a page is another one, as it is counted from today.
    pub(crate) reread_at: Option<Timestamp>,
    data: Arc<SiteData>,
    /// Only for old themes, which can ask for them.
    folders: ServerFolders,
    /// Those of `warnings` which are about Markdown.
    pub(crate) markdown_warnings: Vec<String>,
    /// The site's own `base_url`. An export uses another one.
    pub(crate) own_address: Option<String>,
    is_export: bool,
    /// The `404` files, which aren't in `pages`.
    pub(crate) error_pages: Vec<Page>,
    not_found: Page,
    pub(crate) stand_ins: StandIns,
    pub(crate) redirects: Redirects,
    pub(crate) scheduled: Option<Scheduled>,
    /// Links out of the site that a warning has named.
    told: Mutex<HashSet<String>>,
    /// The pages that the server has found for the sitemap and the feed.
    pub(crate) listing: Listing,
}

/// What counts in place of what is on the disk, for a look at a site before anything of
/// it is saved.
#[derive(Debug, Clone, Default)]
pub struct Instead {
    /// The texts of files, by their paths from the content folder, such as `blog/a.md`.
    /// The files needn't be there.
    pub texts: BTreeMap<String, String>,
    /// Files, named in the same way, that are shown although visitors don't get them yet:
    /// a draft as the page that it would be, and a post before its date.
    pub shown: Vec<String>,
    /// Settings that take the place of those with the same name, `theme` too.
    pub settings: Map<String, Json>,
    /// Takes the place of the site's `base_url`. It ends with `/`.
    pub address: Option<String>,
    /// The folder with the theme's folder, in place of the site's `themes`.
    pub themes: Option<PathBuf>,
}

/// What a visitor asks for.
#[derive(Debug, Clone, Default)]
pub struct PageRequest {
    /// Still percent-encoded, such as `/sub/page`.
    pub path: String,
    /// Without the `?`.
    pub query: Option<String>,
    /// The `Host` header, such as `example.com:8080`. It can be anything.
    pub host: String,
    pub https: bool,
}

impl PageRequest {
    /// For something that isn't there, on any site.
    fn nowhere() -> PageRequest {
        PageRequest {
            // No page can have this path, and a query could name one.
            path: "/..".into(),
            query: None,
            ..PageRequest::default()
        }
    }
}

/// What the visitor gets.
#[derive(Debug, Clone)]
pub struct PageResponse {
    pub status: u16,
    pub content_type: &'static str,
    pub body: String,
    /// Where the visitor should go instead. Only if the status is 301.
    pub location: Option<String>,
    /// Why there is no page, as plain text for the log. Only if the status is
    /// 500 or 503.
    pub error: Option<String>,
    /// Things that are wrong but didn't stop the page, for the log.
    pub warnings: Vec<String>,
}

/// A page for an export.
pub(crate) struct Made {
    /// The HTML, or why there is none.
    pub(crate) body: Result<String, String>,
    pub(crate) warnings: Vec<String>,
    /// Whether a template looks at what follows a `?` in the address.
    pub(crate) reads_query: bool,
}

/// Where the site is on the server, as Pico tells it to old themes.
#[derive(Debug)]
struct ServerFolders {
    base_dir: String,
    theme_dir: String,
}

impl ServerFolders {
    /// The variables of a template which hold these.
    const NAMES: [&str; 2] = ["base_dir", "theme_dir"];

    /// What an export has in their place, as others see it.
    const IN_EXPORT: &str = "/site";

    fn new(root: &Path, theme: &str) -> ServerFolders {
        // PHP gives the place without links.
        let root = real_path(root).unwrap_or_else(|_| root.to_owned());
        let base_dir = shown(&root);
        ServerFolders::at(base_dir.trim_end_matches('/'), theme)
    }

    fn at(base_dir: &str, theme: &str) -> ServerFolders {
        ServerFolders {
            theme_dir: format!("{base_dir}/themes/{theme}"),
            base_dir: base_dir.to_owned(),
        }
    }
}

/// The page a request leads to.
struct Shown<'a> {
    page: &'a Page,
    /// Its place in `pages`. An error page has none.
    at: Option<usize>,
    status: u16,
    /// Whether the visitor asked for the home page, also if there is none.
    is_front: bool,
    /// Which part of a list the address names.
    part: usize,
    /// What the address says to look for.
    wanted: Option<Wanted>,
}

impl Site {
    /// Reads the site in the folder `root`.
    pub fn load(root: &Path) -> Result<Site> {
        Site::load_with(root, &Instead::default())
    }

    /// The same as if this were on the disk. It writes nothing.
    pub fn load_with(root: &Path, instead: &Instead) -> Result<Site> {
        Site::build(root, instead, None, None, Timestamp::now())
    }

    /// The same as if its settings named this theme.
    #[cfg(not(target_os = "wasi"))]
    pub(crate) fn load_with_theme(root: &Path, theme: &str) -> Result<Site> {
        let settings = Map::from_iter([("theme".to_owned(), theme.into())]);
        let instead = Instead {
            settings,
            ..Instead::default()
        };
        Site::load_with(root, &instead)
    }

    /// Reads the site for an export, as if `instead` were on the disk. `address` takes the
    /// place of its `base_url`. What isn't used of the site isn't among the warnings.
    pub(crate) fn load_for_export(root: &Path, instead: &Instead, address: &str) -> Result<Site> {
        Site::build(root, instead, None, Some(address), Timestamp::now())
    }

    /// The same as if it were read at the time `now`, as dates can depend on it.
    pub(crate) fn load_at(root: &Path, address: &str, now: Timestamp) -> Result<Site> {
        Site::build(root, &Instead::default(), None, Some(address), now)
    }

    /// Whether the templates only escape text as a plugin is there: see
    /// `own_autoescape_wins`.
    #[cfg(not(target_os = "wasi"))]
    pub(crate) fn escapes_for_plugin(&self) -> bool {
        self.theme_source.version.is_old() && self.escapes
    }

    /// Reads the site again. If the theme got worse, the new site keeps the
    /// theme of this one.
    pub fn reload(&self) -> Result<Site> {
        let as_it_is = &Instead::default();
        let mut new = Site::load_with(&self.root, as_it_is)?;
        match theme_choice::choose(&new, self) {
            Some(kept) => {
                let mut site =
                    Site::build(&self.root, as_it_is, Some(&kept), None, Timestamp::now())?;
                // The change to wait for is one to the theme on the disk.
                site.theme_files = new.theme_files;
                Ok(site)
            }
            None => {
                new.warnings.extend(new.stops_escaping(self));
                Ok(new)
            }
        }
    }

    /// The warning for a theme which became an old one, so that text which was
    /// escaped isn't any more. Its settings file may only have got lost.
    fn stops_escaping(&self, before: &Site) -> Option<String> {
        let (name, new, old) = (
            &self.cfg.theme,
            self.theme_source.version,
            before.theme_source.version,
        );
        // With the option off, the owner wants it so.
        let is_it = *name == before.cfg.theme
            && new.is_old()
            && !old.is_old()
            && before.escapes
            && !self.escapes
            && self.cfg.raw["twig_config"]["autoescape"] != false;
        is_it.then(|| {
            if before.theme_source.own_version.is_old() {
                return format!(
                    "the plugin PicoDeprecated isn't switched off any more, so the templates of the \
                     theme \"{name}\", which is for version {new} of Pico's themes, no longer escape \
                     text, as in Pico (hint: `PicoDeprecated.enabled: false` in the settings brings \
                     that back)"
                );
            }
            format!(
                "the theme \"{name}\" was for version {old} of Pico's themes and now is for version \
                 {new}, so its templates no longer escape text, as in Pico (hint: `api_version: {old}` \
                 in its pico-theme.yml brings that back)"
            )
        })
    }

    /// The site's folder, spelt as in messages.
    fn shown_root(&self) -> PathBuf {
        shown(&self.root).into()
    }

    /// Whether the theme is an older one, as the one on the disk is worse.
    pub fn keeps_theme(&self) -> bool {
        self.keeps_theme
    }

    /// The real places of the files that make the theme, other than `.twig`
    /// files and its settings. Some may not be there yet.
    pub(crate) fn theme_files(&self) -> &HashSet<PathBuf> {
        &self.theme_files
    }

    /// The folder of the theme.
    #[cfg(not(target_os = "wasi"))]
    pub(crate) fn theme_folder(&self) -> &Path {
        &self.theme_source.dir
    }

    /// Whether something failed that may be over soon, such as reading a page
    /// or template.
    pub(crate) fn needs_retry(&self) -> bool {
        self.needs_retry
    }

    fn build(
        root: &Path,
        instead: &Instead,
        kept: Option<&Kept>,
        export: Option<&str>,
        now: Timestamp,
    ) -> Result<Site> {
        check_folder(root)?;
        let (mut cfg, mut warnings) = Config::load_with(root, &instead.settings)?;
        let own_address;
        if let Some(address) = export {
            own_address = cfg.set_for_export(address);
        } else {
            warnings.extend(left_out::plugins(root, &cfg.raw));
            warnings.extend(left_out::files_in_root(root, &cfg));
            own_address = match &instead.address {
                Some(address) => cfg.set_for_export(address),
                None => cfg.base_url.clone(),
            };
            if leads_out(&cfg.content_dir, root).unwrap_or(false) {
                let real = real_path(&cfg.content_dir)?;
                warnings.push(format!(
                    "the pages come from {}, which is outside the site's folder: every page there \
                     is public",
                    shown(real)
                ));
            }
        }
        let stand_ins = StandIns::of(root, &cfg, &mut warnings);
        if cfg.raw["debug"].is_null() {
            cfg.raw["debug"] = false.into();
        }
        let maybe_old = left_out::maybe_old_plugins(root);
        let mut kept_escapes = None;
        let themes = instead.themes.clone();
        let themes = themes.unwrap_or_else(|| root.join("themes"));
        let theme_source = match kept {
            Some(kept) => {
                warnings.extend(kept.warnings.iter().cloned());
                kept_escapes = keep_theme(&mut cfg, kept.running);
                kept.running.theme_source.clone()
            }
            None => {
                let mut source =
                    ThemeSource::load((root, &themes), &cfg.theme, cfg.count, &mut warnings)?;
                if left_out::is_off("PicoDeprecated", &cfg.raw) {
                    // Pico then treats every theme as a new one.
                    source.version = ThemeVersion::CURRENT;
                }
                source
            }
        };
        let warns_as_old = theme_source.version.is_old() && kept_escapes.is_none();
        if warns_as_old {
            // The theme's own settings are about to join them.
            warnings.extend(autoescape_warning(&cfg, &maybe_old));
        }
        // Before the pages are read, as it has the names of their headers.
        let settings = theme_source.settings(&mut cfg, &maybe_old, &mut warnings)?;
        let escapes = kept_escapes.unwrap_or(settings.escapes);

        // What Pico works out for itself.
        for (name, value) in [
            ("rewrite_url", Json::from(cfg.rewrite_url.unwrap_or(true))),
            ("timezone", cfg.timezone.as_str().into()),
        ] {
            cfg.raw[name] = value;
        }
        let mut opts = settings.meta;
        for (header, key) in stand_ins.headers() {
            opts.headers.retain(|(name, _)| name != header);
            opts.headers.push((header.into(), key.into()));
        }
        opts.now = Some(now.as_second());
        opts.date_format = cfg.date_format.clone();
        opts.timezone = cfg.timezone.clone();
        opts.count = theme_source.count;
        opts.lower_names = theme_source.version.is_before_pico_2();
        let mut tree = ContentTree::scan(&cfg.content_dir, &cfg.content_ext)?;
        warnings.extend(tree.warnings.iter().cloned());
        let due;
        (tree, due) = tree.with(&instead.texts, &instead.shown, &cfg.content_ext);
        let base_url = cfg.base_url.as_deref().unwrap_or("http://localhost/");
        let mut pages = build_pages(&tree, &cfg, base_url, &opts);
        let mut scheduled = None;
        if stand_ins.has(SCHEDULED_POSTS) {
            let zone = date::time_zone(&cfg.timezone).unwrap_or(TimeZone::UTC);
            (tree, scheduled) = hold_back(tree, &mut pages, &due, &zone, now, &mut warnings);
        }
        stand_ins.change_addresses(&cfg, &mut pages);
        for page in pages.iter_mut().filter(|page| page.address != page.id) {
            page.url = page_url(&page.address, base_url, cfg.rewrite_url.unwrap_or(true));
        }
        let is_error_page = |file: &&PageFile| file.id.rsplit('/').next() == Some("404");
        let error_pages: Vec<Page> = tree
            .files
            .iter()
            .filter(is_error_page)
            .map(|file| Page::read(file, String::new(), &opts))
            .collect();
        // Only now, as pages can need templates that nothing else names.
        let mut page_templates = BTreeSet::new();
        if theme_source.version.is_before_pico_2() {
            page_templates.insert(INDEX.to_owned());
            let own = pages.iter().chain(&error_pages).map(Site::template_of);
            page_templates.extend(own.flatten().flatten());
        }
        let mut theme = match kept {
            Some(kept) => kept.running.theme.clone(),
            None => {
                let theme = load_theme(&themes, &cfg.theme, &page_templates)?;
                warnings.extend(theme.warnings.iter().cloned());
                warnings.extend(theme.errors.iter().map(ToString::to_string));
                theme
            }
        };
        if warns_as_old {
            warnings.extend(folders_warning(&cfg.theme, &theme, export.is_some()));
        }
        theme.set_escapes(escapes);
        warnings.extend(stand_ins.unused_templates(&cfg.theme, |name| theme.has(name)));
        let theme_files = theme_files(&theme_source.dir, &theme, &page_templates);
        for page in pages.iter().chain(&error_pages) {
            warnings.extend(page.warnings.iter().cloned());
            warnings.extend(page.error.as_ref().map(ContentError::to_string));
        }
        let not_found = built_in_page(&opts)?;
        let has_settings = opts.count.total().is_some();
        let changing = line_ends::changing(&pages, &error_pages, &not_found, has_settings);
        let changing = changing
            .iter()
            .map(|(page, line)| (*page, *line, CHANGING_END));
        warnings.extend(named(changing, &tree, &cfg));
        // An export makes each page anyway, and finds them then.
        let doubts = match export {
            Some(_) => Vec::new(),
            None => doubts(pages.iter().chain(&error_pages), &cfg),
        };
        let faults = doubts.iter();
        let faults = faults.map(|(page, Refused { line, reason })| (*page, *line, reason.as_str()));
        let markdown_warnings = named(faults, &tree, &cfg);
        warnings.extend(markdown_warnings.iter().cloned());
        let doubtful = doubts.iter().map(|(page, _)| page.id.clone()).collect();

        let is_unread = |page: &Page| matches!(page.error, Some(ContentError::Read { .. }));
        let needs_retry = kept.map_or(theme.has_unread, |kept| kept.needs_retry)
            || pages.iter().chain(&error_pages).any(is_unread);

        let basis = pages
            .iter()
            .chain(&error_pages)
            .map(|page| page.basis)
            .max();
        let reread_at = date::time_zone(&cfg.timezone)
            .and_then(|zone| date::next_change(basis.unwrap_or(Basis::Fixed), now, &zone));
        let due = scheduled.as_ref().and_then(|scheduled| scheduled.next());
        let reread_at = reread_at.into_iter().chain(due).min();

        let extras = stand_ins.extras(&cfg, &pages);
        let pages = Arc::new(pages);
        let data = SiteData::new(
            &cfg,
            pages.clone(),
            folder_name(root, &cfg.content_dir),
            assets_folder(root, &cfg.raw),
            doubtful,
            extras,
        );
        let (theme_url, assets_url) = data.static_urls();
        let theme_folder = (&*theme_source.dir, &*theme_url);
        let files = StaticFiles::new(root, &cfg, theme_folder, &assets_url, &mut warnings)
            .with_context(|| format!("cannot read {}", shown(root)))?;
        if export.is_none() {
            warnings.extend(closed_warnings(&files, root, &data));
        }
        let mut site = Site {
            files,
            markdown_warnings,
            own_address,
            is_export: export.is_some(),
            theme_source,
            escapes,
            theme_files,
            keeps_theme: kept.is_some(),
            needs_retry,
            reread_at,
            not_found,
            data: Arc::new(data),
            folders: match export {
                Some(_) => ServerFolders::at(ServerFolders::IN_EXPORT, &cfg.theme),
                None => ServerFolders::new(root, &cfg.theme),
            },
            root: root.to_owned(),
            cfg,
            tree,
            pages,
            theme,
            warnings,
            error_pages,
            stand_ins,
            redirects: Redirects::default(),
            scheduled,
            told: Mutex::default(),
            listing: Listing::default(),
        };
        if site.stand_ins.has(REDIRECTS) {
            site.read_redirects();
        }
        // Without an index, an export names each such page as it is made.
        if export.is_none() || site.has_index() {
            site.warnings.extend(site.lacked_warnings());
        }
        if site.stand_ins.has(ROBOTS) && !site.has_own(MadeFile::Robots) {
            let warning = made_files::closed_unasked(&site.cfg.raw);
            site.warnings.extend(warning);
        }
        Ok(site)
    }

    /// The rules for browsers, for a file with this type.
    #[cfg(feature = "server")]
    pub(crate) fn policy(&self, content_type: &str) -> String {
        let place = match content_type.starts_with("image/svg") {
            true => security::Place::HeaderOfSvg,
            false => security::Place::Header,
        };
        let own = [&self.own_address, &self.cfg.base_url];
        let own: Vec<&str> = own.into_iter().flatten().map(String::as_str).collect();
        self.cfg.security.policy(&own, place)
    }

    /// Makes the page a visitor asked for. It never fails: a page which
    /// can't be made gives an error page with the status 500. The status 503
    /// means that the server is too busy, and nothing is wrong with the site.
    pub fn handle(&self, req: &PageRequest) -> PageResponse {
        self.handle_while(req, &|| true)
    }

    /// The same, but `may_list` is asked before each page that is only made to
    /// see whether it belongs into a sitemap or feed.
    pub(crate) fn handle_while(
        &self,
        req: &PageRequest,
        may_list: &dyn Fn() -> bool,
    ) -> PageResponse {
        if let Some(file) = self.made_file(req) {
            return made_files::answer(self, file, &self.base_url(req), may_list);
        }
        let shown = self.find(req);
        if shown.at.is_none()
            && let Some(names) = self.names(req)
            && let Some(page) = self.redirect(&names, Some(&self.base_url(req)))
        {
            return page;
        }
        if let Some(at) = shown.at
            && self
                .files
                .is_shut(&verdict(&self.files.top(), &self.pages[at]))
        {
            return self.not_found(req.clone());
        }
        let request = self.request(req, &shown);
        let (status, body, error) = match self.show(&shown, &request) {
            Ok(body) => (shown.status, body, None),
            Err(e) => {
                let status = match e.downcast_ref() {
                    Some(RenderError::Busy(_)) => 503,
                    _ => 500,
                };
                let reason = format!("{e:#}");
                (status, error_page(status, &reason), Some(reason))
            }
        };
        PageResponse {
            status,
            content_type: HTML,
            body,
            location: None,
            error,
            warnings: request.take_warnings(),
        }
    }

    /// Makes the page with this id for an export. Without one, the page for
    /// what isn't there.
    pub(crate) fn make(&self, id: Option<&str>) -> Option<Made> {
        let shown = self.shown(id)?;
        let request = self.request(&PageRequest::default(), &shown);
        let body = self.show(&shown, &request).map_err(|e| format!("{e:#}"));
        Some(Made {
            body,
            warnings: request.take_warnings(),
            reads_query: request.reads_query(),
        })
    }

    /// The id of the page that the server shows for this address, and whether
    /// the query names it, as in `/?sub/page`. A part of a list has its address as
    /// its id, such as `page/2`.
    pub(crate) fn leads_to(&self, path: &str, query: Option<&str>) -> Option<(Cow<'_, str>, bool)> {
        let Target::Page(path) = self.files.target(path) else {
            return None;
        };
        let request = PageRequest {
            path,
            query: query.map(str::to_owned),
            ..PageRequest::default()
        };
        if self.made_file(&request).is_some() {
            return None;
        }
        let is_named = matches!(self.asked(&request), Asked::Name(_));
        let shown = self.find(&request);
        let page = &self.pages[shown.at?];
        let id = match self.part_name(&page.address, shown.part) {
            Some(name) => name.into(),
            None => Cow::from(&page.id),
        };
        Some((id, is_named))
    }

    /// The address of a part of a list. `None` for the page itself.
    fn part_name(&self, address: &str, part: usize) -> Option<String> {
        let pagination = self.data.extras.pagination.as_ref()?;
        (part > 0).then(|| pagination.address(without_index(address), part))
    }

    /// The address of the page with this id. A part of a list has its address as its id.
    pub(crate) fn address_of<'a>(&'a self, id: &'a str) -> &'a str {
        self.data.find(id).map_or(id, |at| &self.pages[at].address)
    }

    /// Whether this is the address of a part of a list, and not the id of a page.
    pub(crate) fn is_part(&self, id: &str) -> bool {
        self.data.find(id).is_none() && self.part(id).is_some()
    }

    /// The part of a list that has this address.
    fn part(&self, address: &str) -> Option<Shown<'_>> {
        let pagination = self.data.extras.pagination.as_ref()?;
        let (page, part) = pagination.split(address)?;
        let Resolution::Page(file) = self.tree.resolve_decoded(page) else {
            return None;
        };
        Some(Shown {
            part,
            ..self.on(self.data.find(&file.id)?)
        })
    }

    /// The page with this place.
    fn on(&self, at: usize) -> Shown<'_> {
        Shown {
            page: &self.pages[at],
            at: Some(at),
            status: 200,
            is_front: self.pages[at].id == "index",
            part: 0,
            wanted: None,
        }
    }

    /// The file that Alola makes for this address, and whether the query names it.
    pub(crate) fn leads_to_made(
        &self,
        path: &str,
        query: Option<&str>,
    ) -> Option<(MadeFile, bool)> {
        let Target::Page(path) = self.files.target(path) else {
            return None;
        };
        let request = PageRequest {
            path,
            query: query.map(str::to_owned),
            ..PageRequest::default()
        };
        let is_named = matches!(self.asked(&request), Asked::Name(_));
        Some((self.made_file(&request)?, is_named))
    }

    fn made_file(&self, req: &PageRequest) -> Option<MadeFile> {
        // Pico doesn't make this one, so it is there without rewriting too.
        if req.path.trim_matches('/') == toc::STYLE && self.offers(MadeFile::TocStyle) {
            return Some(MadeFile::TocStyle);
        }
        let file = match self.asked(req) {
            Asked::Nothing => None,
            Asked::Path(path) => {
                let name = percent_decode_str(path).decode_utf8().ok()?;
                MadeFile::named(name.trim_matches('/'))
            }
            Asked::Name(name) => MadeFile::named(&name),
        };
        file.filter(|file| self.offers(*file))
    }

    /// Whether Alola makes this file. As in Pico, one that the site has comes
    /// first. On the server, its `.htaccess` can close the address.
    pub(crate) fn offers(&self, file: MadeFile) -> bool {
        self.stand_ins.makes(file)
            && !self.has_own(file)
            && (self.is_export || self.files.top().page(file.name()).access != Access::Closed)
    }

    /// Whether the site has a file or folder with this name.
    pub(crate) fn has_own(&self, file: MadeFile) -> bool {
        // Nothing in `plugins/` is sent.
        file != MadeFile::TocStyle && self.root.join(file.name()).symlink_metadata().is_ok()
    }

    /// What to log about each `.htaccess` that can't be read, once.
    pub(crate) fn news(&self) -> Vec<String> {
        self.files.news()
    }

    /// All that was logged about them.
    pub(crate) fn said(&self) -> Vec<String> {
        self.files.said()
    }

    /// Whether the server sends a file for this address, without its base path.
    pub(crate) fn sends(&self, path: &str) -> bool {
        match self.files.target(path) {
            Target::File(wanted) => matches!(self.files.open(&wanted), Ok(Some(_))),
            _ => false,
        }
    }

    /// Fills in the placeholders of an address in the settings.
    pub(crate) fn fill_url(&self, url: &str, base_url: String) -> Option<String> {
        let request = Request::new(self.data.clone(), base_url, "", None);
        request.fill_url(url).ok()
    }

    /// The page for something that isn't there, whatever the visitor asked
    /// for. Its status is 404, unless that page has an error.
    pub(crate) fn not_found(&self, req: PageRequest) -> PageResponse {
        let nowhere = PageRequest::nowhere();
        self.handle(&PageRequest {
            path: nowhere.path,
            query: nowhere.query,
            ..req
        })
    }

    /// The variables that a template gets for this request.
    pub fn context(&self, req: &PageRequest) -> Result<Value> {
        let shown = self.find(req);
        self.variables(&shown, &self.request(req, &shown))
    }

    fn request(&self, req: &PageRequest, shown: &Shown) -> Arc<Request> {
        let query = req.query.as_deref().unwrap_or("");
        let base_url = self.base_url(req);
        let mut request = Request::new(self.data.clone(), base_url, query, shown.at);
        if self.data.extras.search.is_some() {
            let words = request.query.get("q").and_then(Option::as_deref);
            let address = without_index(&shown.page.address);
            let of_form = Wanted::of_form(address, words.unwrap_or(""));
            request.wanted = shown.wanted.clone().or(of_form);
            // An export doesn't read it.
            let has_rules = request.wanted.is_some() && !self.is_export;
            request.rules = has_rules.then(|| self.files.top());
        }
        Arc::new(request)
    }

    fn base_url(&self, req: &PageRequest) -> String {
        match &self.cfg.base_url {
            Some(url) => url.clone(),
            None => base_url(&req.host, req.https),
        }
    }

    fn find(&self, req: &PageRequest) -> Shown<'_> {
        let error_page = match self.resolve(req) {
            Resolution::Page(file) => match self.data.find(&file.id) {
                Some(at) => return self.on(at),
                None => None,
            },
            Resolution::NotFound { error_page } => match self.find_more(req) {
                Some(shown) => return shown,
                None => error_page,
            },
        };
        let page =
            error_page.and_then(|file| self.error_pages.iter().find(|page| page.id == file.id));
        Shown {
            page: page.unwrap_or(&self.not_found),
            at: None,
            status: 404,
            is_front: self.asked(req).is_index(),
            part: 0,
            wanted: None,
        }
    }

    /// The address that a visitor asks for, decoded.
    fn names(&self, req: &PageRequest) -> Option<String> {
        let names = match self.asked(req) {
            Asked::Nothing => None,
            Asked::Path(path) => safe_url_segments(path),
            Asked::Name(name) => safe_segments(name.split('/').map(str::to_owned)),
        }?;
        Some(names.join("/"))
    }

    fn read_redirects(&mut self) {
        // The query names a page in any case.
        let asked = |address: &str| PageRequest {
            query: Some(encoded_url(address, "", false)[1..].to_owned()),
            ..PageRequest::default()
        };
        let top = self.cfg.base_url.as_deref().map_or("/", url_path);
        let why_not = |old: &str| {
            let is_page = self.find(&asked(old)).at.is_some();
            if is_page || self.made_file(&asked(old)).is_some() {
                return Some("there is a page at this address, and it comes first");
            }
            // Such as `con`, which is always there.
            let is_odd = old.split('/').any(windows::is_odd_here);
            if !old.is_empty() && !is_odd && self.root.join(old).symlink_metadata().is_ok() {
                return Some("there is a file or folder at this address, and it comes first");
            }
            match self.files.target(&encoded_url(old, top, true)) {
                Target::Page(_) => None,
                _ => Some("this is in a folder for files, where only files count"),
            }
        };
        let mut warnings = Vec::new();
        self.redirects = Redirects::new(
            &self.cfg.raw[REDIRECTS],
            &self.pages,
            self.own_address.as_deref(),
            |address| self.find(&asked(address)).at,
            why_not,
            &mut warnings,
        );
        self.warnings.extend(warnings);
    }

    /// What leads visitors from this old address to the new one, if there is one.
    /// `own` is the address of the site, if it is known.
    pub(crate) fn redirect(&self, old: &str, own: Option<&str>) -> Option<PageResponse> {
        let to = self.redirects.get(old)?;
        let top = self.files.top();
        let is_closed = match to {
            To::Page(at, _) => {
                let verdict = verdict(&top, &self.pages[*at]);
                // An export has the page, so it has what leads there too.
                self.files.is_shut(&verdict) && !(self.is_export && verdict.unread.is_some())
            }
            // It could lead back here, and nobody knew before.
            To::Web(url) => own.and_then(|own| inside(url, own)).is_some_and(|path| {
                asked(path).is_some_and(|name| self.redirects.get(&name).is_some())
            }),
            To::Path(_) => false,
        };
        if is_closed || !self.is_export && top.page(old).access == Access::Closed {
            return None;
        }
        let base_url = match own {
            Some(own) if !self.is_export => own.to_owned(),
            _ => self.base_url(&PageRequest::default()),
        };
        let url = to.url(&self.pages, &base_url, self.cfg.rewrite_url.unwrap_or(true));
        let shown = escape(&url).ok()?;
        Some(PageResponse {
            status: 301,
            content_type: HTML,
            body: format!(
                "<!DOCTYPE html>\n<html>\n<head>\n<meta charset=\"utf-8\">\n<title>Moved</title>\n\
                 <link rel=\"canonical\" href=\"{shown}\">\n\
                 <meta http-equiv=\"refresh\" content=\"0; url={shown}\">\n</head>\n\
                 <body><p>This page has <a href=\"{shown}\">moved</a>.</p></body>\n</html>\n"
            ),
            location: Some(url),
            error: None,
            warnings: Vec::new(),
        })
    }

    /// What a plugin shows at an address for which the site has no page.
    fn find_more(&self, req: &PageRequest) -> Option<Shown<'_>> {
        let address = self.names(req)?;
        let short = self.data.extras.short.get(&address);
        let short = short.map(|at| self.on(*at));
        short
            .or_else(|| self.part(&address))
            .or_else(|| self.found(req))
    }

    /// The page that shows what a visitor looks for at an address such as
    /// `search/words`.
    fn found(&self, req: &PageRequest) -> Option<Shown<'_>> {
        self.data.extras.search.as_ref()?;
        let wanted = match self.asked(req) {
            Asked::Nothing => None,
            Asked::Path(path) => Wanted::of_path(path),
            Asked::Name(name) => Wanted::of_path(&name.replace('%', "%25")),
        }?;
        let Resolution::Page(file) = self.tree.resolve_decoded(&wanted.page()) else {
            return None;
        };
        Some(Shown {
            wanted: Some(wanted),
            ..self.on(self.data.find(&file.id)?)
        })
    }

    /// The plugin PicoSearch, if the site has it.
    pub(crate) fn search(&self) -> Option<&Search> {
        self.data.extras.search.as_ref()
    }

    /// Whether the page with this address shows what PicoSearch finds.
    pub(crate) fn is_search(&self, address: &str) -> bool {
        self.search().is_some() && search::is_page(without_index(address))
    }

    /// The words in an address such as `search/words`, still percent-encoded.
    pub(crate) fn words_in(&self, path: &str) -> Option<String> {
        self.search()?;
        let request = PageRequest {
            path: format!("/{path}"),
            ..PageRequest::default()
        };
        Some(self.find(&request).wanted?.terms)
    }

    fn resolve(&self, req: &PageRequest) -> Resolution {
        match self.asked(req) {
            Asked::Nothing => Resolution::NotFound {
                error_page: match self.tree.resolve_decoded("404") {
                    Resolution::NotFound { error_page } => error_page,
                    Resolution::Page(_) => None,
                },
            },
            Asked::Path(path) => self.tree.resolve(path),
            Asked::Name(name) => self.tree.resolve_decoded(&name),
        }
    }

    /// Pico's `evaluateRequestUrl`. A page named in the query comes first,
    /// as in `/?sub/page`.
    fn asked<'a>(&self, req: &'a PageRequest) -> Asked<'a> {
        let query = req.query.as_deref().unwrap_or("");
        let first = match query.split_once('&') {
            // With nothing before the `&`, PHP takes it all. To PHP `0` is
            // nothing.
            Some(("" | "0", _)) | None => query,
            Some((first, _)) => first,
        };
        if !query.is_empty() && query != "0" && !first.contains('=') {
            let Ok(name) = percent_decode_str(first).decode_utf8() else {
                return Asked::Nothing;
            };
            return match name.trim_matches('/') {
                // To PHP this is no name at all.
                "0" => Asked::Path("/"),
                name => Asked::Name(name.to_owned()),
            };
        }

        let path = req.path.split(['?', '#']).next().unwrap_or("");
        let name = path.trim_matches('/');
        if name.is_empty() || name == "index.php" || name == "0" {
            return Asked::Path("/");
        }
        // Without rewriting, Pico only ever sees requests for `index.php`.
        if self.cfg.rewrite_url == Some(false) {
            return Asked::Nothing;
        }
        Asked::Path(path)
    }

    /// The template a page names, if any. `Some(None)` is one which isn't a
    /// name.
    pub(crate) fn template_of(page: &Page) -> Option<Option<String>> {
        let name = page.meta.get("template").filter(|name| is_truthy(name))?;
        Some(php::to_text(name).map(|name| format!("{name}.twig")))
    }

    /// The files that can be the template with this name, the first choice
    /// first.
    fn template_files(&self, name: &str) -> Vec<String> {
        let mut files = vec![name.to_owned()];
        if self.theme_source.version.is_before_pico_2() {
            files.push(html_name(name));
        }
        files
    }

    /// The one of them which is there.
    pub(crate) fn template_file(&self, name: &str) -> Option<String> {
        let mut files = self.template_files(name).into_iter();
        files.find(|file| self.theme.has(file))
    }

    pub(crate) fn has_index(&self) -> bool {
        self.template_file(INDEX).is_some()
    }

    /// The templates that pages ask for by name and the theme lacks, with the files of
    /// these pages. Without an index, that is one of them.
    pub(crate) fn lacked_templates(&self) -> BTreeMap<String, Vec<String>> {
        let mut lacked: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let pages = self.pages.iter().chain(&self.error_pages);
        for page in pages.filter(|page| page.error.is_none()) {
            let name = match Site::template_of(page) {
                Some(Some(name)) => name,
                Some(None) => continue,
                None => INDEX.into(),
            };
            if self.template_file(&name).is_none() {
                let file = self.data.file_name(&page.id);
                lacked.entry(name).or_default().push(file);
            }
        }
        lacked
    }

    /// What to say about these, a line for each.
    pub(crate) fn lacked_warnings(&self) -> Vec<String> {
        let index = self.template_file(INDEX);
        let say = |(name, mut files): (String, Vec<String>)| {
            files.sort();
            let (these, are, show) = match files.len() {
                1 => ("this page", "is", "shows"),
                _ => ("these pages", "are", "show"),
            };
            let what = match &index {
                Some(index) => format!("{are} shown with {index}, where Pico shows an error"),
                None => format!("{show} an error"),
            };
            let names = no_template(&self.template_files(&name));
            format!("{names}, so {these} {what}: {}", left_out::listed(&files))
        };
        self.lacked_templates().into_iter().map(say).collect()
    }

    /// The page with this id, also if it is an error page. Without an id, the
    /// one for what isn't there.
    pub(crate) fn page(&self, id: Option<&str>) -> Option<&Page> {
        self.shown(id).map(|shown| shown.page)
    }

    fn shown(&self, id: Option<&str>) -> Option<Shown<'_>> {
        let Some(id) = id else {
            return Some(self.find(&PageRequest::nowhere()));
        };
        if let Some(at) = self.data.find(id) {
            return Some(self.on(at));
        }
        if let Some(shown) = self.part(id) {
            return Some(shown);
        }
        Some(Shown {
            page: self.error_pages.iter().find(|page| page.id == id)?,
            at: None,
            status: 404,
            is_front: false,
            part: 0,
            wanted: None,
        })
    }

    /// Whether this page can be made, named as for `page`. `None` if the server
    /// is too busy to tell.
    pub(crate) fn can_show(&self, id: Option<&str>) -> Option<bool> {
        let Some(shown) = self.shown(id) else {
            return Some(false);
        };
        let request = self.request(&PageRequest::default(), &shown);
        match self.show(&shown, &request) {
            Ok(_) => Some(true),
            Err(e) if matches!(e.downcast_ref(), Some(RenderError::Busy(_))) => None,
            Err(_) => Some(false),
        }
    }

    /// The file of a page as messages name it.
    pub(crate) fn file_name(&self, page: &Page) -> String {
        self.id_file_name(&page.id)
    }

    pub(crate) fn id_file_name(&self, id: &str) -> String {
        self.data.file_name(id)
    }

    fn show(&self, shown: &Shown, request: &Arc<Request>) -> Result<String> {
        let page = shown.page;
        if let Some(error) = self.data.error_text(page) {
            bail!("{error}");
        }
        let file = self.data.file_name(&page.id);
        let template = match Site::template_of(page) {
            Some(name) => {
                name.ok_or_else(|| anyhow!("{file}: the template must be a name, not a list"))?
            }
            None => INDEX.into(),
        };
        // Pico shows an error if the first isn't there. But a page is better than none, as
        // few themes have the templates that were made for another one.
        let found = self.template_file(&template);
        let Some(template) = found.or_else(|| self.template_file(INDEX)) else {
            bail!("{file}: {}", no_template(&self.template_files(&template)));
        };
        let context = self.variables(shown, request)?;
        self.theme
            .render(&template, context)
            .map_err(|e| match e.downcast_ref() {
                Some(RenderError::Template(msg)) => anyhow!("themes/{}/{msg}", self.cfg.theme),
                _ => e,
            })
    }

    /// Pico's `getTwigVariables`, and what its plugin PicoDeprecated adds for
    /// old themes.
    fn variables(&self, shown: &Shown, request: &Arc<Request>) -> Result<Value> {
        let html = match shown.at {
            Some(at) => request.content(at),
            None => request.html(shown.page.body(), shown.page),
        };
        let mut html = html.map_err(|reason| anyhow!(reason))?;
        let mut toc = None;
        if let Some(plugin) = &self.data.extras.toc {
            let file = self.data.file_name(&shown.page.id);
            let made = plugin.add(&html, &shown.page.meta);
            let (page, list) = made.map_err(|reason| anyhow!("{file}: {reason}"))?;
            html = page.into();
            toc = Some(Value::from_object(Content(list.into())));
        }
        let (previous, next) = shown.at.map_or((None, None), |at| self.data.siblings(at));
        let mut own = vec![
            (
                "meta",
                match shown.at {
                    Some(at) => self.data.shown_meta(at),
                    None => self.data.meta_of(shown.page),
                },
            ),
            ("content", Value::from_object(Content(html))),
            ("previous_page", request.page(previous)),
            ("current_page", request.page(shown.at)),
            ("next_page", request.page(next)),
        ];
        let version = self.theme_source.version;
        if version.is_old() {
            own.extend([
                ("prev_page", request.page(previous)),
                ("base_dir", self.folders.base_dir.as_str().into()),
                ("theme_dir", self.folders.theme_dir.as_str().into()),
            ]);
        }
        if version.is_before_pico_2() {
            let rewrites = self.cfg.rewrite_url.unwrap_or(true);
            own.extend([
                ("rewrite_url", rewrites.into()),
                ("is_front_page", shown.is_front.into()),
            ]);
        }
        if let Some(pagination) = &self.data.extras.pagination {
            own.extend(pagination_variables(pagination, shown.part.max(1), request));
        }
        if let Some(related) = &self.data.extras.related {
            let places = shown.at.map(|at| related.to(at, &self.pages));
            own.push((
                "related_pages",
                request.pages(Some(places.unwrap_or_default())),
            ));
        }
        if self.stand_ins.has(PAGES_IMAGES) {
            let base_url = &request.base_url;
            let (root, id) = (self.shown_root(), &shown.page.id);
            let mut skipped = Vec::new();
            let found = images::of_page(&root, &self.cfg.raw, id, base_url, &mut skipped);
            for name in skipped {
                let mut told = self.told.lock().unwrap_or_else(PoisonError::into_inner);
                if told.insert(name.clone()) {
                    request.warn(format!(
                        "{}: {} (hint: put the file or folder itself there)",
                        name.trim_end_matches('/'),
                        images::LEADS_OUT
                    ));
                }
            }
            own.push((
                "images",
                from_json(&found.map_err(|reason| anyhow!(reason))?),
            ));
        }
        own.extend(pico_api::nested_pages(request).map(|all| ("nested_pages", all)));
        own.extend(pico_api::old_menu(request).map(|menu| ("at_navigation", menu)));
        own.extend(pico_api::categories(request).map(|all| ("pico_categories_page", all)));
        own.extend(toc.map(|toc| ("toc", toc)));
        if self.data.extras.search.is_some() {
            let terms = request.wanted.as_ref().map(|wanted| &*wanted.terms);
            own.push(("search_terms", terms.into()));
        }
        Ok(Value::from_pairs(
            request.variables().into_iter().chain(own),
        ))
    }
}

/// The pages whose date is still to come.
#[derive(Debug)]
pub(crate) struct Scheduled {
    count: usize,
    /// The date of the first, in Unix time.
    next: i64,
}

impl Scheduled {
    fn next(&self) -> Option<Timestamp> {
        Timestamp::from_second(self.next).ok()
    }

    /// What to say of them in an export.
    pub(crate) fn note(&self, timezone: &str) -> String {
        let (these, their) = match self.count {
            1 => ("1 page is".to_owned(), "its"),
            count => (format!("{count} pages are"), "their"),
        };
        let date = date::time_zone(timezone)
            .and_then(|zone| date::format("%Y-%m-%d at %H:%M", self.next, &zone).ok());
        let next = match date {
            Some(date) => {
                format!(" The next one is due on {date} ({timezone}), and needs a new export then")
            }
            None => String::new(),
        };
        format!("{these} left out, as {their} date is still to come.{next}")
    }
}

/// Takes out the pages whose date is still to come, but for some.
fn hold_back(
    tree: ContentTree,
    pages: &mut Vec<Page>,
    not_these: &HashSet<String>,
    zone: &TimeZone,
    now: Timestamp,
    warnings: &mut Vec<String>,
) -> (ContentTree, Option<Scheduled>) {
    let later = |page: &Page| {
        let time = page.local_time(zone, now).ok().flatten();
        time.filter(|time| *time > now.as_second())
    };
    let mut held = HashSet::new();
    for page in pages.iter().filter(|page| !not_these.contains(&page.id)) {
        let unclear = page.local_time(zone, now).err();
        if let Some(why) = &unclear {
            let file = tree.files.iter().find(|file| file.id == page.id);
            let file = file.map_or(page.id.clone(), |file| shown(&file.path));
            warnings.push(format!(
                "{file}: left out, as {why}, so nobody knows when it is due (hint: write it like \
                 2027-01-05 or 2027-01-05 09:00)"
            ));
        }
        if unclear.is_some() || later(page).is_some() {
            held.insert(page.id.clone());
        }
    }
    // Drafts aren't shown then either.
    let times = pages
        .iter()
        .filter(|page| !page.is_draft() && held.contains(&page.id));
    let times: Vec<i64> = times.filter_map(later).collect();
    pages.retain(|page| !held.contains(&page.id));
    let scheduled = times.iter().min().map(|next| Scheduled {
        count: times.len(),
        next: *next,
    });
    (tree.without(&held), scheduled)
}

/// What the plugin Pagination gives to templates. As there, a list or number that
/// is empty isn't there at all.
fn pagination_variables(
    pagination: &Pagination,
    part: usize,
    request: &Arc<Request>,
) -> Vec<(&'static str, Value)> {
    let total = pagination.total();
    // As there, also on other pages, these lead to the main list.
    let url = |part| request.page_url(&pagination.address("", part));
    let next = if part < total {
        url(part + 1)
    } else {
        String::new()
    };
    let prev = if part > 1 {
        url(part - 1)
    } else {
        String::new()
    };
    let [both, next_link, prev_link] = pagination.links(&next, &prev);
    let mut variables = vec![
        ("page_number", part.into()),
        ("page_indicator", pagination.indicator.as_str().into()),
        ("next_page_url", next.into()),
        ("prev_page_url", prev.into()),
        ("next_page_link", next_link.into()),
        ("prev_page_link", prev_link.into()),
        ("pagination_links", both.into()),
        ("page_of_page", format!("Page {part} of {total}.").into()),
    ];
    if total > 0 {
        variables.push(("total_pages", total.into()));
        variables.push(("paged_pages", request.pages(Some(pagination.part(part)))));
    }
    variables
}

/// What a request names, before anything is looked up.
enum Asked<'a> {
    /// Something which is never there.
    Nothing,
    /// Still percent-encoded.
    Path(&'a str),
    Name(String),
}

impl Asked<'_> {
    fn is_index(&self) -> bool {
        let name = match self {
            Asked::Nothing => return false,
            Asked::Path(path) => path,
            Asked::Name(name) => name.as_str(),
        };
        matches!(name.trim_matches('/'), "" | "index")
    }
}

/// The pages whose HTML may differ from Pico's or can't be made, with the reason
/// and the line in the file.
fn doubts<'p>(pages: impl Iterator<Item = &'p Page>, cfg: &Config) -> Vec<(&'p Page, Refused)> {
    let options = MarkdownOptions::from_config(cfg);
    let doubt = |page: &'p Page| {
        let text = page
            .text()
            .filter(|text| Converter::can_doubt(&options, text))?;
        let mut doubt = match Converter::new(&options).html(text, false) {
            Ok(html) => html.doubt?.into(),
            Err(refused) => refused,
        };
        doubt.line += page.lines_before_text();
        Some((page, doubt))
    };
    pages.filter_map(doubt).collect()
}

/// What the site's `.htaccess` says about a page, at whichever of its addresses.
pub(crate) fn verdict(top: &Top, page: &Page) -> Verdict {
    let own = top.page(&page.id);
    if page.address == page.id {
        return own;
    }
    let short = top.page(&page.address);
    if short.access > own.access {
        short
    } else {
        own
    }
}

/// What the `.htaccess` files in the served folders do.
fn closed_warnings(files: &StaticFiles, root: &Path, data: &SiteData) -> Vec<String> {
    let mut found = files.closed(root);
    let top = files.top();
    let mut pages = Vec::new();
    for page in data.pages.iter() {
        let verdict = verdict(&top, page);
        files.is_shut(&verdict);
        match (verdict.access, verdict.line) {
            (Access::Closed, Some(line)) => pages.push((data.file_name(&page.id), line)),
            (Access::Unclear, _) if !found.iter().any(|(name, _)| name == ".htaccess") => {
                found.push((".htaccess".into(), Access::Unclear));
            }
            _ => {}
        }
    }
    let named = |wanted: Access| -> Vec<String> {
        let folders = found.iter().filter(|(_, access)| *access == wanted);
        folders.map(|(folder, _)| folder.clone()).collect()
    };
    let (closed, unclear) = (named(Access::Closed), named(Access::Unclear));
    let mut warnings: Vec<String> = pages
        .iter()
        .take(NAMED)
        .map(|(file, line)| {
            format!("{file}: not served, as the site's .htaccess closes this page with {line}")
        })
        .collect();
    if pages.len() > NAMED {
        warnings.push(format!(
            "{} more pages aren't served, as the site's .htaccess closes them",
            pages.len() - NAMED
        ));
    }
    if !closed.is_empty() {
        warnings.push(format!(
            "not served, as an .htaccess closes them: {}",
            left_out::listed(&closed)
        ));
    }
    if !unclear.is_empty() {
        let place = |name: &String| match name.ends_with('/') {
            true => format!("{name}.htaccess"),
            false => name.clone(),
        };
        let unclear: Vec<String> = unclear.iter().map(place).collect();
        warnings.push(format!(
            "served all the same, as Alola doesn't understand each line of an .htaccess. Check \
             whether these are to be private: {}",
            left_out::listed(&unclear)
        ));
    }
    warnings.extend(files.news());
    warnings
}

/// The files which make the theme in the folder `dir` and which don't end with
/// `.twig`. A link counts with everything on its way, also if nothing is there.
fn theme_files(
    dir: &Path,
    theme: &ThemeEnv,
    page_templates: &BTreeSet<String>,
) -> HashSet<PathBuf> {
    let html = page_templates
        .iter()
        .filter_map(|name| normal_name(&html_name(name)));
    let mut files: HashSet<PathBuf> = theme
        .other_files()
        .chain(html)
        .map(|name| dir.join(name))
        .collect();
    let links = files.iter().chain(&theme.links);
    let targets: Vec<PathBuf> = links.flat_map(|file| link_targets(file)).collect();
    files.extend(targets);
    files
}

/// Whether the site's own `autoescape` counts for an old theme.
///
/// PicoDeprecated means to let it win, but it only sees the setting if its part
/// for old themes is there before the settings are read. A plugin for an older
/// version of Pico brings that part in, and the theme itself is too late. Which
/// version a plugin is for can't be told here, so any plugin will do: text that
/// is escaped does less harm. `true` never counts, as Pico turns it into `html`
/// and then doesn't know it again.
fn own_autoescape_wins(cfg: &Config, maybe_old: &[String]) -> bool {
    cfg.raw["twig_config"]["autoescape"] == "html" && !maybe_old.is_empty()
}

/// What the site's own `autoescape` does with an old theme, if it is on. The
/// settings mustn't have those of the theme in them yet.
fn autoescape_warning(cfg: &Config, maybe_old: &[String]) -> Option<String> {
    let own = &cfg.raw["twig_config"]["autoescape"];
    if own_autoescape_wins(cfg, maybe_old) {
        Some(format!(
            "setting \"twig_config\": autoescape is on, so the templates of the theme \"{}\" escape \
             text. The theme is for a version before Pico 2.1, and for such a theme Pico only does so \
             if a plugin for an older version of Pico is there too. Alola can't tell whether one of \
             these is: {}",
            cfg.theme,
            left_out::listed(maybe_old)
        ))
    } else if is_truthy(own) {
        let unless = if *own == true {
            ""
        } else {
            " without plugins for older versions"
        };
        Some(format!(
            "setting \"twig_config\": autoescape has no effect, as in Pico{unless}, because the theme \
             \"{}\" is for a version before Pico 2.1: its templates print text as it is (hint: they \
             can use the filter `escape`)",
            cfg.theme
        ))
    } else {
        None
    }
}

/// What an old theme can show of the server.
fn folders_warning(name: &str, theme: &ThemeEnv, is_export: bool) -> Option<String> {
    let seen = match is_export {
        true => format!(
            "an export doesn't show yours, and has {} in their place",
            ServerFolders::IN_EXPORT
        ),
        false => "as in Pico, visitors can see them if the page prints them".to_owned(),
    };
    if let Some(template) = theme.reader_of(&ServerFolders::NAMES) {
        return Some(format!(
            "themes/{name}/{template}: this uses {}, which are folders on the server; {seen}",
            ServerFolders::NAMES.join(" or ")
        ));
    }
    let template = theme.reader_of(&["twig_variable"])?;
    Some(format!(
        "themes/{name}/{template}: this uses `_context`, which has {} as well, folders on the \
         server; {seen}",
        ServerFolders::NAMES.join(" and ")
    ))
}

/// Without this, the first thing that is missing would be the theme.
pub(crate) fn check_folder(root: &Path) -> Result<()> {
    let hint = "(hint: --root gives the folder of the site)";
    match root.metadata() {
        Ok(meta) if meta.is_dir() => Ok(()),
        Ok(_) => bail!("{} is not a folder {hint}", shown(root)),
        Err(e) if e.kind() == ErrorKind::NotFound => {
            bail!("there is no folder {} {hint}", shown(root))
        }
        Err(e) => Err(e).with_context(|| format!("cannot read {}", shown(root))),
    }
}

fn load_theme(themes: &Path, name: &str, page_templates: &BTreeSet<String>) -> Result<ThemeEnv> {
    let dir = themes.join(name);
    ThemeEnv::load_for_pages(&dir, page_templates).map_err(|errors| {
        let errors: Vec<String> = errors.iter().map(ToString::to_string).collect();
        anyhow!("the theme \"{name}\" can't be used:\n{}", errors.join("\n"))
    })
}

/// Puts the name of the running theme into the settings. If they name another
/// one, this returns whether to escape, as their own option is meant for that.
fn keep_theme(cfg: &mut Config, running: &Site) -> Option<bool> {
    if cfg.theme == running.cfg.theme {
        return None;
    }
    cfg.theme.clone_from(&running.cfg.theme);
    cfg.raw["theme"] = cfg.theme.as_str().into();
    let escapes = running.cfg.raw["twig_config"]["autoescape"].clone();
    match &mut cfg.raw["twig_config"] {
        Json::Object(twig) => {
            twig.insert("autoescape".into(), escapes);
        }
        other => *other = Map::from_iter([("autoescape".to_owned(), escapes)]).into(),
    }
    Some(running.escapes)
}

/// Warnings that name the first pages for each reason, and count the others.
fn named<'a>(
    faults: impl Iterator<Item = (&'a Page, usize, &'a str)>,
    tree: &ContentTree,
    cfg: &Config,
) -> Vec<String> {
    let mut warnings = Vec::new();
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for (page, line, reason) in faults {
        let count = counts.entry(reason).or_default();
        *count += 1;
        if *count <= NAMED {
            let file = tree.root.join(format!("{}{}", page.id, cfg.content_ext));
            warnings.push(format!("{}:{line}: {reason}", shown(&file)));
        }
    }
    for (reason, count) in counts {
        match count.saturating_sub(NAMED) {
            0 => {}
            1 => warnings.push(format!("1 more page has the same: {reason}")),
            more => warnings.push(format!("{more} more pages have the same: {reason}")),
        }
    }
    warnings
}

/// A theme's folder and what its `pico-theme.yml` says.
#[derive(Debug, Clone)]
struct ThemeSource {
    /// Its real place, without links.
    dir: PathBuf,
    /// As messages name it.
    file: PathBuf,
    /// The version it counts as.
    version: ThemeVersion,
    /// The one in the file.
    own_version: ThemeVersion,
    /// The rest of the file.
    own: Map<String, Json>,
    /// For the YAML of the pages.
    count: YamlCount,
}

/// The theme's settings with those of the site on top.
struct ThemeSettings {
    escapes: bool,
    meta: MetaOptions,
}

impl ThemeSource {
    /// `count` is that of the site's settings, which Pico reads first.
    fn load(
        folders: (&Path, &Path),
        name: &str,
        mut count: YamlCount,
        warnings: &mut Vec<String>,
    ) -> Result<ThemeSource> {
        let dir = theme_folder(folders, name)?;
        let file = dir.join("pico-theme.yml");
        let is_there = file.is_file() || file.is_symlink();
        let mut own = if is_there {
            refuse_link_out(&file, &dir)?;
            read_yaml_map(&file, &mut count, warnings)?
        } else {
            Map::new()
        };
        let version = own.shift_remove("api_version");
        if is_unreadable(version.as_ref()) {
            warnings.push(format!(
                "{}: api_version isn't a version number, so the theme counts as one for version 0, \
                 the oldest",
                shown(&file)
            ));
        }
        let version = ThemeVersion::read(version.as_ref());
        let dir = real_path(&dir).with_context(|| format!("cannot read {}", shown(&dir)))?;
        Ok(ThemeSource {
            dir,
            file,
            version,
            own_version: version,
            own,
            count,
        })
    }

    /// Pico's `loadTheme`. Puts the result into `cfg.raw` for themes.
    fn settings(
        &self,
        cfg: &mut Config,
        maybe_old: &[String],
        warnings: &mut Vec<String>,
    ) -> Result<ThemeSettings> {
        let own_wins = own_autoescape_wins(cfg, maybe_old);
        let mut theme = self.own.clone();
        let own_twig = theme.shift_remove("twig_config");
        let mut twig = Map::from_iter([
            ("debug".to_owned(), cfg.raw["debug"].clone()),
            ("cache".to_owned(), false.into()),
            ("auto_reload".to_owned(), Json::Null),
            ("autoescape".to_owned(), "html".into()),
            ("strict_variables".to_owned(), false.into()),
            ("charset".to_owned(), "utf-8".into()),
        ]);
        for name in ["autoescape", "strict_variables", "charset"] {
            if let Some(value) = own_twig.as_ref().and_then(|own| own.get(name))
                && !value.is_null()
            {
                twig[name] = value.clone();
            }
        }
        if let Json::Object(site) = &cfg.raw["twig_config"] {
            for (name, value) in site {
                if !twig.contains_key(name) {
                    warnings.push(format!(
                        "setting \"twig_config\": unknown option \"{name}\""
                    ));
                }
                twig.insert(name.clone(), value.clone());
            }
        }
        let escapes = check_twig_options(&mut twig, self.version, own_wins)?;
        cfg.raw["twig_config"] = twig.into();

        let mut meta = MetaOptions::default();
        if let Some(Json::Object(headers)) = theme.shift_remove("meta") {
            for (name, key) in headers {
                let key = php::to_text(&key).ok_or_else(|| {
                    anyhow!(
                        "{}: the meta header \"{name}\" must have a name, not a list",
                        shown(&self.file)
                    )
                })?;
                if !meta.headers.iter().any(|(known, _)| *known == name) {
                    meta.headers.push((name, key));
                }
            }
        }

        // The site's own settings win. A list has the keys 0, 1 and so on.
        let mut merged = match cfg.raw["theme_config"].take() {
            Json::Object(site) => site,
            Json::Array(site) => (0..)
                .zip(site)
                .map(|(at, value): (usize, Json)| (at.to_string(), value))
                .collect(),
            _ => Map::new(),
        };
        for (name, value) in theme {
            merged.entry(name).or_insert(value);
        }
        cfg.raw["theme_config"] = merged.into();
        Ok(ThemeSettings { escapes, meta })
    }
}

/// Refuses options which would change the page in a way that isn't here.
/// Returns whether templates escape.
///
/// Those of old themes only do if `own_wins`: see `own_autoescape_wins`.
fn check_twig_options(
    twig: &mut Map<String, Json>,
    version: ThemeVersion,
    own_wins: bool,
) -> Result<bool> {
    let escapes = match &twig["autoescape"] {
        Json::Bool(true) if version.is_old() => {
            twig["autoescape"] = "html".into();
            false
        }
        _ if version.is_old() => own_wins,
        Json::Bool(false) => false,
        Json::Bool(true) => true,
        Json::String(strategy) if strategy == "html" => true,
        other => bail!(
            "twig_config: autoescape {other} is not supported; it can be \"html\", true or false"
        ),
    };
    if escapes {
        twig["autoescape"] = "html".into();
    }
    if is_truthy(&twig["strict_variables"]) {
        bail!(
            "twig_config: strict_variables is not supported, as a missing variable is always \
             empty here; set it to false"
        );
    }
    let is_utf8 = twig["charset"]
        .as_str()
        .is_some_and(|name| ["utf-8", "utf8"].contains(&name.to_ascii_lowercase().as_str()));
    if !is_utf8 {
        bail!(
            "twig_config: charset {} is not supported; it can only be utf-8",
            twig["charset"]
        );
    }
    Ok(escapes)
}

/// The folder of the theme, which must be inside `themes`.
fn theme_folder((root, themes): (&Path, &Path), name: &str) -> Result<PathBuf> {
    let is_plain = !name.is_empty()
        && !name.contains(['\\', '\0'])
        && Path::new(name)
            .components()
            .all(|part| matches!(part, Component::Normal(_)));
    if !is_plain {
        bail!("setting \"theme\": \"{name}\" is not the name of a theme");
    }
    let dir = themes.join(name);
    let real = real_path(&dir)
        .with_context(|| format!("setting \"theme\": there is no folder {}", shown(&dir)));
    let is_empty = ["config", "content", "themes"]
        .iter()
        .all(|name| !root.join(name).exists());
    if real.is_err() && is_empty {
        bail!(
            "the folder {} has no site (hint: `alola new FOLDER` makes one, and --root gives the \
             folder of one that is there)",
            shown(root)
        );
    }
    let real = real?;
    let real_themes =
        real_path(themes).with_context(|| format!("cannot read {}", shown(themes)))?;
    if real == real_themes || !real.starts_with(&real_themes) {
        bail!("setting \"theme\": \"{name}\" leads to outside the folder themes");
    }
    Ok(dir)
}

/// `dir` as messages name it: from the site's folder if it is inside.
fn folder_name(root: &Path, dir: &Path) -> String {
    let dir = shown(dir.strip_prefix(root).unwrap_or(dir));
    format!("{}/", dir.trim_end_matches('/'))
}

/// Pico's `getUrlFromPath` for the folder with assets.
fn assets_folder(root: &Path, config: &Json) -> String {
    let dir = Path::new(config["assets_dir"].as_str().unwrap_or("assets"));
    let names = |dir: &Path| -> Option<String> {
        let names: Option<Vec<&str>> = dir
            .components()
            .filter(|part| *part != Component::CurDir)
            .map(|part| match part {
                Component::Normal(name) => name.to_str(),
                _ => None,
            })
            .collect();
        names.map(|names| names.join("/"))
    };
    match dir.strip_prefix(root).ok().and_then(names) {
        Some(folder) if folder.is_empty() => String::new(),
        Some(folder) => format!("{folder}/"),
        None => {
            let name = dir.file_name().unwrap_or_default().to_string_lossy();
            format!("{name}/")
        }
    }
}

/// Pico's `getBaseUrl` for a site that sets none.
fn base_url(host: &str, https: bool) -> String {
    let (host, port) = split_host(host).unwrap_or(("localhost", None));
    let https = https || port == Some(443);
    let (scheme, usual) = if https { ("https", 443) } else { ("http", 80) };
    match port {
        Some(port) if port != usual => format!("{scheme}://{host}:{port}/"),
        _ => format!("{scheme}://{host}/"),
    }
}

/// Whether a `Host` header is that of a browser on this computer.
pub(crate) fn is_local_host(host: &str) -> bool {
    let Some((name, _)) = split_host(host) else {
        return false;
    };
    let address = name.trim_start_matches('[').trim_end_matches(']');
    name.eq_ignore_ascii_case("localhost")
        || address.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

/// The name and port of a `Host` header, if it is one.
fn split_host(host: &str) -> Option<(&str, Option<u16>)> {
    if host.len() > 255 {
        return None;
    }
    let (name, port) = match host.rfind(':') {
        Some(at) if !host[at..].contains(']') => (&host[..at], Some(&host[at + 1..])),
        _ => (host, None),
    };
    let port = match port {
        Some(port) if port.bytes().all(|b| b.is_ascii_digit()) => {
            Some(port.parse().ok().filter(|port| *port != 0)?)
        }
        Some(_) => return None,
        None => None,
    };
    let is_address = name
        .strip_prefix('[')
        .and_then(|name| name.strip_suffix(']'))
        .is_some_and(|address| address.parse::<Ipv6Addr>().is_ok());
    let is_name = name.starts_with(|c: char| c.is_ascii_alphanumeric())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-._".contains(&b));
    (is_address || is_name).then_some((name, port))
}

fn built_in_page(opts: &MetaOptions) -> Result<Page> {
    Ok(Page::built_in("404", NOT_FOUND, opts)?)
}

/// A plain page which says what is wrong.
fn error_page(status: u16, msg: &str) -> String {
    // It only fails for a very long text, which an error isn't.
    let escaped = escape(msg).unwrap_or_default();
    format!(
        "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n    <meta charset=\"utf-8\">\n    \
         <title>Error {status}</title>\n</head>\n<body>\n    <h1>Error {status}</h1>\n    \
         <p>This page can't be shown.</p>\n    <pre>{escaped}</pre>\n</body>\n</html>\n"
    )
}

/// The same for the public, who isn't told what is wrong.
pub(crate) fn public_error_page(status: u16) -> String {
    error_page(status, "").replace("    <pre></pre>\n", "")
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn folder() -> tempfile::TempDir {
        let root = tempfile::tempdir().unwrap();
        let theme = root.path().join("themes/default");
        fs::create_dir_all(&theme).unwrap();
        fs::create_dir(root.path().join("content")).unwrap();
        fs::write(theme.join("index.twig"), "{{ content }}").unwrap();
        fs::write(theme.join("pico-theme.yml"), "api_version: 3").unwrap();
        fs::write(root.path().join("content/index.md"), "a").unwrap();
        fs::write(root.path().join("content/latin.md"), b"a\n\xe9").unwrap();
        root
    }

    #[test]
    fn a_server_which_is_too_busy_says_so() {
        let mut site = Site::load(folder().path()).unwrap();
        site.theme.stack = 1 << 60;
        let page = site.handle(&PageRequest {
            path: "/".into(),
            ..Default::default()
        });
        let error = page.error.unwrap();
        assert_eq!(page.status, 503, "{error}");
        assert!(error.starts_with("the server is too busy"), "{error}");
        assert!(page.body.contains("Error 503") && !page.body.contains("theme"));
    }

    /// `Site::show` stops before it gets this far.
    #[test]
    fn the_current_page_does_not_hide_its_error() {
        let site = Site::load(folder().path()).unwrap();
        let at = site.data.find("latin").unwrap();
        let request = Request::new(site.data.clone(), "http://x/".into(), "", Some(at));
        let request = Arc::new(request);
        for source in [
            "{{ current_page.content }}",
            "{{ current_page.content is defined ? 1 }}",
            "{% for v in current_page %}{% endfor %}",
        ] {
            let theme = ThemeEnv::from_sources(&[("a", source)], true).unwrap();
            let own = [("current_page", request.page(Some(at)))];
            let all = request.variables().into_iter().chain(own);
            let result = theme.render("a", Value::from_pairs(all));
            let error = result.map_or_else(|e| e.to_string(), |body| format!("gave {body:?}"));
            assert_eq!(
                error, "a:1: content/latin.md:2: the text is not valid UTF-8",
                "{source}"
            );
        }
    }
}
