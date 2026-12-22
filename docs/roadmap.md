# Put off until later

What the first stage left out, by the stage that should take it up. `CLAUDE.md` has the stages.

## Stage 2: DrPepper

- Themes made for older versions of Pico, with an `api_version` below 3 or no `pico-theme.yml`. Pico runs them with its plugin PicoDeprecated; Alola refuses them.
- The Markdown gaps in `corpus/markdown/result.txt`, and the details of `single_line`. Each one closed takes its warning out of `src/content/markdown_gaps.rs`.
- Macros and variables share their names, so one can hide the other.
- Macros that are used before their definition.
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
