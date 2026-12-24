# Headache

Every page has a headache from 0 to 10, and the higher it is, the more you see double.

![The front page](screenshot.jpg)

## Settings

All of them are optional, and go under `theme_config` in `config/config.yml`.

| Setting | What it does | Without it |
|---|---|---|
| `headache` | The most that any page may have, from `0` to `10`. With `0`, the whole site is clear | `10` |
| `menu` | The links at the side. Each has a `name`, and a `page` (a file in `content/`, without `.md`) or a `url` | No menu |
| `footer` | One line of text at the end | © with the year and the name of the site |
| `language` | The language you write in, such as `en` or `de` | `en` |
| `icon` | A picture for the browser's tab | A small headache |

## Headers of a page

| Header | What it does |
|---|---|
| `Headache` | How bad the page is, from `0` to `10`. Without it: a point for about every hundred words, each table and each piece of code. The front page and the blog have half a point for each post in their list. The least is 1 |
| `Crumb` | A word for the page in the ring of posts. Without it: its number |
| `Image`, `ImageAlt` | On the front page: a picture beside the words, and what is in it. On other pages, `Image` is for links that people share |
| `Tags` | Words with a comma between them. One with a page in `content/tags/` is a link |
| `Status` | For a project. `Retired`, `Finished`, `Archived`, `Abandoned` and `Closed` ones have a list of their own |

Nothing moves or flashes, and even a 10 can be read to the end.

## Example

```yaml
theme: headache

theme_config:
    language: en
    headache: 6
    menu:
        - { page: blog, name: Posts }
        - { page: about, name: About }
```

The templates are `index`, `blog`, `post`, `projects`, `project`, `tags`, `tag` and `search`.
