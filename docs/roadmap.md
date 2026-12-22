# Put off until later

What the first stage left out, by the stage that should take it up. `CLAUDE.md` has the stages.

## Stage 2: DrPepper

What the first comparison with real Pico showed, by how many of 36 themes it stops or changes
(`corpus/README.md` has the score):

- Themes without `api_version: 3`: 20 themes. Pico's plugin for old themes turns escaping off for them, gives them
  front matter names in lower case, `prev_page`, `base_dir`, `theme_dir`, `rewrite_url` and `is_front_page`, and takes
  `.html` templates. To accept them without that would give wrong pages without a word.
- The seven Markdown test pages: 11 themes, so all that work and show them.
- `random()`: 2 themes. Pico's own page differs each time then, so the check needs an answer for that too.
- Arrow functions, such as `filter(p => not p.hidden)`: 2 themes, and 2 more in templates that weren't reached.
- A loop whose condition reads what the loop sets: 2 themes, in feeds.
- One theme each: `date()`, a macro before its definition.
- A list where a text is wanted. Pico prints `Array`, and Alola gives an error for the page. 1 theme.

Also seen, but not in these counts:

- `e('html_attr')` and `_context`: 1 theme each. Both are among the 20 that are refused, so these only showed in a
  trial that let them through.
- `embed`: 1 theme, which is not one of the 36, as Pico can't show it without a plugin.

Known before:

- The Markdown gaps in `corpus/markdown/result.txt`, and the details of `single_line`. Each one closed takes its warning out of `src/content/markdown_gaps.rs`.
- Macros and variables share their names, so one can hide the other.
- Constructs that the translator refuses. Watch for them in the corpus.
- YAML tags that drop text without a word.
- YAML that Symfony refuses but Alola accepts.
- The empty `|` block in YAML.
- The sign of `Etc/GMT+5`.
- Month names by `locale`.
- A higher work limit for pages that render many others.
- A simpler way to charge for work in the Twig helpers.
- Includes of files that are not `.twig`, such as `header.html`. Pico allows them; Alola refuses them.

## Stage 3: Ribena

- `alola build`, which writes a Pico site as plain HTML, CSS and JS: section 10 of the design has the details. Sitemaps and feeds join it in stage 4, with the plugin replacements.

## Stage 5: Vimto

These come before any document suggests a public address.

- Linked `themes`.
- Splitting `site.rs`, when multi-site starts.
- Range requests.
- `X-Forwarded-Proto`, from a trusted proxy only.
- A time limit for headers, a cap on connections, and a limit for visitors who read slowly.
- Hiding the details of errors from the public.

## User documentation

- Pages that start with `_` have no `current_page`.
- The macros of a file can be seen by the files it includes.

## When next in the file

- Settings of the wrong type give an error that doesn't name the file.
- Better wording for settings that aren't UTF-8.
- A line in the log for refused files such as `icon.pharmacy.svg` and `x.phpunit.js`.
