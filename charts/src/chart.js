// A sea chart of a real place that fills the window, with small boats that
// sail very slowly along ways worked out beforehand over real water.

const FRAMES = 10;
/// Pixels in a second: some seven minutes from one side to the other.
/// Slower in a harbour.
const SPEED = [[3, 4.6], [1.3, 2]];
/// Boats in a harbour are a little smaller.
const SIZE = [1, 0.74];
/// The line ahead, in pixels before that, as in style.css.
const LINE = [23, 14];
const FONT = 'Alegreya, "Iowan Old Style", "Palatino Linotype", Palatino, Georgia, serif';
/// Size of the letters, and the space between them as a share of it.
const LETTERS = { sea: [23, 0.26], water: [14.5, 0.05], cove: [14, 0.03], route: [13, 0.05], land: [13.5, 0.02] };

const NIGHT = {
  sea: ['#1a3e53', '#17384c', '#143144', '#122b3d', '#102635', '#0d1f2d', '#0b1926', '#0a1520', '#08111a'],
  line: 'rgb(84 146 172 / 0.42)',
  grid: 'rgb(120 160 180 / 0.07)',
  foreshore: '#14303c',
  land: ['#070d12', '#080f15', '#0a1218', '#0c141b', '#0e171e', '#101a22', '#121d26'],
  hill: 'rgb(150 180 195 / 0.05)',
  glow: 'rgb(90 150 175 / 0.10)',
  coast: 'rgb(226 220 196 / 0.62)',
  lake: '#0f222d',
  bridge: 'rgb(226 220 196 / 0.34)',
  figure: 'rgb(169 183 187 / 0.6)',
  rose: 'rgb(243 146 190 / 0.42)',
  ink: '#e4dfd0',
  paper: '#0a141c',
};
const DAY = {
  sea: ['#b7dce7', '#c5e3ec', '#d3eaf0', '#dfeff4', '#eaf4f6', '#f1f8f8', '#f6fbf9', '#fafcfa', '#fcfdfb'],
  line: 'rgb(90 150 170 / 0.55)',
  grid: 'rgb(60 90 100 / 0.1)',
  foreshore: '#b5cf9f',
  land: ['#f4e2ab', '#f1dca0', '#edd591', '#e9ce85', '#e4c677', '#dfbe6b', '#dab65f'],
  hill: 'rgb(120 90 20 / 0.12)',
  glow: 'rgb(110 150 80 / 0.28)',
  coast: 'rgb(20 33 43 / 0.85)',
  lake: '#b7dce7',
  bridge: 'rgb(20 33 43 / 0.45)',
  figure: 'rgb(72 87 95 / 0.75)',
  rose: 'rgb(190 40 120 / 0.42)',
  ink: '#14212b',
  paper: '#fafcfa',
};

// ---- what the build script packed

function unpack(text) {
  const bytes = atob(text);
  const numbers = [];
  let [number, shift] = [0, 0];
  for (let i = 0; i < bytes.length; i++) {
    const byte = bytes.charCodeAt(i);
    number += (byte & 127) * 2 ** shift;
    shift += 7;
    if (byte > 127) continue;
    numbers.push(number % 2 ? -(number + 1) / 2 : number / 2);
    [number, shift] = [0, 0];
  }
  return numbers;
}

/// Rings in chart units from the lower left corner of the box.
function readRings(text) {
  const numbers = unpack(text);
  const rings = [];
  for (let i = 0; i < numbers.length; ) {
    const ring = new Float64Array(numbers[i++] * 2);
    let [x, y] = [0, 0];
    for (let k = 0; k < ring.length; k += 2) {
      ring[k] = x += numbers[i++];
      ring[k + 1] = y += numbers[i++];
    }
    rings.push(ring);
  }
  return rings;
}

/// A closed way: metres from the lower left corner of the box.
function readWay([kind, text, ahead]) {
  const numbers = unpack(text);
  const count = numbers.length / 2;
  const [xs, ys] = [new Float64Array(count), new Float64Array(count)];
  let [x, y] = [0, 0];
  for (let i = 0; i < count; i++) {
    xs[i] = (x += numbers[i * 2]) / 10;
    ys[i] = (y += numbers[i * 2 + 1]) / 10;
  }
  // How far the line ahead may reach at each point, in the build's pixels.
  return { kind, xs, ys, count, free: Uint8Array.from(unpack(ahead)) };
}

/// Where a boat is on its way, and where it heads: a smooth curve along
/// the points, and the direction of that same curve. `at` counts points.
function placeOn(way, at, into) {
  const { xs, ys, count } = way;
  const i = Math.floor(at);
  const t = at - i;
  // A ferry's line has ends, the others are closed.
  const from = way.isLine ? (k) => Math.max(0, Math.min(count - 1, k)) : (k) => (k + count) % count;
  const [a, b, c, d] = [from(i - 1), from(i), from(i + 1), from(i + 2)];
  const [w0, w1, w2, w3] = [(1 - t) ** 3 / 6, (3 * t ** 3 - 6 * t * t + 4) / 6, (-3 * t ** 3 + 3 * t * t + 3 * t + 1) / 6, t ** 3 / 6];
  const [v0, v1, v2, v3] = [-((1 - t) ** 2) / 2, (3 * t * t - 4 * t) / 2, (-3 * t * t + 2 * t + 1) / 2, (t * t) / 2];
  into.x = xs[a] * w0 + xs[b] * w1 + xs[c] * w2 + xs[d] * w3;
  into.y = ys[a] * w0 + ys[b] * w1 + ys[c] * w2 + ys[d] * w3;
  into.dx = xs[a] * v0 + xs[b] * v1 + xs[c] * v2 + xs[d] * v3;
  into.dy = ys[a] * v0 + ys[b] * v1 + ys[c] * v2 + ys[d] * v3;
  return into;
}

/// A ferry's line, with its room ahead both ways and how open the sea is.
function readFerry(ferry) {
  const line = readWay([0, ferry.points, '']);
  const step = Math.hypot(line.xs[1] - line.xs[0], line.ys[1] - line.ys[0]);
  return { ...ferry, ...line, isLine: true, step, free: ferry.free.map(unpack), open: unpack(ferry.open) };
}

/// Pixels in a second for each knot, much as for the small boats.
const KNOT = 0.5;
/// Size of a ferry, and pixels of the line ahead.
const FERRIES = { ship: [1, 34], small: [0.5, 34], chain: [0.45, 34], lifeboat: [0.62, 34] };

/// The share of a ferry's line that may be shown. The line begins 14 pixels
/// ahead of the middle.
function ferryLine(route, at, way, metresPerFree, scale, size) {
  const i = Math.floor(at);
  const free = route.free[way > 0 ? 0 : 1];
  const room = Math.min(...[-1, 0, 1, 2].map((k) => free[Math.max(0, Math.min(route.count - 1, i + k))])) * metresPerFree * scale * 0.9 - 1;
  return Math.max(0, Math.min(1, (room / size - 14) / FERRIES[route.look][1]));
}

function ferrySize(route, at) {
  const open = route.look === 'ship' ? route.open[Math.round(at)] / 100 : 1;
  return FERRIES[route.look][0] * (0.5 + 0.5 * open);
}

function newFerry(route) {
  return { route, at: 0, last: 0, way: 1, wait: route.first, turns: 0, isAway: route.look === 'ship' && route.first > 30, x: 0, y: 0 };
}

