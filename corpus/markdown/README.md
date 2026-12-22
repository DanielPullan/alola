# Markdown compared with Pico's

`cases.json` has 104 short texts, and `pico.json` what Parsedown 1.8.0-beta-7 and
Parsedown Extra 0.8.0-beta-1, which Pico 2.1.4 uses, made of them. The answers
were recorded on 22 December 2026.

`cargo xtask markdown` compares Alola with them, prints the score and writes
`result.txt`. A test fails if the score drops. The score leaves out white space
next to tags. By the stricter rules for whole pages it is lower, and shown too.

To add a case, put it in `cases.json` and make `pico.json` anew with `run.php`.
The cases whose name starts with `SAMPLE` are Pico's own sample pages, under
Pico's MIT licence, which is in `LICENSE-pico.md`.
