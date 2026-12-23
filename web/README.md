# The web page

A page that turns a Pico site into plain files, in the visitor's own browser. They drop a folder or a zip on it, look
through the pages, and save a zip that any web host can serve. Alola itself runs in the page, as WebAssembly. Nothing is
sent anywhere.

## Build it

You need Rust, with `rustup target add wasm32-wasip1`, and Node 22 or later. In the top folder of the repository:

    web/build-engine.sh
    node web/build.mjs --source https://the-address-of-the-source/

The first makes `web/dist/alola.wasm`. The second puts it into the page, with the script, the style and the licences, and
prints the size and the SHA-256. It makes these files in `web/dist`:

- `index.html`: the whole page. It needs no other file.
- `_headers`: headers for Cloudflare Pages and Netlify.
- `nginx.conf`: the same for nginx.

The same sources give the same bytes. That holds for `build.mjs` on any computer; the `.wasm` needs the same version of
Rust. The build uses no npm packages: the two libraries are in `vendor/`, with their licences and SHA-256.

`--source` is for when the source is public. The page then links to it, calls itself open source and says how to compare
the SHA-256. Without it none of that is in the page, as nobody could do it. Compare only pages built with the same one.

## The sea as a background

    node web/extras/build-sea.mjs

makes `web/dist/sea.html`: the chart and its boats without the page, to fill a screen. It is one file and loads nothing.
Open it in a browser. It is night, and each visit has a new island.

| | |
|---|---|
| `sea.html#seed=7` | One certain island |
| `sea.html#day` | By day. Both together: `#day&seed=7` |
| F, or a double click | Full screen, and back |
| Space | The boats rest, or go on |

The boats keep still for those who ask their system for less motion.

## Before the zip goes online

Everything in the zip will be public. The page says so beside the download, with a list of all files in it that are no page
and no part of the theme, as they come from the site's own folder. Alola leaves out what looks private, but only the owner
of a site can know.

## Host it

Put `index.html` on any static host. That is enough.

The page has its Content-Security-Policy in itself. If the host can send headers, send those in `_headers` or `nginx.conf`
too: they also stop others from showing the page in a frame. The policy names the script by its hash, so take the new
headers with each new page.

The host mustn't change the file. Switch off analytics, "Rocket Loader", minifying and the like. The browser would refuse
the scripts they add, but the SHA-256 would no longer be the one that visitors get when they build the page.

## Check that nothing is sent

You needn't believe the page. Any of these shows it:

1. **Switch off the network.** Load the page, go offline and drop your site. Close the tab before you go online again.
   In a private window, nothing can stay behind either.
2. **Keep the page.** Save it before you drop a site, as "HTML only", and open it from your disk with no network. Other
   ways of saving change the file, so it can't be compared.
3. **Watch it.** Open the network list in your browser's developer tools, then drop your site.
   Entries that start with `blob:` or `data:` are from the page's own memory. The list shows requests. A browser can
   also open a connection without one, and not every list shows that.
4. **Build it.** Follow the steps above, then compare with what the host sends:

       curl -s https://the-address-of-the-page/ | shasum -a 256

**What the policy can and can't do.** It refuses requests from the page, the worker and the preview: `fetch`, sockets,
pictures, frames, forms and scripts from elsewhere. It can't stop a script from

- opening another page with something in its address,
- having the browser connect ahead to a server (`preconnect`), with something in the server's name. For a frame or a form,
  Chrome does so by itself before it refuses them,
- using the browser's video calls (WebRTC). There is a rule for that, `webrtc 'block'`, but Chrome doesn't know it yet.

This page does none of them, but the policy is no proof of that. The first check is.

**The preview** shows pages of the site in a frame that runs no scripts. The frame has `allow-same-origin`, so that the
page can fill it and see which link was clicked. That is only dangerous together with `allow-scripts`, which it doesn't
have. A page isn't put in as it is, but built anew from a list of harmless elements and attributes (`src/allowed.js`).
Links to other places have no address there, only in the zip. Styles are read by the rules of CSS and written anew, with
no address in them but parts of the same page and what this page made itself. That is: pictures and fonts, known by their
bytes, and SVG built anew from the same list of elements. This matters, as Firefox opens an SVG that a style uses a part of
(`filter: url(x.svg#blur)`) as a document of its own, outside the policy. Such a part isn't shown. Films and sound are left
out, as a browser may take such a file for a list of addresses; a small box stands in their place.
`test/ways-out.mjs` shows it some 150 hostile pages, clicks on them and counts connections. It is run in Chrome, Firefox
and WebKit.

