"""Makes one animated sea chart, as one HTML file, for a place in places.json.

    nice ./venv/bin/python -I build.py dorset

Data is fetched once into data/, each download in a folder of its own.
All lengths are metres on the British National Grid (EPSG:27700).
"""
import base64, csv, hashlib, heapq, io, json, math, random, struct, sys, time, urllib.parse, urllib.request, zipfile
from pathlib import Path

import numpy as np
import pyproj
import shapefile
import shapely
from shapely.geometry import LineString, MultiPolygon, Polygon, box as make_box
from shapely.ops import unary_union

HERE = Path(__file__).resolve().parent
DATA = HERE / 'data'
OS_API = 'https://api.os.uk/downloads/v1/products'
EMODNET = 'https://ows.emodnet-bathymetry.eu/wcs'
AGENT = {'User-Agent': 'chart-builder/1.0'}

DEPTHS = [5, 10, 15, 20, 30, 40, 50, 60]
# The size of a pixel is that of the widest usual view on a 1440 pixel screen.
SCREEN = 1440


def say(*what):
    print(f'{time.process_time():6.1f}s', *what, flush=True)


# ---------------------------------------------------------------- downloads

def fetch(url, path, md5=None):
    if not path.exists():
        path.parent.mkdir(parents=True, exist_ok=True)
        say('fetching', path.relative_to(HERE))
        part = path.with_suffix('.part')
        with urllib.request.urlopen(urllib.request.Request(url, headers=AGENT), timeout=300) as answer, open(part, 'wb') as out:
            while block := answer.read(1 << 20):
                out.write(block)
        part.rename(path)
    if md5 and hashlib.md5(path.read_bytes()).hexdigest() != md5:
        raise SystemExit(f'{path} is not the file that Ordnance Survey lists')
    return path


def os_product(product, area, form, folder):
    path = DATA / folder / 'a.zip'
    if path.exists():
        return zipfile.ZipFile(path)
    listing = fetch(f'{OS_API}/{product}/downloads', DATA / 'lists' / f'{product}.json')
    entry = next(d for d in json.loads(listing.read_text()) if d['area'] == area and d['format'] == form and not d.get('subformat'))
    return zipfile.ZipFile(fetch(entry['url'], path, entry['md5']))