/// Whether a ferry at rest may set out. Ships go one after the other through
/// the channel; the chain ferry waits for all that come by its line.
function mayLeave(ferry, ferries, scale) {
  const { route } = ferry;
  if (route.look === 'ship') {
    // Two at sea are enough.
    if (ferries.filter((other) => other.route.look === 'ship' && other.wait <= 0).length > 1) return false;
    return ferries.every((other) => other === ferry || other.route.look !== 'ship' || other.wait > 0 || (other.way > 0 && other.route.open[Math.round(other.at)] === 100));
  }
  if (route.look !== 'chain') return true;
  const middle = Math.floor(route.count / 2);
  const crossing = (route.count * route.step * scale) / (route.knots * KNOT) + 12;
  return ferries.every((other) => {
    if (other === ferry || other.wait > 0) return true;
    // Where the other line comes closest to this one.
    other.meets ??= new Map();
    if (!other.meets.has(ferry)) {
      let [best, least] = [0, Infinity];
      for (let i = 0; i < other.route.count; i++) {
        const far = Math.hypot(other.route.xs[i] - route.xs[middle], other.route.ys[i] - route.ys[middle]);
        if (far < least) [best, least] = [i, far];
      }
      other.meets.set(ferry, least < route.count * route.step ? best : null);
    }
    const meet = other.meets.get(ferry);
    if (meet === null) return true;
    const ahead = (meet - other.at) * other.way * other.route.step * scale;
    return ahead < -16 || ahead > crossing * other.route.knots * KNOT;
  });
}

/// Moves a ferry by some seconds along its line, with a rest at each stop.
function sailFerry(ferry, ferries, seconds, scale, isSeen) {
  const { route } = ferry;
  const leaves = (stop) => (stop === 0 && route.leaves[0]) || (stop === route.count - 1 && route.leaves[1]);
  if (ferry.wait > 0) {
    ferry.wait -= seconds;
    // Ships that stay at their berth for long go dark, so that the next can use it.
    const isAtBerth = !leaves(ferry.last);
    if (route.look === 'ship' && isAtBerth && ferry.wait > 8 && ferry.wait < route.rest - 18 && route.rest > 60) ferry.isAway = true;
    if (ferry.wait > 8 || (ferry.wait > 0 && !ferry.isAway)) return;
    if (!mayLeave(ferry, ferries, scale)) {
      ferry.wait = Math.max(ferry.wait, 0.5);
      return;
    }
    if (ferry.isAway && isAtBerth) ferry.isAway = false;
    else if (ferry.wait <= 0) [ferry.wait, ferry.isAway] = [0, false];
    if (ferry.wait < 0) ferry.wait = 0.5;
    return;
  }
  const open = route.open[Math.round(ferry.at)] / 100;
  const next = ferry.way > 0 ? route.stops.find((stop) => stop > ferry.at) : route.stops.findLast((stop) => stop < ferry.at);
  // Gently away from one stop and up to the next.
  const pixels = (stop) => (leaves(stop) ? Infinity : Math.abs(stop - ferry.at) * route.step * scale);
  const ease = route.look === 'chain' ? 1 : Math.min(1, 0.12 + Math.min(pixels(next), pixels(ferry.last)) / 24);
  // Nobody has to wait while it sails out of sight.
  const speed = KNOT * (route.slow + (route.knots - route.slow) * open) * ease * (isSeen ? 1 : 5);
  ferry.at += (ferry.way * speed * seconds) / (route.step * scale);
  if (ferry.way > 0 ? ferry.at < next : ferry.at > next) return;
  ferry.at = ferry.last = next;
  ferry.turns = 0;
  if (next > 0 && next < route.count - 1) {
    ferry.wait = Math.min(route.rest, 9);
    return;
  }
  ferry.wait = route.rest;
  ferry.way = -ferry.way;
  ferry.isAway = Boolean(leaves(next));
  // It turns round at its berth; the chain ferry just goes back.
  ferry.turns = route.look === 'chain' || ferry.isAway ? 0 : Math.min(route.rest, 14);
}

// ---- a rescue: a lifeboat, and now and then a helicopter

/// Knots of a lifeboat: to a call, out of the harbour, and with a boat in tow.
const LIFEBOAT = { knots: 25, slow: 13, tow: 6 };
/// Pixels from the lifeboat to the boat that it tows.
const TOW = 15;
/// Seconds that it stays beside the boat.
const HELPS = 22;
/// Pixels in a second of the helicopter, and from the boat to where it hovers.
const FLIGHT = 58;
const HOVER = 25;

/// When the next lifeboat is called, and the next helicopter: in seconds, by chance.
function newDuty(random) {
  return { lifeboat: 240 + random() * 300, helicopter: 2400 + random() * 600 };
}

/// Counts down. A helicopter only comes with a lifeboat's call.
function onDuty(duty, seconds, random) {
  duty.lifeboat -= seconds;
  duty.helicopter -= seconds;
  if (duty.lifeboat > 0) return null;
  duty.lifeboat = 480 + random() * 240;
  if (duty.helicopter > 0) return 'lifeboat';
  duty.helicopter = 2400 + random() * 600;
  return 'helicopter';
}

/// A line to a place in this view with room round it, or null.
function chooseRescue(rescues, view, others, withHelicopter, random) {
  const place = (x, y) => [(x - view.left) * view.scale, (view.top - y) * view.scale];
  const isIn = ([x, y], edge) => x > edge && y > edge && x < view.width - edge && y < view.height - edge;
  const good = [];
  for (const line of rescues.lines) {
    const end = place(line.xs[line.count - 1], line.ys[line.count - 1]);
    if (!isIn(end, 70)) continue;
    const near = Math.min(400, ...others.map((other) => Math.hypot(other.x - end[0], other.y - end[1])));
    let worth = Math.min(near, 90) + random() * 60;
    if (!isIn(place(line.xs[0], line.ys[0]), 8)) worth -= 400;
    // Further west it would be another base's.
    if (withHelicopter && line.xs[line.count - 1] < rescues.eastOf) worth -= 200;
    // The longer it flies over the picture, the more there is to see.
    if (withHelicopter) worth += Math.min(100, (view.width - end[0]) * 0.13);
    good.push([worth, line]);
  }
  return good.length ? good.reduce((a, b) => (b[0] > a[0] ? b : a))[1] : null;
}

function newRescue(route) {
  const lifeboat = { route, at: 0, last: 0, way: 1, wait: 5, x: 0, y: 0 };
  return { route, lifeboat, stage: 'called', time: 0, helicopter: null };
}

/// Moves the lifeboat by some seconds. The stages: called, out, helps, home, over.
function advanceRescue(rescue, ferries, seconds, scale) {
  const { route, lifeboat } = rescue;
  const point = route.step * scale;
  const last = route.count - 1 - TOW / point;
  const open = route.open[Math.round(lifeboat.at)] / 100;
  rescue.time += seconds;
  const next = (stage) => Object.assign(rescue, { stage, time: 0 });
  if (rescue.stage === 'called') {
    lifeboat.wait = Math.max(0.1, 5 - rescue.time);
    // Not while the chain ferry crosses; after that, it waits for the lifeboat.
    if (rescue.time < 5 || ferries.some((ferry) => ferry.route.look === 'chain' && ferry.wait <= 0)) return;
    lifeboat.wait = 0;
    next('out');
  } else if (rescue.stage === 'out') {
    const ease = Math.min(1, 0.15 + Math.min(last - lifeboat.at, lifeboat.at) * point / 30);
    lifeboat.at += ((LIFEBOAT.slow + (LIFEBOAT.knots - LIFEBOAT.slow) * open) * KNOT * ease * seconds) / point;
    if (lifeboat.at >= last) {
      lifeboat.at = last;
      next('helps');
    }
  } else if (rescue.stage === 'helps') {
    // With a helicopter it goes on until that has been overhead for a while.
    const isDone = !rescue.helicopter || rescue.helicopter.stage === 'out' || (rescue.helicopter.stage === 'hover' && rescue.helicopter.time > 16);
    if (rescue.time < HELPS || !isDone) return;
    lifeboat.way = -1;
    next('home');
  } else if (rescue.stage === 'home') {
    lifeboat.at -= (LIFEBOAT.tow * KNOT * Math.min(1, 0.2 + rescue.time / 8) * seconds) / point;
    if (lifeboat.at > 0) return;
    lifeboat.at = 0;
    lifeboat.wait = 1;
    next('over');
  }
}

