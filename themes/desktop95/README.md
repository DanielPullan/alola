# Desktop 95

A homepage in grey, bevelled windows, with a title in pixel letters, a word counter and little buttons.

![The front page](screenshot.jpg)

## Settings

All are optional, and go under `theme_config` in `config/config.yml`.

| Setting | Default | What it does |
|---|---|---|
| `release` | none | A text in the banner after the word "Release" |
| `badges` | the three below | The buttons at the side: each a text, or a `text` with a `url`. `[]` shows none |
| `menu` | the pages `blog`, `projects`, `tags`, `about` and `search`, if they are there | Items with a `name`, and a `page` (its file in `content/`, without `.md`) or a `url` |
| `footer` | the year and the title | A line of text, or a list of links like those in `menu` |
| `author` | the title | The name after © when `footer` is a list or isn't there |
| `icon` | `%assets_url%/icon.svg` | The icon in the browser's tab |
| `language` | `en` | The language of the site |

```yaml
theme: desktop95
theme_config:
    release: 20.11.2012
    badges:
        - Best viewed in 1994
        - Made of 100% code
        - Blink-free zone
        - { text: Sign my guestbook, url: "%base_url%?guestbook" }
```

The banner is drawn from `site_title`. The pixel letters are A to Z with the accents of most European languages, digits and
punctuation. A title or button with anything else is shown in ordinary letters.

Dates follow the setting `date_format` of the site. Without it, the theme writes them in its own way.

## Headers of a page

| Header | What it does |
|---|---|
| `Template` | `blog`, `post`, `projects`, `project`, `tags`, `tag`, `search`, or `page` for a long page without the boxes at the side |
| `Image` | A picture for links that people share. On the front page it takes the place of the computer |
| `ImageAlt` | What is in that picture, for those who can't see it |
| `Status` | A word about a project. `Retired` puts it in the window with the stripes |
| `Retired` | On the page of all projects: a line above the retired ones |
