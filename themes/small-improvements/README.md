# Small Improvements

A calm, tidy site that counts its days, puts everything on a grid and draws a chart of its progress, until the newest post, which does not fit.

![The front page](screenshot.jpg)

## Settings

All of them are optional, and go under `theme_config` in `config/config.yml`.

| Setting | What it does | Without it |
|---|---|---|
| `menu` | The links at the top. Each has a `name`, and a `page` (a file in `content/`, without `.md`) or a `url` | No menu |
| `motto` | The line below the name of the site. `""` for none | Small improvements |
| `calm` | With `true`, the newest post looks like all the others, and nothing is cracked but the chart | `false` |
| `footer` | One line of text at the end | © with the year and the name of the site |
| `language` | The language you write in, such as `en` or `de` | `en` |
| `icon` | A picture for the browser's tab | A small chart |

## Headers of a page

| Header | What it does |
|---|---|
| `Image`, `ImageAlt` | On the front page: a picture beside the words, and what is in it. On other pages, `Image` is for links that people share |
| `Tags` | Words with a comma between them. One with a page in `content/tags/` is a link |
| `Status` | For a project. `Retired`, `Finished`, `Archived`, `Abandoned` and `Closed` ones have a list of their own |

Posts in `content/blog/` and projects in `content/projects/` count, if they have a `Date`. Day 1 is the date of the oldest.

## Example

```yaml
theme: small-improvements

theme_config:
    language: en
    menu:
        - { page: blog, name: Posts }
        - { page: about, name: About }
    motto: A little better every day
```

The templates are `index`, `blog`, `post`, `projects`, `project`, `tags`, `tag` and `search`.
