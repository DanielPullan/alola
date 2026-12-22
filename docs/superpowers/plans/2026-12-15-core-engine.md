# Core Engine (Plan 1 of 5) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A single Rust binary that serves one existing Pico 2.x site (content, config, Twig theme) unchanged, plus a harness that scores compatibility against real Pico.

**Architecture:** `Site::load` reads config, scans content, translates the theme's Twig to minijinja and compiles it once; an axum server renders requests from that in-memory `Site`, swapped atomically when files change. The translator only rewrites Twig syntax minijinja lacks; Pico's variables, filters and functions are registered natively.

**Tech Stack:** Rust stable, minijinja 3.x, comrak, serde + saphyr-parser (YAML), axum + tokio, notify, arc-swap, thiserror/anyhow. Corpus harness: Docker + Pico 2.1.4 (PHP only inside the harness).

**Spec:** `docs/superpowers/specs/2026-12-15-engine-design.md`

**Later plans (not this one):** 2 Markdown Extra + translator gaps driven by corpus results + themes with an `api_version` below 3 or none (added on 22 December) · 3 CLI `init`/`build` (Pico site → static HTML, spec §10)/`convert`/`check` + release builds · 4 built-in plugin replacements (§7) · 5 multi-site mode + operator config + limits (§9). (The static build moved up from 5 on 22 December.) `Site::handle` (Task 6) is the single render path `build` will reuse, so keep it free of HTTP types.

## Global Constraints

- Rust stable; mainstream maintained crates only; **no forks** of dependencies.
- minijinja **3.x, major version pinned** (`minijinja = "3"`); a major bump is a corpus-gated upgrade.
- Output must match Twig: `none` → `""`, `true` → `"1"`, `false` → `""` (minijinja custom formatter).
- **Never modify user files.** Read-only access to `content/`, `config/`, `themes/`.
- **Failures are loud:** any untranslatable template or unparsable page reports file and line; never silently render wrong HTML.
- Licence: MIT.
- Templates cannot execute code; no outbound network calls anywhere in the engine.
- Binary name and crate name: `alola`.

## Review Focus

1. **Path traversal in URLs** (`/../`, `%2e%2e/`, `%2f`, null bytes, symlink pointing outside `content/`) → plain 404, never file contents. Test in Task 2 and Task 7.
2. **Windows-edited files** (UTF-8 BOM, CRLF line endings) in front matter and config → parse identically to LF files. Test in Task 1 and Task 3.
3. **One page with broken YAML** → that page returns 500 naming file and line; every other page, and `pages` in templates, still work. Test in Task 4.
4. **Twig-looking text inside `{% raw %}`/`{% verbatim %}` blocks** and theme JS/CSS → translator leaves it byte-for-byte. Test in Task 5.
5. **Unicode and spaces in filenames/URLs** (`/café`, `/my%20page`) → percent-decoded and resolved as Pico does. Test in Task 2.

---

### Task 1: Crate skeleton + config loading

