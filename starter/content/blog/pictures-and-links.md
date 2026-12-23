---
Title: Pictures and links
Description: Where to put a picture, and how to link to another page
Date: 2026-12-08
Tags: writing, pictures
Image: "%assets_url%/harbour.png"
Template: post
---

Put pictures in `assets/`, and show them like this:

<pre><code>![A boat in the harbour](&#37;assets_url&#37;/harbour.png)</code></pre>

![A boat in the harbour, with a low sun behind it](%assets_url%/harbour.png)

The words in the square brackets are for those who can't see the picture, so say what is in it.

A link to a page of your own has the name of its file, without `.md`:

<pre><code>[How to write a post](&#37;base_url&#37;?blog/first-post)</code></pre>

It looks like this: [How to write a post](%base_url%?blog/first-post).

## A page for each tag

The tags of this post are links, as each has a page in `content/tags/`. For a new tag, copy one of those and change its `Title` and
`Filter`. A tag without a page is shown as a word.
