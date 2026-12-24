# Moonlight

A quiet night with one house in it, where each post has the moon that was in the sky on its date.

![The front page](screenshot.jpg)

The moon is worked out from `Date`, for ten in the evening, so there is nothing to fill in. Pages without a date have tonight’s
moon; in a site made with `alola build`, that is the moon of the night it was built. The more tags a post has, the more flowers
grow by the house.

## Settings

All are optional, below `theme_config` in `config/config.yml`.

| Setting | Default | What it does |
|---|---|---|
| `south` | `false` | `true` shows the moon as it is seen from south of the equator |
| `menu` | none | Each item has a `name`, and a `page` (its file in `content/`, without `.md`) or a `url` |
| `footer` | none | One line of text at the foot of every page |
| `language` | `en` | The language you write in |
| `icon` | the theme’s own | The small picture in the browser’s tab, such as `%assets_url%/icon.svg` |

Dates follow the setting `date_format` of the site. Without it, the theme writes them in its own way.

## Headers

| Header | Default | What it does |
|---|---|---|
| `Date` | none | Which moon |
| `Tags` | none | One flower for each, up to six |
| `Image` | none | On the front page: a round picture beside the words. Elsewhere: the picture for links that people share |
| `Status` | none | For projects, such as `Active`. Those with `Retired` have a row of their own |

`Template: page` has wider lines, for tables and long lists.

## Example

    theme: moonlight
    theme_config:
        south: true
        menu:
            - { page: blog, name: Posts }
            - { page: about, name: About }
        footer: Written at night.
