# Guide

For people who have a Pico 2.x site and want it without PHP. You know Pico, Markdown, Twig, a shell and your web server, so
this doesn't explain them. If you don't, start with [Your first blog, step by step](first-blog.md), or with
[Writing with the app](#writing-with-the-app), a chapter that needs none of that.

- [Quick start](#quick-start)
- [Install](#install)
- [Writing with the app](#writing-with-the-app)
- [Moving off PHP](#moving-off-php)
- [Running a site](#running-a-site)
- [Checking a site](#checking-a-site)
- [Publishing plain files](#publishing-plain-files)
- [Security headers](#security-headers)
- [Plugins](#plugins)
- [Settings](#settings)
- [Where it differs from Pico](#where-it-differs-from-pico)
- [When something is wrong](#when-something-is-wrong)

Alola is an early version. Compare the pages with your old site before you switch.

| You want | Use |
|---|---|
| To write and publish in the browser, without a terminal | [the app](#writing-with-the-app) |
| Plain files, now and then, nothing installed | <https://alola.3264.uk> |
| Plain files, from a script | `alola build` |
| The site shown live from its folders, as Pico does | `alola serve` |
| The site's sources, without Pico and PHP | `alola convert` |
| A new post in a site | [`alola post`](#a-new-post) |
| To know what is wrong in a site | [`alola check`](#checking-a-site) |
| Browsers to refuse what doesn't come from your site | [the strict setting](#the-strict-setting) |
| Another theme for a site | [`alola theme`](#another-theme) |
| The newest version of Alola | [`alola update`](#updating) |

The app changes a site as you tell it to. Of the commands, only two do: `alola post` adds a file, and `alola theme` adds a theme and changes
the setting `theme`.

## Quick start

**In the browser.** Open <https://alola.3264.uk>, drop the site's folder or a zip of it, and save the zip that you get. It all
runs in the tab and nothing is uploaded. The page takes up to 20,000 files and 500 MB.

**On the command line** ([install](#install) it first):

    alola build --root /srv/notes --out /tmp/notes --address https://example.com/

`--root` is the folder with `content/`, `config/` and `themes/`; without it, the current one. `--out` has to be new or empty, and
outside the site. Leave out `--address` if you don't know it. For a small site it prints something like this:

    skipped: _drafts/plan: content/_drafts/plan.md: its name, or that of its folder, starts with `_`, so Pico doesn't show it
    note: plugins aren't run, so what they add to the site is missing: PicoMailForms
    note: the plugin PicoDeprecated isn't run: plugins for older versions of Pico, and an old config.php, don't work. Themes for older versions work without it
    note: files/prices.pdf isn't there, but it is linked from /
    Made 5 pages and 43 other files in /tmp/notes
    Everything in the folder has been converted. Look through it and take out what shouldn't be public before you upload it.

**Take the last line seriously.** An export has everything in the site's folder, linked or not: backups, notes, database dumps. An
`.htaccess` isn't read, so what it closes or puts behind a password on your server is in the export too. Only this stays out:

- Pico and its settings: `config/`, `plugins/`, `vendor/`, `lib/`, `index.php`, Composer's files, and the README, licence and
  changelog at the top
- the Markdown files in `content/`, and the templates and `.yml` files of themes
- `node_modules/` at the top
- PHP files. A note names them
- names that start with a dot, and links on the disk

Pages with `Hidden: true` are made, as Pico shows them to anyone who has the address.

## Install

Get the program for your system from the [releases](https://github.com/DanielPullan/alola/releases), or as in the
[README](../README.md#install). It is one file and needs no PHP, no Rust and no libraries. On a server with Linux:

    curl -L https://github.com/DanielPullan/alola/releases/download/v0.5.1/alola-0.5.1-linux-x86_64.tar.gz | tar -xz
    sudo install alola-0.5.1-linux-x86_64/alola /usr/local/bin/

    $ alola --version
    alola 0.5.1

**To check what you got**, put the archive and `SHA256SUMS` of the release into one folder. On Linux, and with `shasum -a 256` in place of
`sha256sum` on a Mac:

    sha256sum --check --ignore-missing SHA256SUMS

It has to print the name of your archive with `OK`. That shows that the file arrived whole. It doesn't show who made it.

**On a Mac**, the program isn't signed with an Apple developer's certificate. If the archive came through a browser, macOS may say that
"alola" was not opened because Apple could not verify that it is free of malware. Don't move it to the Bin. If you trust where it came from,
choose "Open Anyway" under System Settings, Privacy & Security. Or take the mark of the download off it:

    xattr -d com.apple.quarantine alola

**From source**, with [Rust](https://rustup.rs) 1.89 or later. On Windows, Rust also asks for the C++ build tools of Visual Studio:

    git clone https://github.com/DanielPullan/alola
    cd alola
    cargo install --locked --path .

### On Windows

There is a `.zip` for Windows on ordinary PCs (`windows-x86_64`) and one for PCs with an ARM chip (`windows-arm64`).
`alola.exe` needs nothing else. Unpack the zip, open PowerShell in that folder, and start it there:

    .\alola.exe serve --root "C:\Users\me\my site"
    .\alola.exe build --root "C:\Users\me\my site" --out "C:\Users\me\export"

- The program isn't signed. Windows may say "Windows protected your PC". If you trust where it came from and the checksum is right,
  choose "More info" and then "Run anyway". `Get-FileHash NAME.zip` shows the checksum.
- Put a path with blanks in double quotes, and leave out a `\` at its end. Windows would take `\"` for a part of the name.
- Ctrl-C stops `alola serve`.
- The commands in this guide are the same there, but for the paths. The examples for web servers and systemd are for Linux.
- As on Linux, `alola serve` sends a file only under the exact name that it has on the disk. So `/assets/Logo.png` doesn't lead to
  `logo.png`.
- Windows can't have files such as `a:b` or `con.html`. A note names each page or file that is left out for that reason.

For a public site, take Linux if you can. It is what we test most.

### Updating

    alola update --check
    alola update

The first only says whether there is a newer version. The second gets it and puts it in the place of the program that you started.
If a folder such as `/usr/local/bin` isn't yours to change, it says so and names the command with `sudo`. If `alola serve` runs, stop it
and start it again afterwards.

- Alola never looks for a new version by itself. It only asks GitHub when you type this
- It uses the `curl` and `tar` of your system, which Windows 10, macOS and nearly every Linux have. A proxy in `https_proxy` works
- It compares the archive with the `SHA256SUMS` of the release, and starts the new program once to see that it works here. If anything is
  wrong, the old one stays. The checksum shows that the file arrived whole. It doesn't show who made it
- If Cargo, Homebrew or a package manager has installed Alola, it changes nothing and says what to use
- On Windows, the old program stays as `alola.old.exe` until the next update. You can delete it once it no longer runs

## Writing with the app

Alola Admin is a program for your own computer. It opens in your browser, and there you write, choose a theme, and publish. You need no
terminal after the start, and nothing of it runs on your web server: that only gets the finished site, or the changed files.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="pictures/app-writing-dark.webp">
  <img src="pictures/app-writing-light.webp" width="900" alt="The app: a post about a heron on the left, and on the right the same post as readers will see it, below a drawing of a boat in a creek">
</picture>

It works on the same files as the rest of Alola: Markdown in `content/`, settings in `config/config.yml`, themes in `themes/`. There is no
database. You can use the commands and any other editor on the same site, also while the app is open:

<picture>
  <source media="(prefers-reduced-motion: reduce) and (prefers-color-scheme: dark)" srcset="pictures/own-editor-still-dark.webp">
  <source media="(prefers-reduced-motion: reduce)" srcset="pictures/own-editor-still-light.webp">
  <source media="(prefers-color-scheme: dark)" srcset="pictures/own-editor-dark.webp">
  <img src="pictures/own-editor-light.webp" width="900" alt="A video. A post is open in the app. A dark window of a text editor comes up with the same post as a text file, a sentence is added and saved. Back in the app, a message says that another program changed the file, and the new sentence is in the text and on the finished page.">
</picture>

- [Get it and start it](#get-it-and-start-it)
- [Open a site, or make one](#open-a-site-or-make-one)
- [Write](#write)
- [Save, Preview and Publish](#save-preview-and-publish)
- [Pictures](#pictures)
- [The look](#the-look)
- [The settings in the app](#the-settings-in-the-app)
- [Nothing gets lost: safety copies and the bin](#nothing-gets-lost-safety-copies-and-the-bin)
- [Publish your site](#publish-your-site)
- [Changed by hand](#changed-by-hand)
- [Where the app keeps its own files](#where-the-app-keeps-its-own-files)
- [Questions and answers](#questions-and-answers)

### Get it and start it

[Download the app](../README.md#download-the-app) for your computer. Its files are called `alola-admin`. Those called only `alola` are the commands,
which you don't need for it.

**On a Mac,** with macOS 11 or later:

1. Open the zip if your browser hasn't done so. Drag **Alola Admin** into your folder Applications, and double-click it there.
2. The first time, macOS warns you that Apple can't check the app for malicious software, as it isn't signed with an Apple developer's
   certificate. Choose "Done", not "Move to Bin".
3. If you trust where it came from, open System Settings, then Privacy & Security, scroll down and choose "Open Anyway". The button is there for
   about an hour after you tried to open the app. macOS asks once more, and for your password.

From then on a double click is enough. The app's boat is in the Dock while it runs. macOS may ask whether the app can look into a folder, such as
Documents. It needs that if your site is there.

**On Windows:**

1. Click the zip with the right mouse button, choose "Extract All", and open the new folder.
2. Double-click **alola-admin**.
3. The first time, Windows may say "Windows protected your PC", as the program isn't signed. If you trust where it came from, choose "More info"
   and then "Run anyway".

A window with a few lines of text opens too. Leave it open while you write: it is the app. If Windows says that Smart App Control has blocked the
app, there is no way to allow only this one. Don't turn off Smart App Control for it.

**On Linux,** unpack the archive, open a terminal in the new folder, and start it with `./alola-admin`. Leave that window open while you write: it is
the app. The README in the archive has four lines that put it into the list of your apps.

On all three, your browser opens with the app's page.

- **If you closed the page,** click the boat in the Dock on a Mac. On Windows and Linux, copy the address from the window into your browser. It is a
  new one after each start, so a bookmark doesn't work. Don't pass it on: whoever can use your computer and has it can use the app.
- **To end the app,** click your site's name at the top of its page and choose **Quit Alola**. Closing the page alone doesn't end it. You can also
  click its boat in the Dock with the right mouse button and choose "Quit" on a Mac, or close its window on Windows and Linux.
- **If you start it twice,** the second one only opens the page of the first. If the second is a newer version, it takes over: the older one ends, and
  your site is open in the new one. While your site is being published, the older one stays, so start the new one again afterwards.
- **For a new version,** press "Update" in the line that the app shows when one is out. The app gets it, checks it, and starts again by itself, and the
  page comes back where you were. What you haven't saved is kept. If the new one doesn't start, you still have the old one.

Once a day, the app asks GitHub which version is the newest. It sends nothing about you or your site, and it gets nothing until you press "Update".
You can switch that off at the end of the app's settings, and look yourself there. If the app says that it can't update itself, get the new one and
put it in the place of the old one: your sites and the app's settings stay. On a Mac, that happens if you never dragged it into Applications. macOS may
ask once more whether the app can look into a folder such as Documents. `alola update` only updates `alola`.

**In a terminal,** you can also build it with [Rust](https://rustup.rs), in a copy of this repository, and start it by its name:

    cargo install --locked --path admin
    alola-admin

It then says something like this:

    Alola Admin is running. Its page is only for you:

        http://127.0.0.1:60491/#4f0c…

    Leave this window open while you write. Ctrl-C ends the app,
    and so does "Quit Alola" in its page.

`--folder DIR` opens the site in that folder. `--no-browser` only prints the address.

### Open a site, or make one

The first page has both:

- **Make a new blog** asks for a name and makes the same blog as [`alola new`](#a-new-blog). It goes into your folder Documents, unless you
  choose another one.
- **Open one you have** takes the folder of a site, with `content` and `themes` in it. It can be made for Alola or for Pico. Opening it changes
  nothing in it.

After that, the app starts with the site that you had open last. The name of the site, at the top left, leads to the others.

The list of your posts and pages has a line of water across it. **Above the line is what is only on your computer:** drafts, posts that wait for
their date, and what is new since you last published. **Below it is what readers see.** Alola knows that from what it has published itself, so
before the first time it can't say what is online.

If you publish [into a folder](#publish-your-site), the part below the line is called **In the folder** and not **Online**. Alola can't know whether you
have uploaded what is in there.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="pictures/app-list-dark.webp">
  <img src="pictures/app-list-light.webp" width="700" alt="The list of a blog: two drafts and a post with a date to come are above a wavy line, and the posts that are online are below it">
</picture>

### Write

**New post** opens an empty post. It is a draft, and it becomes a file with the first words that you write.

- You write Markdown, as in any Pico page. The buttons above the text put in the signs for you, and **What the signs mean** explains them.
- **Details** has the date, the address, the tags, a description, and a picture for lists and shared links. The other lines of the front matter
  are there too, and stay as they are.
- **Post options from your theme** has the lines that this theme reads, such as a colour or a place. What belongs to another theme stays in the
  file.
- **Focus mode** hides everything but the text. Escape brings the rest back.
- Ctrl or Cmd with S saves. With B it makes words bold, with I italic, and with K a link.

The button beside Preview says how a post stands:

| It says | What it means | In the file |
|---|---|---|
| Draft | Only you see it | The name starts with `_` |
| Ready for readers | It goes out the next time you publish, not before | Nothing special |
| A date | It waits for that day | `Date` is in the future, and [ScheduledPosts](#scheduledposts) is on |
| Archived | It leaves the lists, and its address goes on working | `Hidden: true` |

If you change the address of a page that is online, the old one leads to the new one from then on. The app writes the old one into `Aliases` and turns
[Redirects](#redirects) on.

### Save, Preview and Publish

These are three things, and only the last one shows anything to anybody.

- **Save** writes the text into its file on your computer. The button says **Saved** until you change something again.
- **Preview** shows the page as your theme makes it, beside the text, in full width or as on a phone. It has your last words even if
  you haven't saved them. It writes nothing into your site.
- **Publish** sends what you have saved. What isn't saved doesn't go along.

### Pictures

Drag a picture onto the text, or use the button **Picture**. The app puts a copy into `assets/` and asks what is in it, for people who can't see it.
Your own file stays as it was. The copy is changed:

- **Where and when it was taken is removed,** as are the camera, comments and other notes that a phone writes into each photo.
- It is turned the right way up.
- Its longer side is at most 2,000 pixels. Choose **Keep it as large as it was** if you want all of it. Moving GIFs keep their size anyway.

JPEG, PNG, GIF and WebP work, up to 50 MB. SVG, BMP and TIFF are refused.

**Photos from an iPhone** are often HEIC, which most browsers don't show. The app makes a JPEG of them:

| On | |
|---|---|
| Mac | Works |
| Linux | Works if `heif-convert` or `heif-dec` is installed. They come with libheif, on Debian and Ubuntu in the package `libheif-examples` |
| Windows | Doesn't work yet. Export the photo as a JPEG. For new photos, choose "Most Compatible" on the phone, in Settings, Camera, Formats |

**Pictures that were there before** stay as they are, with the place in them. In Settings, **Check my pictures** finds those with a place or
other details, and very large ones. It cleans the ones you choose and keeps the originals [outside of the site](#where-the-app-keeps-its-own-files).

### The look

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="pictures/app-look-dark.webp">
  <img src="pictures/app-look-light.webp" width="700" alt="The theme Silt with its options: a cottage and a boat at the mouth of a river">
</picture>

**Look** shows your theme, with its options for the whole site. Below are the others: 80 themes, 68 for Pico and 12 made for Alola.
[Their pictures](themes.md) are in these docs too.

- **Try** a theme to see your own site in it. Your site doesn't change, and readers see nothing. The app gets the theme from GitHub first.
- **Use** puts the theme into `themes/` and changes the setting `theme`. Your old theme stays, and Undo goes back to it.
- **Add one from a folder** takes a theme that isn't in the list.

The options come from what is known about the theme. For a theme that Alola doesn't know, the app finds the names in its templates, without an
explanation.

The Pico themes are other people's work, and we haven't reviewed them. Their scripts run in the preview, and could send what it shows to
somewhere else. They can't get at the rest of the app.

### The settings in the app

Each setting is saved into `config/config.yml` as you change it. Your comments and all other lines stay. Readers see it after you publish.

- **Title, address, language and menu.** Give the address as soon as you know it, as the feed and the sitemap need it.
- **Dates.** Choose how they look, such as 24.12.2026 or 24 December 2026. Some themes write dates in their own way, and the app says so.
  [More on dates](#my-dates-look-wrong).
- **Extras** are the [plugins](#plugins) that Alola does the work of, such as the feed, tags and the search. Turn them on or off. Other plugins of
  your site are listed, and aren't run.
- **Light or dark** is for the app alone.

**Security** has one switch, **Only what comes from your own site**. With it, your readers' browsers refuse scripts, styles, fonts and frames from other
websites. Pictures aren't affected. It is [the strict setting](#the-strict-setting), `strict` under `alola_security`.

- When you turn it on, the app first looks through your site. If nothing would stop, it is on at once.
- If something would, you see a list of it, with the page or the file of the theme. Nothing has changed yet. Press **Allow** beside what you want to
  keep, such as a video, and then **Turn it on**.
- Some things can't be allowed, such as a script that stands in the page itself. The list says what to do about them. **Turn it on anyway** leaves
  them stopped.
- **See what is stopped** shows the list again later. **Allowed from elsewhere** has the websites that you allowed, and **Take out** removes one.

It works on any web host. A few basic rules, such as that no other website can show yours in a frame, can only come from the web server. `alola serve`
sends them by itself. For finished pages, [give your web host these lines](#for-plain-files).

### Nothing gets lost: safety copies and the bin

- **Safety copies.** When you stop typing for a second, the app keeps a copy of what isn't saved. If the browser or the computer stops, it offers
  the text when you open the page again. Saving removes the copy.
- **Changed by another program.** If the file has changed since you opened it, the app doesn't write over it. You see both texts, and keep
  yours, the other one, or both as two drafts. One that you don't keep goes into the bin.
- **The bin.** What you delete goes into the bin, and **Put back** gets it out. It is at the bottom of the list of your posts. Alola never
  empties it. A page that was online stays online until you publish. Text that wasn't saved before its page went away is in the bin too, and
  **Make the page again** brings it back.

There is no list of older versions. [How to get an older text back](#questions-and-answers) is among the questions.

### Publish your site

The first time, the app asks where your site should go. You can change that later in Settings.

| | For | You need |
|---|---|---|
| **To my own server or web host** | A server or a host with SFTP | Its name, your user name, the folder, and an SSH key |
| **To GitHub** | A site in a Git repository, such as for GitHub Pages | Git, and a repository that you can push to |
| **Into a folder on this computer** | Any web host. You upload the files yourself | Nothing |

**SFTP.** The app uses `ssh` and `sftp` of your computer, with the key that these use, or another one that you name. Windows 10 and later, macOS and
nearly every Linux have both programs. The app never asks for a password. If your
key has a passphrase, load it into `ssh-agent` first. **How to give it to your server** shows the public part of the key, which your host wants.

- **Test the connection** checks the server, the key and the folder, one after the other, and sends nothing of your site. If a step fails, it says
  which one.
- The first time, it shows the server's fingerprint. Compare it with the one that your host gives. If it is another one later, the app stops and
  asks.
- The folder on the server has to be there already.
- **The finished pages** is right for nearly everybody: drafts and settings stay with you. **The site itself** is for a server that runs
  [`alola serve`](#running-a-site). Then drafts and settings go along.

**GitHub, or another place for Git.** The folder of your site has to be in a repository that has such a place already. The app commits only what is in
that folder, and pushes the branch that you are on. It never forces. If there is something newer in the other place, it asks you to run `git pull` first. The
whole site goes there, so **in a public repository everybody can read your drafts**. For GitHub Pages the app can add
[the file that makes the site](#publishing-plain-files).

**A folder.** The app writes the finished site there, and you upload what is in it. The folder has to be outside your site. The app only deletes
files there that it made itself.

Then **Publish** shows a page before it sends anything:

- what will change for readers, page by page. **Show what** has the old and the new text
- what is wrong, such as links that lead nowhere, as [`alola check`](#checking-a-site) finds it
- the drafts that stay with you. **Take it along** makes one ready
- **See the whole site first**, to walk through it as it will be

With SFTP, the new files go up beside the old ones and are swapped at the end. If the connection breaks before that, readers see the old site, and the
next time goes on from there.

**Posts with a date** can't put themselves online if your site is made of finished files. Keep the app open on that day, and press Publish. With GitHub
Pages the site can be made anew each morning, and `alola serve` shows the post by itself.

### Changed by hand

The app remembers each file as it left it. If one on the server is different now, somebody else has changed it: you with another program, your
web host, or the app on another computer. Then it sends nothing and asks:

- **Leave what is there alone:** these files stay, and the rest is sent. If your site still has its own version of such a file, it asks
  again the next time.
- **Put mine there:** your files take their place. What was changed there is gone.
- **Stop, and look at it later.**

It also asks before it removes a file that was there before the app and was the same as yours, if your site has it no longer. Leave it
alone once, and the app doesn't ask about it again.

All other files on the server that the app didn't put there and that your site doesn't have are left alone.

### Where the app keeps its own files

Safety copies, the bin, the originals of cleaned pictures, themes that you tried, and where to publish are kept outside your site:

| On | Folder |
|---|---|
| Mac | `~/Library/Application Support/Alola Admin` |
| Windows | `%LOCALAPPDATA%\Alola Admin` |
| Linux | `~/.local/state/alola-admin` |

Only your user can read it on a Mac and Linux. It has no passwords and no keys. `ALOLA_ADMIN_STATE` names another folder, with its whole path.

**This belongs to the place of your site's folder.** If you move or rename that folder, the app takes it for another site: the bin looks empty, and you
say again where to publish. So save all texts, and take what you need out of the bin, before you move it.

### Questions and answers

**Is it safe?** Only your own computer can reach the app, and no setting changes that. Each start has a new secret, and without it the app
answers nothing. Other websites can't use it. It doesn't protect you from other programs that run as your user, or from add-ons in your
browser. [SECURITY.md](../SECURITY.md#the-app) has the details.

**Does my text go anywhere?** Not before you publish, and then only to the place that you chose. The app has no account and counts nothing. Once a
day it asks GitHub for the number of the newest version, which you can switch off. It gets a theme from there when you try one. Two things aren't in its hands. A theme can load fonts or scripts from other
websites, in the preview too. And some browsers can send what you type to a spell checker, if you have turned that on.

**Why is it a program, and not a page on my server?** A page on the server needs a login, and a program behind it that can change the site. Those
have to be kept up to date, and others can attack them. With finished pages, your server has neither.

**Can two people write?** The app has no users and doesn't lock pages. Two people can each have the site on their computer and share it with Git.
Then `git pull` before you write, and publish when you are done. With SFTP, the app finds what the other one has published and
[asks](#changed-by-hand), but it doesn't bring those texts to you.

**Can I use my own editor as well?** Yes, any one. When you come back to the app, it shows what you saved there. If you have unsaved text in the app too, it
asks which one you want, and writes over nothing.

**Can I use it from another computer, or on a phone?** Not over the network: the app only answers the computer it runs on. You can install it on
another computer and share the site's folder with Git. There is no app for phones.

**My host only has FTP, or wants a password for SFTP.** Choose **Into a folder on this computer**, and upload what is in it with the program that you use
for that. If your host offers SFTP with a key, take that. FTP without encryption sends your password so that others on the way can read it.

**How do I add a contact form?** Alola has none, as a form needs a program that receives it. You can put your mail address into a page:
`[Write to me](mailto:me@example.com)`. Or use a form service, which gives you some HTML to paste into the page. What people write
then goes to that service first.

**How do I get back an older text?** If you deleted the page, look into the bin. If you changed and saved it, **Show what** on the Publish page still has the
text as you last published it, until you publish again. With Git you have every version that was committed. Otherwise you need a backup, such as
Time Machine or File History.

**How do I move to another computer?** Copy the folder of the site, install the app there, and open the folder. Then say where to publish. The
app compares the files that are there already: those that are the same are fine, and for others it [asks](#changed-by-hand). The bin and safety
copies stay on the old computer. Keep the old SSH key, or give your server a new one.

**My post isn't online.** Saved isn't published: press Publish. If it still isn't there, look whether it says Draft or has a date to come. If you
publish into a folder, the files have to be uploaded too.

**The connection test fails.** It names the step:

| Step | Look at |
|---|---|
| The server | The name, without `https://` and `sftp://`. The port. Whether your host has turned SFTP on |
| The key | Whether the host has the public part of it. The user name. Whether a key with a passphrase is in `ssh-agent` |
| The folder | Whether it is there. Some hosts start in the web folder, others above it. Whether you can write into it |

**My photo got smaller.** That is [meant](#pictures). Add it again with **Keep it as large as it was**.

**The options of my theme are gone.** You have another theme now, and each has its own. The old ones are still in the files, and come back with the
old theme.

## Moving off PHP

    alola convert --root /var/www/notes --out /srv/notes

This copies the sources of the site. From then on you edit the copy, and use `alola serve` or `alola build` with it.

**It leaves behind** `plugins/`, `vendor/`, `index.php`, Composer's files, all PHP, version control, and what isn't a `.yml` file in
`config/`. It names what it left out and which plugins you lose:

    note: these plugins are lost, with all that they add to the site: PicoMailForms
    note: these look private, and are in the copy too. The copy is for you, and not for a web host: backup/
    note: PHP files aren't in the copy, and what they do is lost: contact.php
    note: keep the new file config/alola.yml. With it, Alola does the work of these plugins itself: PicoRobots

**It checks itself.** Alola makes every page from both folders. If one differs, you get an error and no copy.

What that can't check is whether Alola makes the same page as Pico. So:

1. Run `alola serve --root /srv/notes` and read the warnings.
2. Compare the pages with the old site, above all one for each template, and lists sorted by date.
3. Look for what the lost plugins and PHP files did: forms, search, redirects, sign-ins.
4. Go through `.htaccess`. It is copied, but Alola only follows what closes files. Move redirects and headers to your web server.

Don't upload the copy itself. It has your settings and drafts in it.

## Running a site

    $ alola serve --root /srv/notes --listen 127.0.0.1:8080
    Serving /srv/notes on http://127.0.0.1:8080/

The default is `127.0.0.1:8080` and the current folder. Changes to pages, settings and templates show without a restart, usually after
a second or two. If a change breaks the settings or a template, the last version that worked stays, and the log says why. On a network
disk, edits made on another machine take some seconds.

**Before you make it public:** plain files are the safer choice so far. `alola serve` has no HTTPS and no limits for slow or very
many visitors, so it always needs a web server in front, as in the examples below. Set `base_url` in `config/config.yml` too, such as
`base_url: https://example.com/`. Without it, the links in your pages have whatever host a visitor's request names, and a cache could
show those links to others.

**If a page is broken,** visitors only see that it can't be shown, and the log says why. You see it on the page as well if you started
`alola serve` in a terminal and open the site on the same computer, as `127.0.0.1` or `localhost`, without a web server in between.

### What your web server has to send

`alola serve` sends pages, `assets/` and the active theme. It doesn't send anything else in the site's folder, such as `images/`
or `favicon.ico`, which Pico's web server did. It names them at the start:

    warning: files in the site's own folder aren't sent, but Pico's web server sends them: backup/, cv/, favicon.ico, images/ (hint: let a web server in front send them, or move them to assets/. Their addresses change then, so links to them have to change too: /images/a.jpg becomes /assets/images/a.jpg)

In the examples, the web server sends just the ones you list. Everything else goes to Alola, so `config/` and `content/` can't be
reached. In the folders you list, they refuse names that start with `.` (but for `.well-known`), PHP, YAML, Twig and Markdown files,
SQL dumps, and copies that end with `~`, `.bak` or `.old`. An `.htaccess` in there doesn't count any more, so list no folder that has
something else private in it.

Alola answers no range requests. Browsers want those for films, so if you have some in `assets/`, list that folder as well.

### nginx

    server {
        listen 80;
        server_name example.com;
        root /srv/notes;

        # Smaller to send. HTML always is one of them.
        gzip on;
        gzip_types text/css text/javascript application/javascript application/json application/xml image/svg+xml;

        # What Alola doesn't send. Nothing else in /srv/notes can be reached.
        location ~ ^/(images|cv)/ {
            disable_symlinks on from=$document_root;
            location ~* /\.(?!well-known/)|\.(php[0-9]?|phtml|phar|ya?ml|twig|md|sql)([.~]|$)|(~|\.bak|\.old)$ {
                return 404;
            }
        }
        location = /cv { return 301 /cv/; }
        location = /favicon.ico { }

        location / {
            proxy_pass http://127.0.0.1:8080;
            proxy_set_header Host $host;
            proxy_set_header X-Forwarded-For $remote_addr;
            proxy_intercept_errors on;
            error_page 500 502 503 @sorry;
        }
        location @sorry {
            default_type text/plain;
            return 503 "Something went wrong. Please try again soon.\n";
        }
    }

### Apache

This needs `mod_proxy`, `mod_proxy_http`, and for `DEFLATE` `mod_filter` and `mod_deflate`.

    <VirtualHost *:80>
        ServerName example.com
        DocumentRoot /srv/notes

        <Directory /srv/notes>
            Options None
            AllowOverride None
            Require all granted
            <FilesMatch "(?i)^\.|\.(php[0-9]?|phtml|phar|ya?ml|twig|md|sql)([.~]|$)|(~|\.bak|\.old)$">
                Require all denied
            </FilesMatch>
        </Directory>
        <DirectoryMatch "^/srv/notes/(.*/)?\.(?!well-known(/|$))">
            Require all denied
        </DirectoryMatch>

        # Smaller to send.
        AddOutputFilterByType DEFLATE text/html text/css text/javascript application/javascript application/json application/xml image/svg+xml

        ProxyPreserveHost On
        # What Alola doesn't send. Nothing else in /srv/notes can be reached.
        ProxyPass /images !
        ProxyPass /cv !
        ProxyPass /favicon.ico !
        ProxyPass / http://127.0.0.1:8080/

        ProxyErrorOverride On 500 503
        ErrorDocument 500 "Something went wrong."
        ErrorDocument 503 "Please try again soon."
    </VirtualHost>

### HTTPS and subfolders

Alola doesn't know about HTTPS. Without `base_url` in `config/config.yml`, the links in your pages start with `http://`:

    base_url: https://example.com/

For a site in a subfolder, name that too, as in `https://example.com/notes/`. Alola then answers at `/notes/about`, so pass the
path on as it is.

### systemd

`/etc/systemd/system/alola.service`:

    [Unit]
    Description=Alola for example.com
    After=network.target

    [Service]
    ExecStart=/usr/local/bin/alola serve --root /srv/notes --listen 127.0.0.1:8080
    DynamicUser=yes
    ProtectSystem=strict
    ProtectHome=yes
    NoNewPrivileges=yes
    MemoryMax=512M
    Restart=on-failure

    [Install]
    WantedBy=multi-user.target

Then:

    systemctl enable --now alola
    journalctl -u alola -f

It runs as a user of its own, which has to be able to read the site. `ProtectHome` hides `/home`. `MemoryMax` keeps a faulty page from
taking the memory of everything else on the server. Each site needs its own process and port.

## A new blog

    alola new my-blog
    alola serve --root my-blog

The folder has to be new or empty. Open <http://127.0.0.1:8080/> and change the files; the page shows it after a reload.

- `config/config.yml` has the name, the menu, the date format and what is switched on, each with a comment
- `content/blog/` has the posts. The two in it say how to write one
- `content/tags/` has a page for each tag, and `content/search.md` is the search
- `themes/slipway/` is the look, and `assets/` has the pictures

It is an ordinary Pico 2.1 site. With Pico, the feed, the sitemap, the tags and the search need the plugins.

### A new post

    alola post "My new post" --root my-blog

This makes `content/blog/my-new-post.md` and says which address the post will have. The file has the title, today's date by the site's
`timezone`, and the `Template` that the other posts in the folder have, if it is the same for all. It never overwrites a file.

- Posts go into `content/blog/`. If the site has no such folder, they go into the only one that has pages with a date. If there are
  several, Alola names them and you choose
- `--in news` puts the post into `content/news/`, and `--in .` into `content/` itself
- The name of the file is the title in small letters, with `-` between the words. You can change it, and the address changes with it

### Another theme

    alola theme
    alola theme moonlight --root my-blog

The first lists the [themes that work](themes.md), with their authors and licences, and says which one the site has. First come twelve that
are made for Alola: they work with any blog, and need no settings. The others are made for Pico, by other people. The second command gets a
theme from its place on GitHub, puts it into `themes/`, and changes the setting `theme`. It also says how to go back, as the old theme stays.
A theme that is in `themes/` already, such as your own, can be named in the same way, and then nothing is fetched.

- **The Pico themes are other people's work, and we haven't reviewed them.** A theme can put scripts into your pages, also from other
  websites, and visitors run those. Where no licence is stated, ask the author before you use it for more than a look
- You get the files that we tried with Alola, and each is compared with its SHA-256. Later changes of the author aren't in them.
  Alola runs none of these files itself
- If the site's front page can't be made with the theme, the settings stay as they are. It also names the
  templates that your pages ask for and the theme lacks. Such pages are shown as ordinary ones, so lists of posts or tags may be missing
- Many Pico themes want settings of their own, such as links for the menu. The README of the theme says which
- If `themes/` has a folder with that name and other files in it, nothing is changed. Rename your folder first
- Only the value of `theme` changes in the settings, and your comments stay. If that line has an unusual form, Alola names it and you change
  it by hand
- It needs `curl`, which Windows 10, macOS and nearly every Linux have
- Don't use `sudo` for a site that isn't root's: Alola refuses that, as others could then make root change any file. As the owner of the
  site, it is `sudo -u OWNER alola theme NAME`

### Your first theme

A theme is a folder in `themes/`, which the setting `theme` names. The smallest one is two files, `pico-theme.yml` with `api_version: 3`
and `index.twig`:

    <!DOCTYPE html>
    <html lang="en">
    <head><meta charset="utf-8"><title>{{ meta.title }}</title></head>
    <body>
    {% for page in pages if page.title and not page.hidden %}<a href="{{ page.url }}">{{ page.title }}</a> {% endfor %}
    <main>{{ content }}</main>
    </body>
    </html>

`Template: post` in a page's header takes `post.twig` in its place. Put the frame into `layout.twig`, and let the others begin with
`{% extends "layout.twig" %}`, as in `themes/slipway/`. Good to know:

- `{{ theme_url }}/style.css` and `{{ assets_url }}/a.png` are the addresses of files. `base_url` has no `/` at its end
- `{{ page.date_formatted }}` is a date as the setting `date_format` writes it, and `{{ meta.date_formatted }}` that of the page being
  shown. The filter `date` has a form of its own, and the setting doesn't count there
- `{{ 'about'|link }}` is the address of a page. `'blog'|link` works for `content/blog/index.md`, and `'feed'|link` for the feed
- `pages('blog')` gives the pages in that folder, without its own `index.md`. `|reverse` turns them round
- the feed wants the site's order oldest first: `pages_order_by: date` with `pages_order: asc`
- settings under `theme_config` are `config.theme_config.menu` and so on
- a header of your own, such as `Image`, needs a name in `pico-theme.yml` to be `meta.image`: `meta: { Image: image }`
- `Image: "%assets_url%/a.png"` keeps its placeholder until the template says `{{ meta.image|url }}`
- with `Tags`, `meta.tags` is a list for the page that is shown, and text for the others, if PicoTags is on

## Checking a site

    alola check --root my-blog

This makes all pages, writes none of them, and says what a visitor would find wrong:

    /about (content/about.md)
      the link to /blgo leads nowhere: change it, or make the page content/blgo.md
      the picture /assets/boat.png isn't there: put the file there, or change the address

    2 things to look at in 10 pages.

It finds links and pictures in the site that lead nowhere, pictures without an `alt`, pages without a title, dates that can't be read,
templates that the theme lacks, and pages that can't be shown. What is wrong on several pages is said once, as it is most likely in the theme.

`alola check --strict` also says what [the strict setting](#the-strict-setting) would stop, before you turn it on.

It doesn't try links to other websites. It takes the site as `alola build` does, so it doesn't notice files outside `assets/` that
[`alola serve` doesn't send](#what-your-web-server-has-to-send).

The exit status is 0 if nothing is wrong, 1 if there is something or the site can't be read, and 2 for a wrong command.

## Publishing plain files

    alola build --root /srv/notes --out /srv/www/notes-new --address https://example.com/

Each page is a folder with an `index.html`: `/about` becomes `about/index.html`. Links are relative, so the folder works anywhere, also
from a subfolder. Web servers redirect `/about` to `/about/`. Old addresses of the form `/?about` now show the front page.

**`--address`** gives the final address, with the subfolder if there is one. These need it:

- `404.html`, which hosts show at any depth. Without the address, its styles and links only work at the top
- `robots.txt`, `sitemap.xml` and the feed. Without the address they are left out
- canonical links and previews for sharing

**404 pages.** `404.html` comes from `content/404.md`, or is a plain one if there is none. Many hosts take it by themselves; Apache and
nginx have to be told. Only the one at the top is made, and not a `404.md` in a folder.

**GitHub Pages**, if your site is in a repository on GitHub: [`github-pages.yml`](github-pages.yml) makes the site and puts it online
each time you push a change to `main`. You need no server and no Alola on your computer.

1. Copy the file into your repository as `.github/workflows/pages.yml`.
2. On GitHub, open Settings, then Pages, and choose "GitHub Actions" as the source.
3. Push a change. A minute or two later the site is at `https://YOUR-NAME.github.io/YOUR-REPOSITORY/`, or at your own address if
   you have set one there. The file finds out the address by itself.

On GitHub's free plan the repository has to be public, so anyone can read all of it, also drafts and older versions. Keep nothing
private in it.

For [posts with a date in the future](#scheduledposts), take out two `#` in the file, and the site is made anew each morning.

**In a script,** `--report FILE` writes pages, skipped pages and notes as JSON. The status is 0 if there is an export, even if pages
are missing, 1 if there is none, and 2 for a wrong command. `--out` won't write into a full folder, so build into a new one and
swap.

Apache:

    <VirtualHost *:80>
        ServerName example.com
        DocumentRoot /srv/www/notes
        ErrorDocument 404 /404.html

        <Directory /srv/www/notes>
            Options None
            AllowOverride None
            Require all granted
        </Directory>

        # Only if you have a feed
        <Location /feed/>
            ForceType application/rss+xml
        </Location>
    </VirtualHost>

nginx:

    server {
        listen 80;
        server_name example.com;
        root /srv/www/notes;
        error_page 404 /404.html;

        # Only if you have a feed
        location = /feed/index.html {
            types { }
            default_type application/rss+xml;
        }
    }

In a subfolder, the error page is `/notes/404.html`.

## Security headers

A web server can tell browsers what to refuse. Alola knows two levels.

**The first level** is for every site. `alola serve` sends it with each answer:

| Header | What it does |
|---|---|
| `Content-Security-Policy: object-src 'none'; base-uri 'self'; frame-ancestors 'self'` | Other websites can't show yours in a frame. No `<object>` and `<embed>`. A `<base>` can only lead to your own site |
| `X-Content-Type-Options: nosniff` | Browsers take a file only for what it is |
| `Referrer-Policy: strict-origin-when-cross-origin` | Other websites see that a visitor came from your site, but not from which page |

If you have set `base_url`, that address counts as your own site too. None of the [themes that work](themes.md) loses anything. If a page of
yours has an `<object>` or `<embed>`, `alola check` names it: use an `<iframe>` or a link.

### The strict setting

With it, scripts, style sheets, fonts and frames only come from your own site, and nothing runs that stands in the page itself. So text that
somebody sneaks into a page can do less. It is off until you turn it on, as most Pico themes load something from elsewhere. The
themes made for Alola and the blog of `alola new` need nothing from elsewhere.

In [the app](#the-settings-in-the-app) it is a switch, under Settings, Security. In a terminal, first see what would stop working:

    alola check --strict

It names the page or the file of the theme, with the line, and says what to do:

    /film (content/film.md)
      line 5: the strict setting stops the frame from www.youtube-nocookie.com: allow it with `frames: www.youtube-nocookie.com`, or link to it instead

Then turn it on in `config/config.yml`, with the names that you want to allow:

    alola_security:
        strict: true
        frames: [www.youtube-nocookie.com]
        styles: [fonts.googleapis.com]
        fonts: [fonts.gstatic.com]

| Name | What it allows |
|---|---|
| `strict` | `true` turns it on, `false` or no line turns it off |
| `scripts` | Scripts from these websites. Each can then do on your pages what it likes |
| `styles` | Style sheets |
| `fonts` | Fonts. Those that stand in your own style sheets are always allowed |
| `frames` | Pages in an `<iframe>`, such as videos and maps |

- A name is that of a website, without what comes after it. `*.example.com` stands for all names below `example.com`.
- Pictures, films and sound can come from anywhere, and forms can go anywhere.
- What stands in the page itself can't be allowed: `<script>` and `<style>` with text in them, `onclick` and the like, and links with
  `javascript:`. Put it into a file. `style="…"` in a tag works, as tables in Markdown need it.
- Alola's own additions work with it: the search in plain files, redirects, the table of contents and all other plugins.
- `alola check` can't see what a script does once it runs. If it loads something from elsewhere, only the browser says so, in its console.

### With a web server in front

Don't send the same header twice. For `alola serve`, set nothing for these three in your web server, and all is well. If two
`Content-Security-Policy` headers arrive, browsers follow both, so the stricter one wins each time. Nothing gets less safe, but you can't
allow anything that way. To send one of your own instead, take Alola's away first. In nginx, in the `location` with `proxy_pass`:

    proxy_hide_header Content-Security-Policy;
    add_header Content-Security-Policy "object-src 'none'; base-uri 'self'; frame-ancestors 'self' https://intranet.example.com" always;

In Apache, `Header set` puts yours in its place. `Header always set` doesn't, and both would arrive:

    Header set Content-Security-Policy "object-src 'none'; base-uri 'self'; frame-ancestors 'self' https://intranet.example.com"

Of two `Referrer-Policy` headers the last one counts, and two with `nosniff` say the same. An `X-Frame-Options` of your web server does no harm: browsers leave it aside, as the policy says who may frame the site.

### For plain files

`alola build` can't send headers. Your web host does, so tell it. nginx, inside `server`:

    add_header Content-Security-Policy "object-src 'none'; base-uri 'self'; frame-ancestors 'self'" always;
    add_header X-Content-Type-Options "nosniff" always;
    add_header Referrer-Policy "strict-origin-when-cross-origin" always;

A `location` with an `add_header` of its own doesn't get these, so repeat them there.

Apache, inside `<VirtualHost>` or in an `.htaccess`. It needs `mod_headers`:

    Header always set Content-Security-Policy "object-src 'none'; base-uri 'self'; frame-ancestors 'self'"
    Header always set X-Content-Type-Options "nosniff"
    Header always set Referrer-Policy "strict-origin-when-cross-origin"

Hosts such as Netlify and Cloudflare Pages read a file `_headers` at the top. Put it into your site's folder, and `alola build` takes
it along:

    /*
      Content-Security-Policy: object-src 'none'; base-uri 'self'; frame-ancestors 'self'
      X-Content-Type-Options: nosniff
      Referrer-Policy: strict-origin-when-cross-origin

**With the strict setting,** `alola build` writes the rules into each page as a `<meta>` tag. That works on any host, also on GitHub Pages,
which sends no headers of yours. The lines above are still good, as a page can't say itself who may frame it.

Two kinds of files don't have the tag: your own HTML files, which are copied as they are, and pages whose template has no `<html>`, `<head>`
or `<body>`. For these the host has to send the strict rules. Put this in place of the first `Content-Security-Policy` above, in one line:

    script-src 'self'; style-src 'self'; font-src 'self' data:; frame-src 'self'; style-src-attr 'unsafe-inline'; object-src 'none'; base-uri 'self'; frame-ancestors 'self'

Add the names that you allow after the `'self'` of their kind, as `script-src` for `scripts`, `style-src` for `styles`, `font-src` for `fonts`
and `frame-src` for `frames`. The page and the header both count, so a name has to be in both. An SVG with a `<style>` in it that is opened by itself
loses its colours with this header; as a picture in a page it keeps them.

## Plugins

Alola runs no PHP, so it runs no plugins. It does the work of some itself, in `alola serve` and `alola build`:

| Plugin | Gives | Needs |
|---|---|---|
| PicoRobots | `/robots.txt`, `/sitemap.xml` | Nothing. Reads its settings and the page header `Sitemap` |
| PicoXMLSitemap | `/sitemap.xml` | Nothing |
| RssMaker | `/feed`, an RSS feed | Pages with a `Date`. In `plugins/`, also `RssMaker.enabled: true` |
| Pagination (rewdy) | Lists in parts: `paged_pages`, `/page/2` | Pages with a `Date`, and a theme that uses it |
| PicoTags (PontusHorn) | The headers `Tags` and `Filter`, `apply_tag_filter`, `get_all_tags()` | A theme that uses them |
| PicoExcerpt | `page.excerpt`, the first words of each page | `PicoExcerpt.enabled: true`, or its name in `alola_plugins` |
| PicoParsePagesContent | `page.content`, the HTML of each page | The same |
| PicoFilePrefixes | `/blog/hello` for `content/blog/20160707.hello.md` | Nothing. Reads its settings |
| PicoSearch (PontusHorn) | `/search/words`, `/blog/search/words`, `apply_search`, `search_terms` | `search.md` and its template |
| TableOfContents (iridescent-dev) | `[toc]` in a page, `toc` in a template: a list of the page's headings | Nothing. Reads its settings and the page header `TOC` |
| PicoPagesList (nliautaud) | `nested_pages`, and the filters `navigation`, `exclude` and `only` | A theme that uses them |
| at_navigation (ahmet2106) | `at_navigation.navigation`, a nested menu | An old theme that uses it. Reads its settings |
| pico_categories_page (julindra) | `pico_categories_page`, all pages with a `Category` in their header | A theme that uses it |
| PicoPagesImages (nliautaud) | `images`, the pictures in the folder of the page | Pictures in `images/`. Reads its setting |

In an export, the first three need `--address`.

**On.** If the plugin is in `plugins/` and Pico would run it, there is nothing to do. Without the plugin, name it in any `.yml` file in
`config/`. This is what `alola convert` does for you:

    alola_plugins: [PicoRobots, RssMaker]

**Off.** This counts for both ways:

    PicoRobots.enabled: false

`PicoDeprecated.enabled: false` switches off those in `plugins/` too, as in Pico, but not those in `alola_plugins`.

A file of your own, such as `robots.txt` in the site's folder, always wins. `alola build` takes it along; for `alola serve`, your web
server has to send it.

### PicoRobots

    PicoRobots:
        robots:
            - user_agents: BadBot
            - disallow: [/drafts/, /tmp/]
              allow: /drafts/ok
        sitemap:
            - url: https://other.example/
              changefreq: weekly
              priority: 0.3

As in the plugin, a rule with neither `disallow` nor `allow`, or with an empty list, closes the whole site. Alola warns if that
shuts out all search engines. `allow: /` lets them in.

A page can say more in its header, or stay out with `Sitemap: false` or `Robots: noindex`:

    Sitemap: { lastmod: 2026-12-02, changefreq: monthly, priority: 0.8 }

Different from the plugin: hidden pages aren't listed; there is no `lastmod` from the file's time; `robots.twig` and
`sitemap.twig` of the theme aren't used.

### PicoXMLSitemap

It lists every page that visitors can get and that isn't hidden, with its `Date` as `lastmod`. If PicoRobots is on too, this
sitemap is the one you get.

### RssMaker

Each entry has the title, `Description` and date, and no text. The order is that of the site, reversed, so for the newest first set
`pages_order_by: date`. In an export the file is `feed/index.html`, which hosts send as HTML; the
[examples above](#publishing-plain-files) mend that. Feed readers may show old entries once more after an export, as the addresses
now end in `/`.

### Pagination

The variables, settings and addresses are those of [rewdy/Pico-Pagination](https://github.com/rewdy/Pico-Pagination):

    {% for page in paged_pages %}
      <h3><a href="{{ page.url }}">{{ page.title }}</a></h3>
    {% endfor %}
    {% if prev_page_url %}<a href="{{ prev_page_url }}">Newer</a>{% endif %}
    {% if next_page_url %}<a href="{{ next_page_url }}">Older</a>{% endif %}

`pagination_limit: 10` in `config/` changes how many there are on a page. An export has each `page/2` that something links to.

A page with `Hidden: true` and a `Date` is in the list, as with the plugin; `{% if not page.hidden %}` leaves it out.

Different from the plugin: drafts aren't in the list, a number that is too high is a 404, and a page of yours at such an address wins. Not covered: the filter
`paginate`, which other plugins have, and folders called `pagination`, which hold older versions.

### PicoTags

As in [PontusHorn/Pico-Tags](https://github.com/PontusHorn/Pico-Tags), pages have `Tags: blog, pancakes`, and a page with
`Filter: blog` lists those with that tag:

    {% for page in pages|apply_tag_filter if page.title %}
      <a href="{{ page.url }}">{{ page.title }}</a>
    {% endfor %}

An address such as `/tags?tag=blog` works with `alola serve`. Plain files can't have it, and a note says so: make a page with
`Filter` for each tag.

Different from the plugin: `get_all_tags()` has no tags that only hidden pages have. Not covered: versions from before 2020, which
changed `pages` itself.

### PicoSearch

As in [PontusHorn/Pico-Search](https://github.com/PontusHorn/Pico-Search), `content/search.md` has `Template: search`, and
`search.twig` shows what was found:

    {% if search_terms %}
      {% for page in pages|apply_search %}
        <a href="{{ page.url }}">{{ page.title }}</a>
      {% else %}
        Nothing found for {{ search_terms|e }}.
      {% endfor %}
    {% endif %}

Keep the `|e`: a theme without `api_version: 3` prints text as it is, and these are words of visitors.

The settings `search_excludes` and `PicoSearch.low_value_words` count. A form with a field `q` gets its answer at once, without the
plugin's redirect.

Different from the plugin: hidden pages are never found, nor are pages that an `.htaccess` closes. A search would give their words away.
The headers of all other pages are searched as in the plugin, so visitors can find out which words are in a page's headers.

Not covered: versions from before 2020, and mwgg's plugin with the same name.

**In plain files** the visitor's browser searches, and what a visitor looks for stays there. There is nothing to set up. `alola build`
and the web page add a script, `alola-search.js`, and a list of all words next to each search page, `search/alola-search.json`. A form
with a field `q` and links such as `/search/words` lead there. The list is loaded only when somebody searches. For 1,000 posts of 400
words it has about 2 MB, which most hosts send compressed, and a note names it if it is larger than 1 MB. `search_excludes` makes it
smaller.

The same pages are found in the same order as with `alola serve`, but:

- The results are a plain list, and not what your template makes of them. In a page without words, `search_terms` is empty, so test
  it as above.
- The list stands at the end of `<main>`, or else of the page. For another place, put an element with `id="alola-search"` there. What
  is in it goes when somebody searches. For your style sheet, the list is `ol.search-results`, and the line above it `.search-status`.
- Hidden pages are never found. Nor are words that only the header has, but for `Title`, `Description`, `Author`, `Date`, `Tags` and
  `Category`, and without the comments beside them and the quotation marks around them. **Everybody can read the list**, and it has all other words of a page's file, also those of comments.
- An old address such as `/search/words` only leads to the search with `--address`, and if the host shows `404.html`.
- The script's own words are English. It needs JavaScript and a web server: files that are opened from a disk can't search, and the
  page says so. It works with [the strict setting](#the-strict-setting). In a `Content-Security-Policy` of your own, `script-src 'self';
  connect-src 'self'` is enough.

### PicoExcerpt and PicoParsePagesContent

As in Pico, both are off until a setting switches them on. The first brings the second along.

    PicoExcerpt.enabled: true
    excerpt_length: 30

A theme then has the first words of each page, 50 if nothing is set, and `&hellip;` if there are more. As with the plugin, that is
HTML, so a theme that escapes text needs `raw`:

    {% for page in pages %}
      <h3>{{ page.title }}</h3> <p>{{ page.excerpt|raw }}</p>
    {% endfor %}

Not covered: where several pages with footnotes are shown together, their numbers can differ from Pico's.

### PicoFilePrefixes

Pages lose what is before the first `.` in their file's name from their address, in `content/blog/` and all below if nothing is set.
Of two with the same address, the higher prefix gets it. For other folders, as in Pico:

    PicoFilePrefixes:
        recursiveDirs: [blog, showcase]
        dirs: [misc]

`dirs` leaves out folders below, and `.` in `recursiveDirs` stands for all. The long address goes on working in `alola serve`. An
export only has the short one, and links lead there. Not covered: with two prefixes, as in `1.2.hello.md`, only `/blog/2.hello` works.

### TableOfContents

As in [iridescent-dev/pico-toc-plugin](https://github.com/iridescent-dev/pico-toc-plugin), a line `[toc]` in a page becomes a list
of its headings, and `{{ toc }}` in a template is the same list. This goes in `config/`, or in the header of one page:

    TOC:
        min_level: 2
        style: numbers
        heading: Contents

The other settings are `min_headers` (2), `max_level` (5) and `tag` (`ol` or `ul`). A theme takes the style sheet from
`{{ plugins_url }}/TableOfContents/style.css`. It is Alola's own there, so if you have changed the plugin's, put yours into the theme.

As with the plugin, the list ends early if a page starts below its highest level, or goes from `#` to `###` and only then to `##`.

### PicoPagesImages

As in [nliautaud/pico-pages-images](https://github.com/nliautaud/pico-pages-images), the page `content/trip/paris.md` has the pictures
in `images/trip/paris/`, and `content/trip/index.md` those in `images/trip/`:

    {% for image in images %}
      <img src="{{ image.url }}" alt="{{ image.name }}" width="{{ image.width }}" height="{{ image.height }}">
      {{ image.meta.title }}
    {% endfor %}

What `image.meta` has comes from a file such as `beach.jpg.meta.yml` next to `beach.jpg`. There are `image.path`, `image.ext` and
`image.size` too. `images_path: assets/photos` in `config/` names another folder. `alola serve` only sends pictures below `assets/`
itself, so a folder there saves you a rule for your web server. JPEG, PNG and GIF are found, as in the plugin.

Different from the plugin: a picture without a `.meta.yml` has none, and not that of the one before. A folder, picture or `.meta.yml`
that is a link to outside the site is left out, and a warning names it.

### PicoPagesList

As in [nliautaud/pico-pages-list](https://github.com/nliautaud/pico-pages-list), a theme prints all pages as a list, nested like their
folders:

    {{ nested_pages|navigation }}
    {{ nested_pages|exclude('blog/', 'about')|navigation }}
    {{ pages|only('blog/')|navigation }}

The items have the classes `is-page` or `is-directory`, `has-childs`, `is-current` and `is-active`, and their own name. A template can go
through `nested_pages` itself, and finds the pages of a folder in `_childs`. Titles go into the HTML as they are, as with the plugin.

Different from the plugin: the page of a folder always gets `is-current`, whatever the order of the pages is.

### at_navigation

As in [ahmet2106/pico-navigation](https://github.com/ahmet2106/pico-navigation), `{{ at_navigation.navigation }}` in an old theme prints
all pages as a nested menu. In new themes PicoPagesList does more. The settings go into a `.yml` file:

    at_navigation:
        id: menu
        class: nav
        exclude:
            single: [about]
            folder: [drafts]

`class_li`, `class_a` and `activeClass` count too. As with the plugin, pages are in the order of their titles, and those with others
below come last. Different from the plugin: hidden pages are left out.

### pico_categories_page

As in [julindra/pico_categories_page](https://github.com/julindra/pico_categories_page), a page has `Category: My story` in its header,
and a theme has the addresses of all such pages:

    {% for category, pages_of_it in pico_categories_page %}
      <h4>{{ category }}</h4>
      {% for title, url in pages_of_it %}<a href="{{ url }}">{{ title }}</a>{% endfor %}
    {% endfor %}

Both are in the order of the alphabet. `meta.category` and `page.category` are there too. Of two pages with the same category and
title only the last is listed, as with the plugin. Pages that are hidden and drafts aren't listed, as otherwise visitors would see
their titles.

### All others

They are named and left out. The site works without what they add. If a theme uses a filter, function or tag of a plugin, the pages
with that template give an error. A variable from a plugin is just empty, with no error, so look for gaps in the page.

**PicoAuth and PicoUsers:** nobody has to sign in any more, so the pages behind them are open to everybody, in all four ways to use
Alola. A line says so each time. Take such pages out, or put a password on them in your web server.

PicoDeprecated is named as well, but [old themes](#themes) work without it. Plugins for older Pico and an old `config.php` don't.

## More than Pico

These are Alola's own. Each is off unless the setting names it, in the same list as the plugins above:

    alola_plugins: [Redirects, ScheduledPosts, SmallerPictures, RelatedPosts, ReadingTime]

With PHP and Pico, the site has none of them. So a page that waits for its date shows there at once.

### Redirects

Old addresses that lead to new ones. A page can name its own old addresses in its header, with a `,` between them:

    Aliases: 2016/hello, old/hello.html

All others go in `config/`, also for other sites:

    Redirects:
        /old/page: /new/page
        /shop: https://shop.example/

`alola serve` answers with a 301. An export has a small page at the old address that sends visitors on, with a canonical link for search
engines. A page or file of the site at an old address comes first, and what goes round in a circle is left out. A line says so.

Not covered: old addresses with a `?`, patterns for many addresses at once, and folders for files such as `assets/`.

### ScheduledPosts

    Date: 2027-01-05 09:00

A page with a date in the future isn't there until then: no address, and nothing in lists, the feed, the sitemap, search or tags. The
setting `timezone` counts, and a date without a time means midnight. A page is left out too, with a warning, if its
date can't be read or is only a number, as in `Date: 2027`, or if the header is written another way, such as `DATE:`.

`alola serve` shows the page when its time comes. Plain files can't, so `alola build` says how many pages it left out and when the next
one is due: make a new export then. Not covered: files that belong to such a page, such as its pictures, are there from the start.

### SmallerPictures

For exports only, with the command and on the web page. A JPEG or PNG in an `<img>` that is a good deal wider than 1600 pixels, by a
quarter or more, gets a smaller version, such as `photo-1600.jpg` for `photo.jpg`, and the page shows that one. For another width:

    SmallerPictures:
        width: 1200

The original stays, and links to it lead to it as before. Photos keep the right way up and their colours, and the smaller version has no
place or camera in it. A picture that can't be read, or is so long or large that this takes too much memory, is shown as it is, with a
note.

A phone's photo takes a fifth of a second, on the web page twice that. The web page stops after two minutes of this and says so. If your
theme doesn't limit how wide pictures are, they now show at the smaller size.

Not covered: pictures in style sheets, in `srcset` or `data-src`, moving pictures, those with colours for printing, and other kinds such
as WebP. `alola serve` sends pictures as they are.

### RelatedPosts

`related_pages` has the pages that share the most `Tags` with the one being shown, the newest first among equals:

    Tags: rust, blog

    {% for page in related_pages %}
      <a href="{{ page.url }}">{{ page.title }}</a>
    {% endfor %}

There are 5 at most, or as many as `RelatedPosts: { limit: 3 }` says. Hidden pages, drafts and posts that are still to come aren't
among them. Not covered: pages without `Tags` have none, as Alola doesn't compare texts.

### ReadingTime

`reading_time` of each page is how many whole minutes it takes to read, at 200 words a minute and at least 1:

    {{ current_page.reading_time }} min read

It also works in lists, as `page.reading_time`. The words are those of the page's file without its header. Not covered: languages without
spaces between words, such as Japanese, where it is far too low.

## Settings

Alola reads `config/config.yml`, then the other `.yml` files in alphabetical order. The first file to set a name wins, as in Pico.

| Setting | In Alola |
|---|---|
| `site_title`, `theme`, `theme_config`, `themes_url`, `assets_url` | As in Pico |
| `date_format` | As in Pico: see [My dates look wrong](#my-dates-look-wrong) |
| `timezone` | As in Pico. Without it, it is UTC, whatever PHP was set to |
| `pages_order_by`, `pages_order_by_meta`, `pages_order` | As in Pico |
| `content_dir`, `content_ext`, `content_config` | As in Pico. A `content_dir` outside the site, such as `../notes`, is read too, and `alola serve` says where it is |
| `assets_dir` | As in Pico, but `alola serve` sends nothing from a folder outside the site |
| `base_url` | As in Pico. `alola build` uses `--address` in its place |
| `rewrite_url` | On unless it is `false`. Then pages are at `/?about`, and `/about` is a 404. No effect in `alola build` |
| `twig_config.autoescape` | `html`, `true` or `false`. Others, such as `js`, are an error |
| `twig_config.strict_variables` | Only `false`. `true` is an error |
| `twig_config.charset` | Only `utf-8` |
| `alola_plugins` | Alola's own: see [Plugins](#plugins) |
| `alola_security` | Alola's own: see [The strict setting](#the-strict-setting) |
| `PicoDeprecated.enabled` | `false` treats an old theme as a new one, as in Pico |
| `twig_config.cache`, `auto_reload`, `debug` | Ignored |
| `debug` | Themes can read it. Otherwise ignored |
| `locale` | Ignored. Names of days and months are in English, with a warning if `date_format` has any |
| `plugins_url` | Only fills in `%plugins_url%` and the variable. Nothing in `plugins/` is sent |
| Your own | Kept for themes and `%config.name%`, with a warning that it is unknown |

`config/config.php` isn't read.

## Where it differs from Pico

The rule is: the same page as Pico 2.1.4, or an error with file and line. Of 76 public themes, real Pico could show 67, and 59 of
those pass a check for the same HTML on every page. The [details](details.md#what-isnt-there-yet) has the other eight, and
[Themes that work](themes.md) shows them.

### Twig

Templates are translated from Twig 1.x. What isn't supported stops the pages that use the template, and no others.

| Doesn't work | Instead |
|---|---|
| `{% embed %}` | `include`, or `extends` with blocks |
| `{% use %}` | Copy the blocks into the file |
| `{% sandbox %}`, and tags of plugins such as `{% trans %}` | Take them out |
| Filters `format`, `date_modify`, `convert_encoding`, and those of plugins | Join with `~`; work the date out in the page's header |
| Functions `constant`, `dump`, `template_from_string`; the test `constant` | |
| `matches` | `in`, `starts with`, `ends with` |
| `json_encode` with options | `json_encode` alone |
| `{% set x = include('a.twig') %}`, the same with `block()` and `parent()` | `{% set x %}{% include 'a.twig' %}{% endset %}` |
| `{% include 'a.twig' with vars %}` | A map written out: `with {name: value}`. With `only` after it, a variable works |
| `{% with {…} only %}` | Without `only`, or a file with `include … only` |
| `{% extends [a, b] %}` | One name |
| `loop.parent` | `{% set %}` before the inner loop |
| `loop.last`, `loop.length`, `loop.revindex` in `{% for … if … %}` | An `{% if %}` inside the loop |
| `{% autoescape 'js' %}` | The filter `escape('js')` |
| Named arguments for macros | Arguments in order |
| A block in a macro | Move it out |
| Methods, such as `date().format('Y')` | The filter `date`. Of a date, only `timestamp` and `offset` work |
| `_context` as a whole, `_self` as a value | `_context.name`. `_self.macro()` works |
| Setting `pages`; variables called `debug`, `range`, `self`, `namespace` or the like, or with letters other than a to z | Another name |
| `include name ~ '.html'` | Name the whole file in some tag. Names put together work for `.twig` files |
| `url_param` with the filters `email`, `url`, `encoded`, `number_float`, `full_special_chars`, `add_slashes` or `validate_…` | `int`, `float`, `bool`, `string`, `special_chars`, `number_int`, `unsafe_raw` |

Different without an error:

- `form_param` is always empty, as Alola takes no forms. A POST gets the status 405.
- Values are compared as in PHP 8, so `0 == 'a'` is false. In PHP 7 it is true.
- `|map(x => …)` works, as in Pico 3. In Pico 2 it gives the list back as it is.
- `loop` in some nested loops and blocks can differ. You get a warning with the place.

The other filters, functions and tags of Twig 1.x and Pico work, with arrow functions, macros, `sort_by`, `pages()` and whitespace
control. A few rare forms of them are refused, each with a hint.

### Pico 3

Pico 3 was never finished, but some sites use it. These parts of it work: `%page_id%`, `%page_url%` and `%page_path%` in pages,
the function `page('blog/first')`, `|map(x => …)`, and `pages_order_by_meta` with a dot, such as `author.name`. All else is as in
Pico 2.1.

### Markdown

It is a port of the Parsedown and Parsedown Extra that Pico 2.1.4 uses, and gives the same HTML, with footnotes, abbreviations,
`{.class}` and `markdown="1"`.

- **HTML that isn't in order**, such as a `<div>` without its end, is mended in nearly the same way as in Pico. You get a warning
  with the line.
- **Limits.** A page can have 4 MiB, its front matter 64 KiB, and blocks can be 100 deep. Beyond that the page gives an error. A page
  that takes more than 10 seconds to make does too.
- **Files that aren't UTF-8** give an error for that page.
- **Links on the disk** in `content/` are left out, with a warning.

### Themes

- `api_version: 3` in `pico-theme.yml` is a theme for Pico 2.1. A lower number, or none, means an old one. Old themes get what
  PicoDeprecated gives them, such as `prev_page`, `base_dir`, `theme_dir` and, below version 2, `is_front_page`, lower-case front
  matter and `.html` templates.
- **Old themes don't escape text,** as in Pico: a `<` in a title goes into the page as it is. `autoescape: true` doesn't change that.
  Use the filter `escape` in the templates.
- `base_dir` and `theme_dir` are `/site` and `/site/themes/NAME` in an export.
- PHP files in a theme do nothing.
- A page whose `Template` the theme doesn't have is shown with the theme's `index.twig`, and a warning names it. Pico shows an error there.
  A template that is broken, or that includes a file which isn't there, is an error here too.

### Dates

- Dates in front matter are read as PHP's `strtotime` does, `date_format` as `strftime`, and the filter `date` as PHP's `date`.
- Names of days and months are always English.
- The filter `date` doesn't know the letters `B`, `u` and `v`.
- PHP takes `7 July, 2016` for 7 July of this year at 20:16. Alola does the same, but warns. Write `2016-07-07`.

### Addresses

- `/404` has the status 404. Pico sends 200.
- Pages whose name or folder starts with `_` are a 404 in both. In Alola that 404 page has no `current_page`.
- An `.htaccess` only counts where it closes something. `alola serve` never sends such files; redirects, headers and passwords are
  up to your web server. `alola build` doesn't read it at all.
- As with Apache, an `.htaccess` that is there but can't be read closes its folder and all below. The site's own closes the pages too.
  The log names it.

## When something is wrong

`alola serve` prints `warning:` lines at the start and after each change. `alola build` and `alola convert` print `note:`, and `alola build` prints
`skipped:` for pages that aren't made. `alola:` is the error that ended it. The parts in brackets are often all you need.

### It doesn't start, or there is no export

    alola: there is no folder nowhere (hint: --root gives the folder of the site)

The path after `--root` is wrong, or you left it out and aren't in the site's folder.

    alola: out1 is not empty (hint: --out needs a new folder)

Alola never writes over anything. Give another folder, or remove the old one.

    alola: setting "theme": there is no folder themes/default: No such file or directory (os error 2)

`theme` names a folder that isn't in `themes/`. Without the setting it is `default`.

    alola: the folder . has no site (hint: `alola new FOLDER` makes one, and --root gives the folder of one that is there)

There is no `config/`, `content/` or `themes/` in it.

    alola: config/config.yml:1: invalid YAML: a bracket is not closed on its line

Mend that line. Quotes round the value help if it has a `:`, `[` or `{`.

    alola: can't listen on 127.0.0.1:8473: another program uses this port; stop it, or choose another port with --listen

Often it is another `alola serve`.

    alola: twig_config: strict_variables is not supported, as a missing variable is always empty here; set it to false

Change the setting in `config/`, or in the theme's `pico-theme.yml`.

    alola: no page could be made; the first says: themes/t/index.twig:1: the tag `embed` is not supported (hint: use `include`, or `extends` with blocks)

Every page needs that template. See [Twig](#twig).

### A page is missing or shows an error

    note: the theme has no template "post.twig", so this page is shown with index.twig, where Pico shows an error: content/c.md

The page has `Template: post`, and the theme has no such file. The page is there, but may lack what that template would add, such as a list
of posts. Add the template, or take the line out of the page.

    skipped: c: content/c.md: the theme has no template "post.twig"

The same, in a theme that has no `index.twig` either.

    skipped: b: content/b.md:3: invalid YAML: this line is indented, but the one it belongs to can't have lines below it

The front matter is broken. The number is the line in the file.

    skipped: both: content/both.md: another page or a folder has the address of this page, so visitors can't see it

There is a `both.md` and a `both/index.md`, and the folder wins, as in Pico. Rename or remove one.

    skipped: g: content/g.md:1: the text is not valid UTF-8

Save the file as UTF-8.

    warning: content/x.md: not served, as the site's .htaccess closes this page with RewriteRule ^x - [F]

The rule in `.htaccess` counts for Alola too. Remove it if the page is to be public.

    warning: .htaccess: it can't be read, so the whole site is closed: Permission denied (os error 13) (hint: let the user that runs Alola read it, or mend or remove it)

Nobody can tell what it closes, so all is a 404. With the systemd unit above, Alola runs as a user of its own: `chmod o+r .htaccess`
lets it read the file. It works again at once, without a restart.

### A page looks wrong

    warning: tw/content/index.md:8: the HTML from here on isn't in order, such as an element without its end tag. Pico mends it in its own way, and the page may differ from Pico's

Close the element, or look at the page and leave it.

    note: content/index.md:3: to Pico the date "7 July, 2016" is another day: PHP counts it from the present, so it moves with the clock (hint: write it like 2016-07-07)

Do as the hint says. Pages sorted by date were in the wrong place in Pico too.

    note: content/f.md:3: cannot read the date "soonish"

The page counts as one without a date.

    note: setting "twig_config": autoescape has no effect, as in Pico, because the theme "t" is for a version before Pico 2.1: its templates print text as it is (hint: they can use the filter `escape`)

See [Themes](#themes).

    warning: the theme "t" has broken or missing templates, so its version from before stays in use (hint: a restart takes the new theme as it is)

You see the old templates until the new ones work. The line before it says what is wrong.

**A header is empty in a template.** Your own headers keep their capitals: `Image: a.webp` is `meta.Image`, and `meta.image` is empty,
without a warning. For `meta.image`, name it in `pico-theme.yml`: `meta: { Image: image }`.

### My fonts, a video or a button stopped working

Somebody may have turned on [the strict setting](#the-strict-setting).

**In the app,** open Settings and go to Security. If **Only what comes from your own site** is on, press **See what is stopped**. Press **Allow** beside what
you want to have back, and publish.

**Without the app,** look for `alola_security` with `strict: true` in the files in `config/`.
`alola check` then names what is stopped, in which file, and what to do.

**To allow one thing,** add its website. `alola check` gives the line. For a YouTube video and Google's fonts:

    alola_security:
        strict: true
        frames: [www.youtube-nocookie.com]
        styles: [fonts.googleapis.com]
        fonts: [fonts.gstatic.com]

A button with `onclick`, or a script in the page itself, can't be allowed. Put the script into a file in `assets/`, load that with
`<script src="%assets_url%/buttons.js" defer></script>`, and let it use `addEventListener`.

**To turn it off,** use the switch in the app, or write `strict: false`. With plain files, build and upload the site again, as the rules are in each page.

If `alola check` finds nothing, open the browser's console with F12 and load the page again. It names what it refused, and which header
said so. That can be one that [your web server sends](#with-a-web-server-in-front).

An `<object>` or `<embed>`, such as for a PDF, never works with `alola serve`. Use an `<iframe>` or a link.

### My dates look wrong

The setting `date_format` in `config/config.yml` says how dates look. Without it, Pico writes `12/24/26 00:00:00`, and so does Alola.

| `date_format` | Gives |
|---|---|
| `"%d.%m.%Y"` | 24.12.2026 |
| `"%d/%m/%Y"` | 24/12/2026 |
| `"%-d %B %Y"` | 24 December 2026 |
| `"%B %-d, %Y"` | December 24, 2026 |
| `"%m/%d/%Y"` | 12/24/2026 |
| `"%Y-%m-%d"` | 2026-12-24 |

Keep the quotation marks. Names of months are always English. If the day itself is wrong, look at the `Date` of the page: write it like
`2026-12-24`. A time close to midnight can fall on another day, so set `timezone` too, such as `timezone: Europe/London`.

**The theme ignores my choice.** Some Pico themes write dates in a form of their own, and no setting changes that. You can see it in the
theme's templates: `date_formatted` follows the setting, and `|date('…')` doesn't. In a copy of the theme, put `{{ page.date_formatted }}` where
it has something like `{{ page.time|date('j F Y') }}`.

The twelve themes made for Alola follow the setting wherever they write a whole date. If a site has no `date_format`, or `"%D %T"`, which
is Pico's own, they keep their own form. If you got one of them before it did this, get it again: rename its folder in `themes/` and run
`alola theme NAME`. What only looks like a date stays, such as the number of a paint in Swatches.

### Files and links

    note: files/prices.pdf isn't there, but it is linked from /

The link was dead before, or the file is outside the site's folder.

    note: images/A.JPG isn't there, but images/a.jpg is, and most web servers tell capitals from small letters. It is linked from x (hint: change the link)

It worked on macOS or Windows, and won't on Linux.

    note: contact.php can't work on a static site, as it is PHP, but it is linked from x

Take the link out, or use a form service.

    note: style sheets with addresses that start with `/` only work if the site is in the top folder of its host: themes/default/s.css

Only matters for a subfolder. Make the addresses in the style sheet relative.

    note: these files of yours don't say that they are in UTF-8, so letters such as é can look wrong: old.html (hint: put <meta charset="utf-8"> at the start of their <head>)

Pages get that line by themselves, but your own HTML files are copied as they are.

    note: robots.txt, sitemap.xml: left out, as they need whole addresses, and the address of the new site isn't known (hint: give it with --address)

Add `--address`.

If a page is wrong and nothing was said, that is a bug. A small page or template, with what Pico makes of it, is the best
[report](../CONTRIBUTING.md).
