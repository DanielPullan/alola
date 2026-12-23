// Draws the sea chart behind the page. Before there is a site, it has an
// island that nobody has surveyed. Afterwards the island is made of the site:
// each page is a place on it, and pages of one folder lie side by side.

const SVG = 'http://www.w3.org/2000/svg';
const STEP = 9;
const MOST_PLACES = 400;
const BLEND = 0.05;
/// The black and white scale is this wide.
const EDGE = 10;
const GOLDEN_ANGLE = Math.PI * (3 - Math.sqrt(5));

/// Heights from the sea floor up, with the class of what lies above each.
const SEA = [[-3.4, 'line'], [-2.7, 'line'], [-2.05, 'line'], [-1.5, 'line'], [-1.05, 'line shelf'], [-0.62, 'line shallow'], [-0.28, 'line shoal']];
const LAND = [[-0.07, 'shore'], [0, 'land'], [0.3, 'land hill'], [0.52, 'land top']];

/// Draws on `svg`, which is `width` × `height`. The island is round `x`, `y`.
/// `pages` are `{ url, name }`, or null before there are any; `avoid` holds
/// the boxes that numbers must stay out of, and `ashore` those that the island
/// has to be under before there are pages. Gives a function that says whether
/// there is open water at a point, for the boats.
export function drawChart(svg, { width, height, x, y, radius, pages, skipped = [], avoid = [], ashore = [], seed = 'alola', onPick }) {
  svg.setAttribute('viewBox', `0 0 ${width} ${height}`);
  const random = randomFrom(seed);
  const places = pages ? placesFor(pages.slice(0, MOST_PLACES), x, y, radius) : [];
  const heightAt = terrain(random, x, y, radius, places, ashore);
  const grid = sample(heightAt, width, height);
  const layers = element('g', {});

  for (let at = 160; at < width; at += 240) layers.append(element('path', { class: 'grid', d: `M${at} 0V${height}` }));
  for (let at = 130; at < height; at += 240) layers.append(element('path', { class: 'grid', d: `M0 ${at}H${width}` }));
  SEA.forEach(([level, name]) => layers.append(element('path', { class: name, d: outline(grid, level) })));
  const taken = [...avoid];
  if (width > 1000) {
    compass(layers, width - 118, height - 118, 78);
    taken.push({ left: width - 204, right: width - 32, top: height - 226, bottom: height - 32 });
  }
  soundings(layers, random, heightAt, width, height, taken);

  if (!pages) {
    layers.append(element('path', { class: 'unsurveyed', d: outline(grid, 0) }));
  } else {
    LAND.forEach(([level, name], i) => {
      layers.append(element('path', { class: `${name} rises`, d: outline(grid, level), style: `--turn:${i};transform-origin:${x}px ${y}px` }));
    });
    skipped.slice(0, 12).forEach((what, i) => taken.push(rock(layers, x, y, radius, i, what, heightAt, width, height)));
    markPlaces(layers, places, taken, width, height, onPick);
  }
  svg.replaceChildren(layers);
  return (px, py) => {
    if (px < EDGE || py < EDGE || px > width - EDGE || py > height - EDGE || isIn(taken, px, py, 0)) return false;
    return grid.values[(Math.round(py / STEP) + 1) * grid.columns + Math.round(px / STEP) + 1] < -0.2;
  };
}

/// Shows which page is open.
export function markOpen(svg, index) {
  for (const place of svg.querySelectorAll('.place')) place.classList.toggle('open', place.dataset.index === String(index));
}

function element(name, attributes, text) {
  const made = document.createElementNS(SVG, name);
  for (const [key, value] of Object.entries(attributes)) made.setAttribute(key, value);
  if (text !== undefined) made.textContent = text;
  return made;
}

