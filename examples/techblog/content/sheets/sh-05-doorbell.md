---
Title: Doorbell with manners
Description: A doorbell that knows when somebody is asleep, and blinks a lamp in its place.
Date: 2025-09-07
Template: sheet
part: SH-05
revision: B
status: In service
supply: 5 V, 80 mA
does: Rings, or doesn’t, depending
features:
    - Two outputs, a bell and a lamp in the kitchen
    - Goes quiet by a switch on the cot, not by a timetable
    - Goes loud again by itself, so nobody has to remember
    - Rings anyway if you mean it
limits:
    - [Time between presses, "0.05", "–", s]
    - [Quiet period, "0", "150", min]
    - [Callers who give up, "–", "not tested", callers]
---
## Description

There’s a big friendly switch on the end of the cot. Press it and the bell is off for two and a half hours, which is longer than any nap on record. In that time the
button at the door blinks the kitchen lamp.

Three presses within four seconds ring the bell whatever the switch says. It’s for emergencies. Neighbours have it explained to them. The man who brings parcels worked
it out by himself in a day.

## States

| State | One press | Three quick presses | Leaves when |
|---|---|---|---|
| Loud | Bell | Bell, three times | Cot switch is pressed |
| Quiet | Lamp | Bell | 150 minutes have gone, or the switch is pressed again |

I drew a third state, *Dusk*, and spent a week on it. Nobody could tell me what it was for, and that included me.

## Code

~~~c
#include <stdbool.h>
#include <stdint.h>

#define QUIET_MS   (150UL * 60 * 1000)
#define INSIST_MS  4000UL

static bool quiet;
static uint32_t quiet_since;
static uint32_t last[2];     /* the two presses before this one */

/* True if the bell should ring, false for the lamp. */
bool door_pressed(uint32_t now)
{
    bool insists = last[0] != 0 && now - last[0] < INSIST_MS;

    last[0] = last[1];
    last[1] = now;
    if (quiet && now - quiet_since >= QUIET_MS)
        quiet = false;
    return !quiet || insists;
}

void cot_pressed(uint32_t now)
{
    quiet = !quiet;
    quiet_since = now;
}
~~~

`now - quiet_since` looks as if it goes wrong when the counter wraps round after 49 days. It doesn’t: both are unsigned, so the difference wraps as well and comes out
right. What does go wrong is comparing `now` with `quiet_since + QUIET_MS`, which is what revision A did, at ten past four, on the forty-ninth night.
