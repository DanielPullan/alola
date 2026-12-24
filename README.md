# Alola

**Alola makes websites out of plain text files, without PHP and without a database.** It works with sites made for
[Pico CMS](https://github.com/picocms/Pico), which was
[declared end of life in 2025](https://github.com/picocms/Pico#readme), and with new ones.

It has three parts. Use one of them, or all:

| | What it does | Where it runs |
|---|---|---|
| [**The converter**](#the-converter) | Turns a Pico site into plain web pages that any web host can send | In your browser, or in a terminal |
| [**The live server**](#the-live-server) | Runs a Pico site as it is, in place of Pico and PHP | On your web server |
| [**The admin app**](#the-admin-app) | Write posts, choose a theme and publish, without touching a file | On your own computer |

All three work on the same folder: your posts are Markdown files, and your theme stays the one you have.

## The converter

Drop your Pico site on **<https://alola.3264.uk>**, look through the pages, and save them as a zip. Nothing is uploaded: it all happens in
your browser, and you can [check that yourself](web/README.md).

<a href="https://alola.3264.uk">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/pictures/try-it-dark.gif">
    <img src="docs/pictures/try-it-light.gif" width="900" alt="Alola's web page, a sea chart with an island. One click on “Try it with an example”, and each page of the site is a place on the island. Below it the pages can be read.">
  </picture>
</a>

The same in a terminal:

    alola build --root my-pico-site --out public

What is in `public` is your whole site as ordinary web pages. It goes to your web host, which needs no PHP for it.

- **Your theme goes on working.** Alola was compared with the real Pico, page by page, and made the same HTML wherever that could be compared.
  [The numbers](docs/details.md)
- **The work of fourteen plugins is built in**, such as search, tags, the sitemap and the feed. Search works in plain files too.
- **It tells you what it can't do.** PHP plugins aren't run, and forms need a server. Notes name what is missing, and where.

Before you upload it, [look through it](#before-you-put-a-site-online).

## The live server

Do you want to go on as before, and see each edit on the site at once? Then let Alola run your Pico site, from the folder that you have:

    $ alola serve --root my-pico-site
    Serving my-pico-site on http://127.0.0.1:8080/

<img src="docs/pictures/live-server.webp" width="900" alt="A terminal with alola serve, and the site that it serves in a browser: the diary of a mountain hut, with hills at dusk above the newest post">

*A site made for Pico, with the theme [clean-blog](docs/themes.md) by Mohamed Safouan Besrour, from a design by Start Bootstrap. The newest post was
added while Alola ran: the last line in the terminal says so.*

- **Nothing has to be changed.** It reads the `content`, `config`, `themes` and `assets` that Pico reads, and writes nothing into them.
- **The addresses stay the same**, so links to your site go on working.
- **Edits are there after a second or two.** Change a file in any editor or copy it to the server, as you did with Pico.
- **A few things that Pico doesn't have**: redirects, posts that wait for their date, smaller pictures, related posts and reading time.

On a public server it [needs nginx or Apache in front](#before-you-put-a-site-online).

## The admin app

Alola Admin is an admin panel that isn't on your website. It runs on your own computer and opens in your browser, and your web server only gets the
finished site. So there is no login on your site that somebody could break into.

**From nothing to a finished site:** a name, a post, a theme, and Publish.

<picture>
  <source media="(prefers-reduced-motion: reduce) and (prefers-color-scheme: dark)" srcset="docs/pictures/new-site-still-dark.webp">
  <source media="(prefers-reduced-motion: reduce)" srcset="docs/pictures/new-site-still-light.webp">
  <source media="(prefers-color-scheme: dark)" srcset="docs/pictures/new-site-dark.webp">
  <img src="docs/pictures/new-site-light.webp" width="900" alt="A video of the app. Somebody names a new blog “Low tide”, writes a short post about a seal, sees the finished page beside the text, and marks the post as ready for readers. Then they try the theme Moonlight, use it, choose a folder, and publish the site into it.">
</picture>

**Use your own text editor whenever you like.** Your posts are plain Markdown files. Open them in any editor, also while the app is open: it shows what
you saved there, and never writes over it without asking.

<picture>
  <source media="(prefers-reduced-motion: reduce) and (prefers-color-scheme: dark)" srcset="docs/pictures/own-editor-still-dark.webp">
  <source media="(prefers-reduced-motion: reduce)" srcset="docs/pictures/own-editor-still-light.webp">
  <source media="(prefers-color-scheme: dark)" srcset="docs/pictures/own-editor-dark.webp">
  <img src="docs/pictures/own-editor-light.webp" width="900" alt="A video. A post is open in the app. A dark window of a text editor comes up with the same post as a text file, a sentence is added and saved. Back in the app, a message says that another program changed the file, and the new sentence is in the text and on the finished page.">
</picture>

**See all your posts and pages.** What is above the water is only on your computer. What is below it is online.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/pictures/app-list-dark.webp">
  <img src="docs/pictures/app-list-light.webp" width="900" alt="The list of a blog: drafts are above a wavy line, and the posts that are online are below it">
</picture>

**Write with the real page beside your text.** Nothing goes online before you press Publish.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/pictures/app-writing-dark.webp">
  <img src="docs/pictures/app-writing-light.webp" width="900" alt="Writing: a post about a heron on the left, and on the right the same post as readers will see it, below a drawing of a boat in a creek">
</picture>

- **Your posts are in a folder of yours,** so you can leave whenever you like.
- **80 themes:** 68 for Pico and 12 made for Alola. You see your own site in a theme before you decide.
- **Three ways to publish:** by SFTP, with Git, such as to GitHub Pages, or into a folder that you upload yourself.
- **Photos that you add lose the place where they were taken.** Your own file stays as it was.
- **It opens the Pico site that you have,** and changes nothing until you do.

[Download the app](#download-the-app) for Mac, Windows or Linux. It is a file of its own, called `alola-admin`.
[The guide](docs/guide.md#writing-with-the-app) goes from the first start to the first publishing, and has
[questions and answers](docs/guide.md#questions-and-answers).

## Examples

Three whole sites to try, and to copy from. Each folder says how it is made.

| [Journal](examples/journal/README.md) | [Portfolio](examples/portfolio/README.md) | [Tech blog](examples/techblog/README.md) |
|---|---|---|
| <img src="docs/pictures/journal.png" alt="Slack Water: a boat in a creek, a tide staff and a cottage"> | <img src="docs/pictures/portfolio.png" alt="Ida Quennock will have a go: painted tools on a yellow pegboard"> | <img src="docs/pictures/techblog.png" alt="The Shed Databook: a red cover like that of an old book of parts"> |

## Themes

[**80 themes: 68 for Pico and 12 made for Alola**](docs/themes.md), each with a picture. The Pico themes have
their authors, and links to where you can get them.

| `desktop95`, made for Alola | `moonlight`, made for Alola | `swatches`, made for Alola |
|---|---|---|
| <a href="docs/themes.md"><img src="docs/pictures/themes/desktop95.jpg" alt="The theme desktop95: a homepage from 1994"></a> | <a href="docs/themes.md"><img src="docs/pictures/themes/moonlight.jpg" alt="The theme moonlight: a full moon over a list of posts"></a> | <a href="docs/themes.md"><img src="docs/pictures/themes/swatches.jpg" alt="The theme swatches: posts as colours on a paint card"></a> |

| `NotePaper` by Maya McDougall | `cuteblog` by Mesin Kasir | `dimension` by Mohamed Safouan Besrour, from a design by HTML5 UP |
|---|---|---|
| <a href="docs/themes.md"><img src="docs/pictures/themes/NotePaper.jpg" alt="The theme NotePaper, by Maya McDougall"></a> | <a href="docs/themes.md"><img src="docs/pictures/themes/cuteblog.jpg" alt="The theme cuteblog, by Mesin Kasir"></a> | <a href="docs/themes.md"><img src="docs/pictures/themes/dimension.jpg" alt="The theme dimension, by Mohamed Safouan Besrour"></a> |

## Install

There are two downloads. Each works without the other, and you need nothing else: no Rust, no PHP and no libraries.

- **To write in your browser and publish,** take [the app](#download-the-app), `alola-admin`
- **For the live server, or to convert in a terminal,** take [the commands](#download-the-commands), `alola`

### Download the app

| | Most computers | ARM |
|---|---|---|
| **Windows** | [x86_64](https://github.com/DanielPullan/alola/releases/download/v0.4.0/alola-admin-0.4.0-windows-x86_64.zip) | [ARM](https://github.com/DanielPullan/alola/releases/download/v0.4.0/alola-admin-0.4.0-windows-arm64.zip) |
| **Mac** | [Intel](https://github.com/DanielPullan/alola/releases/download/v0.4.0/alola-admin-0.4.0-macos-x86_64.zip) | [Apple's chip, M1 and later](https://github.com/DanielPullan/alola/releases/download/v0.4.0/alola-admin-0.4.0-macos-arm64.zip) |
| **Linux** | [x86_64](https://github.com/DanielPullan/alola/releases/download/v0.4.0/alola-admin-0.4.0-linux-x86_64.tar.gz) | [ARM](https://github.com/DanielPullan/alola/releases/download/v0.4.0/alola-admin-0.4.0-linux-arm64.tar.gz) |

Unpack it and double-click **Alola Admin**, or **alola-admin** on Windows. The app isn't signed, so a Mac or Windows warns you the first time.
[The guide](docs/guide.md#get-it-and-start-it) says what to choose then, and how to start it on Linux. On a Mac it needs macOS 11 or later.

### Download the commands

`alola` is for a terminal, not for a double click:

| | Most computers | ARM |
|---|---|---|
| **Windows** | [x86_64](https://github.com/DanielPullan/alola/releases/download/v0.4.0/alola-0.4.0-windows-x86_64.zip) | [ARM](https://github.com/DanielPullan/alola/releases/download/v0.4.0/alola-0.4.0-windows-arm64.zip) |
| **Mac** | [Intel](https://github.com/DanielPullan/alola/releases/download/v0.4.0/alola-0.4.0-macos-x86_64.tar.gz) | [Apple's chip, M1 and later](https://github.com/DanielPullan/alola/releases/download/v0.4.0/alola-0.4.0-macos-arm64.tar.gz) |
| **Linux** | [x86_64](https://github.com/DanielPullan/alola/releases/download/v0.4.0/alola-0.4.0-linux-x86_64.tar.gz) | [ARM](https://github.com/DanielPullan/alola/releases/download/v0.4.0/alola-0.4.0-linux-arm64.tar.gz) |

Unpack it, open a terminal in the new folder, and start it with `./alola --help`, or `.\alola.exe --help` on Windows.
[All releases](https://github.com/DanielPullan/alola/releases) also have the checksums and the web page.

**The commands aren't signed either**, so a Mac or Windows may refuse them if they came through a browser. They don't if you get them in a
terminal, such as on a Mac with Apple's chip:

    curl -L https://github.com/DanielPullan/alola/releases/download/v0.4.0/alola-0.4.0-macos-arm64.tar.gz | tar -xz
    cd alola-0.4.0-macos-arm64
    ./alola new my-blog

or in PowerShell:

    Invoke-WebRequest https://github.com/DanielPullan/alola/releases/download/v0.4.0/alola-0.4.0-windows-x86_64.zip -OutFile alola.zip
    Expand-Archive alola.zip .
    cd alola-0.4.0-windows-x86_64
    .\alola.exe new my-blog

The [guide](docs/guide.md#install) says what to do if a browser's download is refused, and how to check the checksum.

<details>
<summary>Build it yourself, if you want to change something</summary>

You need [Rust](https://rustup.rs). It is tested with version 1.89, on Linux, macOS and Windows.

    git clone https://github.com/DanielPullan/alola
    cd alola
    cargo install --locked --path .      # alola
    cargo install --locked --path admin   # the app, alola-admin

[CONTRIBUTING.md](CONTRIBUTING.md) has the rest.

</details>

### All commands

| Command | What it does |
|---|---|
| `alola build` | Writes the whole site as files that any web host can send |
| `alola serve` | Shows the site live from its folders. Edits are there after a second or two |
| `alola convert` | Copies the site without Pico and PHP, so that you can go on writing without them |
| `alola new` | Makes a small blog that is ready to write in |
| `alola post` | Makes the file for a new post, with the title and today's date in it |
| `alola check` | Finds links and pictures that lead nowhere, and other things that visitors would find wrong |
| `alola theme` | Lists [themes that work](docs/themes.md), or gets one and uses it |
| `alola update` | Replaces the program with the newest release |

If you are new to this, take [Your first blog, step by step](docs/first-blog.md), which explains each step.

## Made with AI

Alola was written with AI tools. If that's not for you, we'd rather be upfront about it.

## Before you put a site online

- **A converted site has everything in the site's folder**, also backups and notes. Look through it, and take out what shouldn't be public.
- **Compare the pages with your old site** before you switch. Alola is an early version.
- **`alola serve` needs a web server in front**, such as nginx or Apache, for HTTPS and for slow or very many visitors. The
  [guide](docs/guide.md#running-a-site) has examples. If you don't need a live site, plain web pages are the safer choice.

## Read more

- [Writing with the app](docs/guide.md#writing-with-the-app), with [questions and answers](docs/guide.md#questions-and-answers)
- [The guide](docs/guide.md): moving a site, plugins, settings, and what to do when something is wrong
- [Themes that work](docs/themes.md), with pictures
- [In detail](docs/details.md): what is copied, what is missing, and old themes
- [How it works](docs/design.md), and [what isn't done yet](docs/roadmap.md)
- [Contributing](CONTRIBUTING.md), and [reporting a security problem](SECURITY.md)
- [Sea charts](charts/README.md): two moving charts in the style of the web page, just to look at

Alola is an independent project. It is not made by, or connected with, the Pico CMS project.

## Licence

Alola has the [MIT licence](LICENSE). It also contains code by others, and parts of it are ports of other programs, such
as Parsedown, Symfony YAML and timelib. Their licences and notices are in
[THIRD-PARTY-LICENSES.txt](THIRD-PARTY-LICENSES.txt). That file and `LICENSE` must go with every copy of the program.
