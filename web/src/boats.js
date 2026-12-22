// At night there are small boats round the island, seen by their lights. They
// sail very slowly, keep to open water, and are there for whoever looks.

const CELL = 9;
/// How far a boat stays from the coast, the words and the edge, in pixels.
const ROOM = 16;
/// Pixels in a second: some six minutes from one side of the chart to the other.
const SLOWEST = 3;
const FASTEST = 5;
/// Radians in a second, so that a boat needs half a minute to turn round.
const SHARPEST = 0.11;
const FRAMES = 10;

/// Where boats may be. `isOpen` says it for a point; the answer here is how far
/// it is from there to the next place where they may not be.
export function makeWater(width, height, isOpen) {
  const columns = Math.ceil(width / CELL) + 1;
  const rows = Math.ceil(height / CELL) + 1;
  const room = new Float32Array(columns * rows);
  const at = (column, row) => (column < 0 || row < 0 || column >= columns || row >= rows ? 0 : room[row * columns + column]);
  for (let i = 0; i < room.length; i++) room[i] = isOpen((i % columns) * CELL, Math.floor(i / columns) * CELL) ? Infinity : 0;
  // Twice through the grid, down and up, gives the distances.
  for (const way of [1, -1]) {
    for (let step = 0; step < room.length; step++) {
      const i = way === 1 ? step : room.length - 1 - step;
      const [column, row] = [i % columns, Math.floor(i / columns)];
      const straight = Math.min(at(column - way, row), at(column, row - way)) + CELL;
      const across = Math.min(at(column - way, row - way), at(column + way, row - way)) + CELL * Math.SQRT2;
      room[i] = Math.min(room[i], straight, across);
    }
  }
  const roomAt = (x, y) => (x < 0 || y < 0 ? 0 : at(Math.round(x / CELL), Math.round(y / CELL)));
  return { roomAt, columns, rows };
}

/// Places for new boats, far from each other and from those there are.
export function harbours(water, count, taken = [], random = Math.random) {
  const free = [];
  for (let row = 0; row < water.rows; row++) {
    for (let column = 0; column < water.columns; column++) {
      const [x, y] = [column * CELL, row * CELL];
      if (water.roomAt(x, y) > ROOM * 1.5) free.push({ x, y });
    }
  }
  const boats = [...taken];
  while (boats.length < count && free.length > 0) {
    const tries = Array.from({ length: 40 }, () => free[Math.floor(random() * free.length)]);
    const apart = ({ x, y }) => Math.min(1e4, ...boats.map((boat) => Math.hypot(boat.x - x, boat.y - y)));
    const best = tries.reduce((a, b) => (apart(b) > apart(a) ? b : a));
    if (apart(best) < 50) break;
    boats.push({ ...best, heading: random() * 2 * Math.PI, turn: 0, wish: 0, plan: 0, speed: SLOWEST + random() * (FASTEST - SLOWEST) });
  }
  return boats;
}

/// Moves one boat by `seconds`. It never goes where there is no room.
export function sail(boat, water, seconds, random = Math.random) {
  boat.plan -= seconds;
  if (boat.plan <= 0) {
    boat.plan = 1.5;
    boat.wish = chooseTurn(boat, water, random);
  }
  boat.turn += Math.max(-0.05 * seconds, Math.min(0.05 * seconds, boat.wish - boat.turn));
  boat.heading += boat.turn * seconds;
  const x = boat.x + Math.cos(boat.heading) * boat.speed * seconds;
  const y = boat.y + Math.sin(boat.heading) * boat.speed * seconds;
  const now = water.roomAt(boat.x, boat.y);
  const next = water.roomAt(x, y);
  // In a narrow place it may still turn, and go where there is more room.
  if (next < ROOM && next < now) return;
  if (next === 0) return;
  boat.x = x;
  boat.y = y;
}

