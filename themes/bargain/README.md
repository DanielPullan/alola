# Bargain

A supermarket leaflet: every page is an offer, every post comes with a receipt, and the price is always right.

![The front page](screenshot.jpg)

## Settings

All are optional, and go under `theme_config` in `config/config.yml`.

| Setting | Default | What it does |
|---|---|---|
| `price` | £0.00 | The price of everything |
| `small_print` | five lines | The lines at the bottom, from the smallest to the largest. `[]` shows none |
| `menu` | the pages `blog`, `projects`, `tags`, `about` and `search`, if they are there | Items with a `name`, and a `page` (its file in `content/`, without `.md`) or a `url` |
| `footer` | the year and the title | A line of text, or a list of links like those in `menu` |
| `author` | the title | The name after © when `footer` is a list or isn't there |
| `icon` | `%assets_url%/icon.svg` | The icon in the browser's tab |
| `language` | `en` | The language of the site |

```yaml
theme: bargain
theme_config:
    price: 0,00 €
    small_print:
        - Batteries not included.
        - Serving suggestion.
        - Thank you for reading.
```

Dates follow the setting `date_format` of the site. Without it, the theme writes them in its own way.

## Headers of a page

| Header | What it does |
|---|---|
| `Template` | `blog`, `post`, `projects`, `project`, `tags`, `tag`, `search`, or `page` for a long page without the shouting |
| `Promise` | What the reader gets, in the star on the offer: `Promise: Dry socks`. Without it, the star has the minutes to read |
| `Image` | A picture for links that people share. It is also on the offer, and on the front page beside the text |
| `ImageAlt` | What is in the picture of the front page, for those who can't see it |
| `Status` | A word about a project. `Retired` puts it with the discontinued lines |
| `Retired` | On the page of all projects: a line above the retired ones |

The lists of posts and of projects end with a chart if there are three or more of different lengths.
