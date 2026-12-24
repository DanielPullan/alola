# Livewire

High-voltage yellow: every post is a safety sign, and they all hang on one wire.

![The front page](screenshot.jpg)

## Settings

All are optional, and go under `theme_config` in `config/config.yml`.

| Setting | Default | What it does |
|---|---|---|
| `menu` | the pages `blog`, `projects`, `tags`, `about` and `search`, if they are there | Items with a `name`, and a `page` (its file in `content/`, without `.md`) or a `url` |
| `footer` | the year and the title | A line of text, or a list of links like those in `menu` |
| `author` | the title | The name after © when `footer` is a list or isn't there |
| `icon` | `%assets_url%/icon.svg` | The icon in the browser's tab |
| `language` | `en` | The language of the site |

```yaml
theme: livewire
theme_config:
    footer: Do not lick.
```

Dates follow the setting `date_format` of the site. Without it, the theme writes them in its own way.

## Headers of a page

| Header | What it does |
|---|---|
| `Template` | `blog`, `post`, `projects`, `project`, `tags`, `tag`, `search`, or `page` for a long page in smaller letters |
| `Sign` | `warning`, `must`, `safe` or `no` |
| `Symbol` | What is on the sign: `bell`, `bolt`, `book`, `brush`, `code`, `cup`, `exclamation`, `glasses`, `keys`, `moon`, `pencil`, `phone`, `prompt`, `quote`, `scales`, `screen` or `watch` |
| `Image` | A picture for links that people share. On the front page it is also where the cable comes from |
| `ImageAlt` | What is in that picture, for those who can't see it |
| `Status` | `Retired` puts a project below the others, with the sign `no` |
| `Retired` | On the page of all projects: a line above the retired ones |

A page without `Sign` and `Symbol` gets them by its date.

```yaml
Title: Never reheat rice twice
Sign: warning
Symbol: cup
```
