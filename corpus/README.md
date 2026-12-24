# The compatibility check

This makes the same pages with Alola and with real Pico 2.1.4, compares them,
and gives a score.

## The score

**59 of 67 public themes pass.** For that, every page has to be the same as in Pico,
and every template has to be used. That is the run of 24 December 2026, with 76 themes
from GitHub. Pico itself can't show nine of the 76, so they don't count: six use filters or
functions that it doesn't know, mostly of plugins, one is for a newer Pico, one lacks files, and one wants settings on
every page. `report.json` has it all, and [Themes that work](../docs/themes.md) has pictures.

| Themes | What happens in Alola |
|---|---|
| 59 | They pass |
| 3 | All their pages are the same, but some templates were never used: `stellar-pico`, `Pico-Theme-NOS`, `bootstrap-sharpmachine` |
| 2 | What can be compared is the same, but some pages show something random: `freelancer-pico` on 2 pages, `Pico-Theme-Bootstrap` on 48 of 49 |
| 2 | All pages are the same but one. It is there for the search template, which Pico can't show without a plugin: `pikion`, `Tooloop-Docs-Theme` |
| 1 | All pages are the same but one, at its four addresses. It has a contact form, which Pico can't show without a plugin: `pico-one-theme` |

By pages, 3060 of 3066 are the same, and 50 more are random. Pico can't make the 6 others.
Nothing else differed: no text, menu, link, date or title.

Five themes, `freelancer-pico`, `NotePaper`, `stellar-pico`, `Pico-Theme-Bootstrap` and
`astral-pico`, show the error of our broken sample page on nearly all pages. Its wording
differs between Pico and Alola and isn't counted. The notes in `report.json` say where that
rule was used.

Three addresses are left out for public themes, as Alola differs there on purpose:
`/404`, `/_private` and `/_drafts/plan`. In an early trial with them, all of the 12 themes
that worked then differed at `/404`, by the status code, and 10 at the other two. There
Pico's `current_page` is still the hidden page. Most themes write its address in the
`head`, and some show a heading or a link that Alola's page lacks. See "Different on
purpose".

### Themes that show no text of the pages

A theme can be the same on every page and prove little. **15 of the 59 that pass never show
the whole text of a page of the sample site:** `Identity`, `NotePaper`, `clean-blog`, `cuteblog`,
`hold`, `launch`, `launcher`, `magazine`, `pena`, `personal`, `pico-theme-historia`,
`pico-theme-webfolio`, `pico_lespas`, `pico_mondrian` and `story`. Some want their words in
settings or front matter that the sample site doesn't have. Others only show the text with a
template that no page of the sample site names. The harness makes one short page for each
template, and that shows its text.

So for these, what was compared is the frame around the text: head, menu, lists of pages and
footer. `stellar-pico` and `astral-pico` show the whole site on one page, without the Markdown
test pages, so their 45 pages are one page 45 times.

50 themes show all the text of the 7 pages that test Markdown, and all of it is the same as
in Pico. `own_text` in `report.json` has the numbers for each theme.

### The files that pages link to

The style sheets, scripts, pictures and fonts on the site that the pages name were checked
too, and those that these style sheets name. **Alola sends all 598 that are there, with the same
bytes.** 232 more are missing on both sides, as the theme or the sample site lacks them.

- **What was shown:** the status code and the bytes. For a file that isn't there, or that
  Pico's `.htaccess` closes, real Pico gave the status.
- **What wasn't:** the container has no web server that sends files. So for a file that is
  there, the harness follows the rules of the `.htaccess` that comes with Pico, and takes it
  that the server sends the file. The type that a server names for a file wasn't compared,
  nor what scripts load later, nor files on other sites.
- **49 addresses differ, and none is a file.** They are folders: the sample site's home page
  links to the theme's, and some themes link to `/assets/`. For 39 of them a web server with
  these rules refuses with 403, as there is no `index.html`. Alola says 404. `report.json` has
  them as `folders`. The other ten are the folders of old themes such as `skull`. They have an
  `index.html`, which is their template, and a web server sends that as it is, with 200. Alola says 404.
- **Pages** that Pico makes at such an address are counted apart too, as `pages`, because
  only their status is compared here. There are two, and both programs make them.
- **Files in the site's own folder,** such as `/images/a.jpg`: the sample site has none, so there was
  nothing to try. `alola serve` doesn't send them, and a web server does.
- `freelancer-pico` and `Pico-Theme-Bootstrap` choose files at random. All that came up were
  the same, but they aren't in the 598 and 232, as those would be others each time.

Files have no part in the score.

### What else to keep in mind

