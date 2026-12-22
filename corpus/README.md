# The compatibility check

This makes the same pages with Alola and with real Pico 2.1.4, compares them,
and gives a score.

**There is no score yet.** The check has not been run against Pico. It is
written and tested with made-up answers only.

## What is compared

Each theme in `themes.txt` gets a copy of the sample site in `sites/demo/`. Pico
and Alola read the very same files. For each address in
`sites/demo/pages.txt`, the two pages and their status codes are compared.

The theme in `sites/demo/themes/demo/` is ours. It uses everything that Pico
gives to themes. It is shown in the table, but it is not part of the score.

| Result | Meaning |
|---|---|
| `pass` | Every page is the same |
| `known_diff` | Pages differ, but only as `known-differences.json` says. Not a pass |
| `diff` | At least one page differs, or Pico could not make it |
| `translate_error` | Alola can't use the theme, or can't make a page that Pico can |
| `not_scored` | Pico can't make any page with it. Not in the total |

The score is the number of `pass` out of all but `not_scored`. `report.json` has
every difference with its place and its kind:

| Kind | Meaning |
|---|---|
| `alola_error`, `pico_error` | One of them can't make the page |
| `status` | Another status code |
| `markdown` | Inside the page's own text |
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
- **The version** in `<meta name="generator">`, if it names Pico or Alola.

Everything else is a difference, also if few would see it. Whether there is a
space between two tags counts, as a style sheet can make it visible, such as
between the links of a menu. These have the kind `spacing`, so they are easy to
set apart. Two things can still be missed: runs of spaces that only a style
sheet makes visible, and what scripts do with comments.

## Known differences

`known-differences.json` lists what is meant to be different, and why. An entry
only covers a difference if both sides are exactly as it says. `report.json`
writes them in the same form, so they can be copied. `*` stands for any theme
or page. The table shows how often each was seen. The entries so far come from
reading Pico's source.

## How to run it

It needs Docker 28 or newer, and git. From Alola's folder:

    cargo xtask corpus --prepare                                # fetches the themes
    docker compose -f corpus/docker-compose.yml up -d --build   # starts Pico
    cargo xtask corpus                                          # compares
    docker compose -f corpus/docker-compose.yml down

`--prepare` comes first, as the container shows the folder that it makes.

- `cargo xtask corpus --theme NAME` takes one theme. It also replaces
  `report.json`, and says there which theme it was.
- `--record DIR` keeps Pico's answers, and `--recorded DIR` uses them again
  without the container.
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

  7.2 is the oldest that Twig 1.44.8 takes.
- Alola compares values as PHP 8 does. In PHP 7, `0 == 'a'` is true. A few
  template cases can differ for that reason alone. They use no block text, so they
  can be tried with an image of PHP 8 too.

**PicoDeprecated** is Pico's plugin for old themes and plugins. It is off, and
Alola has nothing like it. Without it, Pico refuses themes whose
`pico-theme.yml` has an `api_version` below 3 or none, as Alola does. To switch
it on:

    PICO_DEPRECATED=1 docker compose -f corpus/docker-compose.yml up -d --build

Then Pico takes such themes, and gives them variables that later versions
dropped, such as `is_front_page`. Alola still refuses them, so they turn from
`not_scored` into `translate_error`. Scores with and without it can't be
compared. `report.json` says under `pico` which one it was.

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
  requests on. It is an nginx that sees no themes and runs none of their code,
  is locked up in the same way, and can't open connections to the outside.
- **Building the image** needs the network. No theme but Pico's own takes part.
- The harness only talks to addresses of this machine and follows no redirects.

A theme's page can hold any script. Don't open `127.0.0.1:8421` in a browser in
which you are signed in to something.
