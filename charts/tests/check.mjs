// Sails every way of a page with the page's own code and compares the angle of
// the line ahead of a boat with its movement. Writes the points for check.py.
import { readFileSync, writeFileSync } from 'node:fs';
const [page, out] = process.argv.slice(2);
const html = readFileSync(page, 'utf8');
const chart = JSON.parse(html.match(/<script type="application\/json" id="chart">(.*?)<\/script>/s)[1]);
const code = html.match(/<script>\n(.*)<\/script>/s)[1];
const { readWay, placeOn, lineShare, SIZE, LINE, SPEED } = new Function(`${code}; return { readWay, placeOn, lineShare, SIZE, LINE, SPEED };`)();
const tips = [];
const points = [];
let worst = 0;
let unexplained = 0;
let count = 0;
for (const packed of chart.ways) {
  const way = readWay(packed);
  // A tenth of a second at a pixel size of 1440 across, as a boat really moves.
  const step = SPEED[way.kind][1] * 0.1 * chart.pixel;
  for (let at = 0; at < way.count; ) {
    const here = { ...placeOn(way, at, {}) };
    const next = at + step / Math.hypot(here.dx, here.dy);
    const there = placeOn(way, next % way.count, {});
    const moved = Math.atan2(there.y - here.y, there.x - here.x);
    const off = Math.abs(((moved - Math.atan2(here.dy, here.dx) + 3 * Math.PI) % (2 * Math.PI)) - Math.PI);
    const turned = Math.abs(((Math.atan2(there.dy, there.dx) - Math.atan2(here.dy, here.dx) + 3 * Math.PI) % (2 * Math.PI)) - Math.PI);
    worst = Math.max(worst, off);
    unexplained = Math.max(unexplained, off - turned / 2);
    points.push(here.x + chart.box[0], here.y + chart.box[1]);
    count++;
    // The tip of the line, on small screens, the usual one and large ones.
    const angle = Math.atan2(here.dy, here.dx);
    for (const zoom of [0.4, 0.7, 1, 1.8, 3]) {
      const scale = zoom / chart.pixel;
      const reach = ((3 + LINE[way.kind] * lineShare(way, at, chart.pixel, scale)) * SIZE[way.kind]) / scale;
      tips.push(here.x + chart.box[0], here.y + chart.box[1], here.x + chart.box[0] + Math.cos(angle) * reach, here.y + chart.box[1] + Math.sin(angle) * reach);
    }
    at = next;
  }
}
// The ferries: every step of each line, the lines ahead both ways, and some
// hours of sailing with their rules.
const { readFerry, ferryLine, ferrySize, newFerry, sailFerry, viewFor, FERRIES, KNOT } = new Function(`${code}; return { readFerry, ferryLine, ferrySize, newFerry, sailFerry, viewFor, FERRIES, KNOT };`)();
const routes = chart.ferries.map(readFerry);
const lifeboats = (chart.rescues?.lines ?? []).map((line) => readFerry({ ...line, look: 'lifeboat', knots: 25 }));
const ferryPoints = [];
const ferryTips = [];
let [ferryWorst, lifeboatWorst] = [0, 0];
for (const [number, route] of [...routes, ...lifeboats].entries()) {
  const step = (route.knots * KNOT * (route.look === 'lifeboat' ? 0.02 : 0.1) * chart.pixel) / route.step;
  for (let at = 0; at < route.count - 1; at += step) {
    const here = { ...placeOn(route, at, {}) };
    const there = placeOn(route, Math.min(at + step, route.count - 1), {});
    const line = Math.atan2(here.dy, here.dx);
    const turned = Math.abs(((Math.atan2(there.dy, there.dx) - line + 3 * Math.PI) % (2 * Math.PI)) - Math.PI);
    const off = Math.abs(((Math.atan2(there.y - here.y, there.x - here.x) - line + 3 * Math.PI) % (2 * Math.PI)) - Math.PI);
    // The very last point is where it stops.
    if (at > 1 && at < route.count - 3) {
      if (route.look === 'lifeboat') lifeboatWorst = Math.max(lifeboatWorst, off - turned / 2);
      else ferryWorst = Math.max(ferryWorst, off - turned / 2);
    }
    ferryPoints.push(number, here.x + chart.box[0], here.y + chart.box[1]);
    for (const zoom of [0.4, 0.7, 1, 1.8, 3]) {
      const scale = zoom / chart.pixel;
      const size = ferrySize(route, at);
      for (const way of [1, -1]) {
        const share = ferryLine(route, at, way, chart.pixel, scale, size);
        const reach = share === 0 ? 0 : ((14 + FERRIES[route.look][1] * share) * size) / scale;
        ferryTips.push(here.x + chart.box[0], here.y + chart.box[1], here.x + chart.box[0] + Math.cos(line) * way * reach, here.y + chart.box[1] + Math.sin(line) * way * reach);
      }
    }
  }
}
writeFileSync(out.replace('points', 'ferry-points'), new Uint8Array(new Float64Array(ferryPoints).buffer));
writeFileSync(out.replace('points', 'ferry-tips'), new Uint8Array(new Float64Array(ferryTips).buffer));
// Calls by chance, for a thousand hours, and rescues from the first to the last second.
if (lifeboats.length) {
  const { newDuty, onDuty, newRescue, advanceRescue, newHelicopter, flyHelicopter } = new Function(`${code}; return { newDuty, onDuty, newRescue, advanceRescue, newHelicopter, flyHelicopter };`)();
  const gaps = { all: [], helicopter: [] };
  let [first, last, lastHelicopter] = [Infinity, null, null];
  for (let page = 0; page < 40; page++) {
    const duty = newDuty(Math.random);
    [last, lastHelicopter] = [null, null];
    for (let second = 0; second < 25 * 3600; second++) {
      const called = onDuty(duty, 1, Math.random);
      if (!called) continue;
      first = Math.min(first, second);
      if (last !== null) gaps.all.push((second - last) / 60);
      last = second;
      if (called !== 'helicopter') continue;
      if (lastHelicopter !== null) gaps.helicopter.push((second - lastHelicopter) / 60);
      lastHelicopter = second;
    }
  }
  const range = (list) => `${Math.min(...list).toFixed(1)} to ${Math.max(...list).toFixed(1)}, ${(list.reduce((a, b) => a + b) / list.length).toFixed(1)} on average`;
  console.log(`1000 hours: first call after ${(first / 60).toFixed(1)} minutes at the soonest; minutes from call to call ${range(gaps.all)}; from helicopter to helicopter ${range(gaps.helicopter)}`);
  const times = [];
  for (const [width, height] of [[1440, 900], [2560, 1440]]) {
    const view = viewFor(chart, width, height);
    for (const route of lifeboats) {
      const rescue = newRescue(route);
      rescue.helicopter = newHelicopter(route, chart.rescues.base, view);
      let time = 0;
      while (time < 1200 && (rescue.stage !== 'over' || rescue.helicopter.stage !== 'gone')) {
        advanceRescue(rescue, [], 0.1, view.scale);
        if (rescue.helicopter.stage !== 'gone') flyHelicopter(rescue.helicopter, 0.1, view.scale, rescue.stage === 'home' || rescue.stage === 'over');
        time += 0.1;
      }
      times.push(time / 60);
    }
  }
  console.log(`${times.length} rescues with a helicopter end well, in minutes: ${range(times)}`);
  if (Math.max(...times) >= 20 || first < 180) process.exitCode = 1;
}
if (lifeboats.length) {
  // They turn sharply between the quays, in steps of a few metres.
  console.log(`${lifeboats.length} lifeboat lines: line and movement differ by at most ${((lifeboatWorst * 180) / Math.PI).toFixed(3)}° beyond the half turn within a step`);
  if (lifeboatWorst > (2 * Math.PI) / 180) process.exitCode = 1;
}
if (routes.length) {
  console.log(`${routes.length} ferries: line and movement differ by at most ${((ferryWorst * 180) / Math.PI).toFixed(3)}° beyond the half turn within a step`);
  let isWrong = ferryWorst > (0.5 * Math.PI) / 180;
  for (const [width, height] of [[1440, 900], [1920, 1080], [2560, 1440]]) {
    const view = viewFor(chart, width, height);
    const ferries = routes.map(newFerry);
    const chain = ferries.find((ferry) => ferry.route.look === 'chain');
    const [trips, first] = [routes.map(() => 0), routes.map(() => null)];
    let [nearest, most] = [Infinity, 0];
    for (let tick = 0; tick < 8 * 3600 * 10; tick++) {
      for (const [i, ferry] of ferries.entries()) {
        const spot = placeOn(ferry.route, ferry.at, {});
        ferry.x = (spot.x - view.left) * view.scale;
        ferry.y = (view.top - spot.y) * view.scale;
        const isSeen = ferry.x > -70 && ferry.y > -70 && ferry.x < width + 70 && ferry.y < height + 70;
        const rested = ferry.wait > 0;
        sailFerry(ferry, ferries, 0.1, view.scale, isSeen);
        if (rested && ferry.wait <= 0) {
          trips[i]++;
          first[i] ??= tick / 10;
        }
      }
      const ships = ferries.filter((ferry) => ferry.route.look === 'ship' && ferry.wait <= 0);
      most = Math.max(most, ships.length);
      if (chain?.wait <= 0) for (const ship of ferries) if (ship !== chain && ship.wait <= 0) nearest = Math.min(nearest, Math.hypot(ship.x - chain.x, ship.y - chain.y));
    }
    console.log(`${width}x${height}, 8 hours: ${routes.map((route, i) => `${route.name} ${trips[i]} times, first after ${first[i]?.toFixed(0)} s`).join('; ')}; at most ${most} ships at once; nothing closer to the moving chain ferry than ${nearest.toFixed(1)} px`);
    isWrong ||= most > 2 || nearest < 9 || trips.some((count) => count < 3);
  }
  if (isWrong) process.exitCode = 1;
}
writeFileSync(out, new Uint8Array(new Float64Array(points).buffer));
writeFileSync(out.replace('points', 'tips'), new Uint8Array(new Float64Array(tips).buffer));
writeFileSync(out.replace('points.bin', 'names.json'), JSON.stringify(chart.names));
console.log(`${chart.ways.length} ways (${chart.ways.filter((w) => w[0] === 1).length} in harbours), ${count} steps; line and movement differ by at most ${((worst * 180) / Math.PI).toFixed(3)}°`);
// A boat also turns within a step, so its line before the step differs from the
// movement by half of that turn. Beyond this there must be nothing.
console.log(`beyond the half turn within a step: ${((unexplained * 180) / Math.PI).toFixed(3)}°`);
if (unexplained > (0.2 * Math.PI) / 180) process.exit(1);
