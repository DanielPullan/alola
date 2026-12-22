# The compatibility check

This makes the same pages with Alola and with real Pico 2.1.4, compares them,
and gives a score.

**There is no score yet.** The check has not been run against Pico. It is
written and tested with made-up answers only.

## What is compared

Each theme in `themes.txt` gets a copy of the sample site in `sites/demo/`. Pico
and Alola read the very same files. For each address in
`sites/demo/pages.txt`, the two pages and their status codes are compared.

The sample site can't know which templates a theme has. So the copy also gets one
page for each template at the top of the theme, such as
`/corpus-templates/template-post` with `Template: post`. Templates whose name
starts with `_`, hidden ones and those in folders are parts of others, and get
none. Then the harness looks for templates that no page used: it puts an error
into one after the other, and sees whether a page has it. An `include` that is
never reached is no use. If a template's own page has an empty `body` and is the
same on both sides, as with one that only has macros, that page is left out and
is no use either. These pages are older than all others with a date, so they
don't push any out of a list of the newest.

The theme in `sites/demo/themes/demo/` is ours. It uses everything that Pico
gives to themes. It is shown twice, for a site in the order of dates and for one
in the order of names (`demo-by-name`). Neither is part of the score. Public
themes are only shown in the order of dates.

No two themes may have the same name, also not in another case.

| Result | Meaning |
|---|---|
| `pass` | Every page is the same, and every template was used |
| `partly_tested` | Every page is the same, but no page used some templates. The report names them. Not a pass |
| `diff` | At least one page differs, or Pico could not make it, or it was empty |
| `translate_error` | Alola can't use the theme, or can't make a page that Pico can |
| `not_scored` | Pico can't make any page with it. Not in the total |

The score is the number of `pass` out of all but `not_scored`. Two numbers next to
it say how far off the rest is, and are never part of it: the pages that are the
same out of all pages, and the themes that differ only in the
Markdown. In `report.json` they are `pages_same`, `pages_total` and
`markdown_only` in `core`.

A page with 500 in `pages.txt` can't be made, as its front matter is broken. If
both sides fail there, it counts as the same. Their messages are not compared, but
Alola's has to be about that front matter. If it is about the theme, or if no
other page works either, it is `alola_error`. If only one side fails, that is
`alola_error` or `pico_error`. On all other pages it is always `pico_error` if
Pico fails, also if Alola does too.

`report.json` has every difference with its place and its kind:

| Kind | Meaning |
|---|---|
| `alola_error`, `pico_error` | One of them can't make the page |
| `status` | Another status code |
| `markdown` | Inside the page's own text. What could also be a part of the theme next to it is not |
| `escaping` | The same characters, escaped more or less often |
| `urls` | Only addresses |
| `missing_part` | Something that only one of them has |
| `spacing` | Only white space next to a tag |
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
and the run ends with an error. The entries so far come from reading Pico's source.

Pages that aren't there, such as `/nowhere`, still show each theme's 404 page.

## How to run it

It needs Docker 28 or newer, and git. From Alola's folder:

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
- `cargo xtask corpus --alola-only` needs no Docker and no network. It lists the
  status of each page as Alola makes it. It checks the sample site and is no
  score.

To check Alola's template tests against the real Twig:

    docker compose -f corpus/docker-compose.yml run --rm --no-deps pico php /corpus/twig/run.php

`cargo xtask twig-cases` writes `twig/cases.json` from
`tests/support/twig_cases.rs`. A test fails if the two don't match.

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
- Alola compares values as PHP 8 does. In PHP 7, `0 == 'a'` is true. A few
  template cases can differ for that reason alone. They use no block text, so they
  can be tried with an image of PHP 8 too.

**PicoDeprecated** is Pico's plugin for old themes and plugins. It is on, as
Pico's starter has it. Alola has nothing like it.

- **For themes with `api_version: 3` it changes nothing** in this check. By its
  source, it only loads the parts for older themes and plugins if there are any.
  The one part that is always there reads an old `config.php` in the site's folder
  or in `config/`, and the sample site has none.
- **Themes with a lower `api_version`, or none**, work in Pico with it. For version
  2 it turns escaping off for the theme and gives it `prev_page`, `base_dir` and
  `theme_dir`. For version 1 it also takes `.html` templates and gives
  `rewrite_url` and `is_front_page`. Alola refuses such themes. They are
  `translate_error`, so they are in the total and count as failures. The table
  lists them by name.

To leave it out:

    PICO_DEPRECATED=0 docker compose -f corpus/docker-compose.yml up -d --build
    cargo xtask corpus --without-pico-deprecated

Then Pico refuses those themes too, and they are `not_scored`. Scores with and
without it can't be compared, so this doesn't replace `report.json`.

## Safety

The themes are made by strangers. A template could try to break out of Twig, and
PHP 7.4 has known holes. So:

- **Fetching.** Only `https`, and only the commit that `themes.txt` names. git
  gets no settings of this machine, no hooks, no credentials, no LFS and no
  submodules. It never writes a theme's files: `xtask` reads them out of the
  commit and writes plain files only, no links and no PHP. Download, size,
  number of files and time are limited. Nothing in a theme is ever run on this
  machine.
- **The container for Pico.** Not root, no capabilities, no new privileges. Its
  own files, the themes and the site are read-only. Only a small `/tmp` can be
  written to, and nothing there can be started. Memory, processes and CPU are
  limited.
- **Network.** Pico is only on an internal network, with no way out and no
  address of the machine that runs Docker. Docker opens no port for such a
  container. So a second one, `gate`, listens on 127.0.0.1:8421 and hands
  requests on. It is an nginx that sees no themes and runs none of their code. It
  is locked up in the same way.
- **What the gate can reach.** Pico, and the machine that runs Docker, at that
  machine's address in the network `outside`. On a Mac that is Docker's virtual
  machine, with any port that it has open to all. It can't open a connection to
  the internet or the local network, as no answer finds its way back. But single
  packets can still leave. It can't look up names other than those of the
  containers. So a theme would have to break out of PHP and then take over nginx
  to get that far. None of this has been tried yet.
- **Building the image** needs the network. No theme but Pico's own takes part.
- The harness only talks to addresses of this machine and follows no redirects.

A theme's page can hold any script. Don't open `127.0.0.1:8421` in a browser in
which you are signed in to something.
