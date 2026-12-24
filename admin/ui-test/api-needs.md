# What the page needs from the API

`admin/ui` was written against this. The fake server (`server.mjs`) does the same, so it can be read as an example.
Marked with **new**: not in the design, or more than it says. All bodies are JSON unless said otherwise.

## All calls

- The page is opened at `http://127.0.0.1:P/#SECRET`. It takes the secret out of the address and sends it as `X-Alola-Admin`.
- An error has a status of 400 or more and `{error, hint, code?, fingerprint?}`, in plain words. Only a wrong secret, Host or
  Origin gives 403: the page then says that this window belongs to an older start of the app.
- 409 from a page or the settings means changed elsewhere, 404 from a page means gone.
- Files of the page: `/`, `/app.css` and `/*.js`, with the Content-Security-Policy of the design. `data:` and `blob:` are
  needed in `img-src`, as pictures are fetched with the secret and shown as blobs.
- Times are seconds since 1970 as a number. Dates of pages are given as they stand in the file.

## App and sites

- `GET start` gives `{version, home, new_in, mode, recent: [{folder, title}], open: {folder, title, address, theme} | null,
  update}`. `update` is `{looks, newest | null, notes | null, failed: {error, hint} | null}`: whether the program looks once a day, a
  newer version, the address of its notes, and why the last update didn't start.
  **new:** `new_in` is the folder that a new blog goes into, `home` the start of the list of folders.
- `PUT app {mode}` **new:** `""`, `light` or `dark`. It has to outlast a restart, as each start has another port.
- `PUT app {looks}` switches the daily look on or off.
- `POST update/look` asks GitHub now, and gives `update` as above. `POST update` gets the newest version and checks it, and gives
  `{version}`, null if there is no newer one. `POST update/go` puts it in its place and gives `{}`. Then nobody answers for a moment, and after
  that the new version does, at the same address with the same secret. If it doesn't start, the old one answers again and says so in
  `failed`. While a site is being published, it is refused with 409 and the code `publishing`. None of them takes a version or an address.
- While the program is about to end or has only just begun, each call gives 503.
- `GET folders?in=` gives `{folder, parent | null, folders: [{name, folder, site: bool}], site: {title, posts, pages, theme,
  theme_title, warnings: []} | null}`. **new:** `parent`, and `site` with what is in it, shown before opening.
- `POST open {folder}` and `POST new {folder, title}` give `{site}`, as `open` above. `folder` is the whole path of the new one.
- `POST quit {stop?}` gives `{}`, and the program ends. While a site is being published it is refused with 409 and the code `publishing`.
  With `stop: true` that is stopped first, or refused with `too_late`.
- `POST reveal {what: "site" | "out" | "page", file?}` **new:** shows it in Finder, Explorer or the like.

## Pages

- `GET pages` gives `{pages, site_waits, gone, published_on, in_bin}`.
  - A page: `{file, title, date, tags: [], description, state, modified, online, waits, address, safety, missed, has_before}`.
  - `state`: `draft`, `scheduled`, `archived`, `not_online`, `online` or `changed`.
  - **new:** `online`: it was in the last publishing. `waits`: publishing would change something about it, also a draft that is
    still online. `safety`: the time of a safety copy, or null. `missed`: its date is over but it isn't online.
    `has_before`: the published text is kept, for "Show what". `fills_itself`: its template makes the whole page,
    such as a feed.
  - **new:** `site_waits`: any of `theme`, `options`, `menu`, `settings`, `pictures`. `gone`: `[{file, title}]`, online but no
    longer here. `published_on`: a time or null. `in_bin`: a number.
- `GET find?words=` gives `{found: [{file, excerpt}]}`, the excerpt as plain text.
- `GET page?file=` gives `{file, text, seen, fields: {title, date, tags, description, image}, headers: {Name: value}, other, state,
  address, modified, safety: {text, seen, at} | null}`. **new:** `headers` has all lines as in the file, `other` the lines that
  aren't in `fields`, as text.
- `POST page/fields {text, set: {Name: value | null}, other?}` gives `{text, fields, headers, other}`. `text` may be the head
  alone, and the page sends just that. Names are found whatever their case, and null takes the line out. `other` replaces the
  other lines; one that can't be read gives 400.
- `PUT page {file, text, seen}` gives `{seen}`, or 409 with `{text, seen, modified}`. It also drops the safety copy.
- `POST page/new {folder, title, template: "post" | "page"}` gives `{file, seen}`, a draft with a free name. The title may be empty.
- `POST page/state {file, seen, to: "ready" | "draft" | "archived", date?}` gives `{file, seen}`.
- `POST page/rename {file, seen, name}` gives `{file, seen}`. **new:** for a page that is online, the page adds the old address
  to `Aliases` before, and switches `Redirects` on.
- `POST page/bin {file, seen}` gives `{id}`. `GET bin` gives `{folder, files: [{id, title, file, when, online}]}`.
  `POST bin/back {id}` gives `{file}`.
