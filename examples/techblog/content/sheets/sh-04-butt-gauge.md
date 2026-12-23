---
Title: Water butt gauge
Description: Says how full the water butt is without anyone going out to knock on it.
Date: 2025-04-13
Template: sheet
part: SH-04
revision: C
status: In service
supply: 2 × AA
does: Measures the depth of a water butt
features:
    - Ultrasonic, so nothing gets wet that shouldn’t
    - One reading an hour, or on demand by shouting
    - Fourteen months on two AA cells, so far
    - Tells a full butt from a frozen one, mostly
limits:
    - [Depth, "0.03", "0.92", m]
    - [Air temperature, "−6", "38", °C]
    - [Spiders in the horn, "0", "1", spider]
---
## Description

The sensor sits under the lid and looks down. It sends a click, listens for the echo and gives the time it took, in microseconds. Half that time, multiplied by the
speed of sound, is the distance to the water. The depth is what’s left.

![Side view of the butt: the sensor under the lid, the gap of air it measures, and the depth of water below it.](%assets_url%/butt.svg)

The one thing that isn’t in the usual example code is the temperature. Sound goes about 0.6 m/s faster for every degree, and a black plastic butt in July is a good
deal warmer than one in January. Without the correction, mine gained 3 cm of rain every sunny afternoon.

## Code

~~~python
BUTT = 0.95      # from the sensor to the bottom, in metres


def depth(echo_us, celsius):
    """How deep the water is, in metres, from the time of an echo."""
    speed = 331.3 + 0.606 * celsius
    gap = speed * echo_us / 1_000_000 / 2
    return max(0.0, BUTT - gap)


def steady(readings):
    """The middle one of several, so one drip can't spoil it."""
    return sorted(readings)[len(readings) // 2]
~~~

The `max` is there for the day that I took the butt away to clean it. The gauge measured the distance to the patio and reported a depth of minus eleven centimetres.

## Calibration

Done with a bucket that holds 10 litres and a daughter who can count.

| Buckets | Depth by stick (m) | Depth by gauge (m) | Error (mm) |
|---:|---:|---:|---:|
| 2 | 0.10 | 0.11 | +10 |
| 6 | 0.31 | 0.31 | 0 |
| 10 | 0.52 | 0.51 | −10 |
| 14 | 0.73 | 0.73 | 0 |
| 17 | 0.88 | 0.86 | −20 |

The butt gets wider in the middle. I’ve left that out, and I know I have.
