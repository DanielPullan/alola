# Alola — Engine Design (Phase 1)

*Name: "Alola" (binary and crate `alola`). Not "Pico", to avoid confusion with the abandoned upstream.*
*Date: 2026-12-15*

## 1. Intent

Pico CMS (PHP, flat-file, Markdown + YAML + Twig) is abandoned; its README now points users elsewhere. A loyal user base is stranded on unmaintained PHP code.

This project is a **Rust rewrite that existing Pico sites can move to with no or minimal changes**: copy over `content/`, `config/` and `themes/`, start the binary, the site renders the same.

Later (Phase 2, separate design) the owner will offer **free, best-effort hosting for ~100 long-standing Pico sites**. Phase 1 must make that cheap and safe, but does not build the hosting service.

The owner doesn't like PHP and wants a modern, efficient, low-maintenance codebase. Pico died from maintenance burden — the design must avoid recreating that.

## 2. Goals

1. **Drop-in content compatibility** — Pico 2.x `content/` folders render unchanged (Markdown, YAML front matter, `%placeholders%`, hidden/404/index conventions, URL scheme).
2. **Drop-in config compatibility** — Pico 2.x `config/*.yml` read as-is; unknown keys ignored with a warning.
3. **Theme compatibility via translation** — Pico 2.x Twig themes work without edits in the large majority of cases, measured by a test corpus (§8).
4. **Built-in replacements for popular plugins** (§6), configured via the same config keys where practical.
5. **Single static binary**, Linux x86_64 + aarch64 (Raspberry Pi), plus macOS/Windows best effort.
6. **Multi-site mode** in one process (§7), so Phase 2 hosting is mostly ops work.
7. **Fast and small** — rendering from cache should be well under 1 ms per page; idle memory per small site should be low enough that 100 sites fit comfortably on a small VPS or Pi 5.

## 3. Non-goals (v1)

- Running PHP plugins (no PHP runtime, no sidecar).
- An admin/editor UI.
- User accounts / auth / password-protected pages.
- The hosting service itself (sign-up, verification, TLS automation for users, backups) — Phase 2.
- A general-purpose Twig engine.

## 4. Anti-goals (failure even if it works)

- The project becomes a template-engine project instead of a CMS.
- A fork of a large dependency that must be maintained forever.
- Ever modifying a user's files without an explicit command.
- A theme that fails translation silently renders wrong HTML. **Failures must be loud** (error with file + line).
- Slower or heavier than Pico on the same site.

## 5. Approaches considered (template layer)

| | Approach | Trade-off |
|---|---|---|
| **A ✅ chosen** | Translate Twig → minijinja syntax at theme load; render with upstream minijinja; Pico filters/functions registered natively | Fastest to build, stays on a maintained engine. Rare Twig edge cases fail (loudly). |
| B | Fork minijinja, add Twig syntax natively | More robust; permanent fork maintenance. Rejected (anti-goal). |
| C | Write a Twig engine from scratch | Full compatibility possible; months of work, becomes the project. Rejected. No usable Rust Twig engine exists (twig-rs never finished its parser). |

**Decided:** A. If one gap recurs across many themes, it may be fixed natively later — by contributing to **minijinja** (actively maintained; v3.0 released late 2026), never by forking it. Pico itself is dead and is only a reference for behaviour, never a dependency.

**minijinja version note:** target minijinja 3.x and pin the major version. Recent releases render `none`/booleans Jinja2-style (`None`, `True`, `False`); Twig renders them as `""`/`"1"`. Use minijinja's custom formatter so output matches Twig, and treat any change of minijinja major version as a corpus-gated upgrade.

### 5.1 How translation runs (decided)

- **Automatic at load (default):** on startup, each theme `.twig` file, and each other file that a template names, is translated in memory and compiled once. A file watcher re-translates only changed files. Requests render precompiled templates — no per-request translation.
- **`convert` command (optional):** writes translated native templates to a **new** folder (never overwrites), prints a report of every change and every untranslatable line (file:line).
- Both share one translator.

### 5.2 Translator scope

Must handle at least (builder to extend from the corpus):
- `a ? b : c`, `a ?: b`, `a ?? b`
- ranges `1..5`
- hash literals with unquoted keys `{key: v}`
- `|raw` → `|safe`, other filter name/arg differences
- `{% import _self as x %}` / macro differences
- `starts with`, `ends with`, `matches`, `in`/`not in`, `b-and`/`b-or` etc.
- `for … in … if` (Twig 1.x form) and `loop.*` variables
- Pico 2.x's Twig 1.x/2.x syntax only (that's what Pico shipped).

Unsupported constructs → hard error with file:line and a hint.

## 6. Compatibility surface

### 6.1 Content
- `content/` tree; `index.md` per folder; `404.md` (nearest ancestor); files/folders starting `_` are hidden (reachable only if Pico allowed it — match Pico behaviour).
- YAML front matter between `---` lines; Pico's meta headers (`Title`, `Description`, `Author`, `Date`, `Robots`, `Template`, `Hidden`) and arbitrary custom keys.
- Placeholders: `%base_url%`, `%theme_url%`, `%assets_url%`, `%site_title%`, `%meta.*%`, `%config.*%`, `%version%`, and any others Pico 2.1 supports.
- Markdown parity with **Parsedown Extra**: tables, footnotes, definition lists, abbreviations, fenced code, header attributes `{#id .class}`, Markdown inside HTML blocks (`markdown="1"`), raw HTML passthrough. Builder chooses comrak or pulldown-cmark plus extensions; parity measured by the corpus.
- URLs: both rewritten (`/sub/page`) and query-style (`?sub/page`) as Pico supports.

