# Your first blog, step by step

This takes about ten minutes. You don't need to know Pico or Markdown, and you don't need to have used a terminal before. All of it
stays on your computer until you publish it yourself.

There are two ways, and both make the same files, so you can change from one to the other at any time:

- [With the app](#with-the-app): you write in your browser, and see the page beside the text
- [In a terminal](#in-a-terminal): you type commands, and write in any editor

## With the app

<picture>
  <source media="(prefers-reduced-motion: reduce) and (prefers-color-scheme: dark)" srcset="pictures/new-site-still-dark.webp">
  <source media="(prefers-reduced-motion: reduce)" srcset="pictures/new-site-still-light.webp">
  <source media="(prefers-color-scheme: dark)" srcset="pictures/new-site-dark.webp">
  <img src="pictures/new-site-light.webp" width="900" alt="A video of the app. Somebody names a new blog “Low tide”, writes a short post about a seal, sees the finished page beside the text, and marks the post as ready for readers. Then they try the theme Moonlight, use it, choose a folder, and publish the site into it.">
</picture>

1. **Get the app and start it.** [Download it](../README.md#download-the-app) for your computer, unpack it and double-click it. Your browser opens with
   the app's page. The first time, a Mac or Windows warns you, as the app isn't signed.
   [The guide says what to choose then](guide.md#get-it-and-start-it), and how to start it on Linux. If a window with a few lines of text
   opens too, leave it open while you write.
2. **Make a blog.** Type its name under "Make a new blog" and press **Make the blog**. It goes into your folder Documents.
3. **Write a post.** Press **New post**, give it a title and write. Press **Preview** to see the page beside your text. Press **Save** when you
   like it.
4. **Say that it is ready.** A new post is a draft, which only you see. Press **Draft** at the top and choose **Ready for readers**. Nothing goes
   online yet.
5. **Choose a look.** Under **Look** you can **Try** other themes on your own blog. **Use** keeps one.
6. **Look through Settings.** The menu is there, and the way dates look. If you know the web address of your blog, put it in. The feed needs it.
7. **Publish.** Press **Publish your site** and say where it should go. **Into a folder on this computer** is the simplest to start with: the app
   writes the finished pages there, and you upload what is in the folder to your web host. It can also send them to a server or to GitHub:
   [what each needs](guide.md#publish-your-site).

The two posts that are there from the start say how to write one. Delete them when you have read them. They go into the bin, where you can get them back.

You can also open your posts in any text editor, even while the app is open. They are text files in `content/blog`.

Closing the page doesn't end the app. [The guide says how to end it](guide.md#get-it-and-start-it). The next time, it opens with your blog.

[Writing with the app](guide.md#writing-with-the-app) has all the rest, and [questions and answers](guide.md#questions-and-answers).

## In a terminal

You type each command into a terminal and press Enter:

- **Mac:** open the app Terminal
- **Windows:** open PowerShell from the Start menu
- **Linux:** open your terminal

## 1. Get Alola

This makes a folder called `alola-try` in your home folder, and puts the program there. Nothing else is installed.

**Mac with Apple's chip** (M1 and later):

    mkdir ~/alola-try
    cd ~/alola-try
    curl -L https://github.com/DanielPullan/alola/releases/download/v0.3.0/alola-0.3.0-macos-arm64.tar.gz | tar -xz --strip-components=1

**Mac with an Intel chip:** the same, but with this as the last line:

    curl -L https://github.com/DanielPullan/alola/releases/download/v0.3.0/alola-0.3.0-macos-x86_64.tar.gz | tar -xz --strip-components=1

**Linux:** the same, but with this as the last line:

    curl -L https://github.com/DanielPullan/alola/releases/download/v0.3.0/alola-0.3.0-linux-x86_64.tar.gz | tar -xz --strip-components=1

**Windows:**

    mkdir ~\alola-try
    cd ~\alola-try
    Invoke-WebRequest https://github.com/DanielPullan/alola/releases/download/v0.3.0/alola-0.3.0-windows-x86_64.zip -OutFile alola.zip
    Expand-Archive alola.zip .
    Copy-Item alola-0.3.0-windows-x86_64\alola.exe .

To see that it is there:

    ./alola --version

It says `alola 0.3.0`. **The `./` matters.** It means "the one in this folder". Without it, your computer looks for `alola` in other
places and doesn't find it. [Further down](#leave-out-the-) is a way to do without it. In PowerShell you can type `./alola` too.

## 2. Make a blog

    ./alola new my-blog

There is now a folder `my-blog`, with everything in it:

| Folder | What is in it |
|---|---|
| `content` | Your pages and posts, as text files. This is where you spend your time |
| `config` | One file, with the blog's name, its menu and its settings |
| `themes` | How it looks |
| `assets` | Pictures |

You can open this folder with [the app](#with-the-app) too.

## 3. See it

    ./alola serve --root my-blog

It says `Serving my-blog on http://127.0.0.1:8080/`. Open <http://127.0.0.1:8080/> in your browser, and there is your blog. That
address only works on your own computer, so nobody else can see it.

**The terminal looks stuck now, but it isn't.** Alola is running, and shows your blog for as long as you leave it. To stop it, hold
Ctrl and press C, on a Mac too. To start it again, type the same command.

## 4. Write a post

Leave Alola running and **open a second terminal** window or tab. Go to the same folder there:

    cd ~/alola-try

This makes the file for a new post. The quotes around the title matter:

    ./alola post "My second post" --root my-blog

It says where the file is, and which address the post will have:

    Made my-blog/content/blog/my-second-post.md
    Its address on the site: /blog/my-second-post

Now open the file. On a Mac and on Linux:

    nano my-blog/content/blog/my-second-post.md

On Windows:

    notepad my-blog\content\blog\my-second-post.md

The title and today's date are at the top already, between the two lines `---`. You can add a description and tags there. Then write
your text below, in place of `Write here.`:

    ---
    Title: My second post
    Date: 2027-01-15
    Template: post
    Description: What it is about
    Tags: writing
    ---

    Hello! This is **my** post.

Save it. In `nano` that is Ctrl and O, then Enter, and Ctrl and X to leave. Go to your browser, load the page again, and your post is
there. The file is called `my-second-post.md`, so its address is <http://127.0.0.1:8080/blog/my-second-post>.

You can also copy the file of another post in `my-blog/content/blog`, give the copy a new name, and change what is in it.

Of the two posts that were there, *How to write a post* says what each line at the top is for, and the other one is about pictures
and links.

## 5. Give it your name

Open `my-blog/config/config.yml` in the same way. The first setting is the name of the blog:

    site_title: The Slipway

Change it, save, and load the page again. Each setting has a line above it that says what it does.

## 6. Put it online

First see whether something is wrong, such as a link that leads nowhere:

    ./alola check --root my-blog

It says `Nothing wrong found in 11 pages.`, or names each page with what to do. Then make the files for your web host:

    ./alola build --root my-blog --out my-site --address https://example.com/

Put your own address in place of `https://example.com/`. The new folder `my-site` is the whole blog as ordinary web pages, and what is
in it goes to your web host, in the way that host asks for. It needs no PHP and no Alola.

Look through `my-site` before you upload it. It has everything that is in `my-blog`, but for drafts, so take out what shouldn't be
public.

If you use GitHub, it can do this step for you each time you change something, and host the blog for free: see
[GitHub Pages](guide.md#publishing-plain-files) in the guide.

The folder after `--out` has to be new or empty. So after your next post, give another name or delete the old folder first.

## Try another look

    ./alola theme
    ./alola theme moonlight --root my-blog

The first lists themes. The second gets one and uses it, and says how to go back. Those at the top of the list are made for Alola and work
with any blog. The [pictures](themes.md) show what they look like.

## Leave out the `./`

On a Mac and on Linux, this puts Alola where your computer looks for programs. It asks for your password:

    sudo mkdir -p /usr/local/bin
    sudo install alola /usr/local/bin/

From then on it is `alola` alone, in any folder.

## If something goes wrong

| It says | What to do |
|---|---|
| `command not found`, or on Windows `is not recognized` | Type `./alola`, and go to the folder first: `cd ~/alola-try` |
| `the folder … has no site` | The name after `--root` is wrong, or you are in another folder |
| `another program uses this port` | Alola may still be running in another window. Or add `--listen 127.0.0.1:8081`, and open that address |
| `is not empty` | Give a new name after `new` or `--out` |
| The browser can't connect | Alola isn't running. Do step 3 again |
| The new post isn't there | Its name has to end in `.md`, be in `content/blog/`, and not start with `_` |

If you have had enough, delete the folder `alola-try`, and Alola is gone.

## What next

- [The guide](guide.md) has the rest: [the app](guide.md#writing-with-the-app), plugins, settings, and running a site on a server
- If you have a Pico site already, name its folder after `--root` in steps 3 and 6
- Something isn't clear here? [Say so](https://github.com/DanielPullan/alola/issues), and we'll mend it
