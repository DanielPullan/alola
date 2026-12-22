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