### 6.2 Theme variables, filters, functions
Expose everything Pico 2.1 gives Twig, including: `config`, `base_url`, `theme_url`, `themes_url`, `assets_url`, `plugins_url`, `site_title`, `meta`, `content`, `pages` (and `pages()` function / page tree), `current_page`, `previous_page`, `next_page`, `is_front_page`, `version`.
Filters: `markdown`, `url`, `link`, `sort_by`, `map`, `content`. Functions: `url_param`, `form_param`, `pages`.
`pico-theme.yml` respected. `Template:` meta selects alternative templates.

### 6.3 Config
Read `config/*.yml` (merged as Pico does). Built-in features read their settings from the keys the equivalent popular plugin used, where reasonable.

## 7. Built-in features (replacing popular plugins)

v1: nested navigation / page lists (Pages List equivalent), hide-from-menu, XML sitemap + robots.txt, RSS/Atom feed, tags + tag pages, pagination, JSON/raw output mode (Pico Output equivalent), file-prefix stripping (File Prefixes equivalent), response caching, force-HTTPS redirect.

Not v1: search, multi-language, image resizing, analytics (theme snippet suffices).

**Theme-facing API of built-ins (my call):** for each feature, pick the most widely used Pico plugin (by GitHub stars/usage in the corpus) and expose **its** Twig variables/filters/functions too, so themes written against it work. Where no plugin dominates, use a clean API of our own. Record the chosen plugin per feature in the docs.

Plugin extensions (e.g. WASM) are **out of v1**. **Event model (my call):** core render pipeline follows Pico 2's stage order and uses Pico's event names (`onContentLoaded`, `onPageRendering`, …) where they map cleanly, so future plugin ports are near one-for-one; events that only made sense for PHP are dropped.

## 8. Compatibility test corpus (key to the whole project)

- Collect as many public Pico 2.x themes and example sites as possible from GitHub.
- Render each with **real Pico 2.1.4 in Docker** (PHP used only in the test harness) to produce reference HTML.
- Render with Alola; compare normalised HTML (whitespace/attribute-order insensitive).
- Output a **compatibility score** and per-theme failure list. CI runs it.
- Two scores (my call): **core** (themes needing no plugins) and **with plugins** (themes using a plugin we replace; the harness installs that PHP plugin for the reference render). Themes needing plugins we don't replace are listed but not scored.
- Release target for v1: builder proposes after first corpus run; owner sets the bar.

## 9. Multi-site mode

- `serve --sites <dir>`: each subfolder is a site with its own `config/`, `content/`, `themes/`; routed by `Host` header.
- **Operator config vs site config (my call):** a separate operator-level file (e.g. `sites.yml`) owns the host→site map, size/render limits, symlink policy and caching limits. Site owners only control their Pico config; any operator-locked key set in a site config is ignored with a warning. Stops one site claiming another's domain or loosening isolation.
- Isolation: per-site path confinement (no `..`, symlinks off by default), template render limits (minijinja fuel / recursion limits), YAML/Markdown size limits, so one bad site can't hang or crash the process.
- Hot reload per site on file change.
- TLS is not the engine's job in v1 — expect Caddy/nginx in front. (Phase 2 may revisit.)
- **Target hardware (decided):** a home VM with several GB RAM, reached only via a public VPS reverse proxy (Caddy, TLS) over Tailscale. So: **all sites stay loaded** (no lazy load/unload needed in v1); one shared file watcher is still preferred.
- **No outbound network from the engine in multi-site mode** (no remote fetches, email, webhooks) — keeps the home IP private. Enforced by design, ideally by having no HTTP client in that code path.
- Trust `X-Forwarded-For`/`X-Forwarded-Proto` only from a configured proxy address (operator config).

## 10. CLI

- `init` — scaffold a site with a default theme.
- `serve` — single site (default) or `--sites` multi-site.
- `build` — **convert an existing Pico site to plain static HTML + CSS** for people who rarely change their site and just want to drop it on a cheap VPS or GitHub Pages. Works directly on an untouched Pico site folder (same compatibility layer as `serve`). Requirements:
  - pretty URLs as folders (`about/index.html`), `404.html` at the root, theme and `assets/` copied, sitemap/RSS generated if enabled
  - `--base-url` for subpath hosting (e.g. GitHub project pages at `/<repo>/`); all internal links rewritten accordingly
  - output to a new folder, never touching the source
  - a report listing anything that can't work statically (themes using `url_param`/`form_param`, query-style links, search) with file:line — loud, not silent
  - optional `--github-pages` adds `.nojekyll` and a sample Actions workflow
- `convert` — translate a theme to native templates (§5.1).
- `check` — validate a site: config, content, theme translation report.

## 11. Constraints

- Rust stable; mainstream, maintained crates only. No forks of large dependencies.
- Security first: untrusted content and themes in multi-site mode; templates cannot execute code.
- MIT licence (my call — matches Pico, keeps it easy for others to contribute).
- Owner works on it part-time; keep the codebase small and boring.

## 12. Left to the builder

Crate choices (HTTP server, Markdown, YAML — note `serde_yaml` is archived, pick a maintained successor, file watching), internal architecture, caching strategy, error formatting, project layout, default theme design, exact normalisation rules for the corpus diff.
