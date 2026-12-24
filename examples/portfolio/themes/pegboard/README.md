# Pegboard

Every post is a tool on a pegboard, with its painted outline behind it. Take one down, and it comes with a ticket.

![The front page](screenshot.jpg)

It is the theme of the example site [Ida Quennock will have a go](../../README.md).

## Settings

All of them are optional, and go under `theme_config` in `config/config.yml`.

| Setting | What it does | Without it |
|---|---|---|
| `menu` | The links at the top. Each has a `name`, and a `page` (a file in `content/`, without `.md`) or a `url` | Links to the posts, projects, tags, about page and search, as far as there are any |
| `posts` | The folder in `content/` that your posts are in | `blog` |
| `tagline` | A few words after the name of the site, on the front page | Just the name |
| `footer` | One line of text at the bottom | © with the year and the author, or the name of the site |
| `author` | Your name, for the footer and for search engines | The name of the site |
| `feed` | `false` for a site without a feed, so that nothing links to one | A link to `/feed` |
| `language` | The language you write in, such as `en` or `de` | `en` |
| `icon` | A picture for the browser's tab | A small hook |

## Headers of a page

| Header | What it does |
|---|---|
| `Tool` | `brush`, `mallet`, `dividers`, `needle`, `spanner`, `shears`, `saw`, `pencil` or `trowel` |
| `Short` | A shorter title, for the label on the board |
| `Place` | A number. Pages with one hang first, in that order |
| `Year` | The first line of the ticket |
| `Ticket` | The other lines of the ticket, as names and values. Without it, it has the date, the time to read, the status and the tags |
| `Image`, `ImageAlt` | On the front page: a picture above the words, and what is in it. On other pages, `Image` is for links that people share |
| `Tags` | Words with a comma between them. One with a page in `content/tags/` is a link |
| `Status` | For a project. `Retired`, `Finished`, `Archived`, `Abandoned` and `Closed` ones hang on a board of their own |

Without `Tool`, a page has one that comes from the letters of its address, so it stays the same. A board holds 24 tools, and the rest
are in a drawer below it.

## Example

```yaml
theme: pegboard

theme_config:
    language: en
    menu:
        - { page: blog, name: Posts }
        - { page: about, name: About }
    tagline: will have a go
```

The templates are `index`, `page` (with wider lines), `blog`, `post`, `projects`, `project`, `tags`, `tag` and `search`.
