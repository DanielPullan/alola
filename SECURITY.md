# Security

**Please don't report a security problem in a public issue.** Use GitHub's private reporting instead: on the page of this
repository, open "Security" and choose "Report a vulnerability". Say what happens, and how to make it happen.

Only the newest version gets fixes.

## Running `alola serve`

For a public site, plain files from `alola build` are the safer choice. `alola serve` has no HTTPS and no limits for slow or very
many visitors, so it always needs a web server in front that has both. The
[guide](docs/guide.md#running-a-site) has examples for nginx and Apache. What is wrong with a broken page is in the log, and not on the
page that visitors see.

These count as security problems of the commands: a request that gets a file which isn't meant to be sent, a page or template that reads
files outside of its site, and one that stops the whole server. So does a way to make `alola theme` or `alola update` write other files
than those they name, or get them from another place.

## The app

`alola-admin` is a program for one person on their own computer. It isn't made to run on a server. The
[guide](docs/guide.md#writing-with-the-app) says what it does.

**What it does against others:**

- It only answers on `127.0.0.1`, so nobody on the network can reach it. No setting changes that.
- Each start has a new secret of 32 random bytes. Without it, the app answers no question and changes nothing. It uses no cookies.
  Only after an update does the new version go on with the secret of the old one, which it gets in a file that only you can read and that is gone at once.
- It refuses requests that come from another website, or for another name than its own address. So a page that you have open in another tab can't use
  the app, also not by giving its own name your computer's address.
- Its page only runs its own scripts and can't be shown in a frame.
- The preview runs the scripts of your theme. So it has an address and a secret of its own, is shut into a frame, and only shows pages. A theme's
  script can't read the editor, save or publish.
- The app writes only into the site that you opened, its own folder, and the place where you publish. It gets no password and stores no key.
- Before it sends anything to a new server, it shows the server's fingerprint. It stops if that changes later.
- It updates itself only when you press "Update". The page can say no more than that: the program itself decides which version, and gets it only from this
  repository's releases, by HTTPS. It compares the checksum, never takes an older version, and checks the new one before it goes in. On a Mac that
  includes the seal of the app.
- Once a day it asks GitHub for the number of the newest version, unless you switch that off. It sends nothing about you or your site.
- What it sends as finished pages has no hidden files and no private keys, also if they are in the site's folder.

**What it doesn't protect you from:**

- **Other programs that you run,** and anybody who uses your account on the computer. They can read your files anyway, and the address of
  the app's page has the secret in it.
- **Add-ons in your browser** that may read all pages.
- **What a theme does with the page that it shows.** Its scripts can send the text of the preview to another website, and it can load fonts and
  pictures from there. The Pico themes are other people's work, and we haven't reviewed them. The themes made for Alola load nothing from elsewhere.
  In a browser that isn't up to date, a hostile theme may also catch letters while you type.
- **The spell checker of the browser.** Some can send what you type to a service, if you have turned that on.
- **Your own settings for `ssh` and `git`.** The app uses these programs, and trusts what you have set up for them.
- **Everybody who can read a public repository.** Drafts are in it too, if you publish with Git.
- There is no HTTPS between your browser and the app. That way never leaves your computer.
- The programs aren't signed. The checksums of a [release](https://github.com/DanielPullan/alola/releases) show that a file arrived whole. They don't
  show who made it.

These count as security problems of the app: a website, or a script of a theme, that reads or changes something in the app beyond the page in the preview;
an answer to somebody without the secret; a picture or a site that makes it write outside the places above; an
update that nobody asked for, or from another place; a draft or a private file that goes
out with finished pages; and a server that is taken for the one you know.