- **The sample site is one small site of ours.** It has hardly any of the settings
  and front matter that themes ask for, so parts of many themes are never shown.
- **The 76 themes come from 51 accounts on GitHub**, and 12 of them from one. The 59 that
  pass come from 39.
- **All themes on the list with a `pico-theme.yml` ask for version 3,** but for one that
  asks for 4. The 58 without one count as version 0. No theme with version 1 or 2 was found.
- **Nobody looked at the pages in a browser for this.** The HTML was compared.

## What is compared

Each theme in `themes.txt` gets a copy of the sample site in `sites/demo/`. Pico
and Alola read the very same files. For each address in
`sites/demo/pages.txt`, the two pages and their status codes are compared.

The sample site can't know which templates a theme has. So the copy also gets one
page for each template at the top of the theme, such as
`/corpus-templates/template-post` with `Template: post`. If the theme's index is an
`index.html`, as in themes for Pico 1.0 and before, its `.html` files are its
templates. Templates whose name
starts with `_`, hidden ones and those in folders are parts of others, and get
none. Then the harness looks for templates that no page used: it puts an error
into one after the other, and sees whether a page has it. An `include` that is
never reached is no use. If a template's own page has an empty `body` and is the
same on both sides, as with one that only has macros, that page is left out and
is no use either. These pages are older than all others with a date, so they
don't push any out of a list of the newest.

In a theme with an `index.twig`, only its `.twig` files are looked at for this. A tag
can also name another file, such as `header.html`, and the check wouldn't notice that
one of these is never used. None of the public themes here has such a tag.

The theme in `sites/demo/themes/demo/` is ours. It uses everything that Pico
gives to themes. It is shown twice, for a site in the order of dates and for one
in the order of names (`demo-by-name`). Neither is part of the score. Public
themes are only shown in the order of dates.

`themes.txt` says how the public themes were chosen.

No two themes may have the same name, also not in another case.

| Result | Meaning |
|---|---|
| `pass` | Every page is the same, and every template was used |
| `partly_tested` | Every page that can be compared is the same, but no page used some templates, or some pages are random. The report names the templates and counts the pages. Not a pass |
| `diff` | At least one page differs, or Pico could not make it, or it was empty |
| `translate_error` | Alola can't use the theme, or can't make a page that Pico can |
| `not_scored` | Pico can't make any page of the sample site with it. Not in the total |

The score is the number of `pass` out of all but `not_scored`. Two numbers next to
it say how far off the rest is, and are never part of it: the pages that are the
same out of all pages, and the themes that differ only in the
Markdown. In `report.json` they are `pages_same`, `pages_total` and
`markdown_only` in `core`.

**Random pages.** If a template of the theme calls `random`, Pico is asked for each page
eight times, and up to 24 times as long as all answers are equal. If the answers differ,
only the whole tags and whole texts that are in all of them are compared. Between these,
anything may stand where Pico's answers differ, but no fewer tags and texts than in the
shortest of these answers. So a tag with one random attribute isn't compared at all, nor
is a text with one random word. If Alola's page fits, it is neither the same nor
different, and `report.json` counts it as `random`, in `core` as `pages_random`. It is no
part of `pages_total`. If it doesn't fit, if Alola or Pico can't make the page, or if any
status codes differ, the page counts as different. With a choice of only two things, all
24 answers have the same one in about 1 of 8 million cases. Then the page would count as
the same or as different by chance.

A page with 500 in `pages.txt` can't be made, as its front matter is broken. If
both sides fail there, it counts as the same. Their messages are not compared, but
Alola's has to be about that front matter. If it is about the theme, or if no
other page works either, it is `alola_error`. If only one side fails, that is
`alola_error` or `pico_error`. Some themes show that message on other pages. It is
not compared there either, but both sides have to show one. On all other pages it is always `pico_error` if
Pico fails, also if Alola does too. So it is if the theme lacks the template of a page, where Alola
shows `index.twig`.

`report.json` has every difference with its place and its kind:

| Kind | Meaning |
|---|---|
| `alola_error`, `pico_error` | One of them can't make the page |
| `status` | Another status code |
| `markdown` | Inside the page's own text. What could also be a part of the theme next to it is not |
| `escaping` | The same characters, escaped more or less often |
| `urls` | Only addresses |
| `missing_part` | Something that only one of them has |
| `spacing` | Only white space next to a tag, outside of the page's own text |
| `other` | None of these |

The kind is a guess that helps with sorting. It never decides whether pages are
the same.

## When two pages are the same

Both are read by an HTML parser, as a browser does it. So `<br>` and `<br />`,
`é` and `&eacute;`, the order of attributes, and missing end tags make no
difference. These don't count either:

