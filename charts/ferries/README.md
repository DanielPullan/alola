# Ferry routes for the sea charts

**For pictures only. Not for navigation.** Looked up on 22 December 2026.

`dorset-ferries.json` holds the routes. Each one lists its own sources, status and estimated parts.
The script that joined the pieces isn't kept: change the points in this file.

## Credit to show

> Ferry routes © OpenStreetMap contributors, available under the Open Database License. https://www.openstreetmap.org/copyright

- OpenStreetMap asks for its credit and for the licence to be made clear. Offline or in print, show the address in full.
- The points are adapted from OpenStreetMap, so `dorset-ferries.json` is itself under the ODbL 1.0. Pass on the points, or a page
  that holds them, with that licence named and linked. By my reading a picture or a video needs only the credit. That is not legal advice.
- The checks used OS OpenMap – Local, OS Terrain 50 and EMODnet, which the charts already credit.

## How the lines were made

- OpenStreetMap `route=ferry` ways from overpass-api.de, 22 December 2026. The Cherbourg line has been taken off the map since the route
  ended, so it comes from the map as it stood on 1 July 2026.
- Corners smoothed: about 90 m along the line in the harbour, 500 m at sea, 25 to 150 m for small boats.
- Each line was checked every 5 m in the box against the full-detail tidal water, less the foreshore. Only the ends of the small ferries at a quay or slipway touch land.
  Squares that are all sea follow the chart's own rule.
- The three ship lines keep to the Middle Ship Channel and Swash Channel as OpenStreetMap maps them, but for under 200 m in all, by at most 62 m.
- EMODnet's depths (cells of about 100 m) agree with the channel, but are too coarse to prove it at the harbour mouth.

## Doubts

- Cherbourg: ended on 12 October 2026. South of the Swash Channel its line is a straight one to Cherbourg, not a recorded track.
- Guernsey and Saint-Malo: no page read shows whether it sails in midwinter.
- Swanage: no mapped line; drawn by hand from the harbour mouth. Dates for 2026 not found.
- Weymouth rowing ferry: season and times not found.
- Most waiting times, harbour speeds and the fast ships' sea speeds are estimates, marked as such.
- Length for the Cherbourg ship: the operator says 158 m, the harbour commissioners 166 m.
- Left out: a landing craft from Sandbanks to Brownsea, by booking only (its page would not open and no line is mapped); a Weymouth to Portland boat (operator
  listed as closed); ferries at Tuckton and Wick (just east of the box); ships from Portsmouth and Rosslare that cross the far south of the box.
