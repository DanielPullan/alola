# Silt

A tidal river runs along the top of every page. On a post it stands as high as it did at nine that morning: the boat floats at high water, and lies on the mud at low.

![The front page](screenshot.jpg)

It is the theme of the example site [Slack Water](../../README.md).

## Settings

All of them are optional, and go under `theme_config` in `config/config.yml`.

| Setting | What it does | Without it |
|---|---|---|
| `menu` | The links in the sky. Each has a `name`, and a `page` (a file in `content/`, without `.md`) or a `url` | Links to the posts, projects, tags, about page and search, as far as there are any |
| `posts` | The folder in `content/` that your posts are in | `blog` |
| `footer` | One line of text at the bottom | © with the year and the author, or the name of the site |
| `author` | Your name, for the footer and for search engines | The name of the site |
| `feed` | `false` for a site without a feed, so that nothing links to one | A link to `/feed` |
| `language` | The language you write in, such as `en` or `de` | `en` |
| `icon` | A picture for the browser's tab | A small tide staff |

Dates follow the setting `date_format` of the site. Without it, the theme writes them in its own way.

## Headers of a page

| Header | What it does |
|---|---|
| `Tide` | How high the water stands, in metres, from 0 to 5 |
| `Turning` | What it was doing, such as `rising` |
| `Wind` | A line about the wind, beside the post |
| `Image`, `ImageAlt` | On the front page: a picture beside the words, and what is in it. On other pages, `Image` is for links that people share |
| `Tags` | Words with a comma between them. One with a page in `content/tags/` is a link |
| `Status` | For a project. `Retired`, `Finished`, `Archived`, `Abandoned` and `Closed` ones have gone out with the tide, in a list of their own |

Without `Tide`, the water follows the moon of the post's date, as real tides do: highest at the new and the full moon, lowest a week later.
It's a drawing, so don't take a boat out by it.

## Example

```yaml
theme: silt

theme_config:
    language: en
    menu:
        - { page: blog, name: Posts }
        - { page: about, name: About }
    footer: Written with wet feet.
```

The templates are `index`, `page` (with wider lines), `blog`, `post`, `projects`, `project`, `tags`, `tag` and `search`.
