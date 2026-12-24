# Heavy

Everything has had a long day: the letters of the site's name sink one by one, the posts are pillows that each weigh more than the one above, and the menu has gone all the way down to the floor.

![The front page](screenshot.jpg)

## Settings

All of them are optional, and go under `theme_config` in `config/config.yml`.

| Setting | What it does | Without it |
|---|---|---|
| `menu` | The links on the floor. Each has a `name`, and a `page` (a file in `content/`, without `.md`) or a `url` | No menu |
| `footer` | One line of text below the heap | © with the year and the name of the site |
| `language` | The language you write in, such as `en` or `de` | `en` |
| `icon` | A picture for the browser's tab | A small weight |

## Headers of a page

| Header | What it does |
|---|---|
| `Image`, `ImageAlt` | On the front page: a picture above the words, and what is in it. On other pages, `Image` is for links that people share |
| `Tags` | Words with a comma between them. One with a page in `content/tags/` is a link |
| `Status` | For a project. `Retired`, `Finished`, `Archived`, `Abandoned` and `Closed` ones lie flat at the bottom |

The weights show how long a post takes to read: one for each minute, up to five.

## Example

```yaml
theme: heavy

theme_config:
    language: en
    menu:
        - { page: blog, name: Posts }
        - { page: about, name: About }
    footer: Written lying down.
```

The templates are `index`, `blog`, `post`, `projects`, `project`, `tags`, `tag` and `search`.
