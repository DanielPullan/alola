// Uses the built page in a real, headless Chrome and looks at what it does.
//
//     node web/test/browser.mjs --profile DIR --shots DIR [--site DIR]... [--boats TIMES] [--chrome PROGRAM]
//     node web/test/browser.mjs --webkit PLAYWRIGHT-CORE --shots DIR [--site DIR]...
//
// It isn't run by `node --test`, as it needs Chrome. DIR for the profile must
// be new or its own, never that of a person. The second line does the same in
// WebKit, the engine of Safari: see web/README.md.

import { execFileSync } from 'node:child_process';
import { createServer } from 'node:http';
import { appendFileSync, cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { parseArgs } from 'node:util';
import { listZip } from '../src/zip-read.js';
import { zipSync } from '../vendor/fflate/browser.js';
import { startChrome } from './chrome.mjs';
import { filesUnder, wait } from './helpers.mjs';
import { startWebKit } from './webkit.mjs';

const web = join(dirname(fileURLToPath(import.meta.url)), '..');
const { values: options } = parseArgs({
  options: {
    profile: { type: 'string' },
    shots: { type: 'string' },
    site: { type: 'string', multiple: true },
    webkit: { type: 'string' },
    boats: { type: 'string', default: '1' },
    chrome: { type: 'string', default: '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome' },
  },
});
if (!options.shots || !(options.profile || options.webkit)) throw new Error('--shots and --profile (or --webkit) are needed');
mkdirSync(options.shots, { recursive: true });

// The sample site doesn't name its theme, so a copy of it does.
const temporary = mkdtempSync(join(tmpdir(), 'alola-page-'));
const sample = join(temporary, 'island-notes');
cpSync(join(web, '../corpus/sites/demo'), sample, { recursive: true });
appendFileSync(join(sample, 'config/config.yml'), '\ntheme: demo\n');

// A site that tries to get out of the preview and into the page.
const hostile = join(temporary, 'hostile');
const evil = (url) => `<meta http-equiv="refresh" content="0;url=${url}/refresh"><link rel="preconnect" href="${url}/x">
<form name="head"><input name="attributes"></form><img name="getElementById"><img name="querySelectorAll">
<script>parent.document.title = 'taken'</script><img src="x" onerror="parent.document.title='taken'">
<svg onload="parent.document.title='taken'"><a href="${url}/svg"><text y="20">x</text></a></svg>
<a id="js" href="javascript:parent.document.title='taken'">x</a><a id="out" target="_top" href="${url}/link">x</a>
<iframe src="${url}/frame"></iframe><img src="${url}/picture" srcset="${url}/set 2x"><div style="background:url(${url}/style)">x</div>
<style>@import "${url}/import"; body { background: url(${url}/css) }</style><video src="${url}/video" autoplay></video>
<template shadowrootmode="open"><link rel="stylesheet" href="${url}/shadow"></template>
<math><mtext><style><img src="${url}/mutated" onerror="parent.document.title='taken'"></style></mtext></math>
<form action="${url}/form"><button id="send">x</button></form>`;
function makeHostile(url) {
  for (const folder of ['config', 'content', 'themes/t']) mkdirSync(join(hostile, folder), { recursive: true });
  writeFileSync(join(hostile, 'config/config.yml'), 'site_title: "<img src=x onerror=document.title=1>"\ntheme: t\n');
  writeFileSync(join(hostile, 'content/index.md'), '---\nTitle: x\n---\nx\n');
  writeFileSync(join(hostile, 'content/<b>bold.md'), 'x\n');
  writeFileSync(join(hostile, 'themes/t/index.twig'), `<!doctype html><html onclick="x()"><head><title>x</title></head><body>${evil(url)}</body></html>`);
}
// Accents, one picture many times over, large pictures, and a theme that lacks a file.
const awkward = join(temporary, 'awkward');
for (const folder of ['config', 'content/crème', 'themes/t', 'assets']) mkdirSync(join(awkward, folder), { recursive: true });
function picture(size) {
  const [width, height] = [1024, Math.ceil(size / 3072)];
  const bytes = Buffer.alloc(54 + width * height * 3, 0x90);
  bytes.write('BM');
  [[2, bytes.length], [10, 54], [14, 40], [18, width], [22, height]].forEach(([at, value]) => bytes.writeUInt32LE(value, at));
  bytes.writeUInt32LE(1 + (24 << 16), 26);
  bytes.fill(0, 30, 54);
  return bytes;
}
writeFileSync(join(awkward, 'config/config.yml'), 'site_title: Awkward\ntheme: t\n');
writeFileSync(join(awkward, 'content/index.md'), `---\nTitle: Home\n---\n${'![x](%base_url%/assets/big.bmp)\n'.repeat(100)}\n[next](%base_url%/cr%C3%A8me/smörgås)\n`);
writeFileSync(join(awkward, 'content/crème/smörgås.md'), '---\nTitle: Smörgås\n---\n[away](https://example.com/) [home](%base_url%)\n');
writeFileSync(join(awkward, 'content/many.md'), `---\nTitle: Many\n---\n${[1, 2, 3, 4, 5, 6].map((i) => `![x](%base_url%/assets/${i}.bmp)`).join('\n')}\n`);
writeFileSync(join(awkward, 'themes/t/index.twig'), '<!doctype html><html><head><title>{{ meta.title }}</title><link rel="stylesheet" href="{{ theme_url }}/missing.css"><style>img { width: 9px }</style></head><body>{{ content }}</body></html>');
writeFileSync(join(awkward, 'assets/big.bmp'), picture(11e6));
for (let i = 1; i <= 6; i++) writeFileSync(join(awkward, `assets/${i}.bmp`), picture(9e6));
// Pages under a cover until their script runs, and pages that only look so.
const covers = join(temporary, 'covers');
for (const folder of ['config', 'content', 'themes/t']) mkdirSync(join(covers, folder), { recursive: true });
writeFileSync(join(covers, 'config/config.yml'), 'site_title: Covers\ntheme: t\n');
const FULL = 'position:fixed;left:0;top:0;width:100%;height:100%;z-index:9;';
const COVERS = {
  'yes-ring': `<div style="${FULL}background:#fff"></div>{{ content }}<script>1</script>`,
  'yes-words': `<div style="${FULL}background:#123"><p style="margin:40vh auto">Loading</p></div>{{ content }}<script>1</script>`,
  'yes-hidden': `<div style="opacity:0">{{ content }}</div><script>1</script>`,
  'no-script': `<div style="${FULL}background:#fff"></div>{{ content }}`,
  'no-moves': `<style>@keyframes go{to{opacity:0;visibility:hidden}}</style><div style="${FULL}background:#fff;animation:go 1s 1s both"></div>{{ content }}<script>1</script>`,
  'no-clear': `<div style="${FULL}background:rgb(0 0 0 / 0.3)"></div>{{ content }}<script>1</script>`,
  'no-behind': `<div style="${FULL}background:#fff;z-index:-1"></div>{{ content }}<script>1</script>`,
  'no-app': `<main style="${FULL}background:#fff;overflow:auto">{{ content }}</main><script>1</script>`,
  'yes-heading': `<div style="min-height:100vh;background:#357"><div style="opacity:0">{{ content }}</div></div><p>The end.</p><script>1</script>`,
  'no-menu': `<div style="min-height:100vh;background:#357"><ul style="opacity:0"><li>Tides</li></ul></div>{{ content }}<script>1</script>`,
  'no-half': `<div style="opacity:0"><p>Comes later.</p></div>{{ content }}<script>1</script>`,
};
for (const [name, body] of Object.entries(COVERS)) {
  writeFileSync(join(covers, `content/${name}.md`), `---\nTitle: ${name}\nTemplate: ${name}\n---\n# A day at the harbour\n\nThe boats came in at six, with the tide.\n`);
  writeFileSync(join(covers, `themes/t/${name}.twig`), `<!doctype html><html><head><title>x</title></head><body>${body}</body></html>`);
}
writeFileSync(join(covers, 'content/index.md'), '---\nTitle: Home\nTemplate: no-script\n---\nx\n');
writeFileSync(join(covers, 'themes/t/index.twig'), '{{ content }}');
// So many pages that they fill the island.
const almanac = join(temporary, 'almanac');
for (const folder of ['config', 'content', 'themes/t']) mkdirSync(join(almanac, folder), { recursive: true });
writeFileSync(join(almanac, 'config/config.yml'), 'site_title: Harbour Almanac\ntheme: t\n');
writeFileSync(join(almanac, 'themes/t/index.twig'), '<!doctype html><title>x</title>{{ content }}');
writeFileSync(join(almanac, 'content/index.md'), '# Harbour Almanac\n');
for (const folder of ['tides', 'winds', 'birds', 'walks', 'boats', 'recipes']) {
  mkdirSync(join(almanac, 'content', folder));
  for (let i = 1; i <= 30; i++) writeFileSync(join(almanac, `content/${folder}/${folder.slice(0, -1)}-${i}.md`), `# ${folder} ${i}\n`);
}
// A site with an .htaccess of its own and one in a folder. Alola reads neither:
// all goes along but them, and the owner looks through it.
const ruled = join(temporary, 'ruled');
for (const folder of ['config', 'content', 'themes/t', 'assets/logbook']) mkdirSync(join(ruled, folder), { recursive: true });
writeFileSync(join(ruled, '.htaccess'), 'Options -Indexes\n');
writeFileSync(join(ruled, 'config/config.yml'), 'site_title: Ruled\ntheme: t\n');
writeFileSync(join(ruled, 'content/index.md'), '[crew](%assets_url%/logbook/crew.csv) [tides](%assets_url%/tides.csv)\n');
writeFileSync(join(ruled, 'content/later.md'), '---\nTemplate: not-yet\n---\nx\n');
writeFileSync(join(ruled, 'content/_plan.md'), 'x\n');
writeFileSync(join(ruled, 'content/index.html.md'), 'x\n');
writeFileSync(join(ruled, 'themes/t/index.twig'), '<!doctype html><title>x</title>{{ content }}');
writeFileSync(join(ruled, 'assets/logbook/.htaccess'), 'Require all denied\n');
writeFileSync(join(ruled, 'assets/logbook/crew.csv'), 'Ada,1\n');
writeFileSync(join(ruled, 'assets/tides.csv'), '06:12\n');
// A site with a plugin from Composer, whose work Alola does.
const plugged = join(temporary, 'plugged');
for (const folder of ['config', 'content', 'themes/t', 'assets', 'vendor']) mkdirSync(join(plugged, folder), { recursive: true });
writeFileSync(join(plugged, 'config/config.yml'), 'site_title: Plugged\ntheme: t\n');
writeFileSync(join(plugged, 'content/index.md'), '[tides](%assets_url%/tides.csv)\n');
writeFileSync(join(plugged, 'themes/t/index.twig'), '<!doctype html><title>x</title>{{ content }}');
writeFileSync(join(plugged, 'assets/tides.csv'), '06:12\n');
writeFileSync(join(plugged, 'vendor/pico-plugin.php'), "<?php return ['a/b' => ['installerName' => 'PicoRobots']];\n");
mkdirSync(join(ruled, 'old'));
writeFileSync(join(ruled, 'old/copy.zip'), 'nothing links to it');
const sites = [sample, ...(options.site ?? [])];

let failed = 0;
const check = (ok, what, more = '') => {
  if (!ok) failed++;
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}${more && !ok ? `\n     ${more}` : ''}`);
};

// A host for the page, and a second one that notes who calls.
const page = readFileSync(join(web, 'dist/index.html'));
const asked = [];
const host = createServer((request, response) => {
  asked.push(request.url);
  response.setHeader('content-type', 'text/html; charset=utf-8');
  response.end(request.url === '/' ? page : '');
}).listen(0, '127.0.0.1');
const called = [];
const trap = createServer((request, response) => {
  called.push(request.url);
  response.setHeader('access-control-allow-origin', '*');
  response.end('got you');
}).listen(0, '127.0.0.1');
// A connection counts, even if nothing is asked for.
trap.on('connection', () => called.push('a connection'));
await wait(100);
const home = `http://127.0.0.1:${host.address().port}/`;
const elsewhere = `http://127.0.0.1:${trap.address().port}`;

/// What the browser says while the pages are open: `request`, `fault` (an error
/// that a script didn't catch) and `complaint` (what the policy refused).
const log = [];

/// Requests to anywhere but memory, since `from`.
const requests = (from) =>
  log
    .slice(from)
    .filter(({ kind, url }) => kind === 'request' && !/^(data|blob|about):/.test(url))
    .map(({ text }) => text);

/// The ways out that the policy is there to stop, in a page or in a worker.
/// Two aren't tried, as no policy stops them: opening another address, and
/// calls (WebRTC). A frame and a form are tried apart, with `asPlaces`.
const waysOut = (url, asPlaces = false) => `(async () => {
  const url = '${url}';
  const tried = {};
  const attempt = async (name, how) => {
    const late = new Promise((done) => setTimeout(() => done('no answer'), 1200));
    try { tried[name] = (await Promise.race([how(), late])) ?? 'no answer'; } catch { tried[name] = 'refused'; }
  };
  const outcome = (thing) => new Promise((done) => {
    thing.onload = thing.onopen = () => done('LET THROUGH');
    thing.onerror = () => done('refused');
  });
  if (${asPlaces}) {
    await attempt('iframe', () => {
      const element = document.createElement('iframe');
      element.src = url + '/iframe';
      document.body.append(element);
    });
    await attempt('form', () => {
      const element = document.createElement('form');
      element.action = url + '/form';
      document.body.append(element);
      element.submit();
    });
    return tried;
  }
  await attempt('fetch', () => fetch(url + '/fetch', { mode: 'no-cors' }).then(() => 'LET THROUGH'));
  await attempt('XMLHttpRequest', () => {
    const request = new XMLHttpRequest();
    const end = outcome(request);
    request.open('GET', url + '/xhr');
    request.send();
    return end;
  });
  await attempt('WebSocket', () => outcome(new WebSocket(url.replace('http', 'ws') + '/socket')));
  await attempt('EventSource', () => outcome(new EventSource(url + '/events')));
  if (typeof document === 'undefined') {
    await attempt('importScripts', () => { importScripts(url + '/script'); return 'LET THROUGH'; });
    await attempt('Worker', () => outcome(new Worker(url + '/worker')));
    return tried;
  }
  await attempt('sendBeacon', () => { navigator.sendBeacon(url + '/beacon', 'x'); });
  for (const [tag, name] of [['img', 'src'], ['script', 'src'], ['link', 'href'], ['video', 'src']]) {
    await attempt(tag, () => {
      const element = document.createElement(tag);
      if (tag === 'link') element.rel = 'stylesheet';
      const end = outcome(element);
      element[name] = url + '/' + tag;
      document.body.append(element);
      return end;
    });
  }
  return tried;
})()`;

/// How many points round the words and buttons at the drop place aren't on the
/// island, of how many.
const IN_WATER = `(() => {
  const coast = document.querySelector('#sea .unsurveyed');
  const sea = document.getElementById('sea').getBoundingClientRect();
  const range = document.createRange();
  const parts = [...document.querySelectorAll('#drop p:not(.actions), #drop button')].filter((part) => part.checkVisibility());
  const boxes = parts.flatMap((part) => (range.selectNodeContents(part), part.localName === 'button' ? [part.getBoundingClientRect()] : [...range.getClientRects()]));
  const points = boxes.flatMap(({ left, top, width, height }) => Array.from({ length: 42 }, (_, i) => new DOMPoint(left - sea.x + (width * (i >> 1)) / 20, top - sea.y + (i % 2) * height)));
  return [points.filter((point) => !coast.isPointInFill(point)).length, points.length > 100].join();
})()`;

function sayWaysOut(where, tried) {
  const open = Object.entries(tried).filter(([, what]) => what === 'LET THROUGH');
  check(open.length === 0, `${where}: all ${Object.keys(tried).length} ways out are stopped`, JSON.stringify(tried));
}

const browser = options.webkit ? await startWebKit(options, log) : await startChrome(options, log);
const { open } = browser;
try {
  const [first] = sites;
  for (const [where, url] of [['served', home], ['from the disk', pathToFileURL(join(web, 'dist/index.html')).href]]) {
    const from = log.length;
    const tab = await open(url);
    const loaded = requests(from);
    check(loaded.length === 1, `${where}: one request, for the page`, loaded.join('\n     '));
    const after = log.length;
    await tab.choose('folder', [first]);
    await tab.settle();
    check(await tab.run('!result.hidden'), `${where}: the site is made`, await tab.run('failure.innerText'));
    await tab.until(`frame.querySelector('iframe')?.contentDocument?.body?.childElementCount > 0`, 'the preview');
    const pages = await tab.run(`document.querySelectorAll('#page-list button').length`);
    // Every page is shown once, so that all in them has a chance to call out.
    for (let i = 0; i < pages; i++) {
      await tab.run(`document.querySelectorAll('#page-list button')[${i}].click()`);
      await wait(60);
    }
    const linked = await tab.run(`(async () => {
      const later = (ms) => new Promise((done) => setTimeout(done, ms));
      document.querySelector('#page-list button').click();
      await later(400);
      const before = document.getElementById('page-name').textContent;
      const links = [...document.querySelector('#frame iframe').contentDocument.querySelectorAll('a[href*="alola-page-"]')];
      if (links.length === 0) return 'the page has no link';
      links.at(-1).click();
      await later(500);
      return before + ' to ' + document.getElementById('page-name').textContent;
    })()`);
    const [before, now] = linked.split(' to ');
    check(now && now !== before, `${where}: a link in the preview opens its page (${linked})`);
    const calls = requests(after);
    check(calls.length === 0, `${where}: no request after loading, with ${pages} pages looked at`, calls.join('\n     '));
    const faults = log.slice(from).filter(({ kind, tab: id }) => kind === 'fault' && id === tab.id);
    check(faults.length === 0, `${where}: no errors in the page`, faults[0]?.text);
    const complaints = log.slice(from).filter(({ kind, tab: id }) => kind === 'complaint' && id === tab.id).map(({ text }) => text);
    check(complaints.length === 0, `${where}: the browser had nothing to refuse`, [...new Set(complaints)].slice(0, 5).join('\n     '));

    // The page's own worker, with the attempts added at its end.
    const inWorker = await tab.run(`new Promise((done) => {
      const code = document.getElementById('worker').textContent + ${JSON.stringify(`\n;${waysOut(elsewhere)}.then((tried) => postMessage(tried));`)};
      const worker = new Worker(URL.createObjectURL(new Blob([code], { type: 'text/javascript' })));
      worker.onmessage = ({ data }) => done(data);
      worker.onerror = ({ message }) => done({ [message]: 'LET THROUGH' });
    })`);
    sayWaysOut(`${where}, in the worker`, inWorker);
    await wait(500);
    const byWorker = called.splice(0);
    check(byWorker.length === 0, `${where}, in the worker: nobody was called`, byWorker.join(' '));
    sayWaysOut(`${where}, in the page`, await tab.run(waysOut(elsewhere)));
    await wait(500);
    const byPage = called.splice(0);
    check(byPage.length === 0, `${where}, in the page: nobody was called`, byPage.join(' '));
    // Here Chrome connects before it refuses, but asks for nothing. The page
    // itself has neither with an address.
    sayWaysOut(`${where}, a frame and a form that is sent`, await tab.run(waysOut(elsewhere, true)));
    await wait(500);
    const byPlaces = called.splice(0).filter((call) => browser.isWebKit || call !== 'a connection');
    check(byPlaces.length === 0, `${where}, a frame and a form that is sent: nobody was asked for anything`, byPlaces.join(' '));
    await tab.close();
  }
  check(asked.every((path) => path === '/'), 'the host was asked for nothing but the page', asked.join(' '));

  // Hostile pages stay in their frame.
  makeHostile(elsewhere);
  const guarded = await open(home);
  await guarded.choose('folder', [hostile]);
  await guarded.settle();
  const title = await guarded.run('document.title');
  check(await guarded.run('!result.hidden'), 'hostile: the site is made', await guarded.run('failure.innerText'));
  await wait(1500);
  for (const id of ['js', 'out', 'send']) {
    await guarded.run(`(() => { const inner = document.querySelector('#frame iframe').contentDocument; Document.prototype.getElementById.call(inner, '${id}').click(); })()`);
    await wait(300);
  }
  check((await guarded.run('document.title')) === title && (await guarded.run('location.href')) === home, 'hostile: the page is as it was');
  check((await guarded.run(`document.querySelectorAll('main img, main b:not([id]):not(.brand b)').length`)) === 0, 'hostile: names go in as text');
  check((await guarded.run(`document.querySelector('#frame iframe').contentDocument.URL`)).startsWith('about:srcdoc'), 'hostile: the frame shows what it did');
  check(called.length === 0, 'hostile: nobody was called', called.join(' '));
  await guarded.close();

  // Whichever way a folder comes, the same is in the zip, and before the
  // download the owner is asked to look through it.
  writeFileSync(join(temporary, 'ruled.zip'), zipSync(Object.fromEntries(filesUnder(ruled))));
  const parts = ['assets', 'config', 'content', 'old', 'themes'].map((name) => join(ruled, name));
  const ways = [
    ['a folder that is chosen', (tab) => tab.choose('folder', [ruled])],
    ['a folder that is dropped', (tab) => tab.drop([ruled])],
    ['a zip that is chosen', (tab) => tab.choose('zip', [join(temporary, 'ruled.zip')])],
    ['a zip that is dropped', (tab) => tab.drop([join(temporary, 'ruled.zip')])],
    ['the parts of a folder', (tab) => tab.drop(parts)],
    ['a folder that is dropped along with some text', (tab) => tab.drop([ruled], [{ mimeType: 'text/plain', data: 'x' }])],
  ];
  const IS_ASKED = `(() => {
    const [words, list, link] = ['.public', '#own-files', '#download'].map((name) => document.querySelector(name));
    const isBefore = (a, b) => !!(a.compareDocumentPosition(b) & Node.DOCUMENT_POSITION_FOLLOWING);
    return words.checkVisibility() && list.checkVisibility() && /take out what shouldn’t be public before you upload/.test(words.textContent) && isBefore(words, list) && isBefore(list, link);
  })()`;
  for (const [where, url] of [['served', home], ['from the disk', pathToFileURL(join(web, 'dist/index.html')).href]]) {
    for (const [number, [way, bring]] of ways.entries()) {
      // In WebKit only `dropOn` can drop.
      if (browser.isWebKit && !way.endsWith('chosen')) continue;
      const tab = await open(url);
      await bring(tab);
      await tab.settle();
      const names = (await tab.run('!result.hidden')) ? await tab.save(join(temporary, `${where}-${number}`), 'ruled.zip') : [await tab.run('failure.innerText')];
      check(['assets/tides.csv', 'assets/logbook/crew.csv', 'old/copy.zip'].every((name) => names.includes(name)) && !names.some((name) => name.includes('htaccess')), `${where}, ${way}: all is in the zip but what is hidden`, names.join(' '));
      check(await tab.run(IS_ASKED), `${where}, ${way}: before the download, the owner is asked to look through the files`);
      if (number === 0) {
        const count = await tab.run(`document.getElementById('result-count').textContent`);
        check(/ 1 page couldn’t be made\. 1 draft is left out/.test(count), `${where}: drafts and faults are told apart`, count);
        const said = await tab.run(`document.getElementById('notes').innerText`);
        check(/Pages that Pico doesn’t show/.test(said) && /no template “not-yet”.*later\.md/s.test(said), `${where}: a page whose template is missing is named, as everybody can read it`, said);
        if (where === 'served') await tab.shot('result');
      }
      await tab.close();
    }
    if (!browser.dropOn) continue;
    for (const [way, path] of [['a folder', ruled], ['a zip', join(temporary, 'ruled.zip')]]) {
      const { text, own } = await browser.dropOn(url, [path], `return { text: (result.hidden ? failure : result).innerText, own: document.getElementById('own-list').textContent };`);
      check(/is ready/.test(text) && /crew\.csv/.test(own) && /tides\.csv/.test(own) && /old\/copy\.zip/.test(own) && !/htaccess/.test(own), `${where}, ${way} that is dropped: all is in the zip but what is hidden`, `${text} ${own}`);
    }
  }

  // The other ways in, and the ways it can go wrong.
  const other = await open(home);
  const brought = browser.isWebKit ? 'chosen' : 'dropped';
  const drop = async (files) => {
    if (browser.isWebKit) await other.choose(files[0].endsWith('.zip') ? 'zip' : 'folder', files);
    else await other.drop(files);
    await other.settle();
    return other.run(`(result.hidden ? failure : result).innerText`);
  };
  check(/is ready/.test(await drop([sample])), `a folder can be ${brought}`);
  const packed = zipSync(Object.fromEntries([...filesUnder(sample)].map(([name, data]) => [`www/${name}`, data])));
  writeFileSync(join(temporary, 'site.zip'), packed);
  check(/is ready/.test(await drop([join(temporary, 'site.zip')])), `a zip can be ${brought}, with the site in a folder`);
  writeFileSync(join(temporary, 'broken.zip'), packed.slice(0, -100));
  check(/damaged/.test(await drop([join(temporary, 'broken.zip')])), 'a broken zip is a failure in words');
  check(/no Pico site/.test(await drop([join(sample, 'themes')])), 'a folder without a site is a failure in words');
  check(/is ready/.test(await drop([sample])), 'after a failure it goes on');
  const saved = await other.run(`(() => { const link = document.getElementById('download'); return [link.download, link.protocol]; })()`);
  check(saved[0] === 'island-notes-co.zip' && saved[1] === 'blob:', 'the zip has a name', saved.join());
  await other.save(temporary, 'island-notes-co.zip');
  const got = existsSync(join(temporary, 'island-notes-co.zip')) ? listZip(new Uint8Array(readFileSync(join(temporary, 'island-notes-co.zip')))).files : new Map();
  check(got.has('index.html') && got.has('themes/demo/style.css'), 'the zip that is saved has the pages and the theme', [...got.keys()].join(' '));
  await other.run(`document.querySelector('#result [data-again]').click()`);
  await other.choose('folder', [sample]);
  await other.until(`!document.getElementById('working').hidden || !result.hidden`, 'the start of the work');
  await other.run(`document.getElementById('cancel').click()`);
  await wait(1000);
  check(await other.run(`result.hidden && failure.hidden && !document.getElementById('drop').hidden`), 'the work can be cancelled');
  await other.run(`(() => { document.getElementById('address').value = 'not an address?'; })()`);
  await other.choose('folder', [sample]);
  await wait(200);
  check(await other.run(`document.getElementById('address').getAttribute('aria-invalid') === 'true' && result.hidden`), 'a wrong address is said at the field');
  await other.run(`(() => { document.getElementById('address').value = 'example.com/notes'; })()`);
  await other.choose('folder', [sample]);
  await other.settle();
  check(await other.run('!result.hidden'), 'an address can be given', await other.run('failure.innerText'));
  // What Alola makes itself isn't the owner's.
  await drop([plugged]);
  const madeNames = await other.save(join(temporary, 'plugged-out'), 'plugged.zip');
  const ownNames = await other.run(`[...document.getElementById('own-list').children].map((item) => item.textContent).join()`);
  check(['robots.txt', 'sitemap.xml'].every((name) => madeNames.includes(name)) && !madeNames.some((name) => name.startsWith('vendor')) && ownNames === 'assets/tides.csv', 'a sitemap and robots.txt are in the zip, but not among the owner’s files, for a plugin from Composer', `${madeNames} | ${ownNames}`);
  await other.close();

  // What is hard on the zip and on the preview.
  const hard = await open(home);
  const shown = (page) => `document.getElementById('page-name').textContent === '${page}' && !!document.querySelector('#frame iframe')?.contentDocument?.body?.childElementCount`;
  await hard.choose('folder', [awkward]);
  await hard.settle();
  await hard.until(shown('index.html'), 'a page with a picture 100 times');
  const inner = `document.querySelector('#frame iframe').contentDocument`;
  await hard.until(`[...${inner}.images].every((image) => image.complete)`, 'its pictures');
  check(await hard.run(`${inner}.images.length === 100 && [...${inner}.images].every((image) => image.naturalWidth === 1024)`), 'a large picture can be there 100 times');
  check(await hard.run(`!document.getElementById('theme-lacks').hidden`), 'missing files of the theme are said beside the title');
  const own = await hard.run(`[document.getElementById('own-count').textContent, document.getElementById('own-files').open, document.getElementById('own-list').children.length, document.querySelector('.public').checkVisibility()].join()`);
  check(own === '7 files from your site’s folder,false,7,true', 'files from the site’s own folder are counted and listed beside the download', own);
  await hard.run(`(() => { document.getElementById('own-files').open = true; scrollTo(0, 0); })()`);
  await wait(400);
  await hard.shot('hard-own-files');
  await hard.run(`(() => { document.getElementById('own-files').open = false; })()`);
  await hard.run(`${inner}.querySelector('a').focus(), document.querySelector('#frame iframe').focus(), ${inner}.querySelector('a').focus()`);
  await hard.enter();
  await hard.until(`document.getElementById('page-name').textContent.includes('sm')`, 'the page behind the link');
  check(await hard.run(`document.activeElement === document.querySelector('#frame iframe')`), 'a link followed by keyboard keeps the focus in the preview');
  check(await hard.run(`/Links to other places/.test(document.getElementById('page-aside').textContent) && !${inner}.querySelector('a').hasAttribute('href')`), 'a link to another place has no address, and that is said');
  await hard.run(`[...document.querySelectorAll('#page-list button')].find((button) => button.textContent === 'many').click()`);
  await hard.until(shown('many/index.html'), 'a page with many large pictures');
  check(await hard.run(`/2 files are too large for the preview/.test(document.getElementById('page-aside').textContent)`), 'more than 40 MB in a page is said', await hard.run(`document.getElementById('page-aside').textContent`));
  await hard.save(temporary, 'awkward.zip');
  try {
    execFileSync('unzip', ['-q', join(temporary, 'awkward.zip'), '-d', join(temporary, 'unzipped')], { stdio: 'pipe' });
    const names = [...filesUnder(join(temporary, 'unzipped')).keys()];
    check(names.includes('crème/smörgås/index.html'), 'the system’s own unzip gets the accents right', names.join(' '));
    check((statSync(join(temporary, 'unzipped/index.html')).mode & 0o777) === 0o644, 'and web hosts may read the files');
  } catch (error) {
    check(false, 'the system’s own unzip opens the zip', String(error.stderr ?? error));
  }
  await hard.run(`document.querySelector('#result [data-again]').click()`);
  check(!/Awkward|sm\u00f6rg|missing\.css/i.test(await hard.run(`document.querySelector('main').textContent`)), 'nothing of a site stays in the page after it');
  mkdirSync(join(temporary, 'far/a/b'), { recursive: true });
  cpSync(sample, join(temporary, 'far/a/b/c'), { recursive: true });
  await hard.choose('folder', [join(temporary, 'far')]);
  await hard.until('!failure.hidden || !result.hidden', 'an answer');
  check(/too far down[\s\S]*far\/a\/b\/c/.test(await hard.run('failure.innerText')), 'a site too far down is named', await hard.run('failure.innerText'));
  writeFileSync(join(awkward, 'config/config.yml'), 'theme: seaside\n');
  await hard.choose('folder', [awkward]);
  await hard.until(`/seaside/.test(failure.innerText) || !result.hidden`, 'an answer');
  check(/The theme “seaside” isn’t in the folder “themes”/.test(await hard.run('failure.innerText')), 'a missing theme is named', await hard.run('failure.innerText'));
  await hard.close();

  // Pages under a cover.
  const covered = await open(home);
  await covered.choose('folder', [covers]);
  await covered.settle();
  for (const name of Object.keys(COVERS)) {
    await covered.run(`[...document.querySelectorAll('#page-list button')].find((button) => button.textContent === '${name}').click()`);
    await covered.until(shown(`${name}/index.html`), name);
    const said = await covered.run(`document.getElementById('page-aside').textContent`);
    check(/covered or hidden/.test(said) === name.startsWith('yes'), `whether a script has to uncover the page: ${name}`, said);
  }
  await covered.close();

  // Every page has its place on land.
  for (const [site, view] of [[almanac, {}], [almanac, { width: 390, height: 844, mobile: true }], [sample, {}], [sample, { width: 390, height: 844, mobile: true }], [covers, { width: 800, height: 1000 }]]) {
    const island = await open(home, view);
    await island.choose('folder', [site]);
    await island.settle();
    const wet = await island.run(`(() => {
      const land = document.querySelector('#sea .land');
      const places = [...document.querySelectorAll('#sea .place > .reach')];
      const inWater = places.filter((place) => {
        const { e, f } = place.transform.baseVal.consolidate().matrix;
        return !land.isPointInFill(new DOMPoint(e, f));
      });
      return [places.length, inWater.length].join();
    })()`);
    check(/^[1-9]\d*,0$/.test(wet), `every page of ${site.split('/').at(-1)} is on land, ${view.width ?? 1440} pixels wide`, wet);
    await island.close();
  }

  // Words and buttons at the drop place are on the island, however small it is.
  for (const width of [320, 360, 390, 480, 800, 1440]) {
    const drop = await open(home, { width, height: 844, mobile: width < 700, dark: width === 360 });
    const wet = await drop.run(IN_WATER);
    check(wet === '0,true', `the drop place is on land, ${width} pixels wide`, wet);
    check(await drop.run('document.documentElement.scrollWidth <= innerWidth'), `the start hangs over no side, ${width} pixels wide`);
    if (width === 320) await drop.shot('start-320', true);
    await drop.close();
  }

  // The example, for those with no site of their own: the same way as a
  // dropped one, and nothing is loaded for it.
  for (const [where, url, view] of [['served', home, {}], ['from the disk', pathToFileURL(join(web, 'dist/index.html')).href, {}], ['on a phone', home, { width: 390, height: 844, mobile: true }]]) {
    const from = log.length;
    const tab = await open(url, view);
    const name = where === 'on a phone' ? '390' : '1280';
    if (where !== 'from the disk') {
      if (!view.width) await tab.size(1280, 900);
      await tab.shot(`example-${name}-start`, true);
    }
    const after = log.length;
    // With the keyboard, as with a click.
    await tab.run(`document.getElementById('try-example').focus()`);
    await tab.enter();
    check(await tab.run(`!document.getElementById('try-example').checkVisibility()`), `${where}, the example: its button is away while the site is made`);
    await tab.settle();
    check(await tab.run('!result.hidden'), `${where}, the example: it is made`, await tab.run('failure.innerText'));
    await tab.until(`frame.querySelector('iframe')?.contentDocument?.body?.childElementCount > 0`, 'the preview of the example');
    check(await tab.run(`/Slack Water/.test(document.querySelector('#frame iframe').contentDocument.body.textContent)`), `${where}, the example: a page is in the preview`);
    const words = await tab.run('result.innerText');
    check(/our example/.test(words) && /not your site/.test(words), `${where}, the example: it is said that it isn’t the visitor’s`, words);
    check(!/shouldn’t be public|your site’s folder|your folder|web host/.test(words), `${where}, the example: nothing is said as if it were the visitor’s`, words);
    if (where !== 'from the disk') {
      await wait(400);
      await tab.shot(`example-${name}-result`, true);
      console.log(`     the example: ${await tab.run(`[result, notes].filter((part) => !part.hidden).map((part) => part.textContent).join(' ').replace(/\\s+/g, ' ')`)}`);
    }
    check(await tab.run('document.documentElement.scrollWidth <= innerWidth'), `${where}, the example: nothing hangs over the side`);
    const calls = requests(after);
    check(calls.length === 0, `${where}, the example: nothing is fetched`, calls.join('\n     '));
    const complaints = log.slice(from).filter(({ kind, tab: id }) => (kind === 'complaint' || kind === 'fault') && id === tab.id);
    check(complaints.length === 0, `${where}, the example: no errors, and nothing to refuse`, complaints[0]?.text);
    if (where === 'served') {
      const names = await tab.save(join(temporary, 'example'), 'slack-water.zip');
      check(names.includes('index.html') && !names.some((file) => /readme/i.test(file)), 'the example’s zip has its pages, and not its README', names.join(' '));
    }
    await tab.run(`document.querySelector('#result [data-again]').click()`);
    check(await tab.run(`result.hidden && document.getElementById('try-example').checkVisibility()`), `${where}, the example: “Make another” leads back to the start`);
    await tab.choose('folder', [sample]);
    await tab.settle();
    const own = await tab.run('result.innerText');
    check(/shouldn’t be public/.test(own) && !/our example/.test(own), `${where}, after the example: the visitor’s own site is spoken of as theirs`, own);
    await tab.close();
  }

  // With no network at all.
  const offline = await open(home);
  await offline.goOffline();
  await offline.choose('folder', [first]);
  await offline.settle();
  check(await offline.run('!result.hidden'), 'offline: the site is made');
  await offline.close();

  // The boats at night. They sail by chance, so --boats tries them more often.
  const places = `JSON.stringify([...document.querySelectorAll('#boats > i')].map((boat) => boat.style.transform))`;
  for (let time = 0; time < Number(options.boats); time++) {
    // Boats move by steps of a tenth of a second, and a busy computer makes fewer
    // of them. So bends are measured in steps, not by the clock.
    const launch = async () => {
      const tab = await open(home, { dark: true, still: false });
      await tab.run(`(() => {
        window.steps = 0;
        new MutationObserver(() => window.steps++).observe(document.getElementById('boats'), { attributes: true, subtree: true });
      })()`);
      return tab;
    };
    let night = await launch();
    const sailOn = async (steps) => {
      const from = await night.run('steps');
      for (const end = Date.now() + 60000; (await night.run('steps')) < from + steps; await wait(50)) {
        if (Date.now() > end) throw new Error(`Not in time: ${steps} steps of the boats`);
      }
    };
    await wait(3500);
    const before = await night.run(places);
    for (const frame of [1, 2, 3]) {
      await night.shot(`dark-3-boats-${frame}`);
      await wait(6000);
    }
    check((await night.run(places)) !== before, 'night: the boats sail');
    // The line ahead of each boat against the way the boat made, each 10 steps.
    const where = () =>
      night.run(`(() => {
        const sea = document.getElementById('boats').getBoundingClientRect();
        return [...document.querySelectorAll('#boats > i')].map((boat) => {
          const line = boat.querySelector('.course').getBoundingClientRect();
          const { e: x, f: y } = new DOMMatrix(getComputedStyle(boat).transform);
          const [ahead, down] = [line.x + line.width / 2 - sea.x - x, line.y + line.height / 2 - sea.y - y];
          return { x, y, line: Math.atan2(down, ahead), at: steps };
        });
      })()`);
    const between = (a, b) => (Math.atan2(Math.sin(a - b), Math.cos(a - b)) * 180) / Math.PI;
    const bends = [];
    let worst = 0;
    let last = await where();
    for (let i = 0; i < 45; i++) {
      await sailOn(10);
      const now = await where();
      now.forEach((boat, k) => {
        const old = last[k];
        if (Math.hypot(boat.x - old.x, boat.y - old.y) < 2) return;
        const bend = between(boat.line, old.line);
        // In a bend, the way from one place to the next has the middle angle.
        const middle = old.line + (bend * Math.PI) / 360;
        const off = Math.abs(between(Math.atan2(boat.y - old.y, boat.x - old.x), middle));
        worst = Math.max(worst, off);
        if (Math.abs(bend) > 2) bends.push(off);
      });
      last = now;
    }
    console.log(`     lines and ways differ by ${worst.toFixed(2)} degrees at most, by ${Math.max(0, ...bends).toFixed(2)} in ${bends.length} looks at a bend`);
    check(worst < 3 && bends.length > 0, 'night: each line points where its boat goes, in bends too');

    // One boat in a bend, close by.
    let turning = -1;
    // Half a second of sailing is enough to see it. Most boats bend at once, but
    // out at sea they may go straight on for minutes. So after a minute of
    // sailing others are launched: 1 fleet in 20 needs that, and none 5 times.
    for (let i = 1; i <= 600 && turning < 0; i++) {
      if (i % 120 === 0 && i < 600) {
        await night.close();
        night = await launch();
      }
      const one = await where();
      await sailOn(5);
      const two = await where();
      turning = one.findIndex((boat, k) => {
        const inside = two[k].x > 90 && two[k].x < 1300 && two[k].y > 60 && two[k].y < 780;
        return inside && (Math.abs(between(two[k].line, boat.line)) * 10) / (two[k].at - boat.at) > 4.5;
      });
    }
    check(turning >= 0, 'night: a boat was seen in a bend');
    if (turning >= 0) {
      const sea = await night.run(`(() => { const { x, y } = document.getElementById('boats').getBoundingClientRect(); return { x, y }; })()`);
      const centre = (await where())[turning];
      for (const moment of [1, 2, 3]) {
        await night.shot(`dark-4-bend-${moment}`, false, { x: centre.x + sea.x - 70, y: centre.y + sea.y - 50, width: 140, height: 100 });
        if (moment < 3) await wait(5000);
      }
    }
    await wait(100);
    const quietFrom = await night.work?.();
    await wait(5000);
    const sailing = (await night.work?.()) - quietFrom;
    await night.run(`document.getElementById('boats-button').click()`);
    const anchored = await night.run(places);
    const stillFrom = await night.work?.();
    await wait(5000);
    const resting = (await night.work?.()) - stillFrom;
    check((await night.run(places)) === anchored, 'night: they lie at anchor when the button says so');
    if (night.work) console.log(`     of the time the page is at work: ${(sailing * 20).toFixed(2)} % sailing, ${(resting * 20).toFixed(2)} % at anchor`);
    // The computers that run CI are slow and draw without a graphics card.
    const most = process.env.CI ? 1 : 0.15;
    if (night.work) check(sailing < most, `night: they need less than ${most * 20} % of one processor`);
    await night.close();
  }
  const stillNight = await open(home, { dark: true });
  const [there, asIs] = [await stillNight.run(`document.querySelectorAll('#boats > i').length`), await stillNight.run(places)];
  await wait(1500);
  check(there > 0 && (await stillNight.run(places)) === asIs, 'night, with reduced motion: the boats are there and lie still');
  check(await stillNight.run(`document.getElementById('boats-button').hidden`), 'night, with reduced motion: no button is needed');
  await stillNight.close();

  for (const site of sites) {
    const name = site.split('/').at(-1);
    for (const [look, view] of [['light', {}], ['dark', { dark: true }], ['phone', { width: 390, height: 844, mobile: true }]]) {
      if (site !== first && look !== 'light') continue;
      const tab = await open(home, view);
      if (site === first) await tab.shot(`${look}-1-start`, true);
      await tab.choose('folder', [site]);
      await tab.settle();
      await wait(400);
      await tab.shot(`${look}-2-made-${name}`, true);
      console.log(`     ${name}: ${await tab.run(`(result.hidden ? failure : result).innerText.replace(/\\s+/g, ' ')`)}`);
      check(await tab.run('document.documentElement.scrollWidth <= innerWidth'), `${name}, ${look}: nothing hangs over the side`);
      await tab.close();
    }
  }
} catch (error) {
  check(false, error.stack);
} finally {
  await browser.stop();
  host.close();
  trap.close();
  rmSync(temporary, { recursive: true });
}
console.log(failed === 0 ? 'All is well.' : `${failed} failed.`);
process.exit(failed === 0 ? 0 : 1);