- **Runs of white space**, which are one space. Not in `pre`, `textarea`,
  `script`, `style`, `noscript`, `iframe` and the like, nor in an element whose
  `style` names `white-space`. There every character counts.
- **White space at the start and end of `body`**, in `head`, and between the
  parts of a table.
- **Comments.**
- **The version** in `<meta name="generator">`, if there is nothing but `Pico` or
  `Alola` and a version number.

Everything else is a difference, also if few would see it. Whether there is a
space between two tags counts, as a style sheet can make it visible, such as
between the links of a menu. These have the kind `spacing`, so they are easy to
set apart.

A feed is not read as HTML, as a browser takes parts of it for comments. A page
without `<html` that starts with `<?xml` or has CDATA is compared as plain text,
line by line. There every character counts.

Two things can still be missed: runs of spaces that only a style
sheet makes visible, and what scripts do with comments.

## Different on purpose

`known-differences.json` lists the pages on which Alola is meant to differ, and
why. They are no pages of the themes, so they have no part in the score. They are
checked once, with Pico's default theme. The report shows them under the score. An
entry has the one difference that has to be there, with both sides exactly as
`report.json` would write them. Nothing at all, or anything more, is `UNEXPECTED`,
and the run ends with an error. Real Pico does what the three entries say.

Pages that aren't there, such as `/nowhere`, still show each theme's 404 page.

## How to run it

It needs git and Docker. Docker 28.1 was used so far. From Alola's folder:

    cargo xtask corpus --prepare                                # fetches the themes
    docker compose -f corpus/docker-compose.yml up -d --build   # starts Pico
    cargo xtask corpus                                          # compares
    docker compose -f corpus/docker-compose.yml down

`--prepare` comes first, as the container shows the folder that it makes.

The run ends with an error, and leaves `report.json` as it was, if it would say
nothing about Alola:

- the router in the container fails, or something else answers,
- the container has other versions or settings than expected,
- Pico can't show its own default theme,
- a page on which Alola differs on purpose has another result than expected,
- or no theme has a score.

It doesn't start if `themes.txt` lacks Pico's default theme, or has it under
another name than `default`.

It also stops if there is a file in a staged site that it didn't write. iCloud
makes such copies. That is why the harness's files are in `cache.nosync/`, which
iCloud leaves alone.

- `cargo xtask corpus --theme NAME` takes one theme. The details go to
  `cache.nosync/last-report.json`, as this is not the score.
- `--container NAME` asks another container than that of `docker-compose.yml`, such as
  one for a second copy of this repository. It has to be locked up in the same way, and to
  show the folders of the copy that the command runs in.
- `cargo xtask corpus --alola-only` needs no Docker and no network. It lists the
  status of each page as Alola makes it. It checks the sample site and is no
  score.

To check Alola's template tests against the real Twig:

    docker compose -f corpus/docker-compose.yml run --rm --no-deps pico php /corpus/twig/run.php

All 240 cases give the same in both. With `--answers` it prints what Twig gave,
which is kept in `twig/twig.json`. A test compares it with the cases, so that
needs no PHP.

`cargo xtask twig-cases` writes `twig/cases.json` from
`tests/support/twig_cases.rs`. A test fails if the two don't match. After a change
there, make `twig.json` anew.

`cargo xtask twig-fuzz --seed 1 --cases 1000` makes random templates with macros,
imports, loops with a condition, blocks, arrow functions, HTML and `_context`, and
compares what Twig and Alola print. It counts where one of them stops with an error.
It fails if both print and it isn't the same, or if only Twig stops. It shows the
shortest of these, which then belongs in `twig_cases.rs`.

`dates/cases.json` has 591 ways to write a date, good and bad. `dates/php.json` has
what PHP's `strtotime` makes of each at two moments. If the two times differ, the
date moves with the clock. The tests of `src/date` hold Alola to it. To make it again
after a change to the cases:

    docker compose -f corpus/docker-compose.yml run --rm --no-deps -T pico \
        php -r "$(sed 1d corpus/dates/run.php)" < corpus/dates/cases.json > corpus/dates/php.json

`ZONE` names another time zone than `Europe/London`.

`yaml/cases.json` has 499 texts, and `yaml/symfony.json` what Pico's YAML reader makes
of them. Of a list of texts one reader reads all, and the last answer counts. Many were
made at random. The tests of `src/yaml` hold Alola to it. After a change to the cases:

    docker compose -f corpus/docker-compose.yml run --rm --no-deps -T pico \
        php -r "$(sed 1d corpus/yaml/run.php)" < corpus/yaml/cases.json > corpus/yaml/symfony.json

