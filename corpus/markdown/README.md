# Markdown compared with Pico's

`src/content/parsedown` is Parsedown 1.8.0-beta-7 and Parsedown Extra 0.8.0-beta-1,
which Pico 2.1.4 uses, in Rust. Both are under the MIT licence in
`licences/parsedown.txt`. The HTML has to be the same byte for byte.

Real Pico in its container made all the answers here, on 22 December 2026. Tests
in `tests/parsedown.rs` compare Alola with every one of them:

- `cases.json` has 104 short texts with their settings, and `pico.json` what Pico
  made of them.
- `plain.json` has these and more awkward ones, each with what Parsedown alone,
  without Extra, makes of it: with the usual settings, with each of three settings
  turned round, and as a single line.
- `extra.json` has texts for what Parsedown Extra adds, with the same settings. Some
  are more than one text, with the character U+001E between them. One parser reads
  them after each other, as in a request: first the page, then what a theme gives to
  the filters `markdown` and `content`.

To add a text, give it a name and its `md`, and make the file anew, with Pico's
container running as `corpus/README.md` says:

    docker compose -f corpus/docker-compose.yml exec -T pico \
        php /corpus/markdown/run.php extra < corpus/markdown/extra.json > extra-new.json

`cargo xtask markdown-fuzz --seed 1 --cases 20000` makes random texts, asks the
container for Pico's HTML and compares. With `--extra` it does so for Parsedown
Extra. It cuts the first difference down to a small text, which then belongs in one
of the files. Texts for which Alola gives a warning may differ. With `--strict` they
may not, which helps to find out how far that goes.

## What goes from one text to the next

Pico has one parser for a request. It reads the page's text first, and then the
template's texts in their order:

- Footnotes are numbered on over all texts.
- Links, abbreviations and footnotes that a text defines are forgotten when the next
  one starts, but `markdown(singleLine=true)` still sees those of the text before it.

Alola does the same, and starts anew for each request.

## Where Alola differs

**HTML that isn't in order**, such as `<div>` without its end. Pico has each HTML
element of a page mended by PHP's `DOMDocument`. For HTML in order Alola prints the
same. For any other it mends much as PHP does, and gives a warning with the file and
line that the page may differ. That also goes for `<html>`, `<head>`, `<body>` and
frames in a text, for which Pico often has no page at all.

**Where PHP gives up.** Its patterns may take a million steps and 192 KiB, and Pico
shows the marks as text beyond that:

- Alola does the same for emphasis and comments that are too long, and for more than
  4914 attributes in a `{.class}`.
- It does so too for bold and italic text with dozens of `\*` after it, which PHP
  tries in every combination. Right at the limit there is a warning.
- It still reads brackets that are more than 3072 deep in each other, a single tag
  or piece of code of hundreds of thousands of characters, and HTML with more than
  24,569 attributes in one tag.

**Alola's own limits.** Each gives an error with the file and line:

- Quotes, lists and other blocks more than 100 deep in each other.
- More than 8 MiB from definitions of links and abbreviations.
- More than 32 MiB of text that is read again. Each `*` around others reads what is
  inside once more. A row of 16,000 marks in a line is fine, one of 32,000 `_` isn't.

The cases whose name starts with `SAMPLE` are Pico's own sample pages, under
Pico's MIT licence, which is in `LICENSE-pico.md`.
