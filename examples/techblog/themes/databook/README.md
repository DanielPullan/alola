# Databook

Every post is the data sheet of an electronic part, with a number, features and limits. The front page is the selection guide.

![The front page](screenshot.jpg)

It is the theme of the example site [The Shed Databook](../../README.md).

## Settings

All of them are optional, and go under `theme_config` in `config/config.yml`.

| Setting | What it does | Without it |
|---|---|---|
| `menu` | The links at the top. Each has a `name`, and a `page` (a file in `content/`, without `.md`) or a `url` | Links to the posts, projects, tags, about page and search, as far as there are any |
| `posts` | The folder in `content/` that your posts are in | `blog` |
| `oldest_first` | `true` for a selection guide that starts with the oldest | The newest first |
| `footer` | One line of text at the bottom | © with the year and the author, or the name of the site |
| `author` | Your name, for the footer and for search engines | The name of the site |
| `feed` | `false` for a site without a feed, so that nothing links to one | A link to `/feed` |
| `language` | The language you write in, such as `en` or `de` | `en` |
| `icon` | A picture for the browser's tab | A small chip |

Dates follow the setting `date_format` of the site. Without it, the theme writes them in its own way.

## Headers of a page

| Header | What it does |
|---|---|
| `Part` | The number of the part, such as `SH-04` |
| `Does` | What it does, in the selection guide. Without it, that is the `Description` |
| `Supply` | What it runs on. Without it, the minutes it takes to read |
| `Revision` | A letter. Without it, `A` |
| `Features` | A list of lines. Without it, the headings of the post and its tags |
| `Limits` | A list of lists, each with a name, the least, the most and the unit. Without it, the post is measured |
| `Image`, `ImageAlt` | On the front page: a picture below the words, and what is in it. On other pages, `Image` is for links that people share |
| `Tags` | Words with a comma between them. One with a page in `content/tags/` is a link |
| `Status` | Without it, the newest post is `Preliminary` and the others are `In service`. `Withdrawn`, `Retired`, `Finished`, `Archived`, `Abandoned` and `Closed` projects are no longer made, and have a table of their own |

Without `Part`, the number is two letters from the address of the post, then the month and day of its date.

## Example

```yaml
theme: databook

theme_config:
    language: en
    menu:
        - { page: blog, name: Posts }
        - { page: about, name: About }
    oldest_first: true
```

The templates are `index`, `page` (with wider lines), `blog`, `post`, `projects`, `project`, `tags`, `tag` and `search`.
