// Where each name lies at many sizes of window, as corners on the National
// Grid for names.py, and which of the names given last are missing.
import { readFileSync, writeFileSync } from 'node:fs';
import { open } from '../shoot.mjs';
const [page, out, ...must] = process.argv.slice(2);
const html = readFileSync(page, 'utf8');
const chart = JSON.parse(html.match(/<script type="application\/json" id="chart">(.*?)<\/script>/s)[1]);
const { viewFor } = new Function(`${html.match(/<script>\n(.*)<\/script>/s)[1]}; return { viewFor };`)();
const sizes = [[1440, 900], [1920, 1080], [2560, 1440], [3840, 2160], [3840, 1080], [3440, 1440], [1280, 720], [1366, 768], [1680, 1050], [1024, 768], [820, 1180], [430, 932], [390, 844], [844, 390]];
const b = await open(1440, 900, 1);
await b.go(page, '#names');
const all = [];
for (const [width, height] of sizes) {
  await b.send('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: false });
  await b.wait(1.6);
  const found = await b.run(`[...document.querySelectorAll('.places text')].map((t) => {
    const [m, w, h] = [t.getCTM(), t.getComputedTextLength() / 2, t.getAttribute('font-size') * 0.36];
    return { text: t.textContent, look: t.getAttribute('class'), corners: [[-w, -h], [w, -h], [w, h], [-w, h]].map(([x, y]) => [m.a * x + m.c * y + m.e, m.b * x + m.d * y + m.f]) };
  })`);
  const view = viewFor(chart, width, height);
  for (const name of found) all.push({ size: `${width}x${height}`, ...name, corners: name.corners.map(([x, y]) => [x / view.scale + view.left + chart.box[0], view.top - y / view.scale + chart.box[1]]) });
  const text = found.map((name) => name.text).join(' ');
  console.log(`${width}x${height}: ${found.length} lines of names; missing: ${must.filter((name) => !text.includes(name)).join(', ') || 'none'}`);
  await b.picture(`shots/names-${width}x${height}.png`);
}
writeFileSync(out, JSON.stringify(all));
await b.close();
