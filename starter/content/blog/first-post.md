---
Title: How to write a post
Description: One file for each post, with a few lines at its top
Date: 2026-12-01
Tags: writing
Template: post
---

A post is a file in `content/blog/`. This one is `first-post.md`, so its address is `/blog/first-post`. To write another, copy the file
and change what is in it, or let `alola post "My new post"` make one with today's date.

## The lines at the top

- **Title** is the heading, and the name in lists
- **Description** is the line below it in lists, and what search engines show
- **Date** puts the post in its place. Write the year first: `2026-12-01`
- **Tags** are words with a comma between them
- **Image** is a picture for lists and for links that people share. You can leave it out
- **Template** is `post`, for the look of a post

## The text

It is Markdown. An empty line starts a new paragraph, `**two stars**` make words **bold**, and a line that starts with `##` is a
heading.

> A line that starts with `>` is a quotation.

A post whose file name starts with `_` is a draft, and nobody sees it.
