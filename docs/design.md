# Design

Alola turns websites made for Pico CMS 2.x into plain files, or shows them, from the folders they already have. This page
says which rule it follows, why themes are translated, and how we know that the pages are right.

## The rule

**The same page as Pico, or a loud error with file and line.**

- What counts is what Pico 2.1.4 does, also where that is odd. People have built their sites on it.
- If Alola can't do something, it says so and names the place. A page that is quietly wrong is the worst outcome, as
  nobody may notice it.
- Between the two are warnings, for what may differ. A few cases differ without one. They are bugs or gaps, and the
  [README](../README.md) and the [roadmap](roadmap.md) name those we know.
- A few differences are meant. `corpus/known-differences.json` has them, with the reason for each.
- Alola never changes the files of a site.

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
| `src/stand_ins.rs`, `src/export/made_files.rs` | Do the work of three plugins: `robots.txt`, the sitemap and the feed |
| `src/htaccess/` | Reads what the `.htaccess` files of a site keep private, for the export and for the server |
| `src/private_names.rs` | Which names of files and folders say that they are private |
| `web/` | The web page that does the same in a browser |
| `src/server.rs`, `src/static_files.rs`, `src/watch/` | The server, the files it sends as they are, and reading the site again after a change |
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

**Private files.** An export is for everybody, so if in doubt, a file stays at home and a note names it.

- Nothing comes from `content/`, `config/` or the folders of plugins.
- From `assets/` and the theme comes what `alola serve` sends. Files with a private name need a link.
- In the site's own folder, only pictures, fonts, styles and scripts come along by themselves. The comment at the top of
  `src/export/own_files.rs` has all rules, in their order.
- A link to a folder leads to its `index.html`, or else its `index.htm`, or to what a `DirectoryIndex` names. A web server looks there
  before it asks Pico, so the folder wins over a page with its address, linked or not. If the folder is closed or can't go along,
  neither does, as visitors don't get the page there either.
- Alola also looks for links in the HTML files and style sheets that go along, and takes what they lead to by these same rules. It
  changes nothing in them. A note names what only came this way.
- The address of such a folder is asked about by itself, with and without the last `/`: `^cv/?$` closes `/cv`, though it doesn't name
  `cv/index.html`, and so does `<Files cv>`. If it is closed, that file stays out, even if a page links to it by its name, as
  hosts send it there too. A rule that only adds the last `/`, or leads from the file to its folder, closes nothing.
- If any line of the site's own `.htaccess` can't be read, it may close the folder. Then links to folders and links in the owner's HTML bring
  nothing along. If a rule hands over to `index.php`, Pico's page shows.
- What an `.htaccess` closes stays out, linked or not. This counts for one in a folder, and for the rules in the site's
  own one that end at `index.php`, at another address, or with an error such as 403 or 404. `alola serve` doesn't send
  those files either.
- If a line in the site's own `.htaccess` isn't clear, nothing comes from the site's own folder without a link, and the
  first note says why. A line isn't clear if Alola can't read it, or if it depends on something that nobody can know
  here, such as the scheme. A rule that sends visitors to another host isn't clear either, unless it is one of the usual
  ones for `https` and `www`: the other host can have a sign-in. The rules that come with Pico, and those for nice addresses
  and against bots, are clear. Files in `assets/` and the theme come along all the same, and so do linked files and pages.
- Pages stay out if a rule refuses visitors or sends them to another host. `alola serve` answers 404 for them. A rule that
  hands over to `index.php` closes files only, as Pico makes the page there. If all pages are closed, the export fails.
- An `.htaccess` in a folder above the site isn't read. Both commands name it in a warning, but the report doesn't, as this
  is a place on somebody's computer.

**The report.** `--report` writes a JSON file, which can't be inside `--out`:

| Name | What it has |
|---|---|
| `alola` | The version |
| `title`, `theme` | From the site's settings, or `null` |
| `pages` | For each page its address in Pico, `url`, and its `file` |
| `assets` | How many other files there are |
| `made` | Those of them that Alola made itself: `robots.txt`, `sitemap.xml` and `feed/index.html` |
| `skipped` | What wasn't made: `what`, `why` (`error`, `hidden-name`, `error-page`, `no-address`, `closed` or `clash`), `text`, `file` and `line` |
| `notes` | What the owner should know, the most urgent first: `kind` (`plugin`, `form`, `query`, `php`, `left-out`, `markdown` or `other`), `text`, `file` and `line` |
| `error` | Why there is no export, or `null` |

**Exit codes.** 0 means that there is an export, also if some pages are missing: the notes and the report name them. 1 means
that there is none, or that the report couldn't be written. 2 means that the command itself was wrong.

## Sitemap, robots.txt and feed

Alola does the work of the plugins PicoRobots, PicoXMLSitemap and RssMaker. These are the ones for Pico 2 with a sign of being in
use. The [README](../README.md) says what they make, and what is different.

**When.** If the plugin is in `plugins/` and Pico would run it, or if the setting `alola_plugins` names it. The setting has the
names of plugins and not of files, as the two for sitemaps don't list the same pages. Themes don't see it among the settings.

**One program for both.** The server and the export make the same text. The two only differ in how the address of a page ends: that of
an export has a `/`.

**Which pages.** Those that visitors can get, and that aren't hidden. Whether a page has an error only shows when it is made. An
export makes all pages anyway. The server has to do it for the sitemap and the feed. What an `.htaccess` closes is looked at each time.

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

**Sitemap and feed.** They came from plugins, and those are gone. So the copy gets the file `config/alola.yml` with the setting
`alola_plugins`. The settings of the plugins themselves stay where they were.

**The check.** Alola reads both folders as if at the same moment, and compares the pages, what becomes of each file for visitors,
and the HTML of every page. One difference is an error, and the copy is taken away again. If a page isn't twice the same from the
site itself, as it shows something random, it can't be compared, and a note names it. If only the site can make a page, that is an
error, random or not. If neither can, the reasons have to be the same, and a note gives them.

**PHP.** The last ending of a name says whether a file is PHP, without endings of copies such as `.bak`. Other text files are
searched for PHP code. They go along, as visitors may get them, and a note names them.

**While it runs.** The place of each folder and file is checked when it is read, so a folder that becomes a link in the meantime
stops the copy. Until everything is there and checked, only the owner can look into the new folders. Then files and folders have
the rights that they have in the site, and the owner can always write.

## How it is checked against real Pico

Nothing here relies on what somebody remembers of Pico. A container has real Pico 2.1.4, with the versions of PHP, Twig
and YAML that belong to it.

- **Cases.** `corpus/` has texts for Twig, Markdown, YAML and dates, with the answers that the real programs gave. The
  normal tests compare Alola with these files, so they need neither PHP nor Docker.
- **Themes.** `cargo xtask corpus` shows a sample site with 40 public themes in both programs, and compares the pages as
  a browser would read them. A theme passes only if every page is the same and every template was used. It also checks the
  files that the pages link to, by Pico's `.htaccess`.
- **Random texts.** `cargo xtask twig-fuzz` and `cargo xtask markdown-fuzz` make random templates and texts, and
  compare what both programs make of them. They cut a difference down to a short one, which then becomes a case.

[corpus/README.md](../corpus/README.md) has the results, what they can't say, and how to run it all.
