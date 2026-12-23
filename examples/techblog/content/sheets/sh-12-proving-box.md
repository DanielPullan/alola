---
Title: Proving box
Description: A picnic box and a light bulb that keep bread dough at 26 degrees.
Date: 2026-12-06
Template: sheet
part: SH-12
revision: B
status: In service
supply: 12 V, 25 W
does: Keeps dough warm while it rises
features:
    - Holds 26 °C to within a degree in a shed at 4 °C
    - Heater is a 25 W car bulb, so you can see that it’s on
    - Two loaves, or one loaf and a cat
    - No screen, no buttons, no opinions
limits:
    - [Temperature inside, "20", "30", °C]
    - [Time without looking, "0", "14", h]
    - [Cats, "0", "0", cats]
---
## Description

Dough wants 26 degrees. My kitchen in December has other plans. The box is a picnic box with a bulb at the bottom, a small fan, and a sensor stuck to the tin with tape.

The bulb is either on or off. It goes on below 25.6 and off above 26.4. In between it stays as it was, and that gap is the whole trick: without it, the relay clicks twice a second all night.

![Temperature in the box over three hours. It climbs from 4 to 26 degrees in 50 minutes, goes a little over, then stays between 25.5 and 26.7.](%assets_url%/warm-up.svg)

## Code

~~~python
LOW, HIGH = 25.6, 26.4


def bulb(celsius, is_on):
    """Whether the bulb should be on now."""
    if celsius is None:          # the sensor has come unstuck
        return False
    if celsius < LOW:
        return True
    if celsius > HIGH:
        return False
    return is_on
~~~

The first `if` came with revision B. In revision A a missing reading counted as 0, and 0 is very cold. That loaf’s in the garden. Birds look at it.

## Results

| Flour | At 19 °C, on the side | At 26 °C, in the box |
|---|---:|---:|
| White | 2 h 40 | 1 h 25 |
| Half wholemeal | 3 h 10 | 1 h 40 |
| Rye, with a starter | 9 h | 5 h 15 |

*Time until it had doubled, by a rubber band round the jar.* One loaf of each, so don’t build a theory on it.
