# Alola

Alola serves websites made with [Pico CMS](https://github.com/picocms/Pico) 2.x. It is written in Rust and needs no PHP.
It reads the folders you already have: `content/`, `config/`, `themes/` and `assets/`.

It is an early version. Try it on your own computer first, and compare the pages with your old site.

## Build it

You need [Rust](https://rustup.rs). It is tested with version 1.89, on Linux and macOS. In Alola's folder:

    cargo build --locked --release

The program is then `target/release/alola`.

## Run it

    target/release/alola serve --root /path/to/your/site

Open <http://127.0.0.1:8080/>. To use another port, add `--listen`:

    target/release/alola serve --root /path/to/your/site --listen 127.0.0.1:9000

Ctrl-C stops it. `alola serve --help` shows the options.

- **It never changes your site's files.** It only reads them.
- **Edits show at once.** Change a page, a setting or a template and load the page again.
- **Read what it prints at the start.** It names what it can't use, with the file and line where there is one.
  A page or template that can't be used gives an error page, not a wrong one. Some things differ
  without a warning: some of the Markdown below, and a few cases in the [roadmap](docs/roadmap.md).

## What isn't there yet

- **Plugins.** None are run. The ones you have are named at the start.
- **Some Markdown.** These look different from Pico, and you get a warning for them:
  - `markdown="1"` on an HTML element, and abbreviations (`*[X]: ...`)
  - `{.class}` or `{#id}` after a link or image. After a heading it works.
  - `#Heading` without a space, a heading that ends with `#` as in `# C#`, `~one~`, and `\` at the end of a line
  - a table straight after a line of text, and addresses such as `www.example.com` or `me@example.com`
  - blank lines inside an HTML element, and text straight after one
- **Some Markdown without a warning:**
  - Footnotes have other ids and classes, so a theme's CSS may miss them. One that is never used is left out.
  - Tables are aligned with `align`, not with `style`. Rows that are too short get empty cells.
  - `***both***` has `<em>` around `<strong>`, and in Pico it is the other way round. Links with accents are written
    with `%`, code blocks end with a line break, and there is one before an inner list, where Pico has nothing.
    In a browser these look the same.
  - If a paragraph starts with a line that has only an inline tag, such as `<span>`, the Markdown in the lines straight
    after it stays as it is.
  - HTML elements that are never closed, or end in the middle of a line, can end in another place.
- **Some of Twig.** A template with something Alola doesn't know gives an error with the file and line.
- **Names of files that are put together**, as in `{% include name ~ '.html' %}`, work for `.twig` files. Any other file
  has to be named in full in some tag, as in `{% include 'header.html' %}`. Otherwise you get an error that says so.
- **Files in the site's own folder**, such as `favicon.ico`, `robots.txt` or `images/`. Let a web server in
  front send them, or move them to `assets/`. Then their addresses change, so links to them have to change too:
  `/images/a.jpg` becomes `/assets/images/a.jpg`.
- **Links in `content/`.** Linked files and folders are skipped, with a warning.
- **More than one site.** Each site needs a program of its own.

**How it does with real themes.** 40 public themes were tried against real Pico 2.1.4, on a small sample site.
Pico can show 36 of them. 8 pass, which means the same HTML on every page with every template used. These 8 don't show
the text of the pages that test Markdown, so for them it didn't count. Of the other 28:

- 6 stop at something in the theme on nearly every page.
- 22 work. In these the theme's own parts, such as menus and titles, are the same. In 21 of them some of the Markdown
  above looks different. In 3 of those a template gives an error, and in one a template needs a plugin, so Pico can't
  show it either. The last of the 22 is the same on every page, but has a template that was never used.

Three addresses are left out here, as Alola differs there on purpose: `/404`, `/_private` and `/_drafts/plan`.

[corpus/README.md](corpus/README.md) has the numbers and what they can't say.

## Old themes

A theme says in its `pico-theme.yml` which version of Pico it is for: `api_version: 3` is Pico 2.1. A lower number, or
none, means an older one. Such a theme gets what Pico's plugin PicoDeprecated gives it, and you don't need the plugin:

- **Its templates don't escape text.** A `<` in a title goes into the page as it is. `autoescape` in the site's
  `twig_config` doesn't change that, but for one case: with `autoescape: html`, Pico does escape if a plugin for an
  older version of Pico is in `plugins/`, even one that is switched off. Alola can't tell which version a plugin is for,
  so it escapes if there is any besides PicoDeprecated and DummyPlugin. If `autoescape` is on, a warning says which it is.
- **It has the variables** `prev_page`, `base_dir` and `theme_dir`. The last two are folders on your server, so you get
  a warning if a template uses them.
- **Below version 2** it also has `rewrite_url` and `is_front_page`, and finds every name in front matter in lower case
  too: `Thumbnail: a.jpg` is `meta.thumbnail` as well. One difference is left: with `HIDDEN:` or `TIME:` in capitals,
  Pico can give a page another place among the others while it is shown. Alola doesn't, and warns.
- **Below version 2** a page's template can also be an `.html` file, such as `index.html`, if there is no `.twig` file with
  that name.

## Before others can see it

Don't put it on a public address yet. Slow visitors and the number of connections aren't limited, and
error pages show the names of your files and what is wrong in them.

If a proxy in front does HTTPS, set `base_url` in `config/config.yml`. Without it, the links in your pages start
with `http://`:

    base_url: https://example.com/

## More

What was put off, and until when, is in [docs/roadmap.md](docs/roadmap.md). Alola has the [MIT licence](LICENSE).
Parts of it follow other programs step by step, which have the MIT licence too: its Markdown is a port of Parsedown
([its notice](corpus/markdown/LICENSE-parsedown.txt)), its YAML of Symfony YAML
([its notice](corpus/yaml/LICENSE-symfony-yaml.txt)), and its reading of dates of timelib, the library in PHP
([its notice](corpus/dates/LICENSE-timelib.txt)).