/// Looks along some curves and takes the one with the most room. If there is
/// room all round, it goes on as it is, with a little of its own mind.
function chooseTurn(boat, water, random) {
  let best = { score: -Infinity, turn: 0 };
  for (const turn of [-1, -0.5, -0.2, 0, 0.2, 0.5, 1].map((share) => share * SHARPEST)) {
    let [x, y, heading, score] = [boat.x, boat.y, boat.heading, 0];
    for (let step = 1; step <= 16; step++) {
      heading += turn * 2;
      x += Math.cos(heading) * boat.speed * 2;
      y += Math.sin(heading) * boat.speed * 2;
      const room = water.roomAt(x, y);
      if (room < ROOM) score -= (20 - step) * 4;
      score += Math.min(room, 60) / 60;
    }
    score -= (Math.abs(turn - boat.turn) / SHARPEST) * 1.5;
    score += random() * 1.5;
    if (score > best.score) best = { score, turn };
  }
  return best.turn;
}

/// How far the line ahead of a boat reaches, in pixels. As in style.css.
export const LINE = 26;

/// What one sees of a boat's lights from the lower edge of the chart: white,
/// and the red on its left or the green on its right while that side, or the
/// bow, is turned this way. From behind there is only the white one.
export function lights(heading) {
  const [ahead, down] = [Math.cos(heading), Math.sin(heading)];
  const fade = (value) => Math.max(0, Math.min(1, value));
  const seen = fade((down + 0.5) * 4);
  return { green: seen * fade(ahead * 4 + 0.5), red: seen * fade(-ahead * 4 + 0.5) };
}

/// The boats on the page. `holder` gets them; `button` drops their anchors.
export class Fleet {
  constructor(holder, button) {
    this.holder = holder;
    this.button = button;
    this.boats = [];
    this.isAnchored = false;
    this.isResting = false;
    this.isInView = true;
    this.night = matchMedia('(prefers-color-scheme: dark)');
    this.still = matchMedia('(prefers-reduced-motion: reduce)');
    for (const query of [this.night, this.still]) query.addEventListener('change', () => this.update());
    document.addEventListener('visibilitychange', () => this.update());
    new IntersectionObserver(([entry]) => {
      this.isInView = entry.isIntersecting;
      this.update();
    }).observe(holder);
    button.addEventListener('click', () => {
      this.isAnchored = !this.isAnchored;
      this.update();
    });
    this.update();
  }

  /// New water, after the chart was drawn. Boats that still have room stay.
  launch(width, height, isOpen, count = width < 700 ? 3 : width < 1100 ? 4 : 6) {
    this.water = makeWater(width, height, isOpen);
    const kept = this.boats.filter((boat) => this.water.roomAt(boat.x, boat.y) >= ROOM);
    for (const boat of this.boats) if (!kept.includes(boat)) boat.element.remove();
    this.boats = harbours(this.water, count, kept.slice(0, count));
    for (const boat of kept.slice(count)) boat.element.remove();
    for (const boat of this.boats) {
      if (!boat.element) {
        boat.element = document.createElement('i');
        boat.element.append(...['course', 'red', 'green', 'white'].map((name) => Object.assign(document.createElement('i'), { className: name })));
        this.holder.append(boat.element);
      }
      this.show(boat);
    }
    this.update();
  }

  rest(isResting) {
    this.isResting = isResting;
    this.update();
  }

  update() {
    const canMove = this.night.matches && !this.still.matches;
    this.button.hidden = !canMove;
    this.button.textContent = this.isAnchored ? 'Set sail' : 'Drop anchor';
    this.button.setAttribute('aria-label', this.isAnchored ? 'Set sail: start the animation again' : 'Drop anchor: pause the animation');
    const moves = canMove && !this.isAnchored && !this.isResting && this.isInView && !document.hidden;
    if (moves === Boolean(this.timer)) return;
    clearInterval(this.timer);
    this.timer = moves ? setInterval(() => this.step(), 1000 / FRAMES) : null;
  }

  step() {
    for (const boat of this.boats) {
      sail(boat, this.water, 1 / FRAMES);
      this.show(boat);
    }
  }

  show(boat) {
    const { element, x, y, heading } = boat;
    // The boat always moves along its heading, so the line shows its way. The
    // angle isn't brought back to 0 after a full turn, which would be a jump.
    element.style.transform = `translate(${x.toFixed(2)}px, ${y.toFixed(2)}px) rotate(${heading.toFixed(4)}rad)`;
    const { red, green } = lights(heading);
    const look = `${red.toFixed(1)} ${green.toFixed(1)}`;
    if (look === boat.look) return;
    boat.look = look;
    element.style.setProperty('--red', red.toFixed(1));
    element.style.setProperty('--green', green.toFixed(1));
  }
}
