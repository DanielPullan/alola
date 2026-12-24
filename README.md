# Alola

**Turn a [Pico CMS](https://github.com/picocms/Pico) site into plain files, or run it without PHP.**

<a href="https://alola.3264.uk">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/pictures/try-it-dark.gif">
    <img src="docs/pictures/try-it-light.gif" width="900" alt="Alola's web page, a sea chart with an island. One click on “Try it with an example”, and each page of the site is a place on the island. Below it the pages can be read.">
  </picture>
</a>

Pico CMS is a flat file CMS that had its last stable release in 2020 and was
[declared end of life in 2025](https://github.com/picocms/Pico#readme). Alola is a Rust-powered tool that turns existing Pico websites into
static HTML and CSS sites, or runs them as they are, without PHP.

## Try it

**In your browser:** drop your site on <https://alola.3264.uk>, look through the pages and save a zip. Nothing is uploaded, and
you can [check that yourself](web/README.md).

**On your computer**, [once it is installed](#install). If you are new to this, take
[Your first blog, step by step](docs/first-blog.md), which explains each step:

    alola new my-blog                        # make a small blog
    alola serve --root my-blog               # see it at http://127.0.0.1:8080
    alola build --root my-blog --out public  # turn it into plain files

For a Pico site that you have, name its folder after `--root`.

<img src="docs/pictures/new-blog.png" width="600" alt="The blog that alola new makes: a sailing boat at sunset above the first post">

*What `alola new` makes*

## What it does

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

- **Your theme goes on working.** Alola was compared with the real Pico, page by page, and made the same HTML wherever that could be compared. [The numbers](docs/details.md)
  [See the themes](docs/themes.md), with pictures and their authors.
- **The work of fourteen plugins is built in**, such as search, tags, pagination, the sitemap and the feed. Each is
  [one line in the settings](docs/guide.md#plugins). Search works in plain files too.
- **A few things that Pico doesn't have**: redirects, posts that wait for their date, smaller pictures, related posts and reading time.
- **It tells you what it can't do.** PHP plugins aren't run, and forms need a server. Notes name what is missing, and where.

It is an early version. Compare the pages with your old site before you switch.

## Examples

Three whole sites to try, and to copy from. Each folder says how it is made.

| [Journal](examples/journal/README.md) | [Portfolio](examples/portfolio/README.md) | [Tech blog](examples/techblog/README.md) |
|---|---|---|
| <img src="docs/pictures/journal.png" alt="Slack Water: a boat in a creek, a tide staff and a cottage"> | <img src="docs/pictures/portfolio.png" alt="Ida Quennock will have a go: painted tools on a yellow pegboard"> | <img src="docs/pictures/techblog.png" alt="The Shed Databook: a red cover like that of an old book of parts"> |

### Themes

[**80 themes to choose from: 68 for Pico, and 12 made for Alola**](docs/themes.md), each with a picture. The Pico themes have
their authors, and links to where you can get them.

| `desktop95`, made for Alola | `moonlight`, made for Alola | `swatches`, made for Alola |
|---|---|---|
| <a href="docs/themes.md"><img src="docs/pictures/themes/desktop95.jpg" alt="The theme desktop95: a homepage from 1994"></a> | <a href="docs/themes.md"><img src="docs/pictures/themes/moonlight.jpg" alt="The theme moonlight: a full moon over a list of posts"></a> | <a href="docs/themes.md"><img src="docs/pictures/themes/swatches.jpg" alt="The theme swatches: posts as colours on a paint card"></a> |

| `NotePaper` by Maya McDougall | `cuteblog` by Mesin Kasir | `dimension` by Mohamed Safouan Besrour, from a design by HTML5 UP |
|---|---|---|
| <a href="docs/themes.md"><img src="docs/pictures/themes/NotePaper.jpg" alt="The theme NotePaper, by Maya McDougall"></a> | <a href="docs/themes.md"><img src="docs/pictures/themes/cuteblog.jpg" alt="The theme cuteblog, by Mesin Kasir"></a> | <a href="docs/themes.md"><img src="docs/pictures/themes/dimension.jpg" alt="The theme dimension, by Mohamed Safouan Besrour"></a> |

## Made with AI

Alola was written with AI tools. If that's not for you, we'd rather be upfront about it.

## Install

Alola is one program. You need nothing else: no Rust, no PHP and no libraries. **Download it for your computer:**

| | Most computers | ARM |
|---|---|---|
| **Windows** | [x86_64](https://github.com/DanielPullan/alola/releases/download/v0.3.0/alola-0.3.0-windows-x86_64.zip) | [ARM](https://github.com/DanielPullan/alola/releases/download/v0.3.0/alola-0.3.0-windows-arm64.zip) |
| **Mac** | [Intel](https://github.com/DanielPullan/alola/releases/download/v0.3.0/alola-0.3.0-macos-x86_64.tar.gz) | [Apple's chip, M1 and later](https://github.com/DanielPullan/alola/releases/download/v0.3.0/alola-0.3.0-macos-arm64.tar.gz) |
| **Linux** | [x86_64](https://github.com/DanielPullan/alola/releases/download/v0.3.0/alola-0.3.0-linux-x86_64.tar.gz) | [ARM](https://github.com/DanielPullan/alola/releases/download/v0.3.0/alola-0.3.0-linux-arm64.tar.gz) |

Unpack it, open a terminal in the new folder, and start it with `./alola --help`, or `.\alola.exe --help` on Windows.
[All releases](https://github.com/DanielPullan/alola/releases) also have the checksums and the web page.

**The programs aren't signed**, so a Mac or Windows may refuse one that came through a browser. They don't if you get it in a
terminal, such as on a Mac with Apple's chip:

    curl -L https://github.com/DanielPullan/alola/releases/download/v0.3.0/alola-0.3.0-macos-arm64.tar.gz | tar -xz
    cd alola-0.3.0-macos-arm64
    ./alola new my-blog

or in PowerShell:

    Invoke-WebRequest https://github.com/DanielPullan/alola/releases/download/v0.3.0/alola-0.3.0-windows-x86_64.zip -OutFile alola.zip
    Expand-Archive alola.zip .
    cd alola-0.3.0-windows-x86_64
    .\alola.exe new my-blog

The [guide](docs/guide.md#install) says what to do if a browser's download is refused, and how to check the checksum.

<details>
<summary>Build it yourself, if you want to change something</summary>

You need [Rust](https://rustup.rs). It is tested with version 1.89, on Linux, macOS and Windows.

    git clone https://github.com/DanielPullan/alola
    cd alola
    cargo install --locked --path .

[CONTRIBUTING.md](CONTRIBUTING.md) has the rest.

</details>

## Before you put a site online

- **An export has everything in the site's folder**, also backups and notes. Look through it, and take out what shouldn't be public.
- **`alola serve` needs a web server in front**, such as nginx or Apache, for HTTPS and for slow or very many visitors. The
  [guide](docs/guide.md#running-a-site) has examples. If you don't need a live site, plain files are the safer choice.

## Read more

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
