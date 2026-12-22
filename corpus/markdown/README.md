# Markdown compared with Pico's

`cases.json` has 104 short texts, and `pico.json` what Parsedown 1.8.0-beta-7 and
Parsedown Extra 0.8.0-beta-1, which Pico 2.1.4 uses, made of them. The answers
were recorded on 22 December 2026.

`cargo xtask markdown` compares Alola with them, prints the score and writes
`result.txt`. Two texts are the same by the same rules as whole pages. A test
fails if the score drops.

To add a case, put it in `cases.json` and make `pico.json` anew with `run.php`,
which says how.

## The port of Parsedown

`src/content/parsedown` is Parsedown 1.8.0-beta-7 in Rust, under the MIT licence
in `LICENSE-parsedown.txt`. Its HTML has to be the same byte for byte.

`plain.json` has the 104 texts and more awkward ones, each with what Parsedown
alone, without Extra, makes of it: with the usual settings, with each of three
settings turned round, and as a single line. A test compares them all. To add a
text, give it a name and its `md`, and make the file anew, with Pico's container
running as `corpus/README.md` says:

    docker compose -f corpus/docker-compose.yml exec -T pico \
        php /corpus/markdown/run.php plain < corpus/markdown/plain.json > plain-new.json

`cargo xtask markdown-fuzz --seed 1 --cases 20000` makes random texts, asks the
container for Pico's HTML and compares. It cuts the first difference down to a
small text, which then belongs in `plain.json`.

Pico and Alola differ where PHP gives up. Its patterns may take a million steps
and 192 KiB, and Pico shows the marks as text beyond that. Alola does the same
for emphasis and comments that are too long. It still reads brackets that are
more than 3072 deep in each other, a single tag or piece of code of hundreds of
thousands of characters, and emphasis with dozens of `\*` after it which PHP
tries in every combination. On the other hand Alola has no page for quotes, lists
and other markup that are more than 100 deep in each other, nor for links that
take more than 8 MiB from their definitions. It says so with the line.
The cases whose name starts with `SAMPLE` are Pico's own sample pages, under
Pico's MIT licence, which is in `LICENSE-pico.md`.
