---
Title: Bin lamp
Description: A lamp by the back door that glows in the colour of tomorrow’s bin.
Date: 2026-10-25
Template: sheet
part: SH-11
revision: A
status: Preliminary
supply: 5 V, 60 mA
does: Shows which bin goes out tonight
features:
    - One colour, one bin, no app
    - Lights from four in the afternoon until the lid bangs
    - Works out the week for itself
    - Knows about bank holidays, once told
limits:
    - [Bins, "1", "4", bins]
    - [Bank holidays, "0", "8", per year]
    - [Arguments settled, "2", "–", per month]
---
## Description

The council collects on Thursdays: recycling one week, rubbish the next, and garden waste with the recycling, but not in winter. There’s a leaflet. There are, by my count, four copies of the leaflet in the
kitchen, from three different years.

The lamp knows one Thursday that was a recycling day. All the others follow from it.

## Code

~~~python
from datetime import date, timedelta

A_RECYCLING_DAY = date(2026, 10, 1)       # a Thursday
MOVED = {date(2026, 12, 24): date(2026, 12, 23)}


def tomorrow_is(today):
    """The bins that go tomorrow: an empty list on most days."""
    tomorrow = today + timedelta(days=1)
    for usual, moved in MOVED.items():
        if tomorrow == usual:
            return []
        if tomorrow == moved:
            tomorrow = usual
            break
    weeks, days = divmod((tomorrow - A_RECYCLING_DAY).days, 7)
    if days:
        return []
    if weeks % 2:
        return ["rubbish"]
    return ["recycling"] + (["garden"] if 3 <= tomorrow.month <= 11 else [])
~~~

`divmod` does the work. The remainder says if it’s a Thursday, and whether the number of weeks is odd says which.

## Colours

| Bin | Colour | Lamp (R, G, B) | Note |
|---|---|---|---|
| Rubbish | White | `180, 170, 150` | The bin’s black. A lamp can’t be |
| Recycling | Blue | `0, 60, 255` | |
| Garden | Green | `20, 200, 40` | Takes turns with blue, a second each |

## Known faults

It goes out when it hears the lid bang. It can’t tell our lid from next door’s. For now that’s a feature: if theirs has gone out, ours ought to.
