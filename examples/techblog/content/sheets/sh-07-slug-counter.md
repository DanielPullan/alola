---
Title: Slug counter
Description: A camera that counted slugs on a path, and what it counted in fact.
Date: 2026-03-15
Template: sheet
part: SH-07
revision: A
status: Withdrawn
supply: 5 V, 600 mA
does: Counts slugs on a path at night
features:
    - One picture a minute, from dusk to dawn
    - Red light, which slugs don’t mind
    - Finds anything dark, wet and slow
    - Also finds leaves, twigs and me
limits:
    - [Slugs in one picture, "0", "12", slugs]
    - [Speed of slug, "0.2", "2", mm/s]
    - [Patience of family, "–", "9", nights]
---
## Description

I wanted to know if the copper tape works. For that you have to count slugs with the tape and without it, and I’m not going out at three in the morning with a clipboard. So
I wrote a program to do it, which took a month of evenings, all of which ended at about three in the morning.

It takes two pictures a minute apart and subtracts one from the other. What’s changed is a slug.

## Results

| Night | Tape | It counted | I counted, from the pictures |
|---|---|---:|---:|
| 1 | No | 41 | 40 |
| 2 | No | 38 | 11 |
| 3 | Yes | 9 | 9 |
| 4 | Yes | 212 | 3 |
| 5 | No | 0 | 26 |

Night 2 was windy. Night 4 was rain: every drop on the path is dark and wet. On night 5 it was so cold that they didn’t move a body’s length in a minute, so nothing changed, and
the program saw an empty path with 26 slugs on it.

## Why it’s withdrawn

I could have gone on. There’s a rule for wind and a rule for rain, and I’d begun to write one for cold.[^rules] But I’d looked at every picture by hand to check the program, and by the
end of that I had my answer: fewer with the tape, by about two thirds. The counting was done. I’d done it.

So the part worked, if you take the part to be *me with a folder of pictures*. The camera’s now watching the bird box, where it only has to be nice to look at.

[^rules]: When each new case needs a rule of its own, the idea underneath is wrong. I’ve written this on the inside of the shed door.