- `POST bin/keep {file, text}` gives `{id}`. **new and important:** it puts a text into the bin that is in no file, such as the
  version that wasn't chosen after a 409. Without it, that text would be lost.
- `PUT safety {file, text, seen}`, `DELETE safety?file=`.
- `GET publish/before?file=` gives `{text}`. **new:** the text as it was published last.

## Preview

- `PUT preview {file, text?, theme?}` gives `{url, warnings: []}`. **new:** without `text` it is the saved page. A theme that
  isn't here yet is fetched, and an error of that comes back here.
- **new, wished:** a small script in each previewed page that sends `{alola: "at", y}` on scrolling and `"escape"` in the same form
  on Escape by `postMessage`, and takes `{alola: "go", y, line}`. The exact messages are in `preview.js`, which checks where they
  come from. Without it all works, but each new preview starts at the top.

## Themes and settings

- `GET themes` gives `{themes: [{name, title, line, picture, pico, here, own_dates}]}`. `picture` is an address below `/api/` or
  null. **new:** `pico`: made for Pico. `here`: no need to fetch it. `own_dates`: it writes dates in its own way.
- `POST theme {name}`, `POST theme/add {folder}` giving `{name}`, `GET theme/offers?name=` as in `offers.rs`.
- `GET theme/headers` gives `{Name: [theme, ...]}`. **new:** which themes know a line, for "Kept for other themes".
- `GET settings` gives `{title, base_url, date_format, theme, menu: [{page, name} | {url, name}], theme_config, config,
  header: {file: {...}}, plugins, seen}`. **new:** `config` has the settings beside `theme_config` that the theme offers.
  `header` has the lines of the files that offers with `store: "header"` name.
  `date_format` is null if nothing is set, and `date_example` is what 24 December 2026, 09:00 looks like now.
  `security` is `{strict, scripts, styles, fonts, frames}`.
- `POST security {set}` gives `{pages, blocked: [{file, line, kind, what, hint, allow, pages}]}`, and writes nothing.
- `PUT settings {set, seen}` gives the same form as `GET`, and 409 if it was changed elsewhere. In `theme_config`, `config` and
  `header` each name is one of the offers, with dots for deeper ones, and null takes it out. All that isn't named stays as it is.
- A plugin: `{name, on, because, needs}`. **new:** `known: false` for one that Alola doesn't run, `fixed` with the reason if it
  can't be switched, `folder: true` if a folder in `plugins/` is why it is on.
- **wished for offers:** a `unit` such as metres, and what the theme does now if it is left alone. The prototype showed both.

## Pictures and check

- `GET pictures` gives `{pictures: [{name, width, height, bytes, place, details, too_large}]}`, newest first.
  `GET pictures/file?name=` gives the picture itself.
- `POST pictures?name=&keep_size=1&instead=` with the file as body gives `{name, before: {width, height, bytes}, after: {...}}`.
  **new:** `instead` puts it in the place of one that is there.
- `POST pictures/clean {files}` gives `{cleaned: [], failed: [{name, error, hint}]}`.
- `GET check` gives `{problems: [{file, line, kind, name?, grave, text, hint?}]}`. `line` counts from 0 in the text below the
  head. `kind` is `picture` (with `name`), `description` or another. The `grave` ones stand under "to put right first".

## Publishing

As in `admin/src/publish`. Beyond that:

- `GET publish` gives the way, or `{way: null}`, with `address`. **new:** `public_key`, the line of the `.pub` file that ssh would
  use, or null. With it the page shows how to give the key to the web host.
- `PUT publish` gives the way as it was kept. Its `address` is the site's `base_url`, and can't be set here.
- `POST publish/test`, `publish/plan`, `publish/accept` and `publish/pages-file` give an answer, or an error with `code`.
- `POST publish/plan` makes the site too. The page may stop waiting and close the connection. A new call must not find the old
  one in its way.
- `POST publish/go {id, hand}` answers at once. `GET publish/progress` gives `{state, step, done, of, file, address, trouble,
  result}`. **new:** `state` is `idle`, `running`, `done`, `failed` or `stopped`. `trouble` is the error with its `code`, and
  `result` is `Done`.
- `POST publish/stop` **new:** stops a run between two files. `Publisher::go` can't do this yet. It should be refused once
  swapping has begun, as the page then says that readers see the site as it was.
  `by_hand` entries with `adopted: true` were there before the app: "keep" is asked once only.
- **wished:** the text of a file changed by hand on the server. The prototype showed both versions side by side. Now only the
  names are shown.

## Who is there

- `GET /proof?n=` gives, as text, the HMAC-SHA-256 with the secret as its key of `127.0.0.1:P`, a new line and `n`. The page asks for
  it before a call if the last proof is older than half a second, so that no text and no secret go to another program on that port.
- `POST /code` with the header `X-Alola-Code` gives the secret, once and for a minute. The program opens the browser at `/#once-CODE`.
- `X-Alola-Window` is a random name for each window. A safety copy of another window goes into the bin before it is written over.
- `GET bin`: an entry with `unsaved: true` is a safety copy whose file has gone. `POST bin/back` makes the file again.
