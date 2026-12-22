# Roadmap

What isn't done yet, in the order in which it should come.

## Next: Twig that is still missing

What the comparison with real Pico shows, by how many of 36 themes it stops or changes
(`corpus/README.md` has the score):

- A list where a text is wanted. Pico prints `Array`, and Alola gives an error for the page. 1 theme.

Also seen, but not in these counts:

- `embed`: 1 theme, which is not one of the 36, as Pico can't show it without a plugin.

Known before:

- Constructs that the translator refuses. Watch for them in the corpus.
- Month names by `locale`.
- A higher work limit for pages that render many others.
- A simpler way to charge for work in the Twig helpers.
- Files that are not `.twig` and whose name is only made while the page renders, as in `include name ~ '.html'`. Alola
  gives an error, unless some `include`, `extends`, `import` or `from` has the whole name.
- In a list of pages, a `|` or `>` text in front matter can end with one line end more or less than in Pico. That needs a page whose front matter starts with a comment or `---`, or a site and theme without any settings file.
- The tag `use`.

## Then: static export and releases

- Release archives need `LICENSE` and `THIRD-PARTY-LICENSES.txt`, and `share/doc/rust/COPYRIGHT-library.html` of the Rust compiler that built them.
- **A web page that turns a Pico site into plain files in the browser.** This is what the project is for first of all. Nothing is uploaded, and visitors can check that.
- **Leaving Pico behind:** a command that makes a clean copy of a site with only `content/`, `config/`, `themes/`, `assets/` and its own files, and names the plugins that are lost.
- `alola build` is there. Sitemaps and feeds join it later, with built-in replacements for popular plugins. Left for later:
  - Addresses that start with `/` in style sheets stay as they are, with a note.
  - Addresses in JSON that is encoded twice, such as JSON in a string of other JSON.
  - An `.htaccess` with `Deny from all` and then `Allow` for some files, such as pictures, should open those. Now the whole
    folder counts as closed, in `alola serve` too.
  - The error "none of the theme's files" should only come if a page links to one of them.
  - `404.html` in folders of their own, which few hosts know.
  - Old themes that print `base_dir` or `theme_dir` show the folder on the computer that made the export, with a note.

## Later: several sites in one program

These come before the README calls Alola ready for a public address.

- Linked `themes`.
- Splitting `src/site.rs` first.
- Range requests.
- `X-Forwarded-Proto`, from a trusted proxy only.
- A time limit for headers, a cap on connections, and a limit for visitors who read slowly.
- Hiding the details of errors from the public.

## To be written down for users

- Pages that start with `_` have no `current_page`.
- The macros of a file can be seen by the files it includes.

## Small things

- Settings of the wrong type give an error that doesn't name the file.
- Better wording for settings that aren't UTF-8.
- A line in the log for refused files such as `icon.pharmacy.svg` and `x.phpunit.js`.
