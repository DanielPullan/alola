# Alola

Alola turns a website made with [Pico CMS](https://github.com/picocms/Pico) 2.x into plain files that any web host can
send, without PHP. Pico makes a site from Markdown files, without a database. Alola reads the same folders, `content/`,
`config/`, `themes/` and `assets/`, and makes the same pages from them. It is written in Rust.

There are four ways to use it:

- **On a web page.** Drop your site on it, look through the pages, and save a zip. All of it happens in your browser, and
  nothing is sent anywhere. It is at <https://alola.3264.uk>. [web/README.md](web/README.md) says how to check that nothing is
  sent, and how to build the page yourself.
- **`alola build`** makes the same files from the command line.
- **`alola serve`** shows the site as Pico does, straight from its folders. For a public site, plain files are the safer choice.
- **`alola convert`** makes a copy of the site without Pico and PHP, so that you can go on writing without them.

Alola is an independent project. It is not made by, or connected with, the Pico CMS project.

**[The guide](docs/guide.md)** says how to use each of them, what differs from Pico, and what the messages mean.

It is an early version. Try it on your own computer first, and compare the pages with your old site.

## Install it from an archive

**There is no release yet.** Until there is one, [build it](#build-it) yourself. A release will have one archive for each
of these, a file `SHA256SUMS`, and the web page as `alola-VERSION-web-page.tar.gz`:

| Your computer | Archive |
|---|---|
| Linux, Intel or AMD | `alola-VERSION-linux-x86_64.tar.gz` |
| Linux, ARM | `alola-VERSION-linux-arm64.tar.gz` |
| Mac with Apple's chip | `alola-VERSION-macos-arm64.tar.gz` |
| Mac with an Intel chip | `alola-VERSION-macos-x86_64.tar.gz` |

Get the archive and `SHA256SUMS` into one folder, and check the archive there. On a Mac:

    shasum -a 256 --check --ignore-missing SHA256SUMS

On Linux it is `sha256sum --check --ignore-missing SHA256SUMS`. It has to print the name of your archive with `OK`. That
shows that the file arrived whole. It doesn't show who made it, so get both files from the same trusted place.

Then unpack it and put the program where you like. With `VERSION` and the system as in your file:

    tar -xzf alola-VERSION-linux-x86_64.tar.gz
    alola-VERSION-linux-x86_64/alola --version

The Linux programs need no libraries of the system.

**On a Mac.** The program isn't signed with an Apple developer's certificate, and Apple hasn't checked it. If you got the
archive with a browser, macOS may refuse to start it, and say that "alola" was not opened because Apple could not verify
that it is free of malware. Don't move it to the Bin. If you trust where it came from and the checksum is right, try to
start it once, then choose "Open Anyway" under System Settings, Privacy & Security. Or take the mark of the download off it:

    xattr -d com.apple.quarantine alola-VERSION-macos-arm64/alola

## Build it

You need [Rust](https://rustup.rs). It is tested with version 1.89, on Linux and macOS. In Alola's folder:

    cargo build --locked --release

The program is then `target/release/alola`.

## Run it

To try it without a site of your own, take the small one from the tests:

    target/release/alola serve --root tests/fixtures/site_basic

Open <http://127.0.0.1:8080/>. The warning about a link is meant to be there, as a test needs it. For your own site, name
its folder:

    target/release/alola serve --root /path/to/your/site

To use another port, add `--listen`:

    target/release/alola serve --root /path/to/your/site --listen 127.0.0.1:9000

There are three finished sites to try and to copy from in `examples/`: a [journal](examples/journal/README.md), a [portfolio](examples/portfolio/README.md) and a [tech blog](examples/techblog/README.md).

Ctrl-C stops it. `alola serve --help` shows the options.

- **It never changes your site's files.** It only reads them.
- **Edits show without a restart**, usually after a second or two. Change a page, a setting or a template and load the page again.
- **Read what it prints at the start.** It names what it can't use, with the file and line where there is one.
  A page or template that can't be used gives an error page, not a wrong one. A few rare things can
  differ without a warning. The [roadmap](docs/roadmap.md) names those we know.

## Start a new blog

    target/release/alola new my-blog

makes a small blog in a new folder: a theme with light and dark, two posts that say how to write more, a feed, a search, pages for tags
and settings with a word on each. The program says how to go on. The [guide](docs/guide.md#a-new-blog) has more, also on themes.

## Turn a site into plain files

`alola build` writes the whole site as HTML and files that any web host can send, without PHP and without Alola:

    target/release/alola build --root /path/to/your/site --out /path/to/a/new/folder

The new folder can't be inside the site.

- **The new folder works anywhere**, also in a folder of a host. Each page is a folder with an `index.html`, and its links
  start at the page.
- **Each page says that it is in UTF-8**, as many web hosts don't. If its theme doesn't, Alola adds `<meta charset="utf-8">`.
- **Say where it will be**, if you know, with `--address https://example.com/notes/`. Search engines, feeds and previews of
  links want whole addresses, and so does `404.html`.
- **Everything in the site's folder is converted. Look through the new folder and take out what shouldn't be public before you
  upload it.** Alola doesn't judge what may be private. Backups, notes and pictures that no page shows go along too, each
  at the same place. So does a folder of your own, such as `cv/` with its `index.html`.
- **An `.htaccess` isn't read.** What one closes on your server now, or keeps behind a password, is in the new folder too.
- **Only this stays behind**, as it isn't part of what a site shows: Pico and its settings (`config/`, `plugins/`,
  `vendor/`, `lib/`, Composer's files, the Markdown files in `content/` and the templates of themes), `node_modules/`, PHP files,
  which a note names, and hidden files and folders, whose names start with a dot.
- **Drafts aren't made into pages**, as with Pico.
- **If a page and a file or folder of yours have the same address, yours wins**, and a note names the page.
- **Links on the disk aren't followed.** A note names them.
- **Read the notes that it prints.** They name what a site without a server can't do, such as forms, plugins and a search,
  the pages that are missing, and links that lead nowhere. `--report FILE` writes the same as JSON.

The web page runs this same program, and gives the same files.

## Sitemap, robots.txt and feed

Three plugins of Pico make such files. Alola doesn't run them, but does what they do, in `alola serve` and in an export:

| Plugin | What it makes |
|---|---|
| [PicoRobots](https://github.com/PhrozenByte/pico-robots) | `/robots.txt` and `/sitemap.xml`, with its settings and the header `Sitemap` of a page |
| [PicoXMLSitemap](https://github.com/DaveKin/Pico_Sitemap) | `/sitemap.xml` |
| [RssMaker](https://github.com/MattByName/Pico-RssMaker) | `/feed`, an RSS feed of all pages with a date. As in Pico, it needs `RssMaker.enabled: true` |

If the plugin is in `plugins/`, there is nothing to do. Without it, name it in `config/config.yml`:

    alola_plugins: [PicoRobots, RssMaker]

- **An export needs `--address`** for them, as they have whole addresses in them. Without it they are left out, and a note says so.
- **Only pages that visitors can get are in them.** Drafts, hidden pages and pages with an error never are.
  `alola serve` leaves out what an `.htaccess` closes too.
- **A file of the site's own comes first**, such as a `robots.txt` in its folder.
- **The feed has the title and the description of each page, even if its template shows neither**, as with the plugin. It never has
  the text.
- **The feed has the order of the site, reversed**, as with the plugin. So the newest page only comes first with
  `pages_order_by: date` in the settings.
- **In an export the feed is `feed/index.html`**, so that `/feed` works on any host. Hosts send it as HTML. Many readers of feeds
  take it all the same, but not all.
- **After an export, readers of feeds may show old entries once more**, as each address now ends in `/`, and they know an entry by it.
- **If a site moves out of its folder**, such as from `/pico/` to `/`, rules of `robots.txt` for the old folder do nothing. A note
  names them.

What is different from the plugins:

- The plugins list pages with `Hidden: true` in the sitemap. Alola doesn't.
- PicoRobots gives the time at which a page's file was changed. Alola leaves it out, as copying a site changes it. It gives
  the `lastmod` that a page or the settings name.
- PicoRobots takes `robots.twig` and `sitemap.twig` from the theme if they are there. Alola doesn't, and warns.
- An address in the settings of PicoRobots where visitors get nothing is left out, with a warning.
- If RssMaker can't read a date, it writes a wrong one, and Alola none.

Other plugins for these files, such as Pico_MultiRSS, or those made for Pico before 1.0, are named as missing.

## Leave Pico and PHP behind

`alola convert` copies a site without Pico's program:

    target/release/alola convert --root /path/to/your/site --out /path/to/a/new/folder

From then on, change your pages, settings and theme in the new folder, and use `alola serve` and `alola build` with it.

- **It has all that is yours**: pages, settings, themes, `assets/`, `.htaccess` files and other files of the site. If a setting
  names a folder for the pages outside the site, that is copied too, and the setting is changed in the copy. The
  same goes for a whole path, such as `/srv/site/content`. This needs the setting on a line of its own: with one in braces, as in
  `{content_dir: /srv/site/content}`, you get an error.
- **It has nothing of Pico's program and no PHP.** `plugins/`, `vendor/`, Composer's files, Pico's own texts and the folders of
  Git stay behind. Alola prints what was left out, and which plugins you lose. A file with another ending that has PHP code in
  it, such as `form.html`, goes along, and Alola names it. It doesn't name `.js`, `.json`, `.map`, `.md`, `.mjs`, `.pdf`,
  `.twig`, `.yaml` and `.yml` files, as these mostly only show such code.
- **What Alola does for plugins stays**, such as the sitemap and the feed. The new file `config/alola.yml` asks for them.
- **It is checked.** Alola makes each page from both folders. If one isn't the same, you get an error with its name and no copy.
  Pages that can't be made from either are named, with the reason.
  Files that pages link to have to be the same too, also through a folder such as `/cv`.
- **Links on the disk that lead out of the site aren't followed.** Alola names them.
- **Don't put the copy on a web host.** It can have private files, and Alola names those that look so. `alola build` makes the
  files for a host. Look through those too.

## More than Pico

Five things that Pico doesn't have, each off until a setting asks for it: redirects from old addresses, posts that wait for their date,
smaller versions of large photos, related posts, and reading time. The [guide](docs/guide.md#more-than-pico) says how.

## What isn't there yet

- **Plugins.** None are run. The ones you have are named at the start, but for the fourteen whose work Alola does itself: the three above, and
  those for pagination, tags, search, categories, excerpts, page content, tables of contents, pictures of a page, prefixes of files and
  two kinds of nested menu. The [guide](docs/guide.md#plugins) has them all.
- **HTML in a page that isn't in order**, such as a `<div>` without its end. Pico mends it in its own way. Alola does
  much the same, but the page may differ, and you get a warning with the file and line. All other Markdown looks as in
  Pico, with footnotes, abbreviations, `{.class}` and `markdown="1"`.
- **Some of Twig.** A template with something Alola doesn't know gives an error with the file and line.
- **Names of files that are put together or in a variable**, as in `{% include name ~ '.html' %}`, work for `.twig` files. Any other
  file needs its whole name in some `include`, `extends`, `import` or `from`, as in `{% include 'header.html' %}`. Otherwise you get an error that says so.
- **Files in the site's own folder**, such as `favicon.ico`, `robots.txt` or `images/`. `alola serve` doesn't send them. Let a web server in
  front send them, or move them to `assets/`. Then their addresses change, so links to them have to change too:
  `/images/a.jpg` becomes `/assets/images/a.jpg`.
- **Links in `content/`.** Linked files and folders are skipped, with a warning.
- **More than one site.** Each site needs a program of its own.

**How it does with real themes.** 40 public themes were tried against real Pico 2.1.4, on a small sample site.
Pico can show 36 of them. 29 pass, which means the same HTML on every page with every template used. The other 7:

- 4 have no difference either, but not all of them could be compared: two have a template that was never used, and two
  show something random.
- 2 have a search template that needs a plugin. Pico can't show it without that either. All their other pages are the same.
- 1 stops on every page, with an error, as it prints a list from our sample site.

This is about HTML on one small site of ours. 10 of the 29 never show the text of its pages, but only what is around it.
The pages were compared as the engine makes them, for `alola serve`. What `alola build` and the web page write, with other
links, wasn't compared with Pico. Nobody has compared how the pages look. Three addresses are left out, as Alola differs
there on purpose: `/404`, `/_private` and `/_drafts/plan`. The style sheets, scripts and pictures that the pages link to in
the theme and in `assets/` were checked too: Alola sends all that are there.
[corpus/README.md](corpus/README.md) has the numbers and what they can't say.

## Old themes

A theme says in its `pico-theme.yml` which version of Pico it is for: `api_version: 3` is Pico 2.1. A lower number, or
none, means an older one. Such a theme gets what Pico's plugin PicoDeprecated gives it, and you don't need the plugin:

- **Its templates don't escape text.** A `<` in a title goes into the page as it is. `autoescape` in the site's
  `twig_config` doesn't change that, but for one case: with `autoescape: html`, Pico does escape if a plugin for an
  older version of Pico is in `plugins/`, even one that is switched off. Alola can't tell which version a plugin is for,
  so it escapes if there is any besides PicoDeprecated and DummyPlugin. In a copy by `alola convert`, the file
  `plugins/older-plugin.txt` stands for such a plugin. If `autoescape` is on, a warning says which it is.
  With such a plugin and `autoescape: js`, Pico escapes for JavaScript. Alola doesn't escape then.
- **It has the variables** `prev_page`, `base_dir` and `theme_dir`. The last two are folders on your server, so you get
  a warning if a template uses them. In an export they are `/site` and `/site/themes/NAME`, so nobody sees the folders of your
  computer.
- **Below version 2** it also has `rewrite_url` and `is_front_page`, and finds every name in front matter in lower case
  too: `Thumbnail: a.jpg` is `meta.thumbnail` as well. One difference is left: with `HIDDEN:` or `TIME:` in capitals,
  Pico can give a page another place among the others while it is shown. Alola doesn't, and warns.
- **Below version 2** a page's template can also be an `.html` file, such as `index.html`, if there is no `.twig` file with
  that name.

As in Pico, all of this is off with `PicoDeprecated.enabled: false` in the settings. The theme then counts as one for version 3.

## Before others can see it

For a public site, plain files are the safer choice. `alola serve` has no HTTPS and no limits for slow or very many visitors, so it
always needs a web server in front. Its error pages show the names of your files and what is wrong in them. The
[guide](docs/guide.md#running-a-site) has examples for nginx and Apache that hide those.

If the web server in front does HTTPS, set `base_url` in `config/config.yml`. Without it, the links in your pages start
with `http://`:

    base_url: https://example.com/

## More

- [docs/design.md](docs/design.md) says how Alola works, and how it is checked against real Pico.
- [docs/roadmap.md](docs/roadmap.md) has what isn't done yet.
- [CONTRIBUTING.md](CONTRIBUTING.md) is for those who want to change something.
- [SECURITY.md](SECURITY.md) says how to report a security problem.

## Sea charts

[charts](charts/README.md) holds two moving sea charts, made in the style of the web page: they are for looking at and aren't
part of the program. The map data in them has licences of its own, which are named there.

## Licence

Alola has the [MIT licence](LICENSE). It also contains code by others, and parts of it are ports of other programs, such
as Parsedown, Symfony YAML and timelib. Their licences and notices are in
[THIRD-PARTY-LICENSES.txt](THIRD-PARTY-LICENSES.txt). That file and `LICENSE` must go with every copy of the program.
