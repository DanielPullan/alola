"""No name may cross the shore: each lies on land or on water in the full data."""
import json, sys
from pathlib import Path
HERE = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(HERE))
import shapely
from shapely.ops import unary_union
import build

name = sys.argv[1]
box = json.loads((HERE / 'places.json').read_text())[name]['box']
frame = build.make_box(*box)
water = []
for square in {build.square_name(x, y) for x, y in build.tiles(box, 100000)}:
    water += build.read_layer(build.os_product('OpenMapLocal', square, 'ESRI® Shapefile', f'os-{square.lower()}'), 'TidalWater', frame)
_, has = build.read_heights(box)
water += [build.make_box(x, y, x + 10000, y + 10000) for x, y in build.tiles(box, 10000) if (x, y) not in has]
water = unary_union(water)
shapely.prepare(water)
crossing = 0
drawn = json.loads((HERE / 'out' / f'{name}-named.json').read_text())
for one in drawn:
    shape = shapely.Polygon(one['corners'])
    share = shape.intersection(water).area / shape.area
    if 0.01 < share < 0.99:
        crossing += 1
        print(f"{one['size']}: {one['text']} is {share:.0%} on water")
print(f'{len(drawn)} lines of names: {crossing} across the shore')
sys.exit(1 if crossing else 0)
