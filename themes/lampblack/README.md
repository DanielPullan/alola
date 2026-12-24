# Lampblack

A brick wall under a street lamp at night, where everything casts the shadow of something else.

![The front page](screenshot.jpg)

A page picks its shadow by the letters of its address, and keeps it.

## Settings

All are optional, below `theme_config` in `config/config.yml`.

| Setting | Default | What it does |
|---|---|---|
| `menu` | none | Each item has a `name`, and a `page` (its file in `content/`, without `.md`) or a `url` |
| `footer` | none | One line of text at the foot of every page |
| `language` | `en` | The language you write in |
| `icon` | the theme’s own | The small picture in the browser’s tab, such as `%assets_url%/icon.svg` |

Dates follow the setting `date_format` of the site. Without it, the theme writes them in its own way.

## Headers

| Header | Default | What it does |
|---|---|---|
| `Shadow` | picked for you; `bicycle` on the front page | `bicycle`, `teacup`, `ladder`, `umbrella`, `tools`, `kettle`, `key`, `watering-can`, `chair` or `scissors` |
| `Says` | what the shadow is | Your own words for the shadow below the title |
| `Image` | none | On the front page: a round picture beside the words. Elsewhere: the picture for links that people share |
| `Status` | none | For projects, such as `Active`. Those with `Retired` have a list of their own |

`Template: page` has wider lines, for tables and long lists.

## Example

    ---
    Title: We are nearly ready
    Date: 2026-02-03
    Shadow: ladder
    Says: we have not started
    Template: post
    ---