Pico reads all its files with one YAML reader, which counts lines from file to file.
By that count it finds out whether a `|` or `>` text at the very end of a block ends
with a line end. `yaml/sites.json` has small sites for this, and `yaml/sites-pico.json`
what each page shows in Pico if it is asked for itself:

    docker compose -f corpus/docker-compose.yml run --rm --no-deps -T pico \
        php -r "$(sed 1d corpus/yaml/sites.php)" < corpus/yaml/sites.json > corpus/yaml/sites-pico.json

In a list of pages Pico has also counted the pages it read before, beginning with the
one that was asked for. So there the line end could be another one on each page. Alola
reads a page in the same way everywhere: as Pico does when the page itself is shown.

## Versions

- **Pico 2.1.4**, set up by its Composer starter, with Twig 1.44.8, Symfony YAML
  2.8.52 and URL rewriting on. The time zone is UTC.
- **PHP 7.4.33.** Pico's `composer.json` allows any PHP from 5.3.6, and Twig
  1.44.8 any from 7.2.5, so they don't set an upper end. Symfony YAML 2.8.52
  does, and Pico takes no later line of it. For a block text (`|` or `>`) it calls
  `abs('')`, which PHP 8 refuses. Such texts are common in front matter. PHP 7.4
  gets no more fixes, which is one more reason to lock it up.
- **To go back a version**, or to try a later one, name another image, and pin it
  by its digest:

      PHP_IMAGE=php:7.3.33-cli-bullseye docker compose -f corpus/docker-compose.yml up -d --build

  7.2 is the oldest that Twig 1.44.8 takes. The harness has to be told, with
  `cargo xtask corpus --php 7.3.33`. The details then go to
  `cache.nosync/last-report.json`.
- Alola compares values as PHP 8 does. In PHP 7, `0 == 'a'` is true. No case in
  `twig/cases.json` shows that, and no difference in the themes came from it.

**PicoDeprecated** is Pico's plugin for old themes and plugins. It is on, as
Pico's starter has it. Alola does the same for old themes by itself.

- **For themes with `api_version: 3` it changes nothing** in this check. By its
  source, it only loads the parts for older themes and plugins if there are any.
  The one part that is always there reads an old `config.php` in the site's folder
  or in `config/`, and the sample site has none.
- **Themes with a lower `api_version`, or none**, work in Pico with it. For version
  2 it turns escaping off for the theme and gives it `prev_page`, `base_dir` and
  `theme_dir`. For version 1 it also takes `.html` templates and gives
  `rewrite_url` and `is_front_page`, and names in front matter in lower case. Alola
  does all of this.

To leave it out:

    PICO_DEPRECATED=0 docker compose -f corpus/docker-compose.yml up -d --build
    cargo xtask corpus --without-pico-deprecated

Then Pico refuses those themes too, and they are `not_scored`. Scores with and
without it can't be compared, so this doesn't replace `report.json`.

## Safety

The themes are other people's code, which we haven't reviewed, and PHP 7.4 has
known holes. So:

- **Fetching.** Only `https`, and only the commit that `themes.txt` names. git
  gets no settings of this machine, no hooks, no credentials, no LFS and no
  submodules. It never writes a theme's files: `xtask` reads them out of the
  commit and writes plain files only, no links and no PHP. Download, size,
  number of files and time are limited. Nothing in a theme is ever run on this
  machine.
- **The container for Pico.** Not root, no capabilities, no new privileges, and
  Docker's filter for system calls, which some set-ups of Docker leave off. Its own
  files, the themes and the site are read-only. Only a small `/tmp` can be written
  to, and nothing there can be started. Memory, processes and CPU are limited.
- **Network.** It has none, only its own loopback address, and so no port. The
  harness starts a small program in it with `docker exec` for each page, which
  hands on the request and the answer. While it runs, it listens on a free port of
  127.0.0.1.
- **What was tried.** On 22 December 2026, from inside: no connection to the
  internet or to the machine that runs Docker, no names looked up, no file written
  outside of `/tmp`, nothing started from there. An earlier form had a second
  container with a port. On Docker Desktop that one could reach the internet, even
  without masquerading, so it is gone. Don't bring it back.
- **Alola reads the themes on this machine**, as it does for its users. It fills in
  templates and runs nothing of theirs.
- **Building the image** needs the network. No theme but Pico's own takes part.
- The harness only talks to this machine and follows no redirects.

A theme's page can hold any script, and loads files from elsewhere. Don't open one
in a browser in which you are signed in to something.
