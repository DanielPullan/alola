// Takes the picture of the live server for the README: node docs/pictures/live.mjs target/release/alola
//
// A site made for Pico, with a Pico theme, is served by the real program. The site is invented. The theme comes from its place on
// GitHub, and its fonts from where it asks for them, so this needs the internet. Node 22 or later and Chrome (set CHROME if it
// isn't found), on a Mac or Linux.
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { browserIn, kB, run } from './tools.mjs';

const [alola] = process.argv.slice(2);
if (!alola) throw new Error('Usage: node docs/pictures/live.mjs target/release/alola');
const home = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'alola-live-'))), site = path.join(home, 'wether-hut');
const wait = ms => new Promise(ok => setTimeout(ok, ms));
const write = (file, text) => { fs.mkdirSync(path.dirname(path.join(site, file)), { recursive: true }); fs.writeFileSync(path.join(site, file), text); };

const HILLS = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1600 900" preserveAspectRatio="xMidYMid slice">
<defs><linearGradient id="s" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#27345c"/><stop offset=".45" stop-color="#9a5a7c"/><stop offset=".72" stop-color="#f0a070"/></linearGradient></defs>
<path fill="url(#s)" d="M0 0h1600v900H0z"/><circle cx="1290" cy="430" r="62" fill="#ffe3b0"/>
<path fill="#a5627c" d="M0 560l210-150 130 90 190-190 170 170 150-90 220 180 180-120 190 140 160-90v400H0z"/>
<path fill="#6c4a70" d="M0 650l180-90 220 110 240-190 210 170 190-80 230 130 330-110v310H0z"/>
<path fill="#3c365c" d="M0 740l300-110 260 90 330-120 300 110 410-90v280H0z"/>
<path fill="#1d2140" d="M0 830q400-150 800-60t800-70v200H0z"/>
<g transform="translate(860 28)"><path fill="#10132a" d="M310 752l62-46 62 46v44H310zM404 704h13v30h-13z"/><path fill="#ffcf70" d="M348 758h18v18h-18zM378 758h18v18h-18z"/></g></svg>`;
const post = (title, date, about, text) => `---\nTitle: ${title}\nDescription: ${about}\nAuthor: the warden\nDate: ${date}\nTemplate: post\n---\n\n${text}\n`;

let server, browser;
try {
  write('config/config.yml', 'site_title: Wether Hut\ntheme: default\ndate_format: "%-d %B %Y"\npagination_limit: 5\nalola_plugins: [Pagination]\n');
  write('assets/hills.svg', HILLS);
  write('content/index.md', '---\nTitle: Wether Hut\nTagline: Twelve beds, one stove, no signal\nDescription: The diary of a mountain hut\nimg: /assets/hills.svg\n---\n');
  write('content/404.md', '---\nTitle: Not here\n---\n\nTry further down the hill.\n');
  write('content/about.md', '---\nTitle: About\nTemplate: post\n---\n\nA hut. It has a roof.\n');
  write('content/the-stove.md', post('The stove has opinions', '2026-11-28', 'It burns for walkers who are polite to it', 'It does.'));
  write('content/first-snow.md', post('First snow, and eleven pairs of wet socks', '2026-12-06', 'The line above the stove holds nine', 'Two went on the lamp.'));
  /* `alola theme` wants a site that works already */
  for (const name of ['index', 'post']) write(`themes/default/${name}.twig`, '{{ content }}');
  execFileSync(path.resolve(alola), ['theme', 'clean-blog', '--root', site], { stdio: ['ignore', 'ignore', 'inherit'] });

  server = await run(alola, ['serve', '--root', site, '--listen', '127.0.0.1:0'], {}, /Serving .* on (http:\S+)/);
  const address = server.said.match(/on (http:\S+)/)[1];
  /* An edit while it runs */
  await wait(1500);
  write('content/a-sheep.md', post('A sheep has booked for Saturday', '2026-12-19', 'Somebody has. The name in the book is just “Baa”', 'We kept a bunk by the door.'));
  await server.until(/reload: .*pages: 5\n/);

  browser = await browserIn(home, '--force-device-scale-factor=1.5', '--host-resolver-rules=');
  const p = await browser.page();
  const size = (width, height) => p.call('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 0, mobile: false });
  const shot = async (format, more) => (await p.call('Page.captureScreenshot', { format, ...more })).data;
  await size(1340, 928);
  await p.goto(address);
  await p.until('document.fonts.status === "loaded"');
  await wait(1000);
  const seen = await shot('png');

  /* What it said, with the name of the folder as one would type it, and with the usual port in place of a free one */
  const usual = text => text.replaceAll(site, 'wether-hut').replaceAll(address, 'http://127.0.0.1:8080/');
  const said = usual(server.said).split('\n').filter(line => /^(Serving|reload)/.test(line));
  const page = `<!DOCTYPE html><meta charset="utf-8"><style>
    body{margin:0;height:800px;position:relative;overflow:hidden;background:#d9eaec;font:15px/1.6 Seravek,"Segoe UI",Ubuntu,"Noto Sans",sans-serif}
    div.w{position:absolute;border-radius:10px;overflow:hidden;box-shadow:0 14px 40px #17212b55,0 0 0 1px #17212b33}
    .bar{display:flex;align-items:center;gap:8px;height:40px;padding:0 14px;background:#eef1f2}.bar i{width:12px;height:12px;border-radius:50%;background:#b9c5ca}
    .bar span{margin-left:16px;flex:1;background:#fff;border-radius:6px;padding:2px 14px;color:#17212b}
    .t{background:#17212b;color:#e9eff1;font:15px/1.75 ui-monospace,"SF Mono",Consolas,"DejaVu Sans Mono",monospace}.t .bar{background:#2b3843;height:32px}.t .bar i{background:#61737e}
    pre{margin:0;padding:14px 20px 18px;font:inherit;white-space:pre}.p{color:#8fd0b0}.s{color:#a9bac3}img{display:block;width:1010px}
  </style><div class="w" style="left:166px;top:24px;width:1010px;height:740px"><div class="bar"><i></i><i></i><i></i><span></span></div><img src="data:image/png;base64,${seen}"></div>
  <div class="w t" style="left:24px;top:384px;width:560px"><div class="bar"><i></i><i></i><i></i></div><pre></pre></div>`;
  await size(1200, 800);
  await p.goto('about:blank');
  await p.eval(`document.open(), document.write(${JSON.stringify(page)}), document.close(),
    document.querySelector('span').textContent = '127.0.0.1:8080',
    document.querySelector('pre').innerHTML = '<span class="p">$</span> alola serve --root wether-hut\\n', document.querySelector('pre').append(${JSON.stringify(said.join('\n'))})`);
  await wait(500);
  const file = path.join(import.meta.dirname, 'live-server.webp');
  fs.writeFileSync(file, Buffer.from(await shot('webp', { quality: 84 }), 'base64'));
  console.log(kB(file));
} finally {
  await browser?.close();
  await server?.stop();
  fs.rmSync(home, { recursive: true, force: true });
}
