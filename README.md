# Alola

**Turn a [Pico CMS](https://github.com/picocms/Pico) site into plain files, or run it without PHP.**

<a href="https://alola.3264.uk">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/pictures/try-it-dark.gif">
    <img src="docs/pictures/try-it-light.gif" width="900" alt="Alola's web page, a sea chart with an island. One click on “Try it with an example”, and each page of the site is a place on the island. Below it the pages can be read.">
  </picture>
</a>

Pico makes a website from a folder of Markdown files. Alola reads the same folders and makes the same pages. It is one program,
written in Rust. You don't need PHP or a database, and your site's files are never changed.

## Try it

**In your browser:** drop your site on <https://alola.3264.uk>, look through the pages and save a zip. Nothing is uploaded, and
you can [check that yourself](web/README.md).

**On your computer**, [once it is installed](#install):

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

- **Your theme goes on working.** Of 40 public themes, Pico itself can show 36, and 29 of those gave the same HTML on every page.
  [The other seven](docs/details.md#what-isnt-there-yet) are explained.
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

## Install

**There is no release yet.** Until there is one, [build it](#build-it) yourself. A release will have one archive for each
of these, a file `SHA256SUMS`, and the web page as `alola-VERSION-web-page.tar.gz`:

| Your computer | Archive |
|---|---|
| Linux, Intel or AMD | `alola-VERSION-linux-x86_64.tar.gz` |
| Linux, ARM | `alola-VERSION-linux-arm64.tar.gz` |
| Mac with Apple's chip | `alola-VERSION-macos-arm64.tar.gz` |
| Mac with an Intel chip | `alola-VERSION-macos-x86_64.tar.gz` |
| Windows, Intel or AMD (most PCs) | `alola-VERSION-windows-x86_64.zip` |
| Windows, ARM | `alola-VERSION-windows-arm64.zip` |

Get the archive and `SHA256SUMS` into one folder, and check the archive there. On a Mac:

    shasum -a 256 --check --ignore-missing SHA256SUMS

On Linux it is `sha256sum --check --ignore-missing SHA256SUMS`. It has to print the name of your archive with `OK`. That
shows that the file arrived whole. It doesn't show who made it, so get both files from the same trusted place.

Then unpack it and put the program where you like. With `VERSION` and the system as in your file:

    tar -xzf alola-VERSION-linux-x86_64.tar.gz
    alola-VERSION-linux-x86_64/alola --version

The Linux programs need no libraries of the system.

**On a Mac.** The program isn't signed with an Apple developer's certificate, and Apple hasn't checked it. If you got the
archive with a browser, macOS may refuse to start it, and say that "alola" was not opened because Apple could not verify
that it is free of malware. Don't move it to the Bin. If you trust where it came from and the checksum is right, try to
start it once, then choose "Open Anyway" under System Settings, Privacy & Security. Or take the mark of the download off it:

    xattr -d com.apple.quarantine alola-VERSION-macos-arm64/alola

**On Windows.** Unpack the zip and start `alola.exe` in a terminal. It isn't signed either. If Windows says "Windows protected your PC" and
you trust where it came from, choose More info, then Run anyway. For a public site, Linux is what we test most.

### Build it

You need [Rust](https://rustup.rs). It is tested with version 1.89, on Linux, macOS and Windows.

    git clone https://github.com/DanielPullan/alola
    cd alola
    cargo install --locked --path .

## Before you put a site online

- **An export has everything in the site's folder**, also backups and notes. Look through it, and take out what shouldn't be public.
- **`alola serve` needs a web server in front**, such as nginx or Apache, for HTTPS and for slow or very many visitors. The
  [guide](docs/guide.md#running-a-site) has examples. If you don't need a live site, plain files are the safer choice.

## Read more

- [The guide](docs/guide.md): moving a site, plugins, settings, and what to do when something is wrong
- [In detail](docs/details.md): what is copied, what is missing, and old themes
- [How it works](docs/design.md), and [what isn't done yet](docs/roadmap.md)
- [Contributing](CONTRIBUTING.md), and [reporting a security problem](SECURITY.md)
- [Sea charts](charts/README.md): two moving charts in the style of the web page, just to look at

Alola is an independent project. It is not made by, or connected with, the Pico CMS project.

## Licence

Alola has the [MIT licence](LICENSE). It also contains code by others, and parts of it are ports of other programs, such
as Parsedown, Symfony YAML and timelib. Their licences and notices are in
[THIRD-PARTY-LICENSES.txt](THIRD-PARTY-LICENSES.txt). That file and `LICENSE` must go with every copy of the program.
