# Ida Quennock will have a go, a portfolio

An invented person who does a bit of everything. It shows:

- a front page built from the headers of other pages: each job hangs on the board as its tool
- tools drawn once, in a macro, and used on the board and on the pages of the jobs
- a ticket for each job, from a list in the page's header, and a page 404 with the outline of a missing tool

From the top folder of Alola:

    alola serve --root examples/portfolio
    alola build --root examples/portfolio --out /tmp/portfolio --address https://example.com/

The first shows it at <http://127.0.0.1:8080/>. The second writes plain files to `/tmp/portfolio`, which must not be there yet.