**Corrections (checked against Pico 2.1.4's source, 21 Dec; these override the text and tests below):**

- Merge like Pico (`loadConfig`): `config.yml` first, then the other `*.yml` alphabetically, **the first file to set a top-level key wins**, and maps are not deep-merged. The merge test therefore expects `"A"`; also test that a key found only in `zz.yml` is picked up.
- `raw` holds the merged config **including defaults** (themes read it as `config`). Take defaults from `loadConfig`, plus its `content_config` defaults.
- `my_custom_setting` and `DummyPlugin.enabled` in the template are examples: not defaults, not known keys.
- `content_dir` unset: use `content/` if it has an index file, else `content-sample/` if that has one, else `content/`. Relative paths resolve against the site root.
- A config file with invalid YAML is an error naming file and line.

**Files:**
- Create: `Cargo.toml`, `src/main.rs`, `src/lib.rs`, `src/config.rs`, `LICENSE` (MIT), `.github/workflows/ci.yml` (fmt, clippy `-D warnings`, test)
- Test: `tests/config.rs`, fixtures under `tests/fixtures/config/`

**Interfaces:**
- Produces: `pub struct Config { pub raw: serde_json::Value, pub site_title: String, pub base_url: Option<String>, pub rewrite_url: Option<bool>, pub theme: String, pub content_dir: PathBuf, pub content_ext: String, pub pages_order_by: String, pub pages_order_by_meta: Option<String>, pub pages_order: String, pub date_format: String }`
- Produces: `impl Config { pub fn load(site_root: &Path) -> anyhow::Result<(Config, Vec<String>)> }` — second value is warnings.

- [ ] **Step 1: Write failing tests**

```rust
#[test] fn defaults_when_no_config_dir() {
    let (c, _) = Config::load(&fixture("empty")).unwrap();
    assert_eq!(c.site_title, "Pico");
    assert_eq!(c.theme, "default");
    assert_eq!(c.content_ext, ".md");
    assert_eq!(c.pages_order_by, "alpha");
    assert_eq!(c.pages_order, "asc");
}
#[test] fn config_yml_loaded_first_then_others_alphabetically_override() {
    // config/config.yml: site_title: A ; config/zz.yml: site_title: Z
    let (c, _) = Config::load(&fixture("merge")).unwrap();
    assert_eq!(c.site_title, "Z");
}
#[test] fn unknown_keys_kept_in_raw_and_warned() {
    let (c, w) = Config::load(&fixture("unknown")).unwrap();
    assert_eq!(c.raw["my_plugin"]["enabled"], true);
    assert!(w.iter().any(|m| m.contains("my_plugin")));
}
#[test] fn bom_and_crlf_config_parses() {
    let (c, _) = Config::load(&fixture("crlf_bom")).unwrap();
    assert_eq!(c.site_title, "Windows Site");
}
```

- [ ] **Step 2:** `cargo test --test config` → FAIL (`Config` not defined).
- [ ] **Step 3: Implement `Config::load`.** Merge order matches Pico 2: `config/config.yml` first, then the remaining `config/*.yml` alphabetically, later keys overriding earlier ones (deep merge of maps). Copy every remaining default from Pico 2.1.4's `config/config.yml.template` into a `DEFAULTS` YAML string. "Known keys" = the keys in that template; anything else produces a warning but stays in `raw`. Strip a leading BOM before parsing.
- [ ] **Step 4:** `cargo test --test config` → PASS; `cargo clippy -- -D warnings` clean.
- [ ] **Step 5: Commit** `git commit -m "crate skeleton and Pico-compatible config loading"`

### Task 2: Content tree + URL resolution

**Corrections (checked against Pico 2.1.4's source, 21 Dec; these override the text and tests below):**

- A folder wins over a file: for `/x`, `x/index.md` comes before `x.md` (`resolveFilePath`). Test it.
- `/404` and `/sub/404` give NotFound, like `_` names. This is a deliberate difference: Pico means to do the same, but its check misses and it answers 200. The page body is the same; only the status differs.
- Pico's own links with rewriting off look like `?sub%2Fpage`. So keep `resolve(url_path)` strict (a decoded `/` inside a segment is rejected), and add `resolve_decoded(&self, path: &str)` for an already decoded path, which splits on `/`. Both share the same `..`, NUL and `_` checks.

**Files:**
- Create: `src/content/mod.rs`, `src/content/tree.rs`
- Test: `tests/resolve.rs`, fixtures `tests/fixtures/site_basic/content/…`

**Interfaces:**
- Consumes: `Config.content_dir`, `Config.content_ext`
- Produces: `pub struct ContentTree { pub root: PathBuf, pub files: Vec<PageFile> }`, `pub struct PageFile { pub id: String /* e.g. "sub/page", "index" */, pub path: PathBuf }`
- Produces: `impl ContentTree { pub fn scan(root: &Path, ext: &str) -> anyhow::Result<ContentTree>; pub fn resolve(&self, url_path: &str) -> Resolution }`
- Produces: `pub enum Resolution { Page(PageFile), NotFound { error_page: Option<PageFile> } }`

- [ ] **Step 1: Write failing tests** (fixture has `index.md`, `about.md`, `sub/index.md`, `sub/page.md`, `sub/404.md`, `404.md`, `_hidden.md`, `café.md`, `my page.md`, and a symlink `escape.md -> ../../outside.md`)

```rust
#[test] fn root_is_index()          { assert_page(&t().resolve("/"), "index"); }
#[test] fn plain_page()             { assert_page(&t().resolve("/about"), "about"); }
#[test] fn folder_index()           { assert_page(&t().resolve("/sub"), "sub/index"); }
#[test] fn nested_page()            { assert_page(&t().resolve("/sub/page"), "sub/page"); }
#[test] fn nearest_404_used()       { assert_404_page(&t().resolve("/sub/nope"), "sub/404"); }
#[test] fn root_404_fallback()      { assert_404_page(&t().resolve("/nope"), "404"); }
#[test] fn underscore_is_not_served(){ assert!(matches!(t().resolve("/_hidden"), Resolution::NotFound{..})); }
#[test] fn unicode_and_spaces()     { assert_page(&t().resolve("/caf%C3%A9"), "café");
                                      assert_page(&t().resolve("/my%20page"), "my page"); }
#[test] fn traversal_rejected() {
    for p in ["/../Cargo", "/%2e%2e/Cargo", "/sub%2f..%2f..%2fCargo", "/a\0b", "/escape"] {
        assert!(matches!(t().resolve(p), Resolution::NotFound{..}), "{p}");
    }
}
```

- [ ] **Step 2:** `cargo test --test resolve` → FAIL.
- [ ] **Step 3: Implement.** Percent-decode once; reject any `..` segment, NUL byte, or decoded `/` inside a segment; `scan` skips symlinks entirely (spec: symlinks off by default). `/x` tries `x.md` then `x/index.md`. `_`-prefixed files/folders are never resolvable (they still appear in `files` for later tasks to decide visibility).
- [ ] **Step 4:** `cargo test --test resolve` → PASS.
- [ ] **Step 5: Commit** `git commit -m "content scanning and safe URL resolution"`

### Task 3: Front matter + meta

**Corrections (checked against Pico 2.1.4's source, 21 Dec; these override the text and tests below):**

- Follow Pico's `parseFileMeta`: only registered headers are renamed (`Title`→`title`, `Formatted Date`→`date_formatted`, and so on). **Custom keys keep their case**, so the first test expects `p.meta["Custom"]`. The key is `date_formatted`, not `formatted_date`.
- Standard keys always exist with value `""`, so `no_front_matter` checks that every value is `""` rather than that the map is empty.
- Themes register more headers in `pico-theme.yml`, so the signature is `parse_page(raw, file, opts: &MetaOptions)`, where `MetaOptions { headers: Vec<(String, String)>, date_format: String, timezone: String }` has a `Default` with Pico's headers, `%D %T` and UTC.
- Fill `date`, `time` and `date_formatted` as Pico does. `date_format` is strftime. A date that can't be parsed gives an empty `time`, as `strtotime` failure does; document the accepted formats.

**Files:**
- Create: `src/content/front_matter.rs`
- Test: `tests/front_matter.rs`

**Interfaces:**
- Produces: `pub struct ParsedPage { pub meta: serde_json::Map<String, serde_json::Value>, pub body: String }`
- Produces: `pub fn parse_page(raw: &str, file: &Path) -> Result<ParsedPage, ContentError>`; `#[derive(thiserror::Error)] pub enum ContentError { #[error("{file}:{line}: {msg}")] Yaml { file: PathBuf, line: usize, msg: String } }`

- [ ] **Step 1: Write failing tests**

```rust
#[test] fn yaml_front_matter() {
    let p = parse_page("---\nTitle: Hi\nCustom: 3\n---\nBody", path()).unwrap();
    assert_eq!(p.meta["title"], "Hi");      // keys lower-cased like Pico 2
    assert_eq!(p.meta["custom"], 3);
    assert_eq!(p.body, "Body");
}
#[test] fn legacy_comment_block()  { /* "/*\nTitle: Hi\n*/\nBody" */ assert_eq!(parse_page(LEGACY, path()).unwrap().meta["title"], "Hi"); }
#[test] fn no_front_matter()       { let p = parse_page("Just text", path()).unwrap(); assert!(p.meta.is_empty()); assert_eq!(p.body, "Just text"); }
#[test] fn crlf_and_bom()          { let p = parse_page("\u{feff}---\r\nTitle: Hi\r\n---\r\nBody", path()).unwrap(); assert_eq!(p.meta["title"], "Hi"); }
#[test] fn bad_yaml_reports_line() {
    let e = parse_page("---\nTitle: Hi\n  bad: [\n---\nx", Path::new("a.md")).unwrap_err();
    assert!(e.to_string().starts_with("a.md:3:"));   // line within the file, not the YAML block
}
```

- [ ] **Step 2:** `cargo test --test front_matter` → FAIL.
- [ ] **Step 3: Implement.** Accept `---` YAML blocks and Pico 1 `/* … */` blocks; lower-case top-level keys; add standard keys Pico always exposes (`title`, `description`, `author`, `date`, `formatted_date`, `time`, `robots`, `template`, `hidden`) with Pico's empty defaults. Line numbers are offset by the opening delimiter.
- [ ] **Step 4:** `cargo test --test front_matter` → PASS.
- [ ] **Step 5: Commit** `git commit -m "front matter parsing with Pico meta semantics"`

### Task 4: Pages model, placeholders, Markdown

**Corrections (checked against Pico 2.1.4's source, 21 Dec; these override the text and tests below):**

- Order like Pico's `sortPages`: `index` sorts as its folder (the root index as `.`), hidden pages go last (first when descending), comparison is by bytes. `alpha_order` expects `["index", "about", "café", "my page", "sub/index", "sub/page"]`, then `_hidden`. `date` and `meta` follow `sortPages` too, including pages with no value.
- Leave out `404` pages, and leave out `x.md` when `x/index.md` exists (`readPages`). `hidden` is the meta value or any `_` path segment.
- `build_pages` also takes `&MetaOptions`. URLs follow `getPageUrl`: `index` is dropped, segments are encoded, and with `rewrite_url: false` the form is `?sub%2Fpage`. **`rewrite_url` unset means on**, as with Pico's shipped `.htaccess`.
- Placeholders follow `substituteFileContent`, so `PlaceholderCtx` also needs `plugins_url`, `themes_url` and whether rewriting is on (for `%base_url%?`). Scalars print as PHP prints them.
- Respect `content_config` (`extra`, `breaks`, `escape`, `auto_urls`): add `render_markdown_with(md, &MarkdownOptions)`; `render_markdown(md)` uses the defaults. `MarkdownOptions` also has `single_line`, which the `markdown` filter needs.

**Files:**
- Create: `src/content/page.rs`, `src/content/placeholders.rs`, `src/content/markdown.rs`
- Test: `tests/pages.rs`, `tests/markdown.rs`

**Interfaces:**
- Consumes: `ContentTree`, `parse_page`, `Config`
- Produces: `pub struct Page { pub id: String, pub url: String, pub title: String, pub meta: serde_json::Map<String, serde_json::Value>, pub raw_content: String, pub hidden: bool, pub time: Option<i64>, pub error: Option<ContentError> }`
- Produces: `pub fn build_pages(tree: &ContentTree, cfg: &Config, base_url: &str) -> Vec<Page>` — ordered per config.
- Produces: `pub fn substitute(body: &str, ctx: &PlaceholderCtx) -> String`, `pub struct PlaceholderCtx<'a> { pub base_url: &'a str, pub theme_url: &'a str, pub assets_url: &'a str, pub site_title: &'a str, pub meta: &'a serde_json::Map<String, serde_json::Value>, pub config: &'a serde_json::Value, pub version: &'a str }`
- Produces: `pub fn render_markdown(md: &str) -> String`

- [ ] **Step 1: Write failing tests**

```rust
#[test] fn alpha_order_and_hidden_flag() {
    let ps = build_pages(&tree(), &cfg(), "http://x/");
    assert_eq!(ids(&ps), ["about", "café", "index", "my page", "sub/index", "sub/page"]); // _ files hidden=true, excluded from listing order but kept
    assert!(ps.iter().find(|p| p.id == "_hidden").unwrap().hidden);
}
#[test] fn date_order_desc() { let ps = build_pages(&tree_dated(), &cfg_with("pages_order_by: date\npages_order: desc"), "/"); assert_eq!(ids(&ps)[0], "newest"); }
#[test] fn broken_page_does_not_break_others() {
    let ps = build_pages(&tree_with_broken(), &cfg(), "/");
    assert!(ps.iter().find(|p| p.id == "broken").unwrap().error.is_some());
    assert!(ps.iter().filter(|p| p.error.is_none()).count() >= 2);
}
#[test] fn placeholders() { assert_eq!(substitute("%base_url%/a %meta.title% %site_title%", &ctx()), "http://x/a Hi My Site"); }
#[test] fn md_tables_footnotes_deflists() {
    let h = render_markdown("|a|b|\n|-|-|\n|1|2|\n\nx[^1]\n\n[^1]: n\n\nTerm\n: Def\n");
    assert!(h.contains("<table>") && h.contains("footnote") && h.contains("<dl>"));
}
#[test] fn md_header_attributes() { assert!(render_markdown("## Hi {#top .big}").contains(r#"<h2 id="top" class="big">Hi</h2>"#)); }
#[test] fn md_raw_html_passthrough() { assert!(render_markdown("<div class=\"x\">hi</div>").contains(r#"<div class="x">hi</div>"#)); }
```

- [ ] **Step 2:** `cargo test --test pages --test markdown` → FAIL.
- [ ] **Step 3: Implement.** comrak with table, footnotes, description lists, strikethrough, autolink on; `unsafe_` HTML on (Pico passes raw HTML). Header attributes `{#id .class}` via a post-pass on comrak's heading AST nodes. `markdown="1"` blocks and abbreviations are deferred to Plan 2. Ordering: `alpha` by id, `date` by `time`, `meta` by `pages_order_by_meta`; ties fall back to id.
- [ ] **Step 4:** `cargo test --test pages --test markdown` → PASS.
- [ ] **Step 5: Commit** `git commit -m "pages model, placeholders and markdown"`

### Task 5: Twig → minijinja translator

**Corrections (checked against Pico 2.1.4's source, 21 Dec; these override the text and tests below):**

- `_self` macros: the two versions in this task disagree. Drop the import and call by plain name: the case expects `{{ x() }}`. `{% import "file.twig" as m %}` stays an import.
- Ranges: ascending integer literals use the table's form. Anything else (`5..1`, `a..b`, letters) becomes `twig_range(a, b)`, registered in Task 6, because Twig ranges can count down.
- `cond ? x` with no else is valid Twig (the default theme uses it) and gives `""`.
- **No silent differences.** Some names exist in both engines but behave differently (`slice`, `replace`, `date`, `round` and others). Keep an explicit list of filters, functions and tests that are the same in both, or that Task 6 registers; anything else is a `TranslateError` with a hint. Same for tags. Theme-defined macros are allowed.
- If `~` prints booleans or `none` differently from Twig, emit something that matches Twig and change that table row.

**Files:**
- Create: `src/theme/translate/mod.rs` (entry), `lexer.rs` (splits text / `{{ }}` / `{% %}` / `{# #}`, honours `{% raw %}`/`{% verbatim %}` and whitespace modifiers `-`), `expr.rs` (Twig expression parser → AST), `emit.rs` (AST → minijinja source)
- Test: `tests/translate.rs`

**Interfaces:**
- Produces: `pub fn translate(src: &str, file: &str) -> Result<String, TranslateError>`
- Produces: `#[derive(thiserror::Error, Debug)] #[error("{file}:{line}:{col}: {msg} (hint: {hint})")] pub struct TranslateError { pub file: String, pub line: usize, pub col: usize, pub msg: String, pub hint: String }`

- [ ] **Step 1: Write failing tests** — table-driven, `(twig, expected_jinja)`:

```rust
const CASES: &[(&str, &str)] = &[
    ("{{ a ? b : c }}",              "{{ (b if a else c) }}"),
    ("{{ a ?: b }}",                 "{{ (a if a else b) }}"),
    ("{{ a ?? b }}",                 "{{ (a if a is defined and a is not none else b) }}"),
    ("{% for i in 1..5 %}",          "{% for i in range(1, 5 + 1) %}"),
    ("{{ {key: v, 'q': 2} }}",       "{{ {'key': v, 'q': 2} }}"),
    ("{{ x|raw }}",                  "{{ x|safe }}"),
    ("{{ a starts with 'x' }}",      "{{ a.startswith('x') }}"),
    ("{{ a ends with 'x' }}",        "{{ a.endswith('x') }}"),
    ("{{ a b-and b }}",              "{{ a|bitwise_and(b) }}"),
    ("{{ a ~ b }}",                  "{{ a ~ b }}"),            // unchanged
    ("{% for p in pages if not p.hidden %}", "{% for p in pages if not p.hidden %}"), // unchanged
    ("{% import _self as m %}{{ m.x() }}",  "{{ self_macros_x() }}"),  // see Step 3
];
#[test] fn cases() { for (t, j) in CASES { assert_eq!(translate(t, "t.twig").unwrap(), *j, "{t}"); } }
#[test] fn text_untouched() { let s = "<script>var o = {a:1}; if (x ? y : z) {}</script>"; assert_eq!(translate(s, "t").unwrap(), s); }
#[test] fn raw_blocks_untouched() { let s = "{% verbatim %}{{ a ? b : c }}{% endverbatim %}"; assert_eq!(translate(s, "t").unwrap(), "{% raw %}{{ a ? b : c }}{% endraw %}"); }
#[test] fn unsupported_is_loud() {
    let e = translate("line1\n{{ a matches '/x/' }}", "theme/index.twig").unwrap_err();
    assert_eq!((e.file.as_str(), e.line), ("theme/index.twig", 2));
}
```

- [ ] **Step 2:** `cargo test --test translate` → FAIL.
- [ ] **Step 3: Implement.** Pratt parser following Twig 2's operator precedence table (copy it from Twig 2.x docs into `expr.rs` as a const). Emit only what differs; pass everything else through re-printed from the AST. `matches` is an explicit unsupported error in this plan (regex filter arrives with Plan 2 if the corpus needs it). For `{% import _self as m %}`: macros defined in the same file are called directly by name (rename `m.x` → `x`); emit the exact output the case table pins and adjust the table only if minijinja 3 supports `self`-imports natively — check its docs first.
- [ ] **Step 4:** `cargo test --test translate` → PASS.
- [ ] **Step 5: Commit** `git commit -m "Twig to minijinja translator"`

### Task 6: Theme environment + Pico template API

**Corrections (checked against Pico 2.1.4's source, 21 Dec; these override the text and tests below):**

- `pages` is both a variable (`pages["_meta"]`) and a function (`pages(depthOffset=-1)`), and the default theme uses both. Use one minijinja object that is an ordered map and callable. Follow `pagesFunction` for the arguments.
- Lookups on missing values must chain to empty as in Twig (`pages["_meta"].meta.tagline`, `current_page.id` on a 404 page), including lookups on `none`.
- Escape as Twig does (PHP `htmlspecialchars` with quotes: `&#039;`, and `/` untouched), not with minijinja's default escaper. `content` and the `markdown` and `content` filters are safe. Respect `autoescape: false`.
- Respect `pico-theme.yml`: its `meta` headers feed `MetaOptions`, `twig_config` applies, and the rest merges under `config.theme_config` with the site's config winning.
- Page objects expose every field in `readPages`, plus `previous_page` and `next_page`. Also provide `is_front_page` (spec §6.2).
- The base URL can come from the request, so page URLs must use that request's base without parsing content again. Accept only valid host characters in `Host`; otherwise use `localhost`.
- `url_param` follows Pico, including returning false without a filter; an unsupported filter is a loud error. `form_param` acts as on a request with no form data.
- Register everything Task 5's list says Task 6 provides. Test by rendering each Task 5 case, not only comparing text.

**Files:**
- Create: `src/theme/mod.rs`, `src/theme/env.rs`, `src/theme/pico_api.rs` (filters/functions), `src/site.rs`
- Test: `tests/render.rs`, fixture `tests/fixtures/site_basic/themes/default/` (a copy of Pico 2.1.4's default theme, MIT)

**Interfaces:**
- Consumes: `translate`, `Config`, `build_pages`, `substitute`, `render_markdown`, `ContentTree::resolve`
- Produces: `pub struct ThemeEnv { /* minijinja::Environment<'static> */ } impl ThemeEnv { pub fn load(theme_dir: &Path) -> Result<ThemeEnv, Vec<TranslateError>>; pub fn render(&self, template: &str, ctx: minijinja::Value) -> anyhow::Result<String> }`
- Produces: `pub struct Site { pub cfg: Config, pub tree: ContentTree, pub pages: Vec<Page>, pub theme: ThemeEnv, pub root: PathBuf }`, `impl Site { pub fn load(root: &Path) -> anyhow::Result<Site>; pub fn handle(&self, req: &PageRequest) -> PageResponse }`
- Produces: `pub struct PageRequest { pub path: String, pub query: Option<String>, pub host: String, pub https: bool }`, `pub struct PageResponse { pub status: u16, pub content_type: &'static str, pub body: String }`

- [ ] **Step 1: Write failing tests**

```rust
#[test] fn default_theme_renders_index() {
    let r = site().handle(&req("/"));
    assert_eq!(r.status, 200);
    assert!(r.body.contains("<title>Welcome | My Site</title>"));
}
#[test] fn twig_style_scalars() { assert_eq!(env_from("{{ t }}|{{ f }}|{{ n }}").render("x", ctx!{t=>true,f=>false,n=>()}).unwrap(), "1||"); }
#[test] fn pico_filters() {
    let out = render_inline("{{ 'sub/page'|link }} {{ '**b**'|markdown }} {{ pages|sort_by(['meta','title'])|map('id')|join(',') }}");
    assert!(out.starts_with("http://x/sub/page <p><strong>b</strong></p>"));
}
#[test] fn template_meta_selects_template() { assert!(site().handle(&req("/about")).body.contains("ABOUT-TEMPLATE")); } // about.md has Template: about
#[test] fn missing_page_uses_404_with_status() { let r = site().handle(&req("/nope")); assert_eq!(r.status, 404); assert!(r.body.contains("Error 404")); }
#[test] fn broken_page_500_others_fine() {
    let s = site_with_broken();
    assert_eq!(s.handle(&req("/broken")).status, 500);
    assert!(s.handle(&req("/broken")).body.contains("broken.md:"));
    assert_eq!(s.handle(&req("/")).status, 200);
}
#[test] fn query_style_url() { assert_eq!(site().handle(&req_q("/", "sub/page")).status, 200); }
#[test] fn theme_translation_error_names_file() { let e = ThemeEnv::load(&fixture("bad_theme")).unwrap_err(); assert!(e[0].file.ends_with("index.twig")); }
```

- [ ] **Step 2:** `cargo test --test render` → FAIL.
- [ ] **Step 3: Implement.** Formatter: `none`→`""`, `true`→`"1"`, `false`→`""`, else default escaping. Register filters `markdown`, `url`, `link`, `sort_by`, `map`, `content` and functions `url_param`, `form_param`, `pages` with Pico 2.1 semantics (read Pico's `PicoTwigExtension.php` for exact behaviour). Context variables exactly as spec §6.2. `base_url` from config, else derived from `PageRequest.host`/`https`. Template: `meta.template` if the file exists, else `index`. Add `strict` undefined behaviour **off** (Twig 1/2 default treats undefined as empty).
- [ ] **Step 4:** `cargo test --test render` → PASS.
- [ ] **Step 5: Commit** `git commit -m "theme environment and Pico template API"`

### Task 7: HTTP server + static files

**Corrections (checked against Pico 2.1.4's source, 21 Dec; these override the text and tests below):**

- Respect `assets_dir`. Symlinks in static folders are not followed. Only GET and HEAD are accepted.

**Files:**
- Create: `src/server.rs`; modify `src/main.rs` (clap: `alola serve [--root DIR] [--listen ADDR]`, default `.` and `127.0.0.1:8080`)
- Test: `tests/server.rs` (axum `tower::ServiceExt::oneshot`, no real socket)

**Interfaces:**
- Consumes: `Site::handle`, `PageRequest`, `PageResponse`
- Produces: `pub fn router(site: Arc<arc_swap::ArcSwap<Site>>) -> axum::Router`

- [ ] **Step 1: Write failing tests**

```rust
#[tokio::test] async fn page_ok()         { assert_eq!(get("/about").await.status(), 200); }
#[tokio::test] async fn theme_asset()     { let r = get("/themes/default/css/style.css").await; assert_eq!(r.status(), 200); assert_eq!(r.headers()["content-type"], "text/css"); }
#[tokio::test] async fn assets_dir()      { assert_eq!(get("/assets/logo.png").await.status(), 200); }
#[tokio::test] async fn no_raw_content()  { assert_eq!(get("/content/about.md").await.status(), 404); }
#[tokio::test] async fn no_config_leak()  { assert_eq!(get("/config/config.yml").await.status(), 404); }
#[tokio::test] async fn no_twig_source()  { assert_eq!(get("/themes/default/index.twig").await.status(), 404); }
#[tokio::test] async fn traversal_404()   { for p in ["/themes/../config/config.yml", "/assets/%2e%2e/config/config.yml"] { assert_eq!(get(p).await.status(), 404, "{p}"); } }
```

- [ ] **Step 2:** `cargo test --test server` → FAIL.
- [ ] **Step 3: Implement.** Static serving only from `themes/<active>/` and `assets/`, same decode/confinement rules as Task 2; never serve `.twig`, `.yml`, `.md`, or dotfiles. Everything else goes to `Site::handle`. Reads `X-Forwarded-*` **not** in this plan (operator config arrives in Plan 4).
- [ ] **Step 4:** `cargo test --test server` → PASS; manual: `cargo run -- serve --root tests/fixtures/site_basic` and open `http://127.0.0.1:8080/` → default theme renders.
- [ ] **Step 5: Commit** `git commit -m "http server and confined static files"`

### Task 8: Hot reload

**Corrections (checked against Pico 2.1.4's source, 21 Dec; these override the text and tests below):**

- Also watch `config/`, and a `content_dir` outside the site root. Use the newest stable `notify` that builds on the installed Rust, not a release candidate.

**Files:**
- Create: `src/watch.rs`; modify `src/main.rs` to start it
- Test: `tests/watch.rs`

**Interfaces:**
- Consumes: `Site::load`, `ArcSwap<Site>`
- Produces: `pub fn watch(root: PathBuf, site: Arc<ArcSwap<Site>>) -> anyhow::Result<notify::RecommendedWatcher>`

- [ ] **Step 1: Write failing tests**

```rust
#[test] fn content_edit_is_picked_up() {
    let (dir, site, _w) = temp_site_with_watcher();
    std::fs::write(dir.join("content/about.md"), "---\nTitle: Changed\n---\n").unwrap();
    wait_until(|| site.load().handle(&req("/about")).body.contains("Changed"), Duration::from_secs(3));
}
#[test] fn bad_edit_keeps_last_good_theme() {
    let (dir, site, _w) = temp_site_with_watcher();
    std::fs::write(dir.join("themes/default/index.twig"), "{{ a matches 'x' }}").unwrap();
    std::thread::sleep(Duration::from_secs(1));
    assert_eq!(site.load().handle(&req("/")).status, 200); // old Site still served; error logged with file:line
}
```

- [ ] **Step 2:** `cargo test --test watch` → FAIL.
- [ ] **Step 3: Implement.** Debounce events ~200 ms; rebuild the whole `Site` (fine at single-site scale) and swap only on success; on failure log the errors and keep serving the previous `Site`.
- [ ] **Step 4:** `cargo test --test watch` → PASS.
- [ ] **Step 5: Commit** `git commit -m "hot reload with last-good fallback"`

### Task 9: Compatibility corpus harness

**Corrections (checked against Pico 2.1.4's source, 21 Dec; these override the text and tests below):**

- Pico must run with rewriting on (`PICO_URL_REWRITING=1`) and `timezone: UTC` so the two sides are comparable. If Pico 2.1.4 doesn't run cleanly on PHP 8.x, use the newest PHP it does run on and say so in the README.
- Cloned themes are untrusted: bind the container to 127.0.0.1, mount themes and content read-only, and never run anything from a cloned repo on the host.

**Files:**
- Create: `corpus/docker-compose.yml` (PHP 8.x + Pico 2.1.4 via its composer starter, serving a mounted site), `corpus/sites/demo/` (sample content exercising every §6 feature), `corpus/themes.txt` (git URLs of public Pico 2.x themes, one per line), `xtask/` crate with `cargo xtask corpus`
- Test: `xtask/tests/normalise.rs`

**Interfaces:**
- Consumes: `Site::load`, `Site::handle`
- Produces: `cargo xtask corpus [--theme NAME]` → writes `corpus/report.json`: `{ "core": {"pass": u32, "total": u32}, "themes": [{ "name": str, "status": "pass"|"diff"|"translate_error", "detail": str }] }` and prints a summary table. The "with plugins" score (spec §8) is added in Plan 3, when built-ins exist.

- [ ] **Step 1: Write failing tests** for the normaliser (`pub fn normalise_html(s: &str) -> String`):

```rust
#[test] fn whitespace_insensitive()  { assert_eq!(normalise_html("<p>a\n  b</p>"), normalise_html("<p>a b</p>")); }
#[test] fn attr_order_insensitive()  { assert_eq!(normalise_html(r#"<a href="x" class="y">"#), normalise_html(r#"<a class="y" href="x">"#)); }
#[test] fn real_difference_kept()    { assert_ne!(normalise_html("<p>a</p>"), normalise_html("<p>b</p>")); }
#[test] fn version_strings_ignored() { assert_eq!(normalise_html(r#"<meta name="generator" content="Pico 2.1.4">"#), normalise_html(r#"<meta name="generator" content="alola 0.1.0">"#)); }
```

- [ ] **Step 2:** `cargo test -p xtask` → FAIL.
- [ ] **Step 3: Implement.** For each theme: shallow-clone into `corpus/cache/` (gitignored), render every page of `corpus/sites/demo` through Pico (HTTP to the container) and through `Site::handle` in-process, compare normalised HTML. Normalisation rules beyond the tests are the builder's call (spec §12); document them in `corpus/README.md`. Seed `themes.txt` with at least 20 themes found via GitHub topics `picocms-theme` / `pico-theme`.
- [ ] **Step 4:** `cargo test -p xtask` → PASS; `docker compose -f corpus/docker-compose.yml up -d && cargo xtask corpus` → prints a score and writes `report.json`. The number itself is the deliverable — it seeds Plan 2.
- [ ] **Step 5: Commit** `git commit -m "compatibility corpus harness and first score"`
