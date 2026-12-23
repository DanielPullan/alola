# Slack Water, a journal

An invented journal from an invented river. It shows:

- a drawing made by the template: each entry has a `tide` in its header, and the water stands that high on its page
- the newest entry in full on the front page, with Pico's filter `content`
- links to the entry before and after, a margin for the details, footnotes, and a glossary as a definition list

From the top folder of Alola:

    alola serve --root examples/journal
    alola build --root examples/journal --out /tmp/journal --address https://example.com/

The first shows it at <http://127.0.0.1:8080/>. The second writes plain files to `/tmp/journal`, which must not be there yet.