/// A helicopter that comes from its base, by a slightly bowed way from outside
/// the picture to a place beside the boat. All in metres.
function newHelicopter(route, base, view) {
  const [x, y] = [route.xs[route.count - 1], route.ys[route.count - 1]];
  const far = Math.hypot(base[0] - x, base[1] - y);
  const [ux, uy] = [(base[0] - x) / far, (base[1] - y) / far];
  const edge = 60 / view.scale;
  // To the first side of the picture that the way crosses.
  const sides = [ux > 0 ? (view.left + view.width / view.scale + edge - x) / ux : Infinity, uy > 0 ? (view.top + edge - y) / uy : Infinity];
  const reach = Math.min(far, ...sides);
  const hover = [x + (ux * HOVER) / view.scale, y + (uy * HOVER) / view.scale];
  const start = [x + ux * reach, y + uy * reach];
  const long = Math.hypot(start[0] - hover[0], start[1] - hover[1]);
  const middle = (bow) => [(start[0] + hover[0]) / 2 - uy * long * bow, (start[1] + hover[1]) / 2 + ux * long * bow];
  return { stage: 'in', time: 0, gone: 0, long, start, hover, bows: [middle(0.09), middle(-0.09)], x: start[0], y: start[1], heading: Math.atan2(uy, -ux) };
}

/// Moves a helicopter by some seconds. The heading is that on the screen.
function flyHelicopter(helicopter, seconds, scale, mayGo) {
  const { start, hover, bows, long } = helicopter;
  helicopter.time += seconds;
  let wish = null;
  if (helicopter.stage === 'hover') {
    // Never quite still.
    const drift = Math.min(1, helicopter.time / 4) * 1.6 / scale;
    helicopter.x = hover[0] + Math.sin(helicopter.time * 0.5) * drift;
    helicopter.y = hover[1] + Math.sin(helicopter.time * 0.37) * drift;
    if (mayGo && helicopter.time > 18) Object.assign(helicopter, { stage: 'out', time: 0, gone: 0 });
  } else {
    const isIn = helicopter.stage === 'in';
    const left = (long - helicopter.gone) * scale;
    const speed = isIn ? Math.min(FLIGHT, 3 + left * 0.42) : Math.min(FLIGHT, 2 + helicopter.time ** 2 * 1.6);
    helicopter.gone = Math.min(long, helicopter.gone + (speed * seconds) / scale);
    const [from, bow, to] = isIn ? [start, bows[0], hover] : [hover, bows[1], start];
    const t = helicopter.gone / long;
    const at = (k) => (1 - t) ** 2 * from[k] + 2 * t * (1 - t) * bow[k] + t * t * to[k];
    const by = (k) => (1 - t) * (bow[k] - from[k]) + t * (to[k] - bow[k]);
    [helicopter.x, helicopter.y] = [at(0), at(1)];
    wish = Math.atan2(-by(1), by(0));
    if (t >= 1) Object.assign(helicopter, { stage: isIn ? 'hover' : 'gone', time: 0 });
  }
  if (wish === null) return;
  const turn = ((wish - helicopter.heading + 3 * Math.PI) % (2 * Math.PI)) - Math.PI;
  helicopter.heading += Math.max(-1.1 * seconds, Math.min(1.1 * seconds, turn));
}

/// The share of its line that a boat may show, so that the tip stays on water.
function lineShare(way, at, metresPerFree, scale) {
  const i = Math.floor(at);
  const { free, count } = way;
  const room = Math.min(free[(i + count - 1) % count], free[i % count], free[(i + 1) % count], free[(i + 2) % count]) * metresPerFree * scale * 0.9 - 1;
  // The line begins 3 pixels ahead of the light.
  return Math.max(0, Math.min(1, (room / SIZE[way.kind] - 3) / LINE[way.kind]));
}

/// The part of the box that a window of this size shows.
function viewFor(chart, width, height) {
  const shape = width / height;
  const views = chart.views;
  let after = views.findIndex((view) => view.shape >= shape);
  if (after < 0) after = views.length - 1;
  const [a, b] = [views[Math.max(0, after - 1)], views[after]];
  const share = a === b ? 0 : Math.max(0, Math.min(1, Math.log(shape / a.shape) / Math.log(b.shape / a.shape)));
  const mix = (key) => a[key] + (b[key] - a[key]) * share;
  const [x0, y0, x1, y1] = chart.box;
  // A strip narrower than any view keeps the height.
  const edge = 250;
  let wide = shape < views[0].shape ? (views[0].width / views[0].shape) * shape : mix('width');
  wide = Math.min(wide, x1 - x0 - 2 * edge, (y1 - y0 - 2 * edge) * shape);
  const high = wide / shape;
  const left = Math.max(x0 + edge, Math.min(x1 - edge - wide, mix('x') - wide / 2));
  const top = Math.min(y1 - edge, Math.max(y0 + edge + high, mix('y') + high / 2));
  return { scale: width / wide, left: left - x0, top: top - y0, width, height };
}

/// What one sees of a boat's lights from the lower edge of the chart: white,
/// and the red on its left or the green on its right while that side, or the
/// bow, is turned this way. From behind there is only the white one.
function lights(heading) {
  const [ahead, down] = [Math.cos(heading), Math.sin(heading)];
  const fade = (value) => Math.max(0, Math.min(1, value));
  const seen = fade((down + 0.5) * 4);
  return { green: seen * fade(ahead * 4 + 0.5), red: seen * fade(-ahead * 4 + 0.5) };
}

/// Ways for this view, far from each other, that stay in it for the most part.
function chooseWays(ways, view, count) {
  const inset = 24;
  const seen = ways.map((way) => {
    let [inside, x, y] = [0, 0, 0];
    for (let i = 0; i < way.count; i++) {
      const px = (way.xs[i] - view.left) * view.scale;
      const py = (view.top - way.ys[i]) * view.scale;
      if (px > inset && py > inset && px < view.width - inset && py < view.height - inset) inside++;
      x += px / way.count;
      y += py / way.count;
    }
    return { way, share: inside / way.count, x, y };
  });
  const good = seen.filter((one) => one.share > 0.93);
  // A harbour that fills but a few pixels is no place for a boat.
  const across = Math.sqrt(view.width * view.height);
  const chosen = [];
  while (chosen.length < count) {
    let [best, most] = [null, 0];
    for (const one of good) {
      if (chosen.includes(one)) continue;
      if (one.way.kind === 1 && chosen.filter((other) => other.way.kind === 1).length >= Math.max(1, Math.round(count * 0.34))) continue;
      const apart = Math.min(across, ...chosen.map((other) => Math.hypot(one.x - other.x, one.y - other.y)));
      const worth = apart * one.share * (one.way.kind === 1 ? 1.25 : 1);
      if (worth > most) [best, most] = [one, worth];
    }
    if (!best || most < 26) break;
    chosen.push(best);
  }
  return chosen.map((one) => one.way);
}

// ---- drawing

