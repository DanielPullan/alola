# Older Themes, Pico's Markdown and Missing Twig (Plan 2 of 5) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Alola serves sites with themes for older versions of Pico, gives the same Markdown as Pico, and knows the Twig that the first comparison found missing.

**Architecture:** The theme's version becomes a value that `Site` carries, and what PicoDeprecated does for old themes follows from it. comrak goes; a port of Parsedown 1.8.0-beta-7 and Parsedown Extra 0.8.0-beta-1 takes its place behind the same two functions. The Twig work stays in the translator and `twig_api`.

**Tech Stack:** as in plan 1, less comrak. The corpus harness (`cargo xtask corpus`) and its locked-down Pico container are the judge.

**Spec:** `docs/superpowers/specs/2026-12-15-engine-design.md`, sections 5, 6 and 8. `docs/roadmap.md`, "Stage 2: DrPepper", has what the comparison showed.

## Global Constraints

- All of plan 1's Global Constraints hold. The first rule above all: a page is what Pico would give, or it fails or warns with file and line; never silently wrong HTML.
- Pico's own code decides: Pico 2.1.4, PicoDeprecated 2.1.4, Twig 1.44.8, Parsedown 1.8.0-beta-7, Parsedown Extra 0.8.0-beta-1, on PHP 7.4.33. All are in the container under `/pico`.
- Themes, PHP and strangers' files run only in the container of `corpus/docker-compose.yml`: no network, read-only, no capabilities. Its lock-up is never loosened.
- No theme file is committed. No private site, or anything from one, is named or copied in the repository.
- Expected values in new tests come from the container, not from memory. The report says how each was made.
- New crates only if mainstream and maintained, with the reason in the report.
- No input makes a page take more than its present limits of work, time and memory. A page may not cost more than linear time in its length, but for a small factor.
- Commits are plain English summary lines without attribution lines.

## Review Focus

1. **Front matter with two spellings of one name** (`Thumbnail:` and `thumbnail:`) in an old theme → the value Pico picks. Test in Task 1.
2. **An old theme on a site that sets `autoescape: html` itself** → escaped, as the site's own setting wins in PicoDeprecated. Test in Task 1.
3. **A theme with stray `.html` files that aren't templates** (a demo page, a licence) → no error and no warning, as nothing uses them. Test in Task 2.
4. **Windows line ends, tabs and a missing last line end in Markdown** → as Pico. Test in Task 3.
5. **Uneven or unclosed marks** (three backticks closed by two, a lone `**`, `[text](` at the end) → as Pico, and in linear time. Test in Task 3.

---

### Task 1: Themes for older versions of Pico

**Files:**
- Modify: `src/site.rs` (`check_version`, `ThemeSource`, `ThemeSettings`, `Site::variables`), `src/content/front_matter.rs`, `src/content/page.rs`, `README.md`
- Create: `src/theme/version.rs`
- Test: `tests/old_themes.rs`

**Interfaces:**
- Produces: `pub struct ThemeVersion(i64)` with `fn read(own: Option<&Json>) -> ThemeVersion` (missing file, missing or unreadable value → 0, as Pico.php:1098-1107) and `fn is_old(self) -> bool` (below 3). `MetaOptions` gains `pub lower_names: bool`.

What PicoDeprecated does, from `/pico/plugins/PicoDeprecated/plugins/PicoThemeApi{0,1,2}CompatPlugin.php`. Read the files; and check in `PicoDeprecated.php` which plugin loads for which version, and whether another compat plugin changes a site without plugins:

- escaping is off for the theme's templates, unless the site's own `twig_config.autoescape` is set and is the value in force
- `prev_page` (the same page as `previous_page`), `base_dir` (no `/` at the end), `theme_dir`
- below version 2: `rewrite_url`, `is_front_page`; and a page's template that isn't there as `NAME.twig` is tried as `NAME.html`, where NAME is the file name without its folder
- below version 2: `lowerFileMeta`. It runs before the page's text is read, so `%meta.name%` sees the result too

`base_dir` and `theme_dir` are paths on the server. Pico puts them in the page if the theme asks. Alola gives them as well, and warns once at start if a template uses one of them.

