# Swatches

A paint card: each post is a colour with a name and a number, and the paint gets onto its page in one of five ways.

![The front page](screenshot.jpg)

A post picks one of 24 paints by the letters of its address, and keeps it. Its number is its date.

## Settings

All are optional, below `theme_config` in `config/config.yml`.

| Setting | Default | What it does |
|---|---|---|
| `paint` | `Third Biscuit` | The paint of pages without a date: one from the card, or a colour such as `"#8ed0e2"` |
| `menu` | none | Each item has a `name`, and a `page` (its file in `content/`, without `.md`) or a `url` |
| `footer` | none | One line of text at the foot of every page |
| `language` | `en` | The language you write in |
| `icon` | the theme’s own | The small picture in the browser’s tab, such as `%assets_url%/icon.svg` |

Dates follow the setting `date_format` of the site. Without it, the theme writes them in its own way.

## Headers

| Header | Default | What it does |
|---|---|---|
| `Paint` | picked for you | One from the card, or a colour such as `"#8ed0e2"` |
| `PaintName` | the name on the card | Your own name for it |
| `Image` | the first letter of the title | The picture on the paint |
| `Status` | none | For projects, such as `Active`. Those with `Retired` have a list of their own |

`Template: page` has wider lines, for tables and long lists.

## The card

| | | | |
|---|---|---|---|
| Third Biscuit | Lido in April | Forgotten Crumpet | Custard Skin |
| Borrowed Cardigan | Power Cut | Next Door’s Hedge | Bathroom, 1974 |
| Sunburnt Ankles | Second-Best Scissors | Landlord | Bank Holiday Sky |
| Swimming Certificate | Beetroot Incident | Municipal Bench | Warm Side of the Pillow |
| Lost Glove | Paddling Pool | Tea, Forgotten | Mint, After Dinner |
| Traffic Cone, Retired | Sherbet Regret | Aunt’s Good Curtains | Chalk, Mostly |

## Example

    ---
    Title: A shed with a view
    Date: 2026-02-03
    Paint: "#7fa35b"
    PaintName: Shed, Second Coat
    Template: post
    ---