function randomFrom(seed) {
  let state = seed;
  return () => {
    state = (state + 0x6d2b79f5) | 0;
    let t = Math.imul(state ^ (state >>> 15), 1 | state);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

function drawChart(canvas, svg, chart, shapes, ferries, view, colours) {
  const dense = Math.min(3, window.devicePixelRatio || 1);
  const { width, height, scale } = view;
  canvas.width = Math.round(width * dense);
  canvas.height = Math.round(height * dense);
  const pen = canvas.getContext('2d', { alpha: false });
  pen.scale(dense, dense);
  pen.lineJoin = 'round';

  const zoom = scale * chart.unit;
  const [offX, offY] = [-view.left * scale, view.top * scale];
  const pathOf = (rings, isRound) => {
    const path = new Path2D();
    for (const ring of rings) {
      const n = ring.length;
      const [x, y] = [(i) => offX + ring[(i + n) % n] * zoom, (i) => offY - ring[(i + 1 + n) % n] * zoom];
      if (isRound) {
        // Long straight pieces, as at the edge of the data, stay straight.
        const near = (i, k) => Math.min(0.5, (300 * scale) / Math.hypot(x(k) - x(i), y(k) - y(i)));
        for (let i = 0; i < n; i += 2) {
          const [before, after] = [near(i, i - 2), near(i, i + 2)];
          const [ax, ay] = [x(i) + (x(i - 2) - x(i)) * before, y(i) + (y(i - 2) - y(i)) * before];
          if (i === 0) path.moveTo(ax, ay);
          else path.lineTo(ax, ay);
          path.quadraticCurveTo(x(i), y(i), x(i) + (x(i + 2) - x(i)) * after, y(i) + (y(i + 2) - y(i)) * after);
        }
      } else {
        path.moveTo(x(0), y(0));
        for (let i = 2; i < n; i += 2) path.lineTo(x(i), y(i));
      }
      path.closePath();
    }
    return path;
  };
  const fill = (path, colour) => { pen.fillStyle = colour; pen.fill(path, 'evenodd'); };
  const stroke = (path, colour, wide) => { pen.strokeStyle = colour; pen.lineWidth = wide; pen.stroke(path); };

  pen.fillStyle = colours.sea[0];
  pen.fillRect(0, 0, width, height);
  chart.depths.forEach((depth, i) => {
    const path = pathOf(shapes[`depth${depth}`], true);
    fill(path, colours.sea[i + 1]);
    stroke(path, colours.line, 0.7);
  });

  // Degrees: thin lines over the water, and the scale round the edge.
  const degrees = (px, py, terms) => {
    const u = (px / scale + view.left) / (chart.box[2] - chart.box[0]);
    const v = (view.top - py / scale) / (chart.box[3] - chart.box[1]);
    let [sum, k] = [0, 0];
    for (let i = 0; i < 4; i++) for (let j = 0; j < 4 - i; j++) sum += terms[k++] * u ** i * v ** j;
    return sum;
  };
  const minute = (degrees(width, height / 2, chart.lon) - degrees(0, height / 2, chart.lon)) * 60 / width;
  const step = [0.1, 0.2, 0.5, 1, 2, 5, 10].find((minutes) => minutes / minute > 34) ?? 10;
  const wideStep = step * 5;
  pen.strokeStyle = colours.grid;
  pen.lineWidth = 1;
  pen.beginPath();
  const cross = (length, from, line) => {
    for (let at = 1; at < length; at++) {
      const [a, b] = [Math.floor(from(at - 1) / wideStep), Math.floor(from(at) / wideStep)];
      if (a !== b) line(at);
    }
  };
  cross(width, (px) => degrees(px, 0, chart.lon) * 60, (px) => {
    const end = Array.from({ length: 81 }, (_, i) => i - 40).reduce((best, shift) => Math.abs(degrees(px + shift, height, chart.lon) - degrees(px, 0, chart.lon)) < Math.abs(degrees(px + best, height, chart.lon) - degrees(px, 0, chart.lon)) ? shift : best, 0);
    pen.moveTo(px, 0);
    pen.lineTo(px + end, height);
  });
  cross(height, (py) => degrees(0, py, chart.lat) * 60, (py) => {
    pen.moveTo(0, py);
    for (let i = 1; i <= 4; i++) {
      const px = (width * i) / 4;
      const off = (degrees(0, py, chart.lat) - degrees(px, py, chart.lat)) / (degrees(px, py - 1, chart.lat) - degrees(px, py, chart.lat));
      pen.lineTo(px, py - off);
    }
  });
  pen.stroke();

  const land = pathOf(shapes.land, false);
  const rose = placeRose(pen, land, width, height, dense);
  const isLand = (x, y) => pen.isPointInPath(land, x * dense, y * dense, 'evenodd');
  const routes = drawRoutes(ferries, view);
  const names = placeNames(pen, chart, view, rose, isLand, coastFinder(shapes.land, view, zoom), routes.names);
  const covered = drawFigures(pen, chart, view, colours, rose, isLand, names);
  showNames(svg, names, covered, routes.paths, width, height);
  if (rose && !rose.isOnLand) drawRose(pen, rose, colours, degrees, chart);

  fill(pathOf(shapes.foreshore, false), colours.foreshore);
  fill(land, colours.land[0]);
  chart.heights.forEach((level, i) => {
    const path = pathOf(shapes[`height${level}`], true);
    fill(path, colours.land[i + 1]);
    stroke(path, colours.hill, 0.6);
  });
  const lakes = pathOf(shapes.lakes, false);
  fill(lakes, colours.lake);
  stroke(lakes, colours.lake, 0.5);
  // A soft glow on the land side of the shore.
  pen.save();
  pen.clip(land, 'evenodd');
  for (const wide of chart.depths.length ? [12, 8, 4] : [7, 4, 2]) stroke(land, colours.glow, wide);
  pen.restore();
  stroke(land, colours.coast, 0.9);
  if (rose?.isOnLand) drawRose(pen, rose, colours, degrees, chart);
  const bridges = new Path2D();
  for (const line of chart.bridges) {
    for (let i = 0; i < line.length; i += 2) bridges[i ? 'lineTo' : 'moveTo']((line[i] - view.left) * scale, (view.top - line[i + 1]) * scale);
  }
  stroke(bridges, colours.bridge, 0.8);

  drawEdge(pen, width, height, step, degrees, chart, colours);
}

/// A corner with nothing but water, for the compass rose.
function placeRose(pen, land, width, height, dense) {
  const r = Math.max(38, Math.min(92, Math.min(width, height) * 0.088));
  const [near, up] = [r * 1.75 + 14, r * 1.7 + 14];
  const corners = [[width - near, height - up], [near, height - up], [near, up + r * 0.3], [width - near, up + r * 0.3]];
  // On water if there is a corner for it, or else where there is only land.
  for (const [x, y, isOnLand] of [...corners, ...corners.map((corner) => [...corner, true])]) {
    let isFree = true;
    for (let i = 0; i < 48 && isFree; i++) {
      const away = r * (i % 2 ? 1.35 : 0.7);
      isFree = Boolean(isOnLand) === pen.isPointInPath(land, (x + Math.cos(i * 0.13 * Math.PI) * away) * dense, (y + Math.sin(i * 0.13 * Math.PI) * away) * dense, 'evenodd');
    }
    if (isFree) return { x, y, r, isOnLand };
  }
  return null;
}

/// Says whether any coast is so near to a point: also a thin breakwater, which
/// lies between the points of a coarser look.
function coastFinder(rings, { left, top, scale, width, height }, zoom) {
  const BOX = 16;
  const found = new Map();
  for (const ring of rings) {
    const n = ring.length;
    for (let i = 0; i < n; i += 2) {
      const [ax, ay] = [ring[i] * zoom - left * scale, top * scale - ring[i + 1] * zoom];
      const [bx, by] = [ring[(i + 2) % n] * zoom - left * scale, top * scale - ring[(i + 3) % n] * zoom];
      if (Math.max(ax, bx) < 0 || Math.max(ay, by) < 0 || Math.min(ax, bx) > width || Math.min(ay, by) > height) continue;
      const parts = Math.min(2000, Math.ceil(Math.hypot(bx - ax, by - ay) / 3)) || 1;
      for (let k = 0; k < parts; k++) {
        const [x, y] = [ax + ((bx - ax) * k) / parts, ay + ((by - ay) * k) / parts];
        const key = Math.floor(x / BOX) * 10000 + Math.floor(y / BOX);
        if (!found.has(key)) found.set(key, []);
        found.get(key).push(x, y);
      }
    }
  }
  return (x, y, near) => {
    for (let i = Math.floor((x - near) / BOX); i <= Math.floor((x + near) / BOX); i++) {
      for (let j = Math.floor((y - near) / BOX); j <= Math.floor((y + near) / BOX); j++) {
        const points = found.get(i * 10000 + j) ?? [];
        for (let k = 0; k < points.length; k += 2) if (Math.hypot(points[k] - x, points[k + 1] - y) < near) return true;
      }
    }
    return false;
  };
}

/// Finds room for the names, the first ones in the list first: near their place,
/// off each other, the rose and the edge, and not across the coast if possible.
function placeNames(pen, chart, view, rose, isLand, isNearCoast, routes) {
  const { width, height, scale } = view;
  const grown = Math.max(0.92, Math.min(1.5, Math.sqrt(Math.min(width, height) / 950)));
  const most = Math.max(6, Math.round((width * height) / 36000));
  const placed = [];
  // The ferries' names after the first few places, as there is little room for them.
  for (const [text, kind, east, north, turn, on] of [...chart.names.slice(0, 4), ...routes, ...chart.names.slice(4)]) {
    if (kind === 'route' && placed.some((other) => other.text === text)) continue;
    const [x, y] = [(east - view.left) * scale, (view.top - north) * scale];
    if (placed.length >= most || x < 12 || y < 12 || x > width - 12 || y > height - 12) continue;
    const isWater = kind !== 'land';
    const wantsLand = on ? on === 'land' : !isWater;
    // In one line, then in two, then a little smaller.
    const words = text.split(' ');
    const half = Math.ceil(words.length / 2);
    const shapes = [[[text], 1, 0]];
    if (words.length > 1 && !turn && kind !== 'sea') shapes.push([[words.slice(0, half).join(' '), words.slice(half).join(' ')], 1, 1.2]);
    if (kind !== 'sea') shapes.push(...shapes.map(([lines, , cost]) => [lines, 0.86, cost + 1]));
    if (kind === 'water') shapes.push([[text], 0.77, 2.5]);
    const lean = (turn * Math.PI) / 180;
    const [c, s] = [Math.cos(lean), Math.sin(lean)];
    let best = null;
    for (const [lines, smaller, extra] of shapes) {
      const letters = LETTERS[kind][0] * grown * smaller;
      const space = LETTERS[kind][1] * letters;
      const high = letters * 1.15;
      pen.font = `${isWater ? 'italic ' : ''}${letters}px ${FONT}`;
      const wides = lines.map((line) => pen.measureText(line).width + space * line.length);
      const wide = Math.max(...wides);
      const tall = high * lines.length;
      const spots = [];
      if (turn) {
        for (const side of [-1, 1]) for (let off = high * 0.5 + 4; off < 60; off += 4) for (const shift of [0, -25, 25, -50, 50, -80, 80]) spots.push([side * -s * off + shift * c, side * c * off + shift * s, off - high / 2 + Math.abs(shift) * 0.25]);
      } else {
        if (isWater) spots.push([0, 0, 0]);
        for (const away of [isWater ? 7 : 5, 11, 17, 25, 36, 50, 68, 90, 120, 150, 185]) {
          for (let i = 0; i < 24; i++) {
            const [dx, dy] = [Math.cos((i * Math.PI) / 12), Math.sin((i * Math.PI) / 12)];
            spots.push([dx * (away + wide / 2), dy * (away + tall / 2), away + Math.abs(dy * dx) * 3]);
          }
        }
      }
      for (const [dx, dy, far] of spots) {
        const [mx, my] = [x + dx, y + dy];
        const least = far * (kind === 'sea' ? 0.05 : 0.12) + extra;
        if (best && least >= best.cost) continue;
        // The name as rows of round pieces, which can lie at any angle.
        const pieces = lines.flatMap((_, row) => {
          const count = Math.ceil(wides[row] / (high * 0.6)) + 1;
          const down = (row - (lines.length - 1) / 2) * high;
          return Array.from({ length: count }, (_, i) => {
            const along = (i / (count - 1) - 0.5) * (wides[row] - high * 0.6);
            return [mx + along * c - down * s, my + along * s + down * c, high * 0.52];
          });
        });
        const isFree = pieces.every(([px, py, r]) => {
          if (px < r + 15 || py < r + 15 || px > width - r - 15 || py > height - r - 15) return false;
          if (rose && Math.hypot(px - rose.x, py - rose.y) < rose.r * 1.38 + r) return false;
          return placed.every((other) => Math.hypot(px - other.x, py - other.y) > r + 5 && other.pieces.every(([ox, oy, or]) => Math.hypot(px - ox, py - oy) > r + or + 3));
        });
        if (!isFree) continue;
        // A name lies on one side of the shore, all of it. That of a harbour with
        // no room goes on the land beside it, with a line, rather than far off.
        const onLand = isLand(pieces[0][0], pieces[0][1]);
        if ((on || (isWater && kind !== 'water')) && onLand !== wantsLand) continue;
        if (pieces.some(([px, py, r]) => isNearCoast(px, py, r + 1.5))) continue;
        // A thin line leads to a place that the name isn't beside.
        const near = pieces.reduce((a, b) => (Math.hypot(b[0] - x, b[1] - y) < Math.hypot(a[0] - x, a[1] - y) ? b : a));
        const reach = Math.hypot(near[0] - x, near[1] - y);
        const isLed = !['sea', 'route'].includes(kind) && (reach - near[2] > 15 || (isWater && onLand));
        const leader = isLed ? [x, y, near[0] - ((near[0] - x) / reach) * (near[2] + 2), near[1] - ((near[1] - y) / reach) * (near[2] + 2)] : null;
        if (leader && placed.some((other) => other.pieces.some(([ox, oy, or]) => [0.2, 0.4, 0.6, 0.8, 1].some((t) => Math.hypot(leader[0] + (leader[2] - leader[0]) * t - ox, leader[1] + (leader[3] - leader[1]) * t - oy) < or + 2)))) continue;
        const cost = least + (onLand === wantsLand ? 0 : isWater ? 5 : 1.5) + (leader ? 2 : 0);
        if (!best || cost < best.cost) best = { cost, mx, my, pieces, far, lines, letters, space, high, leader };
      }
    }
    if (best) placed.push({ text, kind, x, y, turn, ...best });
  }
  return placed;
}

/// Puts the names on the page, and the depths that they hide while shown.
function showNames(svg, names, covered, routes, width, height) {
  const make = (name, attributes, text = '') => {
    const made = document.createElementNS('http://www.w3.org/2000/svg', name);
    for (const [key, value] of Object.entries(attributes)) made.setAttribute(key, value);
    made.textContent = text;
    return made;
  };
  svg.setAttribute('viewBox', `0 0 ${width} ${height}`);
  const [places, under] = [make('g', { class: 'places' }), make('g', { class: 'covered' })];
  for (const d of routes) places.append(make('path', { class: 'route', d }));
  for (const { kind, x, y, mx, my, letters, space, turn, far, lines, high, leader } of names) {
    const look = kind === 'land' ? 'land' : kind === 'route' ? 'pink' : 'water';
    if (leader) places.append(make('path', { class: 'leader', d: `M${leader[0].toFixed(1)} ${leader[1].toFixed(1)}L${leader[2].toFixed(1)} ${leader[3].toFixed(1)}` }));
    // A dot at the place itself, if it is small and its name stands beside it.
    if (leader || (far > 0 && !turn && (kind === 'land' || kind === 'cove'))) places.append(make('circle', { class: look, cx: x.toFixed(1), cy: y.toFixed(1), r: 1.9 }));
    lines.forEach((line, row) => {
      const down = (row - (lines.length - 1) / 2) * high;
      // The space after the last letter would push the name off its middle.
      places.append(make('text', { class: look, 'font-size': letters.toFixed(1), 'letter-spacing': space.toFixed(2), transform: `translate(${(mx + space / 2).toFixed(1)} ${(my + down).toFixed(1)}) rotate(${turn.toFixed(1)})` }, line));
    });
  }
  for (const [text, x, y] of covered) under.append(make('text', { 'font-size': 13, x, y }, text));
  svg.replaceChildren(places, under);
}

/// The ferries' lines in this view, and a name beside each ship's.
function drawRoutes(ferries, view) {
  const [paths, names, drawn] = [[], [], []];
  for (const { look, name, xs, ys, count, open } of ferries) {
    let d = '';
    const seen = [];
    // Where it shares the channel with a line that is drawn, that one is enough.
    const own = [];
    for (let i = 0; i < count; i++) {
      const [px, py] = [(xs[i] - view.left) * view.scale, (view.top - ys[i]) * view.scale];
      const isShared = drawn.some(([x, y]) => Math.hypot(x - px, y - py) < 4);
      own.push([px, py, isShared]);
      if (open[i] > 60 && px > 36 && py > 36 && px < view.width - 36 && py < view.height - 36) seen.push(i);
    }
    for (let i = 1; i < own.length; i++) {
      // A few points alone would be a speck.
      if (own.slice(Math.max(0, i - 3), i + 3).filter((one) => one[2]).length > 3 || own[i][2]) continue;
      d += `${d.endsWith(`${own[i - 1][0].toFixed(1)} ${own[i - 1][1].toFixed(1)}`) ? '' : `M${own[i - 1][0].toFixed(1)} ${own[i - 1][1].toFixed(1)}`}L${own[i][0].toFixed(1)} ${own[i][1].toFixed(1)}`;
    }
    drawn.push(...own);
    if (d) paths.push(d);
    if (look !== 'ship' || seen.length < 8) continue;
    // Some places to try; the first with room is taken.
    for (const share of [0.55, 0.7, 0.4, 0.85, 0.25]) {
      const i = Math.max(2, Math.min(count - 3, seen[Math.floor(seen.length * share)]));
      let turn = (Math.atan2(ys[i - 2] - ys[i + 2], xs[i + 2] - xs[i - 2]) * 180) / Math.PI;
      if (turn > 90) turn -= 180;
      if (turn <= -90) turn += 180;
      names.push([name, 'route', xs[i], ys[i], turn || 0.01, 'water']);
    }
  }
  return { paths, names };
}

/// Depths from the survey, each at the place where it holds. Gives back those
/// that lie under a name, which have to go while the names are shown.
function drawFigures(pen, chart, view, colours, rose, isLand, names) {
  const covered = [];
  const [rows, columns, text] = chart.figures;
  const depths = atob(text);
  const { width, height, scale } = view;
  const random = randomFrom(7);
  pen.fillStyle = colours.figure;
  pen.font = `italic 13px ${FONT}`;
  pen.textAlign = 'center';
  pen.textBaseline = 'middle';
  for (let y = 44; y < height - 26; y += 76) {
    for (let x = 48; x < width - 26; x += 104) {
      const [px, py, skip] = [x + random() * 66 - 26, y + random() * 48 - 24, random() < 0.2];
      const column = Math.round((px / scale + view.left) / 500);
      const row = Math.round((view.top - py / scale) / 500);
      if (skip || row < 0 || column < 0 || row >= rows || column >= columns) continue;
      const depth = depths.charCodeAt(row * columns + column);
      const [atX, atY] = [(column * 500 - view.left) * scale, (view.top - row * 500) * scale];
      if (!depth || atX < 22 || atY < 22 || atX > width - 22 || atY > height - 22) continue;
      if (rose && Math.hypot(atX - rose.x, atY - rose.y) < rose.r * 1.5) continue;
      const isNearLand = [[-13, 0], [13, 0], [0, -10], [0, 10]].some(([dx, dy]) => isLand(atX + dx, atY + dy));
      if (isNearLand) continue;
      const isCovered = names.some((name) => Math.hypot(name.x - atX, name.y - atY) < 12 || name.pieces.some(([nx, ny, r]) => Math.abs(nx - atX) < r + 10 && Math.abs(ny - atY) < r + 7));
      if (isCovered) covered.push([String(depth), atX, atY]);
      else pen.fillText(String(depth), atX, atY);
    }
  }
  return covered;
}

function drawRose(pen, { x, y, r }, colours, degrees, chart) {
  // North by the degrees there, which is not quite the top of the grid.
  const east = degrees(x + 50, y, chart.lon) - degrees(x - 50, y, chart.lon);
  const lean = (degrees(x, y - 50, chart.lon) - degrees(x, y + 50, chart.lon)) / east;
  pen.save();
  pen.translate(x, y);
  pen.rotate(-Math.atan(lean));
  pen.strokeStyle = pen.fillStyle = colours.rose;
  pen.lineWidth = 1;
  pen.beginPath();
  for (const size of [r, r * 0.62]) {
    pen.moveTo(size, 0);
    pen.arc(0, 0, size, 0, 2 * Math.PI);
  }
  for (let turn = 0; turn < 360; turn += 5) {
    const long = (turn % 30 === 0 ? 0.15 : turn % 10 === 0 ? 0.1 : 0.05) * r;
    const [s, c] = [Math.sin((turn * Math.PI) / 180), Math.cos((turn * Math.PI) / 180)];
    pen.moveTo(s * r, -c * r);
    pen.lineTo(s * (r - long), -c * (r - long));
  }
  pen.moveTo(0, r * 0.8);
  pen.lineTo(0, -r * 1.02);
  pen.moveTo(-r * 0.8, 0);
  pen.lineTo(r * 0.8, 0);
  pen.stroke();
  pen.beginPath();
  pen.moveTo(0, -r * 1.3);
  pen.lineTo(r * 0.09, -r * 1.02);
  pen.lineTo(0, -r * 1.085);
  pen.lineTo(-r * 0.09, -r * 1.02);
  pen.fill();
  pen.restore();
}

/// The black and white scale: each piece is a round number of minutes.
function drawEdge(pen, width, height, step, degrees, chart, colours) {
  const thick = 7;
  const strip = (length, valueAt, box) => {
    let start = 0;
    for (let at = 1; at <= length; at++) {
      const [a, b] = [Math.floor(valueAt(at - 1) / step), Math.floor(valueAt(at) / step)];
      if (a === b && at < length) continue;
      pen.fillStyle = Math.abs(a) % 2 ? colours.ink : colours.paper;
      box(start, at);
      start = at;
    }
  };
  pen.globalAlpha = 0.86;
  strip(width, (px) => degrees(px, 0, chart.lon) * 60, (a, b) => pen.fillRect(a, 0, b - a, thick));
  strip(width, (px) => degrees(px, height, chart.lon) * 60, (a, b) => pen.fillRect(a, height - thick, b - a, thick));
  strip(height, (py) => degrees(0, py, chart.lat) * 60, (a, b) => pen.fillRect(0, a, thick, b - a));
  strip(height, (py) => degrees(width, py, chart.lat) * 60, (a, b) => pen.fillRect(width - thick, a, thick, b - a));
  pen.fillStyle = colours.paper;
  for (const x of [0, width - thick]) for (const y of [0, height - thick]) pen.fillRect(x, y, thick, thick);
  pen.strokeStyle = colours.ink;
  pen.globalAlpha = 0.55;
  pen.lineWidth = 1;
  pen.strokeRect(thick + 0.5, thick + 0.5, width - 2 * thick - 1, height - 2 * thick - 1);
  pen.globalAlpha = 1;
}

// ---- the page

function start() {
  const chart = JSON.parse(document.getElementById('chart').textContent);
  document.getElementById('chart').remove();
  const shapes = Object.fromEntries(Object.entries(chart.shapes).map(([name, text]) => [name, readRings(text)]));
  delete chart.shapes;
  const ways = chart.ways.map(readWay);
  const routes = chart.ferries.map(readFerry);
  delete chart.ferries;
  const rescues = chart.rescues && { ...chart.rescues, lines: chart.rescues.lines.map((line) => readFerry({ ...line, look: 'lifeboat', knots: LIFEBOAT.knots })) };
  delete chart.rescues;
  const [canvas, svg, holder, about] = ['sea', 'names', 'boats', 'about'].map((id) => document.getElementById(id));
  const still = matchMedia('(prefers-reduced-motion: reduce)');
  const spot = { x: 0, y: 0, dx: 0, dy: 0 };
  let [view, boats, timer, isAnchored] = [null, [], null, false];
  const ferries = routes.map(launchFerry);
  const duty = newDuty(Math.random);
  let [rescue, isWaiting, flown] = [null, false, 0];

  function show(boat) {
    placeOn(boat.way, boat.at, spot);
    boat.x = (spot.x - view.left) * view.scale;
    boat.y = (view.top - spot.y) * view.scale;
    const heading = Math.atan2(-spot.dy, spot.dx);
    boat.ahead = [Math.cos(heading), Math.sin(heading)];
    boat.element.style.transform = `translate(${boat.x.toFixed(2)}px,${boat.y.toFixed(2)}px) rotate(${heading.toFixed(4)}rad) scale(${SIZE[boat.way.kind]})`;
    const { red, green } = lights(heading);
    const line = lineShare(boat.way, boat.at, chart.pixel, view.scale).toFixed(2);
    const look = `${red.toFixed(1)} ${green.toFixed(1)} ${line}`;
    if (look === boat.look) return;
    boat.look = look;
    boat.element.style.setProperty('--red', red.toFixed(1));
    boat.element.style.setProperty('--green', green.toFixed(1));
    boat.element.style.setProperty('--line', line);
  }

  function build(kind, parts) {
    const element = document.createElement('i');
    element.className = kind;
    for (const name of parts) element.append(Object.assign(document.createElement('i'), { className: name }));
    holder.append(element);
    return element;
  }

  function launchFerry(route) {
    const element = build(`ferry ${route.look}`, ['course', 'hull', 'cabins', 'red', 'green', 'aft mast', 'fore mast']);
    const ferry = { ...newFerry(route), element };
    // Where nothing may move, the first ship is better seen at sea.
    if (still.matches && route.look === 'ship' && !ferry.isAway) Object.assign(ferry, { at: (route.count - 1) * 0.5, wait: 0 });
    return ferry;
  }

  function showFerry(ferry) {
    const { route, element, way } = ferry;
    placeOn(route, ferry.at, spot);
    ferry.x = (spot.x - view.left) * view.scale;
    ferry.y = (view.top - spot.y) * view.scale;
    let heading = Math.atan2(-spot.dy, spot.dx) + (way < 0 ? Math.PI : 0);
    const isAtRest = ferry.wait > 0;
    if (ferry.turned) heading += Math.PI * ferry.turned;
    if (isAtRest && ferry.turns) {
      const share = Math.max(0, Math.min(1, (route.rest - ferry.wait) / ferry.turns));
      heading += Math.PI * (1 - share * share * (3 - 2 * share));
    }
    const size = ferrySize(route, ferry.at);
    let line = isAtRest ? 0 : ferryLine(route, ferry.at, way, chart.pixel, view.scale, size);
    // Nor does it reach over the chain ferry at its side.
    for (const other of ferries) {
      if (other === ferry || other.route.look !== 'chain') continue;
      const [dx, dy] = [other.x - ferry.x, other.y - ferry.y];
      const ahead = dx * Math.cos(heading) + dy * Math.sin(heading);
      if (ahead > 0 && Math.abs(dy * Math.cos(heading) - dx * Math.sin(heading)) < 7) line = Math.min(line, Math.max(0, ((ahead - 8) / size - 14) / FERRIES[route.look][1]));
    }
    element.style.transform = `translate(${ferry.x.toFixed(2)}px,${ferry.y.toFixed(2)}px) rotate(${heading.toFixed(4)}rad) scale(${size.toFixed(3)})`;
    const { red, green } = lights(heading);
    const look = `${red.toFixed(1)} ${green.toFixed(1)} ${line.toFixed(2)} ${ferry.isAway}`;
    if (look === ferry.look) return;
    ferry.look = look;
    element.classList.toggle('away', ferry.isAway);
    element.style.setProperty('--red', red.toFixed(1));
    element.style.setProperty('--green', green.toFixed(1));
    element.style.setProperty('--line', line.toFixed(2));
  }

  /// Calls a lifeboat, or both. Asked for by key it comes at once, in place of
  /// one that is only on its way home.
  function call(withHelicopter, isAsked = false) {
    if (!rescues || still.matches) return;
    if (rescue) {
      if (!isAsked || rescue.helicopter?.stage === 'in' || rescue.helicopter?.stage === 'hover') return;
      if (withHelicopter && !rescue.helicopter && rescue.stage !== 'home') {
        sendHelicopter();
        return;
      }
      endRescue();
    }
    const route = chooseRescue(rescues, view, [...boats, ...ferries.filter((ferry) => !ferry.isAway)], withHelicopter, Math.random);
    if (!route) return;
    rescue = newRescue(route);
    rescue.lies = Math.random() * 2 * Math.PI;
    rescue.lifeboat.element = build('ferry lifeboat away', ['course', 'hull', 'cabins', 'red', 'green', 'fore mast', 'blue']);
    rescue.lost = build('lost waits', ['white', 'beacon']);
    rescue.lost.style.opacity = 0;
    if (withHelicopter) sendHelicopter();
    showRescue();
  }

  function sendHelicopter() {
    const helicopter = newHelicopter(rescue.route, rescues.base, view);
    rescue.helicopter = helicopter;
    helicopter.light = build('searchlight', ['beam', 'pool']);
    // The light lies on the water, below the boats.
    holder.prepend(helicopter.light);
    helicopter.element = build('helicopter', ['tail', 'fin', 'cabin', 'red', 'green', 'strobe', 'rotor']);
    showHelicopter();
    update();
  }

  function endRescue() {
    const elements = [rescue.lifeboat.element, rescue.lost, rescue.helicopter?.element, rescue.helicopter?.light].filter(Boolean);
    for (const element of elements) element.style.opacity = 0;
    setTimeout(() => elements.forEach((element) => element.remove()), 2600);
    rescue = null;
  }

  function showRescue() {
    const { route, lifeboat, lost, stage, time, lies } = rescue;
    const isTowed = stage === 'home' || stage === 'over';
    const at = isTowed ? Math.min(route.count - 1, lifeboat.at + TOW / (route.step * view.scale)) : route.count - 1;
    placeOn(route, at, spot);
    const [x, y] = [(spot.x - view.left) * view.scale, (view.top - spot.y) * view.scale];
    // It lies as it drifted, until the lifeboat takes it in tow.
    const homeward = Math.atan2(spot.dy, -spot.dx);
    const share = isTowed ? 1 : stage === 'helps' ? Math.max(0, Math.min(1, (time - 9) / 10)) : 0;
    const turn = ((homeward - lies + 5 * Math.PI) % (2 * Math.PI)) - Math.PI;
    lost.style.transform = `translate(${x.toFixed(2)}px,${y.toFixed(2)}px) rotate(${(lies + turn * share * share * (3 - 2 * share)).toFixed(4)}rad) scale(0.95)`;
    lost.style.opacity = stage === 'over' ? 0 : 1;
    lost.classList.toggle('waits', stage === 'called' || stage === 'out');
    // Beside the boat the lifeboat turns round, bow to the way home.
    const round = stage === 'helps' ? Math.max(0, Math.min(1, (time - 5) / 12)) : 0;
    lifeboat.turned = round * round * (3 - 2 * round);
    lifeboat.isAway = stage === 'over' || (stage === 'called' && time < 1);
    lifeboat.element.classList.toggle('hurries', stage === 'called' || stage === 'out' || stage === 'helps');
    const wait = lifeboat.wait;
    if (stage === 'helps') lifeboat.wait = 1;
    showFerry(lifeboat);
    lifeboat.wait = wait;
  }

  function showHelicopter() {
    const { helicopter, route } = rescue;
    const [x, y] = [(helicopter.x - view.left) * view.scale, (view.top - helicopter.y) * view.scale];
    helicopter.element.style.transform = `translate(${x.toFixed(2)}px,${y.toFixed(2)}px) rotate(${helicopter.heading.toFixed(4)}rad)`;
    helicopter.element.classList.toggle('hovers', helicopter.stage === 'hover');
    helicopter.light.classList.toggle('lit', helicopter.stage === 'hover');
    if (helicopter.stage !== 'hover') return;
    placeOn(route, route.count - 1, spot);
    const [px, py] = [(spot.x - view.left) * view.scale, (view.top - spot.y) * view.scale];
    helicopter.light.style.transform = `translate(${px.toFixed(2)}px,${py.toFixed(2)}px)`;
    helicopter.light.firstChild.style.transform = `translate(${(x - px).toFixed(2)}px,${(y - py).toFixed(2)}px) rotate(${Math.atan2(py - y, px - x).toFixed(4)}rad) scale(${(Math.hypot(px - x, py - y) / 100).toFixed(3)})`;
  }

  /// The helicopter is too quick for ten frames in a second, so it has its own.
  function fly(now) {
    isWaiting = false;
    const helicopter = rescue?.helicopter;
    if (!helicopter || timer === null) return;
    const seconds = Math.min(0.1, (now - flown) / 1000);
    if (seconds > 0.024) {
      flown = now;
      flyHelicopter(helicopter, seconds, view.scale, rescue.stage === 'home');
      if (helicopter.stage === 'gone') {
        helicopter.element.remove();
        helicopter.light.remove();
        rescue.helicopter = null;
        return;
      }
      showHelicopter();
    }
    isWaiting = true;
    requestAnimationFrame(fly);
  }

  function sail(boat, i, seconds) {
    // The later boat gives way, so that no two lie on each other for long.
    let wish = 1;
    for (let k = 0; k < i; k++) {
      const [dx, dy] = [boats[k].x - boat.x, boats[k].y - boat.y];
      const isAhead = dx * boat.ahead[0] + dy * boat.ahead[1] > 0;
      if (isAhead && Math.hypot(dx, dy) < 44) wish = 0.25;
    }
    // All small boats give way to a ferry, and to a lifeboat.
    for (const ferry of rescue ? [...ferries, rescue.lifeboat] : ferries) {
      const [dx, dy] = [ferry.x - boat.x, ferry.y - boat.y];
      if (ferry.wait <= 0 && Math.hypot(dx, dy) < 70 && dx * boat.ahead[0] + dy * boat.ahead[1] > 0) wish = 0.15;
    }
    boat.pace += (wish - boat.pace) * Math.min(1, seconds * 0.4);
    placeOn(boat.way, boat.at, spot);
    const point = Math.hypot(spot.dx, spot.dy) * view.scale;
    boat.at = (boat.at + (boat.speed * boat.pace * seconds) / point) % boat.way.count;
  }

  function launch() {
    const count = Math.max(4, Math.min(14, Math.round(Math.sqrt(view.width * view.height) / 125)));
    const chosen = chooseWays(ways, view, count);
    const random = randomFrom(11);
    const kept = new Map(boats.map((boat) => [boat.name, boat]));
    boats = chosen.map((way) => {
      const name = ways.indexOf(way);
      const at = random();
      const boat = kept.get(name) ?? { name, way, at: at * way.count, pace: 1, element: null };
      kept.delete(name);
      const [slow, fast] = SPEED[way.kind];
      boat.speed ??= slow + random() * (fast - slow);
      if (!boat.element) {
        boat.element = document.createElement('i');
        boat.element.className = ['', 'harboured'][way.kind];
        for (const name of ['course', 'red', 'green', 'white']) boat.element.append(Object.assign(document.createElement('i'), { className: name }));
        holder.append(boat.element);
      }
      return boat;
    });
    for (const boat of kept.values()) boat.element.remove();
    boats.forEach(show);
    ferries.forEach(showFerry);
    if (rescue) showRescue();
    if (rescue?.helicopter) showHelicopter();
  }

  function draw() {
    const isDay = /\bday\b/.test(location.hash);
    document.documentElement.classList.toggle('day', isDay);
    view = viewFor(chart, innerWidth, innerHeight);
    drawChart(canvas, svg, chart, shapes, routes, view, isDay ? DAY : NIGHT);
    launch();
  }

  function update() {
    document.getElementById('anchor').textContent = isAnchored ? 'set sail' : 'drop anchor';
    const moves = !isAnchored && !still.matches && !document.hidden;
    document.body.classList.toggle('rests', !moves);
    if (still.matches && rescue) endRescue();
    if (moves && rescue?.helicopter && !isWaiting) {
      isWaiting = true;
      flown = performance.now();
      requestAnimationFrame(fly);
    }
    if (moves === (timer !== null)) return;
    clearInterval(timer);
    timer = moves ? setInterval(step, 1000 / FRAMES) : null;
  }

  function step() {
    for (let i = 0; i < boats.length; i++) {
      sail(boats[i], i, 1 / FRAMES);
      show(boats[i]);
    }
    for (const ferry of ferries) {
      const isSeen = ferry.x > -70 && ferry.y > -70 && ferry.x < view.width + 70 && ferry.y < view.height + 70;
      sailFerry(ferry, rescue ? [...ferries, rescue.lifeboat] : ferries, 1 / FRAMES, view.scale, isSeen);
      showFerry(ferry);
    }
    if (rescue) {
      advanceRescue(rescue, ferries, 1 / FRAMES, view.scale);
      showRescue();
      if (rescue.stage === 'over' && !rescue.helicopter) endRescue();
    }
    const called = onDuty(duty, 1 / FRAMES, Math.random);
    if (called) call(called === 'helicopter');
  }

  let [resized, rested] = [0, 0];
  addEventListener('resize', () => {
    clearTimeout(resized);
    resized = setTimeout(draw, 120);
  });
  const readNames = () => document.body.classList.toggle('named', /\bnames\b/.test(location.hash));
  addEventListener('hashchange', () => {
    readNames();
    draw();
  });
  document.addEventListener('visibilitychange', update);
  still.addEventListener('change', update);

  const fill = () => (document.fullscreenElement ? document.exitFullscreen() : document.documentElement.requestFullscreen?.())?.catch(() => {});
  addEventListener('dblclick', fill);
  addEventListener('keydown', (event) => {
    if (event.ctrlKey || event.metaKey || event.altKey || event.repeat) return;
    if (event.key === 'f' || event.key === 'F') fill();
    else if (event.key === 'n' || event.key === 'N') document.body.classList.toggle('named');
    else if (event.key === 'h' || event.key === 'H') {
      isAnchored = false;
      update();
      call(true, true);
    } else if (event.key === 'i' || event.key === 'I') about.hidden = !about.hidden;
    else if (event.key === ' ') {
      event.preventDefault();
      isAnchored = !isAnchored;
      update();
    }
  });
  const quieten = () => document.body.classList.add('quiet');
  addEventListener('pointermove', () => {
    document.body.classList.remove('quiet');
    clearTimeout(rested);
    rested = setTimeout(quieten, 2000);
  });
  rested = setTimeout(quieten, 2000);

  readNames();
  draw();
  update();
}

if (typeof document !== 'undefined') start();
