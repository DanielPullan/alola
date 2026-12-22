# Sea charts at night, as moving backgrounds

`dorset.html` is the coast of Dorset, with its ferries, lifeboats and now and then a helicopter. `sea.html` is a made-up sea with an
island. Each is one file that works offline and asks for nothing: open it in a browser. All else here is only for building
`dorset.html`. The source of `sea.html` is in `../web/extras`. Stills are in `pictures/`.

The keys below are those of `dorset.html`.

**These are pictures, not charts. Do not use them for navigation.**

| Key | What it does |
|---|---|
| F, or a double click | Full screen |
| Space | Drop anchor, set sail |
| N | Names of places, on and off |
| H | A rescue with a lifeboat and a helicopter, at once |
| I | Sources and credits |

Add `#day` to the address for the paper colours, `#names` to begin with the names, or `#day,names` for both. The boats stay still if the system asks for less motion.

## What is real

- The coast, the water, the foreshore, the rivers and the hills, with their shapes simplified.
- The depths. Each figure is the EMODnet model's depth at that spot, in metres below the lowest tide, rounded.
- The lines of the ferries, apart from the stretches named below.
- The scale round the edge, in minutes of longitude and latitude, and north on the compass rose.

- The places of the names, from OS Open Names. Two are set by eye, as that data doesn't have them: Poole Harbour and Portland Harbour.

The small boats and their ways are made up, and so are all times: the ferries keep no timetable.

## The ferries

The ferries are those of a normal season: Cherbourg, Guernsey and Saint-Malo, Jersey, the Sandbanks chain ferry, Brownsea Island
and Swanage. Poole to Cherbourg ran until October 2026. The chain ferry waits at its side while anything is about to pass,
and the big ships go one after the other. Estimated: the outer ends of the three ship lines, and most of the way to Swanage,
which is drawn by hand. `ferries/README.md` has the details.

The points are in `ferries/dorset-ferries.json`, a file of their own under the Open Database License:

> Ferry routes © OpenStreetMap contributors, available under the [Open Database License](https://opendatacommons.org/licenses/odbl/1-0/). https://www.openstreetmap.org/copyright

## The rescues

Every 8 to 12 minutes a lifeboat goes to a small boat that lies still and brings it home. The first goes out 4 to 9 minutes after
the page opens. About once in 40 to 60 minutes a helicopter comes too. They always end well. All of them are made up. With reduced motion there are none.

Lifeboats are the RNLI's. They set out from its four stations in the picture, Lyme Regis, Weymouth, Swanage and Poole, placed by
the postcodes that rnli.org gives. Rescue helicopters are HM Coastguard's. This one comes from the direction of Lee-on-Solent, which
had 260 of the 2,849 taskings in the year to March 2025 (gov.uk). Reports from when the Portland base closed in 2017 say that Lee-on-Solent
covers the sea east of Portland Bill, so the helicopter prefers calls there. The base's own position is set by eye.

## Sources

The code here has Alola's MIT licence. The map data doesn't: it keeps the licences below, also inside `dorset.html` and the stills.

| Data | From | Licence |
|---|---|---|
| OS OpenMap – Local (2026-10), squares SY and SZ | api.os.uk/downloads | Open Government Licence v3.0 |
| OS Terrain 50 (2026-07) | api.os.uk/downloads | Open Government Licence v3.0 |
| OS Open Names (2026-10) | api.os.uk/downloads | Open Government Licence v3.0 |
| EMODnet Digital Bathymetry (DTM 2024), a cut-out | ows.emodnet-bathymetry.eu | CC BY 4.0 |

The credits, which key I shows as well and which must stay with the pictures:

> Contains OS data © Crown copyright and database right 2026.

> EMODnet Digital Bathymetry (DTM 2024), EMODnet Bathymetry Consortium, https://doi.org/10.12770/cf51df64-56f9-4a99-b1aa-36b8d7b743a1.
> This data product was created by EMODnet and is owned by the EU and licensed under the Creative Commons Attribution 4.0 International (CC BY 4.0) license.

Ordnance Survey leaves out the 10 km squares that are all sea. The build takes a square for sea if OS Terrain 50 has no
tile there either.

## Building

    python3.12 -m venv venv && ./venv/bin/pip install --only-binary :all: -r requirements.txt
    ./venv/bin/python -I build.py dorset
    ./test.sh dorset
    node tests/names.mjs out/dorset.html out/dorset-named.json && ./venv/bin/python -I tests/names.py dorset
    # test.sh puts out/dorset.html beside this file, if it passes
    node shoot.mjs dorset.html out/dorset-3840x2160.png 1920 1080 2

The data is fetched once, into `data/`. Another place in Great Britain needs a name, a title and a box in `places.json`, in metres on
the National Grid: left, bottom, right, top. `views` is optional and says which part to show for each shape of window
(width divided by height). `names` is optional too, the most important first: what to write, how, and which
entry of OS Open Names it is. The build stops if that isn't exactly one.
`ferries` picks routes from `ferries/<name>-ferries.json`, with the seconds until the first sailing and between sailings. `rescues`
names the lifeboat stations with their postcodes, and the helicopter's base. The ways of the boats suit coasts and harbours, not rivers.

`test.sh` sails every way with the page's own code. It checks each point against the full-detail water polygons, and the
line ahead of the boat against its movement. It does the same for the ferries and runs them for eight hours to see that nothing
passes the moving chain ferry. The names test looks for names across the shore at 14 sizes. `node tests/run.mjs dorset.html` tries the keys and measures for a minute.
