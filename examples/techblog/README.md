# The Shed Databook, project notes

Notes on home-made gadgets, laid out like the data sheets of electronic parts. It shows:

- a selection table on the front page, made from the headers of the notes
- features and limits from lists in a page's header, and headings that the style sheet numbers
- Markdown with code, tables and a footnote; drawings that follow light and dark
- `sitemap.xml` and `robots.txt` without a plugin, asked for in `config/config.yml`

From the top folder of Alola:

    alola serve --root examples/techblog
    alola build --root examples/techblog --out /tmp/techblog --address https://example.com/