/// The same numbers for the same text, so that a site always has its island.
function randomFrom(seed) {
  let state = 2166136261;
  for (const character of seed) state = Math.imul(state ^ character.codePointAt(0), 16777619);
  return () => {
    state = (state + 0x6d2b79f5) | 0;
    let t = Math.imul(state ^ (state >>> 15), 1 | state);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

/// The front page in the middle; the others, by address, go round it.
function placesFor(pages, x, y, radius) {
  const spread = radius * Math.min(0.8, 0.3 + pages.length * 0.035);
  const front = pages.findIndex((page) => page.url === '');
  const others = pages.map((page, index) => ({ ...page, index })).filter((page) => page.index !== front);
  const spots = others
    .map((_, i) => {
      const angle = i * GOLDEN_ANGLE;
      const away = spread * Math.sqrt((i + 1.6) / (others.length + 1.1));
      return { x: x + Math.cos(angle) * away * 1.12, y: y + Math.sin(angle) * away * 0.86, turn: (angle % (2 * Math.PI)) };
    })
    .sort((a, b) => a.turn - b.turn);
  const placed = others.map((page, i) => ({ ...page, x: spots[i].x, y: spots[i].y }));
  if (front >= 0) placed.unshift({ ...pages[front], index: front, x, y, front: true });
  return placed;
}

/// How far the coast stays from a box at least, in pixels, how much further it
/// goes in and out, and how steep it is there.
const BEACH = 11;
const BAYS = 70;
const SLOPE = 0.008;

function terrain(random, x, y, radius, places, ashore) {
  const lattice = Array.from({ length: 64 * 64 }, () => random() * 2 - 1);
  const ease = (t) => t * t * (3 - 2 * t);
  const noise = (u, v) => {
    const [i, j] = [Math.floor(u), Math.floor(v)];
    const [s, t] = [ease(u - i), ease(v - j)];
    const at = (a, b) => lattice[((b & 63) << 6) | (a & 63)];
    return (at(i, j) * (1 - s) + at(i + 1, j) * s) * (1 - t) + (at(i, j + 1) * (1 - s) + at(i + 1, j + 1) * s) * t;
  };
  const reach = radius * (places.length > 0 ? 0.42 : 1);
  const ground = Math.max(14, Math.min(24, radius * 0.075));
  return (px, py) => {
    const [u, v] = [(px - x) / radius, (py - y) / radius];
    const rough = noise(u * 1.7 + 20, v * 1.7 + 20) * 0.34 + noise(u * 4.1 + 40, v * 4.1 + 40) * 0.15 + noise(u * 9 + 30, v * 9 + 30) * 0.07;
    const away = Math.hypot(u / 1.12, v / 0.9);
    let height = places.length > 0 ? 0.56 - away * 1.1 : 0.92 - away;
    let nearest = Infinity;
    if (places.length > 0) {
      // Each place lifts the ground round it, and neighbours grow together.
      let sum = Math.exp(height / BLEND);
      for (const place of places) {
        const far = Math.hypot(px - place.x, py - place.y);
        // One without a name has no dot either.
        if (place.name) nearest = Math.min(nearest, far);
        sum += Math.exp(Math.min(0.12, 0.2 - far / reach) / BLEND);
      }
      height = Math.min(BLEND * Math.log(sum), Math.max(height, 0.2));
    }
    // Rougher out at sea, where nobody has to live.
    let found = height + rough * (height > 0 ? 0.45 : Math.min(1.6, 0.45 - height));
    // No dot is in the water, however rough it is there. Further out this ends
    // soon, so that the sea stays as it is.
    const near = 1 - nearest / ground;
    // Words in the middle of a small island need more land than it has.
    for (const box of ashore) {
      const far = Math.hypot(Math.max(box.left - px, 0, px - box.right), Math.max(box.top - py, 0, py - box.bottom));
      const beach = BEACH + Math.max(0, rough + 0.1) * BAYS;
      found = Math.max(found, (beach - far) * SLOPE + Math.min(0, rough) * Math.min(1, far / 60));
    }
    return Math.max(found, near > 0 ? near * 0.06 + rough * 0.03 : near * 1.2 + rough * 0.03);
  };
}

function sample(heightAt, width, height) {
  const columns = Math.ceil(width / STEP) + 3;
  const rows = Math.ceil(height / STEP) + 3;
  const values = new Float32Array(columns * rows);
  for (let row = 0; row < rows; row++) {
    for (let column = 0; column < columns; column++) {
      const isEdge = row === 0 || column === 0 || row === rows - 1 || column === columns - 1;
      // Deep all round, so that every line closes.
      values[row * columns + column] = isEdge ? -99 : heightAt((column - 1) * STEP, (row - 1) * STEP);
    }
  }
  return { columns, rows, values };
}

/// The line at one height round all that is higher: marching squares.
function outline({ columns, rows, values }, level) {
  const next = new Map();
  const point = (a, b) => {
    const share = Math.min(0.98, Math.max(0.02, (level - values[a]) / (values[b] - values[a])));
    const at = (from, to) => (from + (to - from) * share - 1) * STEP;
    return [at(a % columns, b % columns), at(Math.floor(a / columns), Math.floor(b / columns))];
  };
  const points = new Map();
  const edge = (a, b) => {
    const key = Math.min(a, b) * 2 + (Math.abs(a - b) === 1 ? 0 : 1);
    if (!points.has(key)) points.set(key, point(Math.min(a, b), Math.max(a, b)));
    return key;
  };
  for (let row = 0; row < rows - 1; row++) {
    for (let column = 0; column < columns - 1; column++) {
      const a = row * columns + column;
      const [b, c, d] = [a + 1, a + columns + 1, a + columns];
      const high = [a, b, c, d].map((corner) => values[corner] > level);
      const corners = [a, b, c, d];
      // Walk round the cell; each way in from low to high joins the next way out.
      for (let i = 0; i < 4; i++) {
        if (high[i] || !high[(i + 1) % 4]) continue;
        let j = (i + 1) % 4;
        while (high[(j + 1) % 4]) j = (j + 1) % 4;
        next.set(edge(corners[j], corners[(j + 1) % 4]), edge(corners[i], corners[(i + 1) % 4]));
      }
    }
  }
  let path = '';
  const round = ([px, py]) => `${px.toFixed(1)} ${py.toFixed(1)}`;
  const middle = ([ax, ay], [bx, by]) => [(ax + bx) / 2, (ay + by) / 2];
  while (next.size > 0) {
    const loop = [];
    let key = next.keys().next().value;
    while (next.has(key)) {
      loop.push(points.get(key));
      const following = next.get(key);
      next.delete(key);
      key = following;
    }
    if (loop.length < 6) continue;
    path += `M${round(middle(loop.at(-1), loop[0]))}`;
    loop.forEach((here, i) => (path += `Q${round(here)} ${round(middle(here, loop[(i + 1) % loop.length]))}`));
    path += 'Z';
  }
  return path;
}

const isIn = (boxes, x, y, margin) =>
  boxes.some((box) => x > box.left - margin && x < box.right + margin && y > box.top - margin && y < box.bottom + margin);

function soundings(layers, random, heightAt, width, height, avoid) {
  for (let row = 40; row < height - 24; row += 74) {
    for (let column = 40; column < width - 24; column += 96) {
      const [x, y] = [column + random() * 60 - 20, row + random() * 44 - 20];
      const deep = -heightAt(x, y);
      if (deep < 0.35 || random() < 0.25 || isIn(avoid, x, y, 18)) continue;
      layers.append(element('text', { class: 'sounding', x: x.toFixed(0), y: y.toFixed(0) }, String(Math.round(deep * 14))));
    }
  }
}

function compass(layers, x, y, r) {
  const rose = element('g', { class: 'compass', transform: `translate(${x} ${y})` });
  let ticks = '';
  for (let degrees = 0; degrees < 360; degrees += 5) {
    const long = degrees % 30 === 0 ? 12 : degrees % 10 === 0 ? 8 : 4;
    const [s, c] = [Math.sin((degrees * Math.PI) / 180), Math.cos((degrees * Math.PI) / 180)];
    ticks += `M${(s * r).toFixed(1)} ${(-c * r).toFixed(1)}L${(s * (r - long)).toFixed(1)} ${(-c * (r - long)).toFixed(1)}`;
  }
  rose.append(
    element('circle', { r }),
    element('circle', { r: r * 0.62 }),
    element('path', { d: ticks }),
    element('path', { d: `M0 ${r * 0.8}V${-r * 1.02}M${-r * 0.8} 0H${r * 0.8}` }),
    element('path', { class: 'solid', d: `M0 ${-r * 1.3}l7 22l-7 -5l-7 5z` }),
  );
  layers.append(rose);
}

/// A page that was left out: the sign for a rock under water.
function rock(layers, x, y, radius, i, what, heightAt, width, height) {
  const angle = 0.5 + i * GOLDEN_ANGLE;
  let away = radius * 0.7;
  while (heightAt(x + Math.cos(angle) * away, y + Math.sin(angle) * away) > -0.3 && away < radius * 2) away += 8;
  const inside = (value, size) => Math.max(EDGE + 6, Math.min(size - EDGE - 24, value - 9));
  const [left, top] = [inside(x + Math.cos(angle) * away, width), inside(y + Math.sin(angle) * away, height)];
  const mark = element('g', { class: 'rock', transform: `translate(${(left + 9).toFixed(1)} ${(top + 9).toFixed(1)})` });
  mark.append(element('title', {}, `Left out: ${what}`), element('circle', { r: 9 }), element('path', { d: 'M-5 0H5M0 -5V5' }));
  layers.append(mark);
  return { left, top, right: left + 18, bottom: top + 18 };
}

/// Short enough for the chart, with both ends: names often begin alike.
function shorten(name) {
  const letters = [...name];
  return letters.length > 24 ? `${letters.slice(0, 11).join('')}…${letters.slice(-12).join('')}` : name;
}

let pen;

/// As wide as the browser will draw it, in the fonts of style.css.
function widthOf(text, isFront) {
  pen ??= document.createElement('canvas').getContext('2d');
  pen.font = `${isFront ? '600 18px' : '14.5px'} ${getComputedStyle(document.body).fontFamily}`;
  return pen.measureText(text).width;
}

/// Adds the boxes of all places and names to `taken`.
function markPlaces(layers, places, taken, width, height, onPick) {
  const box = (left, top, wide, high) => ({ left, top, right: left + wide, bottom: top + high });
  for (const place of places) taken.push(box(place.x - 6, place.y - 6, 12, 12));
  for (const [i, place] of places.entries()) {
    const mark = element('g', { class: place.front ? 'place front' : 'place', 'data-index': place.index, style: `--turn:${Math.min(i, 40)}` });
    const at = `translate(${place.x.toFixed(1)} ${place.y.toFixed(1)})`;
    mark.append(element('title', {}, place.name), element('circle', { class: 'reach', r: 13, transform: at }));
    // The front page is the lighthouse.
    if (place.front) mark.append(element('path', { class: 'light', transform: at, d: 'M0 0C6 -10 20 -22 30 -20C28 -10 12 -2 0 0Z' }), element('path', { class: 'star', transform: at, d: 'M0 -8L2 -2L8 0L2 2L0 8L-2 2L-8 0L-2 -2Z' }));
    else mark.append(element('circle', { class: 'dot', r: 3.6, transform: at }));

    const name = shorten(place.name);
    const wide = widthOf(name, place.front) + 6;
    const gap = place.front ? 15 : 11;
    const spots = [[gap, -8, 'start'], [-gap - wide, -8, 'end'], [-wide / 2, 9, 'middle'], [-wide / 2, -25, 'middle']];
    const free = spots.find(([dx, dy]) => {
      const wanted = box(place.x + dx, place.y + dy, wide, 16);
      const isInside = wanted.left > 14 && wanted.right < width - 14 && wanted.top > 14 && wanted.bottom < height - 14;
      return isInside && !taken.some((other) => wanted.left < other.right && wanted.right > other.left && wanted.top < other.bottom && wanted.bottom > other.top);
    });
    if (free) {
      const [dx, dy, anchor] = free;
      taken.push(box(place.x + dx, place.y + dy, wide, 16));
      const textX = place.x + (anchor === 'start' ? dx : anchor === 'end' ? -gap : 0);
      mark.append(element('text', { x: textX.toFixed(1), y: (place.y + dy + 12.5).toFixed(1), 'text-anchor': anchor }, name));
    }
    mark.addEventListener('click', () => onPick(place.index));
    layers.append(mark);
  }
}
