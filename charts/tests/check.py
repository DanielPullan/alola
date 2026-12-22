"""Checks each sailed point, each line ahead and each name against the
full-detail data, read afresh. The data stops the water at a bridge, so a point
there has to lie between two pieces of water and near a road or a railway."""
import csv, io, json, sys
from pathlib import Path
HERE = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(HERE))
import numpy as np, shapely
from shapely.ops import unary_union
import build

name = sys.argv[1]
place = json.loads((HERE / 'places.json').read_text())[name]
box = place['box']
frame = build.make_box(*box)
points = np.fromfile(HERE / 'out' / f'{name}-points.bin').reshape(-1, 2)
tidal, dry, archives = [], [], []
for square in {build.square_name(x, y) for x, y in build.tiles(box, 100000)}:
    archives.append(build.os_product('OpenMapLocal', square, 'ESRI® Shapefile', f'os-{square.lower()}'))
    tidal += build.read_layer(archives[-1], 'TidalWater', frame)
    dry += build.read_layer(archives[-1], 'Foreshore', frame)
_, has = build.read_heights(box)
empty = [build.make_box(x, y, x + 10000, y + 10000) for x, y in build.tiles(box, 10000) if (x, y) not in has]
pieces = shapely.STRtree(shapely.get_parts(unary_union(tidal)))
dry = shapely.STRtree(dry)
made = shapely.points(points)


def hits(tree, shapes):
    found = np.zeros(len(shapes), bool)
    found[tree.query(shapes, 'intersects')[0]] = True
    return found


in_water = hits(pieces, made)
open_sea = hits(shapely.STRtree(empty), made) & ~in_water
left = np.nonzero(~in_water & ~open_sea)[0]
bridged = 0
if len(left):
    near = [line for archive in archives for line in build.read_lines(archive, ('Road', 'RailwayTrack'), shapely.MultiPoint(points[left]).buffer(45))]
    lines = shapely.STRtree(near)
    for i in left:
        close = sorted(made[i].distance(pieces.geometries[k]) for k in pieces.query(made[i].buffer(85), 'intersects'))
        is_near = lines.query_nearest(made[i], return_distance=True, all_matches=False)[1]
        bridged += len(close) > 1 and close[0] + close[1] <= 85 and len(is_near) > 0 and is_near[0] <= 45
on_dry = hits(dry, made)
on_land = len(left) - bridged
print(f'{len(made)} points: {in_water.sum()} in tidal water, {open_sea.sum()} in squares that are all sea, {bridged} under bridges, '
      f'{on_land} on land, {on_dry.sum()} on foreshore')
under = [build.under_bridges(unary_union(tidal), frame, archives)[0]] if bridged else []
land = shapely.get_parts(frame.difference(unary_union([*tidal, *empty, *under])))
land = shapely.STRtree([g for g in land if g.area > 1])
print(f'closest to land: {land.query_nearest(made[::3], return_distance=True, all_matches=False)[1].min():.0f} m')
tips = shapely.linestrings(np.fromfile(HERE / 'out' / f'{name}-tips.bin').reshape(-1, 2, 2))
crossing = hits(land, tips) | hits(dry, tips)
print(f'{len(tips)} lines ahead, at five screen sizes: {crossing.sum()} touch land, a breakwater or foreshore')

known = {}
if place['names']:
    archive = build.os_product('OpenNames', 'GB', 'CSV', 'open-names')
    squares = {build.square_name(x, y) for x, y in build.tiles(box, 100000)}
    for file in archive.namelist():
        if file.startswith('Data/') and file.endswith('.csv') and file.split('/')[-1][:2] in squares:
            for row in csv.reader(io.TextIOWrapper(archive.open(file), 'utf-8-sig')):
                known.setdefault((row[2], row[7]), []).append((float(row[8]), float(row[9])))
wrong, by_eye = [], []
drawn = json.loads((HERE / 'out' / f'{name}-names.json').read_text())
for (label, kind, how), (text, _, x, y, *_) in zip(place['names'], drawn, strict=True):
    x, y = x + box[0], y + box[1]
    if 'by eye' in how:
        by_eye.append(f'{label} ({"in" if hits(pieces, shapely.points([[x, y]]))[0] else "not in"} tidal water)')
    elif text != label or not any(abs(x - a) <= 1 and abs(y - b) <= 1 for a, b in known.get((how['data'], how['type']), [])):
        wrong.append(label)
print(f'{len(drawn)} names: {len(wrong)} not where the data says {wrong}; by eye: {", ".join(by_eye) or "none"}')

ferries = np.fromfile(HERE / 'out' / f'{name}-ferry-points.bin').reshape(-1, 3)
bad = 0
if len(ferries):
    given = {r['id']: r for r in json.loads((HERE / 'ferries' / f'{name}-ferries.json').read_text())['routes']}
    for number, key in enumerate(place['ferries']['show']):
        mine = ferries[ferries[:, 0] == number][:, 1:]
        spots = shapely.points(mine)
        fine = (hits(pieces, spots) | hits(shapely.STRtree(empty), spots)) & ~hits(dry, spots)
        if under:
            fine |= shapely.intersects(under[0], spots)
        # A small ferry comes up to a quay or a slipway, where the land begins.
        ends = np.minimum(np.hypot(*(mine - mine[0]).T), np.hypot(*(mine - mine[-1]).T))
        at_quay = ~fine & (ends < 60) & (given[key]['kind'] != 'ship')
        bad += (~fine & ~at_quay).sum()
        print(f'{given[key]["name"]}: {len(mine)} points, {(~fine & ~at_quay).sum()} off the water, {at_quay.sum()} at a quay or slipway')
    # The lifeboats' lines come after the ferries', and begin at a berth.
    mine = ferries[ferries[:, 0] >= len(place['ferries']['show'])]
    if len(mine):
        spots = shapely.points(mine[:, 1:])
        off = ~(hits(pieces, spots) | hits(shapely.STRtree(empty), spots)) | hits(dry, spots)
        bad += off.sum()
        print(f'{len(set(mine[:, 0]))} lifeboat lines: {len(mine)} points, {off.sum()} off the water')
    lines = shapely.linestrings(np.fromfile(HERE / 'out' / f'{name}-ferry-tips.bin').reshape(-1, 2, 2))
    lines = lines[shapely.length(lines) > 0]
    over = hits(land, lines) | hits(dry, lines)
    bad += over.sum()
    print(f'{len(lines)} lines ahead of ferries and lifeboats: {over.sum()} touch land, a breakwater or foreshore')
sys.exit(1 if on_land or on_dry.any() or crossing.any() or wrong or bad else 0)
