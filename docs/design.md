# Design

Alola turns websites made for Pico CMS 2.x into plain files, or shows them, from the folders they already have. This page
says which rule it follows, why themes are translated, and how we know that the pages are right.

## The rule

**The same page as Pico, or a loud error with file and line.**

- What counts is what Pico 2.1.4 does, also where that is odd. People have built their sites on it.
- If Alola can't do something, it says so and names the place. A page that is quietly wrong is the worst outcome, as
  nobody may notice it.
- Between the two are warnings, for what may differ. A few cases differ without one. They are bugs or gaps, and the
  [details](details.md) and the [roadmap](roadmap.md) name those we know.
- A few differences are meant. `corpus/known-differences.json` has those on pages of the sample site, with the reason for each.
- One more is meant: a page whose template the theme lacks is shown with `index.twig`, and a warning says that Pico shows an error.
  Few themes have the templates that were made for another one, and a plain page is better than none.
- The commands never change the files of a site. `alola theme` is the one exception: it changes the setting `theme`, as it is asked to. The
  [app](#the-app) is there to change them, and does so only when you do.

## The parts

| Part | What it does |
|---|---|
| `src/config.rs`, `src/yaml/` | Read the settings, as Pico's YAML reader does |
| `src/content/` | Finds the pages, reads their front matter, and turns Markdown into HTML |
| `src/date/` | Reads and writes dates as PHP does |
| `src/theme/` | Translates the templates, and gives them the variables, filters and functions of Pico and Twig |
| `src/site.rs` | Turns a request into a page |
| `src/export/` | Writes the whole site as files, with links that work anywhere, and notes on what is missing |
| `src/export/convert.rs` | Copies a site without Pico and PHP, and compares the pages of both |
| `src/stand_ins.rs`, `src/stand_ins/`, `src/export/made_files.rs`, `src/export/search.rs` | Do the work of fourteen plugins, such as the sitemap, pagination and tags, and have the five things that only Alola has |
| `src/starter.rs`, `starter/` | The blog that `alola new` makes |
| `src/post.rs` | Makes the file for a new post, for `alola post` |
| `src/export/check.rs` | Makes all pages without writing them, and says what is wrong in them, for `alola check` |
| `src/themes/` | The list of themes with the hash of each file, and what `alola theme` does with it |
| `src/update.rs` | Puts the newest release in the place of the program, for `alola update`. The app updates itself with parts of it |
| `src/owner.rs` | Says what these two may change when root starts them |
| `src/fetch.rs` | Gets files from GitHub with the system's `curl`, for these two. Nothing else in the command uses the network, but for the server |
| `src/security.rs`, `src/export/strict.rs` | What browsers are told to refuse, and what of a site that stops |
| `src/export/pictures.rs` | Makes smaller versions of large pictures for an export |
| `src/htaccess/` | Reads what the `.htaccess` files of a site keep private, for the server |
| `src/private_names.rs` | Which names of files the server never sends, and which ones `alola convert` names as private |
| `src/windows.rs` | What Windows makes of names: devices, streams, short names and paths that start with `\\?\` |
| `web/` | The web page that does the same in a browser |
| `src/server.rs`, `src/static_files.rs`, `src/watch/` | The server, the files it sends as they are, and reading the site again after a change |
| `admin/` | [The app](#the-app) `alola-admin`, a program of its own |
| `xtask/` | Tools for working on Alola. Never part of the program |

Markdown, YAML and dates are ports of the libraries that Pico and PHP use. Other libraries for these read many texts in
another way, and each such difference could change a page.

## Why Twig is translated to minijinja

Pico's themes are written in Twig 1.x. [minijinja](https://github.com/mitsuhiko/minijinja) is a template engine for
Rust with a syntax close to Twig's. There were three ways to bring them together:

- **Write a Twig engine.** That is a large project of its own, next to the one we want.
- **Change minijinja to read Twig.** Then we would have to keep our own copy of it up to date for good.
- **Translate each template into minijinja's syntax.** This is what Alola does.

The translation happens in memory when a site is read, not for each request. Where the two engines differ, the
translated template calls a helper that does what Twig or PHP would do. Each tag stays on its line, so errors from
minijinja point to the right place too. What the translator doesn't know, it refuses, with the line and a hint.

Templates can only use what Alola gives them. Time, size and depth are limited, so a loop without end stops one page
and not the server.

## How the export works

`alola build --root DIR --out DIR [--address URL] [--report FILE]` writes each page as a folder with an `index.html`, and
the files that pages need next to them. The web page runs the same command. `--out` has to be a new or empty folder
outside the site. If the export fails, everything that was made is taken away again.

**Links.** Links in Pico are whole addresses, but nobody knows yet where the export is going to be. So Alola makes the
pages for a made-up host with a long random name. Afterwards it looks for this name in the finished pages, and turns each
address into a link that starts from the page itself, or at `--address` where a link has to be whole. The name is one of a
few in `src/export/address.rs`, and Alola takes the first of which the site has no piece. If a filter of the theme has cut
an address up, the rest of it goes, with a note.

**UTF-8.** Hosts often don't name the encoding, so a page that doesn't name UTF-8 in its first 1024 bytes gets `<meta charset="utf-8">` at
the start of its head. If it has no doctype, `<html>`, `<head>` or `<body>` at its start, a script may read it, and a tag would be in the way.
Then it gets a byte order mark. `alola serve` says it in a header.

**Folders on the server.** Old themes can print `base_dir` and `theme_dir`. In an export these are `/site` and
`/site/themes/NAME`, and not the folders of the computer that made it.

**What goes along.** Everything in the site's folder, at the same place. Alola can't know what is private, so it doesn't guess. It says
each time that the owner has to look through the files. An `.htaccess` isn't read.

- Only what isn't part of a site stays behind, by one fixed rule: Pico and its settings, `node_modules/`, PHP files, and what is hidden.
  The comment at the top of `src/export/own_files.rs` has it.
- Files in `content/` that aren't pages go along.
- There are never two files at one place. A web server looks for a file before it asks Pico, so a file or folder of the owner's
  wins over a page with its address. A note names the page.
- Links on the disk aren't followed, and nothing outside the site's folder is read, but for a `content_dir` that leads there. Notes name
  links on the disk and files that can't be read.
- Alola looks for links in the HTML files and style sheets that go along, and names those that lead nowhere. It changes nothing in them.

**The report.** `--report` writes a JSON file, which can't be inside `--out`:

| Name | What it has |
|---|---|
| `alola` | The version |
| `title`, `theme` | From the site's settings, or `null` |
| `pages` | For each page its address in Pico, `url`, and its `file` |
| `assets` | How many other files there are |
| `made` | Those of them that Alola made itself: `robots.txt`, `sitemap.xml` and `feed/index.html` |
| `skipped` | What wasn't made: `what`, `why` (`error`, `hidden-name`, `error-page`, `no-address`, `search` or `clash`), `text`, `file` and `line` |
| `notes` | What the owner should know, the most urgent first: `kind` (`plugin`, `form`, `query`, `php`, `left-out`, `markdown` or `other`), `text`, `file` and `line` |
| `error` | Why there is no export, or `null` |

**Exit codes.** 0 means that there is an export, also if some pages are missing: the notes and the report name them. 1 means
that there is none, or that the report couldn't be written. 2 means that the command itself was wrong.

## Sitemap, robots.txt and feed

Alola does the work of the plugins PicoRobots, PicoXMLSitemap and RssMaker. These are the ones for Pico 2 with a sign of being in
use. The [details](details.md) say what they make, and what is different.

**When.** If the plugin is in `plugins/` and Pico would run it, or if the setting `alola_plugins` names it. The setting has the
names of plugins and not of files, as the two for sitemaps don't list the same pages. Themes don't see it among the settings.

**One program for both.** The server and the export make the same text. The two only differ in how the address of a page ends: that of
an export has a `/`.

**Which pages.** Those that visitors can get, and that aren't hidden. Whether a page has an error only shows when it is made. An
export makes all pages anyway. The server has to do it for the sitemap and the feed. It also leaves out what an `.htaccess` closes, and looks at that each time.

**What this costs the server.** As much as if someone visited every page once. If each page has a menu of all pages, that grows with
the square of their number, and can take many seconds for thousands of them. So visitors can't make the server do it at will:

- One request at a time does it, for the whole server. It takes one of the places for making pages, and there are always two or more.
- Others who ask meanwhile get the last answer. If there is none, they get the status 503, and are asked to come back in 5 seconds.
- The answer is kept for a minute, or for nine times as long as it took, if that is more. So this takes a tenth of the time of one
  processor at most. For that long, a page that starts or stops failing with the time is judged by the old answer.
- It stops as soon as the site has changed, and the next request starts with the new site. So a site that changes more often than
  its pages take to make never gets a sitemap or feed from the server.

**No text in the feed.** RssMaker has none either. A template can show only a part of a page, such as a request to sign in, and a
feed would give the rest away.

**No time of the file.** PicoRobots takes it for `lastmod`. It changes when a site is copied, and a browser doesn't know it.
Then two exports of one site wouldn't be the same.

## Pagination, tags, search, menus and the rest

These follow the plugins of the same names, and are switched on in the same way as the three above. The [guide](guide.md#plugins) has
what they do and what isn't covered.

- A page or file of the site always wins over an address that a plugin makes, such as `page/2`.
- An export makes `page/2` once a page that it has made links there. So a theme decides which lists have parts.
- What needs all pages, such as the order of a list, is worked out once when the site is read.
- What a template gets for all pages at once, such as a menu, is only made if it asks for it. Otherwise an export would do it for each page.
- The style sheet for a table of contents is Alola's own, as nothing in `plugins/` is sent.
- The pictures of a page are looked for each time, as Pico does. The size comes from the start of the file, so nothing is unpacked.
- A search counts towards the work that a page may take, so a long one can't stop the server.

## What only Alola has

Redirects, scheduled posts, smaller pictures, related posts and reading time. The [guide](guide.md#more-than-pico) has them all. A site
that asks for none gets the pages that Pico makes, so each is off until `alola_plugins` names it. A plugin of Pico with such a name
doesn't count, as it does something else.

- **Redirects** are looked at last, once no page, file or plugin has the address. Where one leads to another, they are followed when the
  site is read, so visitors get to the end at once and never go round in a circle.
- **Scheduled posts** are taken out before anything else sees the pages. So no list can forget to look at the date. The server reads the site
  again at the moment when the next one is due. Pico takes a date without quotes for UTC. Here the site's `timezone` counts.
- **Smaller pictures** are made with the crate `image`, only for JPEG and PNG, and only for those that a page shows. The number of pixels is
  checked before anything is unpacked. It adds 370 kB to the web page. In a browser
  a crash ends the whole program. So it notes the picture it works on in a file, and the page starts it again without that picture.

## How a site leaves Pico behind

`alola convert --root DIR --out DIR` copies the sources of a site. The rules for `--out` are those of `alola build`.

**What goes along.** Everything in the site's folder, but for what has no use without Pico: its program and its own texts,
`plugins/`, `vendor/`, Composer's files, all PHP, version control, and what isn't a settings file in `config/`. `content-sample/`
stays behind if there is a `content/`. A page always goes along, wherever it is, and so do the folders that `content_dir` and
`assets_dir` name. All that is left out is named, but for what systems leave in folders, such as `.DS_Store`.

**Folders of the settings.** If `content_dir` leads out of the site, or if one of the two is a whole path, it would lead out of the
copy. So Alola changes this line in the copy, and says so. An `assets_dir` outside stays as it is, as Alola doesn't send those
files anyway.

**Links on disk.** A link to something in the copy is made again, as a path that starts at the link. No other is followed. If
`content` or `themes` itself is a link out of the site, that is an error.

**Without plugins.** One thing in Alola depends on them: with `autoescape: html`, an old theme only escapes text if there is a
plugin that may be old too. Then the copy gets the file `plugins/older-plugin.txt`, which stands for it. It says in plain words why
it is there. No setting of Pico has this effect, and a new one would show up among the variables of the theme.

**The plugins whose work Alola does.** They are gone. So the copy gets the file `config/alola.yml` with the setting
`alola_plugins`. The settings of the plugins themselves stay where they were.

**The check.** Alola reads both folders as if at the same moment, and compares the pages, which files an
export of each has, and the HTML of every page. One difference is an error, and the copy is taken away again. If a page isn't twice the same from the
site itself, as it shows something random, it can't be compared, and a note names it. If only the site can make a page, that is an
error, random or not. If neither can, the reasons have to be the same, and a note gives them.

**PHP.** The last ending of a name says whether a file is PHP, without endings of copies such as `.bak`. Other text files are
searched for PHP code. They go along, as visitors may get them, and a note names them.

**While it runs.** The place of each folder and file is checked when it is read, so a folder that becomes a link in the meantime
stops the copy. Until everything is there and checked, only the owner can look into the new folders. Then files and folders have
the rights that they have in the site, and the owner can always write.

## What browsers are told to refuse

The [guide](guide.md#security-headers) says what the two levels do. Why they are as they are:

- **The first level has no switch,** as nothing in the listed themes notices it. It uses `frame-ancestors` and not `X-Frame-Options` too, as one
  header can't contradict itself.
- **The strict level is a choice.** Most listed themes would lose something. It only names scripts, styles, fonts and frames. Pictures
  and connections stay free, as limits there would break much and protect little once foreign scripts are out.
- **`style="…"` stays allowed.** Markdown makes it for tables, and it can't load a style sheet.
- **Each kind has its own names,** so that allowing a video doesn't allow scripts from the same place.
- **An export has the rules in each page,** in front of all else in `<head>`, as rules only count for what follows. A site that doesn't choose
  strict gets the same files as before, to the last byte.
- **`alola check --strict` looks at the pages as visitors get them,** and then looks in the templates, the page's own text and the style sheets for the
  place where each thing stands. What a template puts together from settings has no such place, so only the pages are named.

## The app

`alola-admin` in `admin/` is for writing, choosing a theme and publishing. The [guide](guide.md#writing-with-the-app) says what it does, and
[SECURITY.md](../SECURITY.md#the-app) what it protects from.

- **A program on the writer's computer, not a page on the web server.** A page there needs a login and a program that can change the site, and
  both can be attacked. So the server only gets files.
- **The browser is the window.** The program answers on `127.0.0.1` and shows its page there. The page is plain JavaScript and CSS inside the
  program, with no framework and no step to build it.
- **A second program, not a command of `alola`.** Who only runs a server doesn't get the code that writes files and publishes.
- **The files of the site are the only truth.** The app has no database. It changes the lines that you change, and leaves comments and all other
  lines as they are. What isn't part of the site, such as the bin, is in the app's own folder.
- **It never writes over what it hasn't seen.** Each page and the settings come with a mark of what was in the file. If the file is different when you
  save, the app asks.
- **The preview is the real page.** It is made by the same code as `alola serve` and `alola build`, with the unsaved text put in the place of the file. It
  has an address of its own, as themes bring scripts by other people.
- **Publishing makes an export,** compares it with what was sent before, and sends the difference. The list of what was sent also shows if somebody
  changed a file there. For SFTP and Git it starts the programs of the system, so your keys and settings for them work, and the app never
  sees a password.
- **An update hands over.** The new version is checked beside the old one, and then the two change places. The old program stops answering, leaves
  its address and secret in a private file, and starts the new one, which goes on at the same address. So the page that is open goes on working. The old
  program ends, and its file goes, only when the new one has shown that it knows the secret. Otherwise it ends the new one, takes its place back and
  answers again. An update is refused while anything else is going on.

| Part | What it does |
|---|---|
| `admin/src/guard.rs`, `admin/src/serve.rs` | Who gets an answer |
| `admin/src/api.rs` | What the page can ask for |
| `admin/src/preview.rs` | The preview, on its own address |
| `admin/src/pictures.rs`, `admin/src/pictures/` | Take the place and other details out of pictures, and make them smaller |
| `admin/src/publish/` | SFTP, Git and the folder |
| `admin/src/updating.rs` | Looks for a newer version, and puts it in the place of this one |
| `admin/ui/` | The page |
| `admin/ui-test/` | Its tests in Chrome |

## Windows

Windows reads a name in more than one way: `a.css.`, `a.css::$DATA`, `A.CSS` and a short name such as `ALONGN~1.CSS` can all be
one file. Rules about names would miss some of these. So the server refuses names with characters or endings that Windows
changes. Then it asks the system for the real place, and only sends the file if each name on the way is the same, letter by
letter. Junctions count as links.

Messages, reports and what templates get have `/` in paths, as elsewhere. A file that Windows can't have under its name isn't
written, and a note says so.

## How it is checked against real Pico

Nothing here relies on what somebody remembers of Pico. A container has real Pico 2.1.4, with the versions of PHP, Twig
and YAML that belong to it.

- **Cases.** `corpus/` has texts for Twig, Markdown, YAML and dates, with the answers that the real programs gave. The
  normal tests compare Alola with these files, so they need neither PHP nor Docker.
- **Themes.** `cargo xtask corpus` shows a sample site with 76 public themes in both programs, and compares the pages as
  a browser would read them. A theme passes only if every page is the same and every template was used. It also checks the
  files that the pages link to, by Pico's `.htaccess`.
- **Random texts.** `cargo xtask twig-fuzz` and `cargo xtask markdown-fuzz` make random templates and texts, and
  compare what both programs make of them. They cut a difference down to a short one, which then becomes a case.

[corpus/README.md](../corpus/README.md) has the results, what they can't say, and how to run it all.
