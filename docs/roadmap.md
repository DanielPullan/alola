# Roadmap

What isn't done yet, in the order in which it should come.

## Next: Twig that is still missing

What the comparison with real Pico shows, by how many of 67 themes it stops or changes
(`corpus/README.md` has the score):

- Nothing at the moment. Themes that Pico itself can't show without a plugin aren't counted.

Also seen, but not in these counts:

- `embed`: 1 theme, which is not one of the 67, as Pico can't show it without a plugin.

Known before:

- Constructs that the translator refuses. Watch for them in the corpus.
- Month names by `locale`.
- A higher work limit for pages that render many others.
- A simpler way to charge for work in the Twig helpers.
- Files that are not `.twig` and whose name is only made while the page renders, as in `include name ~ '.html'`. Alola
  gives an error, unless some `include`, `extends`, `import` or `from` has the whole name.
- In a list of pages, a `|` or `>` text in front matter can end with one line end more or less than in Pico, where it
  depends on the page that is shown. That needs a page whose front matter starts with a comment or `---`, or a site and
  theme without any settings file. Alola warns, with these limits:
  - It names one such text of a page, and five pages. The other pages are only counted.
  - It warns if the text can change. Whether it does can depend on the order in which the server's disk lists the files, as
    Pico doesn't sort them.
  - A page that Alola can't read at all, as it is too large or not UTF-8, has no part in it.
- With an old theme, a plugin for an older Pico and `autoescape: js`, Pico escapes for JavaScript. Alola doesn't escape, and
  warns.
- `parent()` or `block('x')` in or after a loop, where the block reads `loop`: Twig can give it the loop around. Alola warns.
- The tag `use`.

## Then: static export and releases

Turning a Pico site into plain files is what the project is for first of all.

What is there:

- `alola build`, on the command line.
- The web page in `web/`, online at <https://alola.3264.uk>. It runs the same program in the visitor's browser. Nothing is uploaded, and visitors can check
  that. The tests for this run in Chrome and Firefox.
- **Sitemaps and feeds:** Alola does the work of PicoRobots, PicoXMLSitemap and RssMaker, or does so without them if a setting asks for it.
- **Other plugins:** Alola also does the work of Pagination, PicoTags, PicoSearch, PicoExcerpt, PicoParsePagesContent, PicoFilePrefixes,
  TableOfContents, PicoPagesImages, PicoPagesList, pico_categories_page and at_navigation.
- **More than Pico:** redirects, scheduled posts, smaller pictures, related posts and reading time, each only if a setting asks for it.
- **Releases:** ready-made programs for Windows, macOS and Linux, on x86_64 and ARM, and the web page.
- **GitHub Pages:** [a file](github-pages.yml) for the repository of a site, which puts it online after each change.
- **The app:** [`alola-desk`](guide.md#writing-with-the-app), to write and publish on your own computer. It has the preview, themes and their options,
  pictures, drafts, a bin, and three ways to publish.
- **Leaving Pico behind:** `alola convert` makes a clean copy of a site without Pico and PHP, and names the plugins that are lost.

What is planned:

- A test of the page in Safari.
- The files that Alola makes itself: the theme's own `robots.twig` and `sitemap.twig`, which PicoRobots takes, and a feed whose
  type web hosts know. As `feed/index.html`, they send it as HTML.
- Small gaps in the export:
  - Addresses that start with `/` in style sheets stay as they are, with a note.
  - Addresses in JSON that is encoded twice, such as JSON in a string of other JSON.
  - `404.html` in folders of their own, which few hosts know.

## Then: the app

- Photos in HEIC on Windows. They work on Macs, and on Linux with a converter.
- Its tests in the browser, in CI and in Firefox and Safari. Now they run by hand, in Chrome.
- Signed programs, so that a Mac and Windows start them without a warning.

It stays small. Not planned: sign-in and several users, use over the network, comments and forms, a database, FTP without encryption, and changing the
code of themes.

## Later: `alola serve`

- Linked `themes`.
- Range requests.
- An `.htaccess` with `Deny from all` and then `Allow` for some files, such as pictures, should open those. Now the whole
  folder counts as closed.
- The address of a folder in `assets/` or in the theme. If it has an `index.html`, a web server sends that. If not, it
  refuses with 403. `alola serve` says 404 to both.
- `X-Forwarded-Proto`, from a trusted proxy only.
- A time limit for headers, a cap on connections, and a limit for visitors who read slowly.

## To be written down for users

- Pages that start with `_` have no `current_page`.
- The macros of a file can be seen by the files it includes.
- Values are compared as in PHP 8. In PHP 7, `0 == 'a'` is true.

## Small things

- Settings of the wrong type give an error that doesn't name the file.
- Better wording for settings that aren't UTF-8.
- A line in the log for refused files such as `icon.pharmacy.svg` and `x.phpunit.js`.