**Safari.** The page is tested in WebKit, the engine of Safari, but not in Safari itself. That is Playwright's build of
WebKit 27.2, on a Mac. Nobody has looked yet at what Safari adds: its windows for choosing and saving, extensions, private
windows, reading ahead of links, Lockdown Mode, and iPhones and iPads. Older versions weren't tried either. The tests count
connections, so a question to a name server alone wouldn't show. If the page matters to you in Safari, do the first check
above.

**Hidden files in a folder.** Alola leaves out what an `.htaccess` closes, so the page has to get those files. Chrome 159
and Firefox 162 on a Mac give it all hidden files, from a chosen folder, a dropped one and a zip. They stay behind if
someone picks the visible files in a folder and drops or packs only those. So if the `.htaccess` at the top of the site is
missing, the page warns before the download. It can't tell if only one further down is.

WebKit 27.2 gives the page no hidden files from a folder, chosen or dropped. So with a folder the `.htaccess` is always missing
there, files that it closes go into the zip, and the page always warns. A zip of the whole folder has the hidden files in it.
Use one in Safari: the page asks for it from the start in browsers on that engine, known by `navigator.vendor`, and has the
button for a zip first there.

A web server also follows an `.htaccess` in the folders above the site. Alola doesn't look at those. If one comes along, the
page names it in a warning before the download. If only the site's own folder is dropped, the page can't know of it.

**Programs in a folder.** The page doesn't read `vendor/`, `lib/` and `node_modules/` unless the settings use them. One file in
there it does take: `vendor/pico-plugin.php`, Composer's list of plugins. Alola reads the names in it, as it makes the sitemap,
`robots.txt` and the feed for sites with such a plugin. It isn't run and isn't in the zip.

**Links in a folder.** If the site's folder has symbolic links, some browsers follow them and others leave them out, and
the page isn't told. Look for missing files, or drop a zip: for a zip, the page names the links that it left out.

## Work on it

| File | What it does |
|---|---|
| `src/page.js` | The page: takes the site, starts the worker, shows the result |
| `src/gather.js`, `src/find-site.js`, `src/read.js` | Read a dropped folder, find the site in it, leave out programs |
| `src/zip-read.js` | Reads zips that nobody has checked |
| `src/worker.js`, `src/engine.js`, `src/file-system.js` | Run Alola on files in memory |
| `src/preview.js`, `src/allowed.js`, `src/covered.js`, `src/css.js`, `src/media.js`, `src/paths.js` | The preview |
| `src/notes.js` | Puts Alola's notes in order and in plain words |
| `src/chart.js`, `src/boats.js` | Draw the island, and the boats round it at night |

Tests, with Node alone, and then in real browsers. Those need a built page, and folders that they may fill:

    node --test web/test/*.test.mjs
    node web/test/browser.mjs --profile /tmp/alola-chrome --shots /tmp/alola-shots
    node web/test/ways-out.mjs --browser chrome --profile /tmp/alola-chrome-2
    node web/test/ways-out.mjs --browser firefox --profile /tmp/alola-firefox

The tests in WebKit need Playwright's build of it, which is no part of this repository. Get it in a folder of its own:

    mkdir /tmp/alola-webkit && cd /tmp/alola-webkit
    npm install --ignore-scripts --save-exact --prefix . playwright-core@1.66.1
    export PLAYWRIGHT_BROWSERS_PATH=/tmp/alola-webkit/browsers
    node node_modules/playwright-core/cli.js install webkit

Then, in the top folder of the repository and with the same `PLAYWRIGHT_BROWSERS_PATH`:

    node web/test/browser.mjs --webkit /tmp/alola-webkit/node_modules/playwright-core --shots /tmp/alola-shots-webkit
    node web/test/ways-out.mjs --browser webkit --program /tmp/alola-webkit/node_modules/playwright-core --profile /tmp/alola-webkit/profile

On a Mac, `browser.mjs` also drops a folder and a zip on the page there. Playwright can't do that, so `test/drop-webkit.m`
does, which needs Apple's command line tools. It opens no window.