- [ ] **Step 1:** Write failing tests in `tests/old_themes.rs`, each with a small theme and site in a temporary folder: `a_theme_without_a_file_is_version_0_and_works`, `versions_1_and_2_differ_as_in_pico` (meta names and `.html` only below 2), `old_themes_do_not_escape`, `the_sites_own_autoescape_wins`, `names_are_lower_case_as_well` (`Thumbnail: a.jpg` → `page.meta.thumbnail` and `meta.Thumbnail`; both spellings present → Pico's pick; a registered header such as `TITLE:` → `title` if that is empty), `old_variables_are_there`, `placeholders_see_the_lower_names`, `version_3_is_unchanged`.
- [ ] **Step 2:** Run `cargo test --release --test old_themes`. Expected: they fail with "can't be used".
- [ ] **Step 3:** Implement. A version Alola can't read is 0 and gets a warning that says so. A theme newer than 3 works as now.
- [ ] **Step 4:** Run `cargo test --release --workspace`. Expected: all pass. Change old tests only where they pinned the refusal.
- [ ] **Step 5:** README: old themes work, and what differs. Commit.

### Task 2: Templates that aren't `.twig`

**Files:**
- Modify: `src/theme/env.rs` (`Files::scan`, `load_lenient`, `twig_include`), `src/theme/translate/mod.rs` if the names it lists lack a kind of use, `src/left_out.rs`, `src/watch.rs` if it filters by ending
- Test: `tests/old_themes.rs`, `tests/translate_render.rs`

**Interfaces:**
- Consumes: `ThemeVersion::is_old`.
- Produces: the loading rule below.

The rule: every `.twig` file is a template, as now. Any other file of the theme is one too if a template names it in `include`, `extends`, `import`, `from`, `use`, `source()` or `include()`, taken on from there; or, below version 2, if a page's template needs it as `NAME.html`. `source()` gives the file's text without reading it as Twig. Files that aren't used are never read for errors. A name made while the page renders, that is there but wasn't loaded, gives an error naming the file, not "no such template". All the rules for links, hidden files, size and names hold for these files.

- [ ] **Step 1:** Write failing tests: `an_html_include_works`, `an_html_include_of_an_html_include_works`, `a_page_template_may_be_html_below_version_2` (and not from version 2), `unused_html_files_are_left_alone` (broken Twig in one: no error, no warning), `a_name_made_while_rendering_says_what_is_wrong`, `a_linked_html_file_outside_the_theme_is_refused`, `changing_an_html_include_reloads`.
- [ ] **Step 2:** Run them. Expected: they fail with "no template".
- [ ] **Step 3:** Implement: load the `.twig` files, then add named files until nothing new is named.
- [ ] **Step 4:** Run the whole suite. Expected: all pass.
- [ ] **Step 5:** Run `cargo xtask corpus` with the Pico container. Expected: the 20 themes refused for their version now give pages; every remaining difference is listed by cause in the report. Fix those that this task or Task 1 caused. Commit `corpus/report.json`, the README's score and the roadmap with it.

### Task 3: Parsedown in Rust

**Files:**
- Create: `src/content/parsedown/mod.rs` (options, entry, elements to HTML), `lines.rs`, `blocks.rs`, `inlines.rs`; `corpus/markdown/LICENSE-parsedown.txt`
- Create: `xtask/src/markdown_fuzz.rs`; modify `corpus/markdown/run.php`, `xtask/src/main.rs`
- Test: `tests/parsedown.rs`, `corpus/markdown/plain.json`

**Interfaces:**
- Produces: `pub(super) fn to_html(md: &str, options: &MarkdownOptions) -> Result<String, String>` for `extra: false`, and for `single_line` (Parsedown's `line`). Nothing uses it yet.
- Produces: `cargo xtask markdown-fuzz --seed N --cases N [--extra]`, which makes random Markdown out of awkward pieces, asks the container for Pico's HTML, compares byte for byte and prints the smallest case it can cut a difference down to.

A port, function by function, with the PHP function's name in a comment where the Rust name differs. MIT: the licence goes in as given, and the module's head says where the code is from. Regular expressions that need backtracking or recursion are written by hand. Work on bytes where PHP does (`strlen`, `substr`), on characters where it uses `mb_` functions.

PHP repeats some searches for each mark in a line. The HTML must be the same, but the time may not: remember failed searches, so that a line of n marks costs about n. Nesting deeper than 100 levels is an error naming the line, not a crash.

- [ ] **Step 1:** Make `corpus/markdown/plain.json` in the container: the 104 cases with `extra: false` and with each of `breaks`, `escape` and `auto_urls` turned, and new ones for the Review Focus lines 4 and 5 — among them `` ```hostname.txt`` exists ``. A failing test `every_plain_answer_is_the_same` in `tests/parsedown.rs` compares byte for byte.
- [ ] **Step 2:** Implement blocks and inlines until it passes.
- [ ] **Step 3:** Test `awkward_texts_take_linear_time`: for each of `` ` ``, `*`, `_`, `[`, `![`, `<`, `&`, `~~`, `>`, `- `, `|a`, `http://`, `\`, a text of 200 KB of it takes at most 6 times as long as 50 KB of it, and at most 2 seconds.
- [ ] **Step 4:** Test `deep_nesting_is_an_error`: 5,000 nested quotes and lists.
- [ ] **Step 5:** Write the fuzz tool. Run 20,000 cases over at least four seeds. Expected: no difference. Each difference found on the way becomes a case in `plain.json`.
- [ ] **Step 6:** Run the whole suite. Commit.

### Task 4: Parsedown Extra, and the change over

**Files:**
- Create: `src/content/parsedown/extra.rs`
- Modify: `src/content/markdown.rs`, `src/theme/pico_api.rs` (`markdown_work`), `Cargo.toml`, `README.md`, `corpus/markdown/README.md`
- Delete: `src/content/markdown_gaps.rs`, `tests/markdown_gaps.rs` and `corpus/markdown/result.txt`, as far as no gap is left
- Test: `tests/parsedown.rs`, `tests/markdown.rs`

**Interfaces:**
- Consumes: Task 3's `to_html` and the fuzz tool.
- Produces: `render_markdown` and `render_markdown_with` as they are, now on the port. comrak is gone from `Cargo.lock`.

Footnotes, definition lists, abbreviations, `{#id .class}` on headings, links and fences, and Markdown inside HTML. The last goes through PHP's `DOMDocument` (`ParsedownExtra.php`, `processTag`), which mends HTML in its own way. Match it for well-formed HTML. For HTML that `DOMDocument` would mend, give a warning with file and line that the page may differ. Pico makes one Parsedown object for the site: check whether footnotes and abbreviations carry over between texts on one page, and do as it does.

- [ ] **Step 1:** Failing test: all 104 answers of `pico.json` byte for byte, by `render_markdown_with`, where the old test counted 69.
- [ ] **Step 2:** Implement `extra.rs` and change over.
- [ ] **Step 3:** Run Task 3's time, depth and fuzz checks with `extra` on: 20,000 cases over four seeds. Expected: no difference without a warning.
- [ ] **Step 4:** Take out the gap warnings that no longer apply, and comrak. Bring `markdown_work` in line with what the port really costs, measured on the awkward texts.
- [ ] **Step 5:** Run the whole suite, then `cargo xtask corpus`. Expected: the seven Markdown pages are the same for every theme that works. Commit with the new score.

### Task 5: Twig that the translator refuses

**Files:**
- Modify: `src/theme/translate/expr.rs`, `src/theme/translate/emit/{loops,macros,names,tags,values}.rs`, `src/theme/twig_api/arrays.rs`
- Test: `tests/support/twig_cases.rs`, `tests/translate.rs`, `corpus/twig/twig.json`

**Interfaces:**
- Produces: arrow functions as an argument of `filter`, `map` and `reduce`.

- [ ] **Step 1:** Add failing cases to `twig_cases.rs`, with answers from real Twig through `corpus/twig/run.php`:
  - `filter(p => not p.hidden)`, `map((v, k) => k ~ v)`, `reduce((c, v) => c + v, 0)`; keys kept; names from outside seen inside; Pico's own `map` filter with a text still works
  - `{% for a in list if not end %}…{% set end = true %}` and other conditions that read what the loop sets
  - a macro used above its definition, by `_self.name()` and by `import _self as m`; macros that call each other
  - a macro and a variable of the same name
  - `_context[name]`, `_context|keys`
- [ ] **Step 2:** Implement. An arrow function anywhere else stays an error with file and line.
- [ ] **Step 3:** Run the whole suite and the Twig check in the container. Expected: every case the same. Commit.

### Task 6: Missing helpers, dates and escapes

**Files:**
- Modify: `src/theme/twig_api/{dates,numbers,text,mod}.rs`, `src/content/front_matter.rs`, `src/php.rs`, `xtask/src/compare.rs`, `corpus/README.md`
- Test: `tests/support/twig_cases.rs`, `tests/front_matter.rs`, `xtask/tests/compare.rs`

- [ ] **Step 1:** Failing cases, answers from the container: `date()` with no argument, a text, a number, a time zone, and compared with `<`; `random` of nothing, a number, a text, a list and an empty list; `e('html_attr')`, `e('js')`, `e('css')`, `e('url')` over all of ASCII and some of the rest.
- [ ] **Step 2:** Implement. `random` needs no particular numbers, only Twig's kinds and ranges.
- [ ] **Step 3:** The harness: a page whose theme uses `random` is asked for from Pico eight times. If those differ, the page counts as `random`, neither same nor different, and the report counts such pages apart.
- [ ] **Step 4:** Front matter dates: ask PHP's `strtotime` in the container about 300 ways to write a date that people use, among them `7 July, 2016`, `30th July 2025`, `July 7, 2016`, `7/7/2016`, `7.7.2016`. Where PHP gives a fixed time, give the same. Where PHP's answer hangs on today's date, warn with file and line that Pico reads it as another day, and give what Pico gives.
- [ ] **Step 5:** Run the whole suite. Commit.

### Task 7: The score, and what is left

**Files:**
- Modify: `corpus/report.json`, `corpus/README.md`, `README.md`, `docs/roadmap.md`, `CLAUDE.md`; whatever the last differences need

- [ ] **Step 1:** Run `cargo xtask corpus` twice. Expected: the same `report.json`.
- [ ] **Step 2:** For every difference left, find the cause and either fix it, or write it into the roadmap with its themes and pages. A silently wrong page must be fixed or must warn.
- [ ] **Step 3:** Run the private site checks named in the dispatch, and report in counts only. Nothing of them is committed.
- [ ] **Step 4:** README: what works, what doesn't, and a score that says no more than was shown. Full suite, fmt and clippy, on macOS and in the `rust:1.89` container. Commit.