def square_name(x, y):
    """The two letters of the 100 km square."""
    letters = 'ABCDEFGHJKLMNOPQRSTUVWXYZ'
    e, n = int(x // 100000), int(y // 100000)
    first = (19 - n) - (19 - n) % 5 + (e + 10) // 5
    second = (19 - n) * 5 % 25 + e % 5
    return letters[first] + letters[second]


def tiles(box, size):
    for x in range(int(box[0] // size) * size, int(math.ceil(box[2] / size)) * size, size):
        for y in range(int(box[1] // size) * size, int(math.ceil(box[3] / size)) * size, size):
            yield x, y


# --------------------------------------------------------------- reading

def read_layer(archive, layer, frame):
    """The polygons of one layer inside the frame, in full detail."""
    names = [n[:-4] for n in archive.namelist() if n.endswith(f'_{layer}.shp')]
    if not names:
        return []
    parts = {ext: io.BytesIO(archive.read(f'{names[0]}.{ext}')) for ext in ('shp', 'shx', 'dbf')}
    found = []
    x0, y0, x1, y1 = frame.bounds
    for shape in shapefile.Reader(**parts).iterShapes():
        bx0, by0, bx1, by1 = shape.bbox
        if bx1 < x0 or bx0 > x1 or by1 < y0 or by0 > y1:
            continue
        geometry = shapely.make_valid(shapely.geometry.shape(shape.__geo_interface__))
        cut = shapely.intersection(geometry, frame)
        if not cut.is_empty:
            found.append(cut)
    return found


def read_lines(archive, layers, area):
    """Roads and railways where they cross the area."""
    shapely.prepare(area)
    x0, y0, x1, y1 = area.bounds
    found = []
    for layer in layers:
        names = [n[:-4] for n in archive.namelist() if n.endswith(f'_{layer}.shp')]
        if not names:
            continue
        for shape in shapefile.Reader(shp=io.BytesIO(archive.read(f'{names[0]}.shp'))).iterShapes():
            bx0, by0, bx1, by1 = shape.bbox
            if bx1 < x0 or bx0 > x1 or by1 < y0 or by0 > y1 or len(shape.points) < 2:
                continue
            line = LineString(shape.points)
            if area.intersects(line):
                found.append(line)
    return found


def under_bridges(tidal, frame, archives):
    """The data stops the water at each bridge. This gives the gaps, up to 80 m,
    where a road or a railway crosses between two pieces of water, and the lines."""
    parts = shapely.STRtree(polygons(tidal))
    closed = tidal.buffer(40, quad_segs=2).buffer(-40.5, quad_segs=2).intersection(frame).difference(tidal)
    gaps = [g for g in polygons(closed, 30) if len(parts.query(g.buffer(1.5), 'intersects')) > 1]
    if not gaps:
        return Polygon(), Polygon()
    area = unary_union(gaps)
    lines = [line for archive in archives for line in read_lines(archive, ('Road', 'RailwayTrack'), area)]
    if not lines:
        return Polygon(), Polygon()
    tree = shapely.STRtree(lines)
    gaps = [g for g in gaps if len(tree.query(g, 'intersects'))]
    area = only_polygons(unary_union(gaps).buffer(1.5))
    return area, unary_union(lines).intersection(area.buffer(4))


def find_names(box, wanted):
    """Where the names of places.json are: from OS Open Names, or by eye."""
    if not wanted:
        return []
    archive = os_product('OpenNames', 'GB', 'CSV', 'open-names')
    squares = {f'{square_name(x, y)}{x // 10000 % 10}{y // 10000 % 10}' for x, y in tiles(box, 20000)}
    known = {}
    for name in archive.namelist():
        if name.split('/')[-1][:4] not in squares:
            continue
        for row in csv.reader(io.TextIOWrapper(archive.open(name), 'utf-8-sig')):
            known.setdefault((row[2], row[7]), []).append((float(row[8]), float(row[9])))
    found = []
    for label, kind, how in wanted:
        spots = [how['by eye']] if 'by eye' in how else known.get((how['data'], how['type']), [])
        spots = [s for s in spots if box[0] < s[0] < box[2] and box[1] < s[1] < box[3]]
        if len(spots) != 1:
            raise SystemExit(f'{label}: the data has {len(spots)} of {how}, not one')
        x, y = spots[0]
        found.append([label, kind, round(x - box[0]), round(y - box[1]), how.get('turn', 0), how.get('on', '')])
    return found


def read_heights(box):
    """OS Terrain 50 on a 100 m grid, and the 10 km squares it has."""
    archive = os_product('Terrain50', 'GB', 'ASCII Grid and GML (Grid)', 'terrain50')
    by_square = {n.split('/')[-1][:4]: n for n in archive.namelist() if n.endswith('.zip')}
    x0, y0, x1, y1 = box
    grid = np.zeros((int((y1 - y0) / 100) + 1, int((x1 - x0) / 100) + 1))
    has = set()
    for x, y in tiles(box, 10000):
        name = f'{square_name(x, y)}{x // 10000 % 10}{y // 10000 % 10}'.lower()
        if name not in by_square:
            continue
        has.add((x, y))
        inner = zipfile.ZipFile(io.BytesIO(archive.read(by_square[name])))
        lines = inner.read(next(n for n in inner.namelist() if n.endswith('.asc'))).decode('ascii').splitlines()
        start = next(i for i, line in enumerate(lines) if line[:1] in '-0123456789')
        tile = np.array([line.split() for line in lines[start:]], dtype=float)[::-1]
        tile = tile.reshape(100, 2, 100, 2).mean(axis=(1, 3))
        for row in range(100):
            for column in range(100):
                r, c = (y + row * 100 - y0) // 100, (x + column * 100 - x0) // 100
                if 0 <= r < grid.shape[0] and 0 <= c < grid.shape[1]:
                    grid[int(r), int(c)] = tile[row, column]
    return grid, has


def read_tiff(path):
    """The one kind of TIFF that the EMODnet service gives: plain float tiles."""
    raw = path.read_bytes()
    order = '<' if raw[:2] == b'II' else '>'
    at, = struct.unpack_from(order + 'I', raw, 4)
    sizes = {1: 'B', 2: 'B', 3: 'H', 4: 'I', 11: 'f', 12: 'd'}
    tags = {}
    for i in range(struct.unpack_from(order + 'H', raw, at)[0]):
        tag, kind, count = struct.unpack_from(order + 'HHI', raw, at + 2 + i * 12)
        if kind not in sizes:
            continue
        code = sizes[kind]
        place = at + 2 + i * 12 + 8
        if struct.calcsize(code) * count > 4:
            place, = struct.unpack_from(order + 'I', raw, place)
        tags[tag] = struct.unpack_from(f'{order}{count}{code}', raw, place)
    if tags[259][0] != 1 or tags[258][0] != 32 or tags[339][0] != 3:
        raise SystemExit('EMODnet sent another kind of TIFF')
    width, height, tw, th = tags[256][0], tags[257][0], tags[322][0], tags[323][0]
    grid = np.zeros((height, width))
    for i, offset in enumerate(tags[324]):
        row, column = divmod(i, math.ceil(width / tw))
        tile = np.frombuffer(raw, order + 'f4', tw * th, offset).reshape(th, tw)
        piece = grid[row * th:(row + 1) * th, column * tw:(column + 1) * tw]
        piece[:] = tile[:piece.shape[0], :piece.shape[1]]
    step_x, _, _, left, _, step_y, _, top = tags[34264][:8]
    return grid, left, top, step_x, step_y


def read_depths(name, box, to_degrees):
    """EMODnet heights (depths are negative, from the lowest tide) at 100 m."""
    corners = [to_degrees.transform(x, y) for x in (box[0], box[2]) for y in (box[1], box[3])]
    lon, lat = [c[0] for c in corners], [c[1] for c in corners]
    query = urllib.parse.urlencode([
        ('service', 'WCS'), ('version', '2.0.1'), ('request', 'GetCoverage'), ('CoverageId', 'emodnet__mean'), ('format', 'image/tiff'),
        ('subset', f'Lat({min(lat) - 0.05:.2f},{max(lat) + 0.05:.2f})'), ('subset', f'Long({min(lon) - 0.05:.2f},{max(lon) + 0.05:.2f})')])
    grid, left, top, step_x, step_y = read_tiff(fetch(f'{EMODNET}?{query}', DATA / f'emodnet-{name}' / 'depth.tif'))
    xs, ys = np.meshgrid(np.arange(box[0], box[2] + 1, 100), np.arange(box[1], box[3] + 1, 100))
    lon, lat = to_degrees.transform(xs, ys)
    c, r = (lon - left) / step_x - 0.5, (lat - top) / step_y - 0.5
    c0, r0 = np.floor(c).astype(int), np.floor(r).astype(int)
    s, t = c - c0, r - r0
    g = grid
    return ((g[r0, c0] * (1 - s) + g[r0, c0 + 1] * s) * (1 - t) + (g[r0 + 1, c0] * (1 - s) + g[r0 + 1, c0 + 1] * s) * t)


# --------------------------------------------------------------- shapes

def blur(grid, sigma):
    reach = int(sigma * 3) + 1
    weights = np.exp(-0.5 * (np.arange(-reach, reach + 1) / sigma) ** 2)
    weights /= weights.sum()
    for axis in (0, 1):
        padded = np.pad(grid, [(reach, reach) if a == axis else (0, 0) for a in (0, 1)], mode='edge')
        grid = np.apply_along_axis(lambda line: np.convolve(line, weights, 'valid'), axis, padded)
    return grid


def outline(grid, level, box, step=100):
    """Marching squares: closed rings round all that is higher than the level."""
    grid = np.pad(grid, 1, constant_values=-1e4)
    rows, columns = grid.shape
    high = grid > level
    count = high[:-1, :-1].astype(int) + high[:-1, 1:] + high[1:, 1:] + high[1:, :-1]
    following, points = {}, {}

    def edge(a, b):
        a, b = min(a, b), max(a, b)
        if (a, b) not in points:
            (ra, ca), (rb, cb) = a, b
            share = min(0.98, max(0.02, (level - grid[a]) / (grid[b] - grid[a])))
            points[a, b] = (box[0] + (ca + (cb - ca) * share - 1) * step, box[1] + (ra + (rb - ra) * share - 1) * step)
        return a, b

    for r, c in zip(*np.nonzero((count > 0) & (count < 4))):
        r, c = int(r), int(c)
        corners = [(r, c), (r, c + 1), (r + 1, c + 1), (r + 1, c)]
        up = [high[k] for k in corners]
        for i in range(4):
            if up[i] or not up[(i + 1) % 4]:
                continue
            j = (i + 1) % 4
            while up[(j + 1) % 4]:
                j = (j + 1) % 4
            following[edge(corners[j], corners[(j + 1) % 4])] = edge(corners[i], corners[(i + 1) % 4])
    rings = []
    while following:
        key, ring = next(iter(following)), []
        while key in following:
            ring.append(points[key])
            key = following.pop(key)
        if len(ring) >= 6:
            rings.append(ring)
    # Rings inside rings are holes: the even-odd rule does it.
    area = Polygon()
    for ring in sorted((only_polygons(shapely.make_valid(Polygon(r))) for r in rings), key=lambda p: -p.area):
        area = area.symmetric_difference(ring)
    return area


def polygons(geometry, least=0):
    if geometry.is_empty:
        return []
    return [p for p in getattr(geometry, 'geoms', [geometry]) if isinstance(p, Polygon) and p.area > least]


def only_polygons(geometry):
    return unary_union([p for g in getattr(geometry, 'geoms', [geometry]) for p in polygons(g)])


def pack(numbers):
    """Whole numbers, small ones first of all, as base64."""
    out = bytearray()
    for number in numbers:
        number = number * 2 if number >= 0 else -number * 2 - 1
        while number > 127:
            out.append(number & 127 | 128)
            number >>= 7
        out.append(number)
    return base64.b64encode(bytes(out)).decode()


def pack_shape(geometry, box, unit, tolerance, least):
    """Rings as steps from point to point, in chart units."""
    numbers, points = [], 0
    for polygon in polygons(shapely.simplify(geometry, tolerance), least):
        for ring in [polygon.exterior, *polygon.interiors]:
            if Polygon(ring).area < least:
                continue
            at, steps = (0, 0), []
            for x, y in ring.coords[:-1]:
                here = (round((x - box[0]) / unit), round((y - box[1]) / unit))
                if here != at or not steps:
                    steps += [here[0] - at[0], here[1] - at[1]]
                    at = here
            if len(steps) >= 6:
                numbers += [len(steps) // 2, *steps]
                points += len(steps) // 2
    return pack(numbers), points


# ---------------------------------------------------------------- the ways

class Water:
    """Where boats may be with some room to the shore, and the way there."""

    def __init__(self, water, shore, room, cell, box):
        self.room, self.cell, self.box = room, cell, box
        self.free = only_polygons(water.buffer(-room, quad_segs=6))
        self.water = water
        lines = []
        for line in shapely.get_parts(shore.boundary):
            coords = shapely.get_coordinates(line)
            lines += [LineString(coords[i:i + 9]) for i in range(0, len(coords) - 1, 8)]
        self.shore = shapely.STRtree(lines)
        xs = np.arange(box[0], box[2], cell)
        ys = np.arange(box[1], box[3], cell)
        self.shape = (len(ys), len(xs))
        shapely.prepare(self.free)
        self.open = shapely.contains_xy(self.free, *np.meshgrid(xs, ys))

    def nearest(self, points):
        """For each point the closest one on the shore, and how far that is."""
        made = shapely.points(points)
        found = self.shore.query_nearest(made, all_matches=False)[1]
        lines = shapely.shortest_line(made, self.shore.geometries[found])
        return shapely.get_coordinates(lines).reshape(-1, 2, 2)[:, 1], shapely.length(lines)

    def cell_of(self, point):
        return int(round((point[1] - self.box[1]) / self.cell)), int(round((point[0] - self.box[0]) / self.cell))

    def route(self, start, end, longest, dear=None):
        a, b = self.cell_of(start), self.cell_of(end)
        rows, columns = self.shape
        if not all(0 <= r < rows and 0 <= c < columns and self.open[r, c] for r, c in (a, b)):
            return None
        queue, came, cost = [(0, a)], {a: None}, {a: 0}
        while queue:
            guess, here = heapq.heappop(queue)
            if here == b:
                break
            if guess * self.cell > longest:
                return None
            for dr, dc in ((0, 1), (1, 0), (0, -1), (-1, 0), (1, 1), (1, -1), (-1, 1), (-1, -1)):
                r, c = there = here[0] + dr, here[1] + dc
                if not (0 <= r < rows and 0 <= c < columns and self.open[there]):
                    continue
                price = cost[here] + math.hypot(dr, dc) * (1 if dear is None else dear[there])
                if price < cost.get(there, 1e9):
                    cost[there], came[there] = price, here
                    heapq.heappush(queue, (price + math.hypot(r - b[0], c - b[1]), there))
        else:
            return None
        path = []
        while b:
            path.append((self.box[0] + b[1] * self.cell, self.box[1] + b[0] * self.cell))
            b = came[b]
        return path[::-1]


def even(points, step):
    """The same closed line, with points at even distances."""
    closed = np.vstack([points, points[:1]])
    along = np.concatenate([[0], np.cumsum(np.hypot(*np.diff(closed, axis=0).T))])
    at = np.linspace(0, along[-1], max(8, round(along[-1] / step)), endpoint=False)
    return np.column_stack([np.interp(at, along, closed[:, i]) for i in (0, 1)])


def smooth(points, sigma):
    turns = np.fft.fftfreq(len(points))
    # Flat for long waves, so that a small round way doesn't shrink.
    keep = np.exp(-0.5 * (2 * np.pi * turns * sigma) ** 4)
    return np.column_stack([np.fft.ifft(np.fft.fft(points[:, i]) * keep).real for i in (0, 1)])


def sharpest(points):
    """The smallest radius of a turn."""
    before, after = np.roll(points, 1, 0), np.roll(points, -1, 0)
    first, second = (after - before) / 2, after - 2 * points + before
    bend = np.abs(first[:, 0] * second[:, 1] - first[:, 1] * second[:, 0])
    return float((np.hypot(*first.T) ** 3 / np.maximum(bend, 1e-9)).min())


def make_way(field, corners, radius, longest):
    """A smooth closed way past the corners, or None."""
    line = []
    for a, b in zip(corners, corners[1:] + corners[:1]):
        part = field.route(a, b, longest)
        if part is None:
            return None
        line += part[:-1]
    if len(line) < 8:
        return None
    step = radius / 5
    points = even(np.array(line), step)
    for turn in range(24):
        points = smooth(even(points, step), 4.5 if turn < 18 else 2.5)
        shore, away = field.nearest(points)
        near = away < field.room
        if near.any():
            push = (points[near] - shore[near]) / np.maximum(away[near], 1)[:, None]
            points[near] += push * (field.room * 1.04 - away[near])[:, None]
        elif turn > 12:
            break
    points = np.round(smooth(even(points, step), 2))
    ring = Polygon(points)
    if not ring.is_valid or sharpest(points) < radius * 0.8 or len(points) < 24:
        return None
    if not field.water.contains(ring.exterior) or field.nearest(points)[1].min() < field.room * 0.85:
        return None
    return points


def free_ahead(field, points, direction, longest):
    """How far it is from each point to the first shore in that direction."""
    lines = shapely.linestrings(np.stack([points, points + direction * longest], axis=1))
    found, pieces = field.shore.query(lines, 'intersects')
    where = shapely.distance(shapely.points(points)[found], shapely.intersection(lines[found], field.shore.geometries[pieces]))
    free = np.full(len(points), float(longest))
    np.minimum.at(free, found, where)
    return free


def find_ways(water, shore, box, pixel, dice):
    """Closed ways in open water, then some in each harbour."""
    ways = []
    open_water = Water(water, shore, 15 * pixel, 5 * pixel, box)

    def grow(field, area, kind, wanted, smallest, largest, radius):
        x0, y0, x1, y1 = area.bounds
        shapely.prepare(area)
        middles, made, tries = [], 0, 0
        while made < wanted and tries < wanted * (300 if kind else 60):
            tries += 1
            spots = [(dice.uniform(x0, x1), dice.uniform(y0, y1)) for _ in range(200)]
            spots = [s for s in spots if shapely.contains_xy(area, *s)][:12]
            if not spots:
                continue
            middle = max(spots, key=lambda s: min((math.dist(s, m) for m in middles), default=0) * dice.uniform(0.6, 1))
            # Small ones among large ones, each longer than wide.
            size = smallest * (largest / smallest) ** dice.random()
            lean, slim, way_round = dice.uniform(0, math.pi), dice.uniform(0.55 if kind else 0.35, 0.9), dice.choice((-1, 1))
            corners = []
            for i in range(count := dice.choice((3, 4, 5))):
                turn = way_round * (i + dice.uniform(-0.25, 0.25)) * 2 * math.pi / count
                u, v = math.cos(turn) * size * dice.uniform(0.7, 1.1), math.sin(turn) * size * slim * dice.uniform(0.7, 1.1)
                corners.append((middle[0] + u * math.cos(lean) - v * math.sin(lean), middle[1] + u * math.sin(lean) + v * math.cos(lean)))
            corners = [c for c in corners if shapely.contains_xy(area, *c)]
            if len(corners) < 3:
                continue
            points = make_way(field, corners, radius, size * 5)
            if points is None:
                continue
            middles.append(tuple(points.mean(axis=0)))
            ways.append({'kind': kind, 'points': points})
            made += 1
        return made

    largest = max(polygons(open_water.free), key=lambda p: p.area)
    if largest.area < (150 * pixel) ** 2:
        return ways
    say('open ways', grow(open_water, largest, 0, 44, 60 * pixel, 330 * pixel, 24 * pixel))
    # What the open water doesn't reach: harbours and lagoons.
    inner = Water(water, shore, 3 * pixel, 1.2 * pixel, box)
    reached = largest.buffer(24 * pixel)
    for harbour in sorted(polygons(only_polygons(inner.free.difference(reached)), (18 * pixel) ** 2), key=lambda p: -p.area)[:6]:
        across = math.sqrt(harbour.area)
        x0, y0, x1, y1 = harbour.bounds
        say(f'harbour at {harbour.representative_point().x:.0f} {harbour.representative_point().y:.0f}, {across:.0f} m:',
            grow(inner, harbour, 1, 3 if across < 40 * pixel else 7, 0.3 * across, max(x1 - x0, y1 - y0) * 0.6, 4 * pixel))
    return ways


def pack_line(field, points, box, pixel, around=0):
    """An open line, how far the line ahead may reach both ways, and how open the sea is."""
    towards = np.gradient(points, axis=0)
    towards /= np.hypot(*towards.T)[:, None]
    # In a bend the least of the directions round about.
    count = len(points)
    free = []
    for way in (1, -1):
        looks = [free_ahead(field, points, way * towards[np.clip(np.arange(count) + k, 0, count - 1)], 60 * pixel) for k in range(-around, around + 1)]
        free.append(np.floor(np.min(looks, axis=0) / pixel).astype(int).tolist())
    # 0 in a harbour, where one is slow and drawn smaller, and 100 at sea.
    away = field.nearest(points)[1] / pixel
    open_sea = np.convolve(np.pad(np.clip((away - 5) / 25, 0, 1), 6, mode='edge'), np.ones(13) / 13, 'valid')
    steps = np.diff(np.vstack([[[0, 0]], np.round((points - box[:2]) * 10)]), axis=0).astype(int)
    return {'points': pack(steps.ravel().tolist()), 'free': [pack(f) for f in free], 'open': pack(np.round(open_sea * 100).astype(int).tolist())}


def read_ferries(name, wanted, water, shore, box, pixel):
    """The chosen ferries of ferries/<name>-ferries.json, ready to sail."""
    if not wanted:
        return [], ''
    given = json.loads((HERE / 'ferries' / f'{name}-ferries.json').read_text())
    known = {route['id']: route for route in given['routes']}
    to_grid = pyproj.Transformer.from_crs(4326, 27700, always_xy=True)
    field = Water(water, shore, 0, 1e4, box)
    frame = make_box(*box)
    made = []
    for key, plan in wanted['show'].items():
        route = known[key]
        line = LineString(np.column_stack(to_grid.transform(*np.array(route['points']).T)))
        inside = max((g for g in shapely.get_parts(line.intersection(frame)) if isinstance(g, LineString)), key=lambda g: g.length)
        count = max(24, round(inside.length / (2 * pixel)))
        points = shapely.get_coordinates(shapely.line_interpolate_point(inside, np.linspace(0, 1, count + 1), normalized=True))
        if route['kind'] != 'chain':
            points[1:-1] = points[:-2] / 4 + points[1:-1] / 2 + points[2:] / 4
        # An end where the line leaves the box is no stop: there it is away.
        leaves = [math.dist(points[k], line.coords[k]) > 1 for k in (0, -1)]
        stops = {0, count}
        for stop in route['stops']:
            if 'point' in stop:
                stops.add(round(inside.project(shapely.Point(to_grid.transform(*stop['point']))) / inside.length * count))
        made.append({'name': route['name'], 'look': route['kind'], 'knots': route['speed_knots'], 'slow': route.get('harbour_speed_knots', route['speed_knots']),
                     **pack_line(field, points, box, pixel),
                     'stops': sorted(stops), 'leaves': leaves, **plan})
        say(f"ferry {route['name']}: {inside.length / 1000:.1f} km, {len(stops)} stops, leaves the box: {leaves}")
    credit = (f'<p>{wanted["note"]} Ferry routes © OpenStreetMap contributors, available under the Open Database License, '
              '<a href="https://opendatacommons.org/licenses/odbl/1-0/">opendatacommons.org/licenses/odbl/1-0</a>, '
              '<a href="https://www.openstreetmap.org/copyright">www.openstreetmap.org/copyright</a>. Parts of them are estimates.</p>\n')
    return made, credit


def lifeboat_curve(field, rough, water, pixel, least):
    """As smooth a line as the shore allows, or None. `least` is the room in
    metres that is kept while the corners are rounded off at the end."""
    points = rough
    room = np.minimum(field.nearest(rough)[1] * 0.6, 1.2 * pixel)
    for turn in range(175):
        if turn == 160:
            room = np.minimum(room, least)
        fresh = points.copy()
        fresh[1:-1] = points[:-2] / 4 + points[1:-1] / 2 + points[2:] / 4
        bad = ~shapely.contains_xy(water, *fresh.T) | (field.nearest(fresh)[1] < room)
        fresh[bad] = points[bad]
        points = fresh
    line = LineString(points)
    count = max(12, round(line.length / pixel))
    points = shapely.get_coordinates(shapely.line_interpolate_point(line, np.linspace(0, 1, count + 1), normalized=True))
    # The page draws a curve that cuts the corners a little: that one has to be
    # on water too.
    ends = np.vstack([points[:1], points[:1], points, points[-1:], points[-1:]])
    curve = np.vstack([ends[:-3] * (1 - t) ** 3 / 6 + ends[1:-2] * (3 * t ** 3 - 6 * t * t + 4) / 6 + ends[2:-1] * (-3 * t ** 3 + 3 * t * t + 3 * t + 1) / 6
                       + ends[3:] * t ** 3 / 6 for t in np.arange(0, 1, 0.1)])
    if (~shapely.contains_xy(water, *curve.T) | (field.nearest(curve)[1] < 2)).any():
        return None
    turns = np.diff(np.unwrap(np.arctan2(*np.diff(points, axis=0).T[::-1])))
    return points if np.abs(turns).max() < 0.75 else None


def make_rescues(wanted, water, shore, box, pixel, dice):
    """From each lifeboat station some lines over water to made-up places at sea."""
    if not wanted:
        return None
    where = find_names(box, [[name, 'land', {'data': code, 'type': 'Postcode'}] for name, code in wanted['stations'].items()])
    exact = Water(water, shore, 0, 1e4, box)
    # With room to the shore at sea, and less on the way out of the harbour.
    wide = Water(water, shore, 1.8 * pixel, 1.1 * pixel, box)
    middles = shapely.points(np.array([(box[0] + c * wide.cell, box[1] + r * wide.cell) for r, c in np.argwhere(wide.open)]))
    sea = shapely.STRtree(middles)
    lines = []
    for name, _, x, y, *_ in where:
        start = np.array([x + box[0], y + box[1]])
        near = make_box(*(start - 2500), *(start + 2500)).intersection(make_box(*box))
        tight = Water(water.intersection(near), shore.intersection(near.buffer(200)), 14, 9, [round(v) for v in near.bounds])
        cells = np.argwhere(tight.open)
        spots = np.column_stack([tight.box[0] + cells[:, 1] * tight.cell, tight.box[1] + cells[:, 0] * tight.cell])
        # Dear near the shore, so that the way keeps off quays and points.
        dear = np.zeros(tight.shape)
        dear[cells[:, 0], cells[:, 1]] = 1 + np.minimum(45 / tight.nearest(spots)[1], 4) ** 2
        order = np.argsort(np.hypot(*(spots - start).T))
        # The first water by the station from where one gets out to sea.
        way_out = None
        for berth in spots[order[::40]][:40]:
            for gate in shapely.get_coordinates(middles[sea.query(shapely.Point(berth).buffer(2300))])[::37]:
                if (way_out := tight.route(berth, gate, 40000, dear)) and len(way_out) > 3:
                    break
            if way_out:
                break
        if not way_out:
            raise SystemExit(f'{name}: no way out to sea')
        made = tries = 0
        failed = 0
        while made < 7 and tries < 400:
            tries += 1
            turn, far = dice.uniform(0, 2 * math.pi), dice.uniform(75, 230) * pixel
            spot = start + far * np.array([math.cos(turn), math.sin(turn)])
            if not (box[0] + 1500 < spot[0] < box[2] - 1500 and box[1] + 1500 < spot[1] < box[3] - 1500):
                continue
            if not shapely.contains_xy(water, *spot) or exact.nearest(spot[None])[1][0] < 14 * pixel:
                continue
            if any(math.dist(spot, line['spot']) < 45 * pixel for line in lines):
                continue
            path = wide.route(way_out[-1], spot, far * 2.2)
            if not path:
                continue
            # Not out to the gate and back again: over at the first place where they meet.
            apart = np.hypot(*(np.array(way_out)[:, None] - np.array(path)[None]).transpose(2, 0, 1))
            meets = apart < 1.6 * wide.cell
            over = int(meets.any(axis=1).argmax())
            line = LineString([*way_out[:over + 1], *path[int(np.nonzero(meets[over])[0][-1]):]])
            count = max(12, round(line.length / pixel))
            rough = shapely.get_coordinates(shapely.line_interpolate_point(line, np.linspace(0, 1, count + 1), normalized=True))
            points = next((good for least in (32, 22, 12) if (good := lifeboat_curve(exact, rough, water, pixel, least)) is not None), None)
            if points is None:
                failed += 1
                continue
            packed = pack_line(exact, points, box, pixel, 4)
            lines.append({'station': name, 'spot': (float(points[-1][0]), float(points[-1][1])), **packed})
            made += 1
        say(f'lifeboats from {name}: {made} lines, {failed} not good enough')
    helicopter = wanted['helicopter']
    return {
        'lines': [{key: value for key, value in line.items() if key != 'spot'} for line in lines],
        'base': [helicopter['from'][0] - box[0], helicopter['from'][1] - box[1]], 'eastOf': helicopter['east of'] - box[0],
    }


# ------------------------------------------------------------------ all of it

def fit(xs, ys, values):
    """A small formula for degrees, good to a metre or so over one chart."""
    terms = np.column_stack([xs ** i * ys ** j for i in range(4) for j in range(4 - i)])
    return np.linalg.lstsq(terms, values, rcond=None)[0].tolist()


def main(name):
    place = json.loads((HERE / 'places.json').read_text())[name]
    box = place['box']
    frame = make_box(*box)
    views = place.get('views') or [{'shape': (box[2] - box[0]) / (box[3] - box[1]), 'x': (box[0] + box[2]) / 2, 'y': (box[1] + box[3]) / 2, 'width': box[2] - box[0]}]
    usual = min(views, key=lambda v: abs(v['shape'] - 1.78))
    pixel = usual['width'] / SCREEN

    names = find_names(box, place.get('names', []))
    unit = max(1, round(pixel / 14))
    fine = pixel / 55
    archives = []
    layers = {'TidalWater': [], 'Foreshore': [], 'SurfaceWater_Area': []}
    for square in sorted({square_name(x, y) for x, y in tiles(box, 100000)}):
        archive = os_product('OpenMapLocal', square, 'ESRI® Shapefile', f'os-{square.lower()}')
        archives.append(archive)
        for layer, found in layers.items():
            found += read_layer(archive, layer, frame)
        say('read', square)
    heights, has = read_heights(box)
    # Ordnance Survey leaves out the 10 km squares that are all sea.
    sea = unary_union([make_box(x, y, x + 10000, y + 10000) for x, y in tiles(box, 10000) if (x, y) not in has])
    water = only_polygons(unary_union([*layers['TidalWater'], sea.intersection(frame)]).buffer(0.01, join_style='mitre').intersection(frame))
    under, bridges = under_bridges(water, frame, archives)
    water = only_polygons(water.union(under))
    # What falls dry lies inside the tidal water of the data; boats stay off it.
    foreshore = only_polygons(unary_union(layers['Foreshore']))
    land = only_polygons(frame.difference(water.union(foreshore.buffer(0.02))))
    water = only_polygons(water.difference(foreshore))
    say(f'water {water.area / 1e6:.0f} km², land {land.area / 1e6:.0f} km²')

    to_degrees = pyproj.Transformer.from_crs(27700, 4326, always_xy=True)
    depths = read_depths(name, box, to_degrees)
    shapes = {}
    # Water that the survey of the sea doesn't reach has no depths.
    deep_water = water.buffer(-150)
    shapely.prepare(deep_water)
    rows, columns = np.meshgrid(np.arange(0, depths.shape[0], 5), np.arange(0, depths.shape[1], 5), indexing='ij')
    wet = shapely.contains_xy(deep_water, box[0] + columns * 100, box[1] + rows * 100)
    has_depths = bool((wet & (depths[::5, ::5] < -2)).any())
    # Over land the ground would make every line crowd the shore.
    ground = blur(np.minimum(depths, 6), 1.3)
    levels = DEPTHS if has_depths else []
    for depth in levels:
        shapes[f'depth{depth}'] = pack_shape(outline(-ground, depth, box), box, unit, 14, (7 * pixel) ** 2)
    hills = blur(heights, 2.2)
    inland = land.buffer(-20)
    high = float(np.percentile(hills[hills > 5], 97))
    step = next(s for s in (10, 20, 40, 80, 160) if high / s <= 6)
    heights = [step * i for i in range(1, 7)]
    for height in heights:
        shapes[f'height{height}'] = pack_shape(only_polygons(outline(hills, height, box).intersection(inland)), box, unit, 22, (7 * pixel) ** 2)
    shapes['foreshore'] = pack_shape(foreshore, box, unit, 6 * fine, 900 * fine)
    shapes['land'] = pack_shape(land, box, unit, 5 * fine, 400 * fine)
    lakes = only_polygons(unary_union(layers['SurfaceWater_Area']).buffer(3).intersection(land))
    shapes['lakes'] = pack_shape(lakes, box, unit, max(2, 9 * fine), 3000)
    for key, (text, points) in shapes.items():
        say(f'{key}: {points} points, {len(text) // 1000} kB')

    # Real figures only: the depth at the middle of a 500 m square of open water.
    figures = []
    for depth, is_wet in zip(depths[::5, ::5].ravel(), wet.ravel()):
        figures.append(min(255, max(0, round(-depth))) if is_wet and has_depths else 0)

    away_from = land.union(foreshore)
    shore = shapely.simplify(away_from, 2 * min(1, fine * 2))
    ways = find_ways(water, shore, box, pixel, random.Random(name))
    ahead = Water(water, shapely.simplify(away_from, 0.5), 5 * pixel, 1e4, box)
    packed = []
    for way in ways:
        steps = np.diff(np.vstack([[[0, 0]], np.round((way['points'] - box[:2]) * 10)]), axis=0).astype(int)
        # How far the line ahead may reach, so that it never lies over land.
        points = way['points']
        towards = np.roll(points, -1, 0) - np.roll(points, 1, 0)
        free = free_ahead(ahead, points, towards / np.hypot(*towards.T)[:, None], 40 * pixel)
        packed.append([way['kind'], pack(steps.ravel().tolist()), pack(np.floor(free / pixel).astype(int).tolist())])

    ferries, ferry_credit = read_ferries(name, place.get('ferries'), water, shapely.simplify(away_from, 0.5), box, pixel)

    rescues = make_rescues(place.get('rescues'), water, shapely.simplify(away_from, 0.5), box, pixel, random.Random(name))
    if rescues:
        ferry_credit += f"<p>{place['rescues']['note']}</p>\n"

    u, v = np.meshgrid(np.linspace(0, 1, 12), np.linspace(0, 1, 12))
    u, v = u.ravel(), v.ravel()
    lon, lat = to_degrees.transform(box[0] + u * (box[2] - box[0]), box[1] + v * (box[3] - box[1]))
    chart = {
        'box': box, 'unit': unit, 'views': views, 'depths': levels, 'heights': heights, 'names': names, 'pixel': pixel,
        'bridges': [[round(v, 1) for x, y in line.coords for v in (x - box[0], y - box[1])] for line in shapely.get_parts(bridges) if isinstance(line, LineString)],
        'shapes': {key: text for key, (text, _) in shapes.items()},
        'figures': [depths[::5].shape[0], depths[:, ::5].shape[1], base64.b64encode(bytes(figures)).decode()],
        'lon': fit(u, v, lon), 'lat': fit(u, v, lat), 'ways': packed, 'ferries': ferries, 'rescues': rescues,
    }
    page = (HERE / 'src' / 'page.html').read_text()
    if not has_depths:
        start, end = page.index('<p>Depths:'), page.index('{{FERRIES}}')
        page = page[:start] + page[end:]
    page = page.replace('{{FERRIES}}', ferry_credit).replace('{{TITLE}}', place['title']).replace('{{STYLE}}', (HERE / 'src' / 'style.css').read_text())
    page = page.replace('{{CHART}}', json.dumps(chart, ensure_ascii=False, separators=(',', ':'))).replace('{{SCRIPT}}', (HERE / 'src' / 'chart.js').read_text())
    # It takes its place beside this script when test.sh has passed it.
    (HERE / 'out' / f'{name}.html').write_text(page)
    say(f'out/{name}.html: {len(page.encode()) // 1000} kB, {len(ways)} ways')


if __name__ == '__main__':
    main(sys.argv[1])
