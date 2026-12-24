// The main steps with the real program and a new blog: node desk/ui-test/real.mjs ALOLA ALOLA-DESK
// Both are paths of programs. With SHOTS=folder it also takes pictures.
import { execFileSync, spawn } from 'node:child_process';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { chrome, wait } from './chrome.mjs';
import { GREEDY, focusStays } from './focus.mjs';

const [alola, desk] = process.argv.slice(2), SHOTS = process.env.SHOTS, CMD = process.platform === 'darwin' ? 4 : 2;
const home = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'alola-desk-real-'))), blog = path.join(home, 'Documents', 'boats'), out = path.join(home, 'Documents', 'out');
fs.mkdirSync(out, { recursive: true });
execFileSync(alola, ['new', blog]);
/* Each file with its text, to see that nothing else has changed */
const all = dir => Object.fromEntries(fs.readdirSync(dir, { recursive: true, withFileTypes: true }).filter(e => e.isFile()).map(e => path.join(e.parentPath, e.name)).map(f => [path.relative(dir, f), fs.readFileSync(f, 'latin1')]));
const env = { ...process.env, HOME: home, USERPROFILE: home, ALOLA_DESK_STATE: path.join(home, 'state') };
async function start() {
  const proc = spawn(desk, ['--no-browser'], { env, stdio: ['ignore', 'pipe', 'inherit'] }); let said = '';
  proc.stdout.on('data', d => { said += d; }); for (let i = 0; !/#\w{64}/.test(said); i++) { assert.ok(i < 200, 'the program doesn’t start'); await wait(50); }
  return { url: said.match(/http:\S+/)[0], stop: () => new Promise(ok => { proc.once('exit', ok); proc.kill(); }) };
}
const text = "document.querySelector('#app').innerText", where = "document.querySelector('#where')?.textContent";
let app, browser, n = 0;
const step = (p, name) => { console.log('ok   ' + name); return SHOTS && p.shot(path.join(SHOTS, `real-${++n}.png`)); };
try {
  app = await start(); browser = await chrome(); const p = await browser.page(); await p.size(1440);
  await p.goto(app.url); await p.click('text=Choose a folder'); await p.click('text=Documents'); await p.click('text=boats'); await p.until("document.querySelector('dialog').textContent.includes('with the theme')");
  const before = all(blog); await step(p, 'the folder shows what is in it');
  await p.click('text=Open'); await p.until(`${text}.includes('New post')`); assert.deepEqual(all(blog), before, 'opening changes nothing'); await step(p, 'a blog from `alola new` is open');

  await p.click('text=New post'); await p.until("document.querySelector('#ttl')"); await p.type('Fog & <b>boats</b>'); await p.click('#txt'); await p.type('We saw *nothing*.\n\n' + 'More fog.\n\n'.repeat(200));
  await p.key('s', { mod: CMD }); await p.until(`${where}?.startsWith('Saved')`); const now = all(blog), made = Object.keys(now).filter(f => !(f in before)); assert.equal(made.length, 1, made.join()); assert.match(now[made[0]], /We saw \*nothing\*/); for (const f in before) assert.equal(now[f], before[f], f); await step(p, 'a new post is a file: ' + made[0]);

  if (await p.eval("document.querySelector('#pvb').getAttribute('aria-pressed')") !== 'true') await p.click('#pvb');
  await p.until("document.querySelector('.see iframe')"); await wait(1500);
  const tree = await p.call('Page.getFrameTree'), frame = tree.frameTree.childFrames?.[0]?.frame; const { targetInfos } = await p.call('Target.getTargets').catch(() => ({ targetInfos: [] }));
  const at = frame?.url || targetInfos.find(t => t.type === 'iframe')?.url || await p.eval("document.querySelector('.see iframe').src"); assert.notEqual(new URL(at).origin, new URL(app.url).origin);
  const html = await (await fetch(at)).text(); assert.ok(html.includes('We saw <em>nothing</em>')); assert.ok(html.includes("alola: \"at\"")); assert.deepEqual(all(blog), now, 'the preview writes nothing'); await step(p, 'the preview shows the post');
  /* The script in the preview tells where it stands, and goes where it is told */
  const y = await p.eval(`new Promise((ok, no) => { const f = document.querySelector('.see iframe'), o = new URL(f.src).origin; addEventListener('message', e => { if (e.origin === o && e.data.alola === 'at') ok(e.data.y); }); f.contentWindow.postMessage({ alola: 'go', y: 700 }, o); setTimeout(() => no(new Error('no answer')), 3000); })`); assert.equal(Math.round(y), 700); await step(p, 'the preview keeps its place');
  const reach = await p.eval(`fetch('${new URL(at).origin}/').then(() => 'read', () => 'refused')`); assert.equal(reach, 'refused');

  await p.click('#stb'); await p.click('text=Ready for readers'); await p.key('Escape'); await p.key('s', { mod: CMD }); await p.until("!location.hash.includes('/_')"); await step(p, 'the post is ready');
  await p.eval("void (location.hash = '#/settings')"); await p.until("document.querySelector('#app h1')");
  await p.eval("void (location.hash = '#/where')"); await p.click('text=Into a folder'); await p.click('text=Choose a folder'); await p.until("document.querySelector('dialog .folders')"); for (let i = 0; !await p.eval("[...document.querySelectorAll('dialog .folders button')].some(b => b.textContent.startsWith('out'))"); i++) { assert.ok(i < 5); await p.click('dialog .folders button'); await wait(200); } await p.click('text=out'); await p.until("document.querySelector('dialog .soft').textContent.endsWith('out')"); await p.click('text=Use this folder'); await p.until("document.querySelector('.where-out')?.textContent.endsWith('out')");
  await p.click('#testb'); await p.until("document.querySelector('#tested').textContent.includes('It works')", 'the test', 10000); await step(p, 'the folder for the finished site is right');
  await p.eval("void (location.hash = '#/publish')"); await p.until("document.querySelector('#pub h1') && !document.querySelector('#pub .loading')", 'the plan', 20000); await step(p, 'what would change: ' + await p.eval("document.querySelector('#pub h1').textContent"));
  assert.deepEqual(fs.readdirSync(out), []); await p.click('.go'); await p.until(`${text}.includes('is online') || ${text}.includes('are online') || /out now|published/i.test(${text})`, 'the end', 20000); await wait(300); assert.ok(!/out now/i.test(await p.eval(text)), 'nothing is out yet'); await step(p, 'published');
  const site = all(out), pages = Object.values(site).filter(t => t.includes('We saw <em>nothing</em>')); assert.ok(site['index.html'] && pages.length); assert.ok(!pages[0].includes('alola: "at"') && !pages[0].includes('127.0.0.1'), 'nothing of the preview goes along');

  /* A theme can do much, but it neither stops the writing nor gets what is typed. Its scripts run at full width only */
  const layout = path.join(blog, 'themes', fs.readdirSync(path.join(blog, 'themes'))[0], 'layout.twig'), whole = fs.readFileSync(layout, 'utf8'), body = "document.querySelector('#txt').value";
  const full = async on => { await p.click(`[data-place=${on ? 'full' : 'side'}]`); await wait(1200); };
  const evil = async (script, what, after) => {
    fs.writeFileSync(layout, whole.replace('</body>', () => `${script.startsWith('<') ? script : `<script>${script}</script>`}</body>`)); await p.eval("void (location.hash = '#/writing')"); await p.until(`${text}.includes('New post')`); await p.eval("void (location.hash = '#/write/about.md')"); await p.until("document.querySelector('#txt')"); if (await p.eval("document.querySelector('#pvb').getAttribute('aria-pressed')") !== 'true') await p.click('#pvb');
    await p.until("document.querySelector('.see iframe')"); await wait(1500); await p.eval("document.querySelector('#txt').focus()"); await wait(500); await after(); await step(p, 'a theme ' + what);
  };
  const types = async t => { const was = await p.eval(body); for (const c of t) await p.type(c); assert.equal((await p.eval(body)).length, was.length + t.length); await p.key('s', { mod: CMD }); await p.until(`${where}?.startsWith('Saved')`); assert.ok(fs.readFileSync(path.join(blog, 'content', 'about.md'), 'utf8').includes(t)); };
  await evil(GREEDY, 'can’t pull the focus', async () => { await focusStays(p, { hostile: true, done: process.env.EACH && (x => console.log('     ' + x)) }); await types('one'); });
  await evil("onclick=()=>{const w=open('about:blank','mine');parent.postMessage({opened:!!w},'*')};addEventListener('load',()=>parent.postMessage({ready:1},'*'))", 'has no way back from a window that it opens', async () => {
    await p.eval("void addEventListener('message', e => { if ('opened' in e.data) window.opened = e.data.opened; })"); await full(true); const [x, y] = await p.eval("(() => { const r = document.querySelector('.see iframe').getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2]; })()"); await p.tap(x, y); await p.until('window.opened !== undefined'); assert.equal(await p.eval('window.opened'), false); await p.call('Page.bringToFront'); await full(false); await p.eval("document.querySelector('#txt').focus()"); await types('zero');
  });
  await evil("setTimeout(()=>{const t=Date.now();while(Date.now()-t<12000);},1500)", 'that never ends doesn’t stop the page', async () => { await full(true); await wait(600); await full(false); await p.eval("document.querySelector('#txt').focus()"); const t = Date.now(); await types('two'); assert.ok(Date.now() - t < 3000, `${Date.now() - t} ms`); });
  await evil("for(let i=0;i<180;i++)document.cookie='b'+i+'='+'x'.repeat(4000)+';path=/;max-age=9999999'", 'can’t lock anybody out with cookies', async () => { await full(true); await full(false); await p.eval("document.querySelector('#txt').focus()"); await types('three'); });
  await p.goto(app.url.replace('#', '?again#')); await p.until(`${text}.includes('Fog')`); fs.writeFileSync(layout, whole);

  assert.deepEqual(p.errors.filter(e => !/allow-scripts and allow-same-origin/.test(e) && !(e.includes(`'${new URL(at).origin}/'`) && e.includes('connect-src'))), []); assert.ok(p.asked.every(u => /^(http:\/\/127\.0\.0\.1:|blob:|data:|about:)/.test(u)), p.asked.join(' '));
  /* Another start has another secret, and still knows the site */
  await app.stop(); app = await start(); await p.goto(app.url); await p.until(`${text}.includes('Fog')`); assert.ok((await p.eval(text)).includes('It is online once what is in there is on your web host.')); await step(p, 'the next start knows the blog, and says that it went to a folder');

  /* A site that has long been online by other means, with a theme that only has the name of a listed one */
  const old = path.join(home, 'Documents', 'old'), themes = path.join(old, 'themes'), change = (f, ...pairs) => { const at = path.join(old, f); let t = fs.readFileSync(at, 'utf8'); for (const [a, b] of pairs) { assert.ok(t.includes(a), `${f}: ${a}`); t = t.replaceAll(a, b); } fs.writeFileSync(at, t); };
  execFileSync(alola, ['new', old]); fs.cpSync(new URL('../../examples/journal/themes/silt', import.meta.url), path.join(themes, 'silt'), { recursive: true });
  for (const f of fs.readdirSync(path.join(themes, 'silt'), { recursive: true }).filter(f => f.endsWith('.twig'))) { const at = path.join(themes, 'silt', f); fs.writeFileSync(at, fs.readFileSync(at, 'utf8').replace(/\.wind\b/g, '.gust').replace(/\.icon\b/g, '.badge')); }
  fs.writeFileSync(path.join(themes, 'silt', 'feed.twig'), '{{ site_title }}'); change('config/config.yml', ['theme: slipway', 'theme: silt'], ['date_format: "%d.%m.%Y"', 'date_format: "%A, %-d %B"'], ['language: en\n', 'language: en-gb\n'], ['footer: Written by me, and made with Alola.', 'footer: [one, two]']);
  fs.writeFileSync(path.join(old, 'content', 'feed.md'), '---\nTitle: Feed\nTemplate: feed\nHidden: true\n---\n'); fs.writeFileSync(path.join(old, 'content', 'shut.md'), '---\nTitle: Shut away\nHidden: true\n---\n\nText.\n');
  const open = async folder => { await p.eval("void (location.hash = '#/start')"); await p.click('text=Choose a folder'); await p.until("document.querySelector('dialog .folders, dialog h2')"); for (let i = 0; !await p.eval(`[...document.querySelectorAll('dialog button')].some(b => b.textContent.startsWith('${folder}'))`); i++) { assert.ok(i < 6, 'no folder ' + folder); await p.click(await p.eval("[...document.querySelectorAll('dialog button')].some(b => b.textContent.startsWith('Documents'))") ? 'text=Documents' : await p.eval("[...document.querySelectorAll('dialog button')].some(b => b.textContent === 'Choose another folder')") ? 'text=Choose another folder' : 'text=One folder up'); await wait(200); } await p.click('text=' + folder); await p.click('text=Open it'); await p.until("location.hash === '#/writing' && document.querySelector('#sitename')"); await wait(400); };
  await open('old'); const list = await p.eval("document.querySelector('main').textContent"); assert.equal(list.split('Alola hasn’t published this site yet').length, 2, 'said once'); for (const no of ['goes out when you publish', 'Leaves the lists']) assert.ok(!list.includes(no), no); assert.ok(list.includes('Archived (1)')); assert.match(list, /7 more that fill themselves.*Feed/s); await step(p, 'before the first time, nothing is said of what is online');
  await p.click('text=Archived (1)'); await p.until(`${text}.includes('Shut away')`); assert.ok(!(await p.eval(text)).includes('Leaves the lists')); await step(p, 'a hidden page is archived');
  const shown = id => p.eval(`(() => { const s = document.querySelector('${id}'); return s.selectedOptions[0].textContent; })()`); await p.eval("void (location.hash = '#/settings')"); await p.until("document.querySelector('#s3')"); assert.equal(await shown('#s3'), 'Thursday, 24 December'); assert.equal(await shown('#s4'), 'English (United Kingdom)'); await step(p, 'dates and languages are in words');
  await p.eval("(() => { const s = document.querySelector('#s3'); s.value = ''; s.dispatchEvent(new Event('change', { bubbles: true })); })()"); for (let i = 0; fs.readFileSync(path.join(old, 'config', 'config.yml'), 'utf8').includes('date_format:'); i++) { assert.ok(i < 100, 'the line stays'); await wait(50); } assert.equal(await shown('#s3'), 'As the theme does it');
  const conf = () => fs.readFileSync(path.join(old, 'config', 'config.yml'), 'utf8'), stops = "document.querySelector('#stops').textContent"; fs.writeFileSync(path.join(old, 'content', 'film.md'), '---\nTitle: Film\n---\n\n<iframe src="https://www.video.example/1"></iframe>\n\n<p onclick="go()">x</p>\n');
  await p.click('#strict'); await p.until(`${stops}.includes('2 things would stop working')`); const said = await p.eval(stops); assert.ok(said.includes('another page from www.video.example') && said.includes('This can’t be allowed.') && said.includes('line 5'), said); assert.ok(!conf().includes('alola_security')); await step(p, 'what the strict setting would stop is shown first');
  await p.click('text=Allow'); await p.until(`${stops}.includes('One thing would')`); await p.click('text=Turn it on anyway'); for (let i = 0; !/strict: true/.test(conf()); i++) { assert.ok(i < 100, 'the setting isn’t written'); await wait(50); } assert.match(conf(), /alola_security:[^]*www\.video\.example/); await p.until("document.querySelector('#allowed li')"); await step(p, 'and is on with the name that is allowed');
  await p.click('text=Take out'); for (let i = 0; conf().includes('www.video.example'); i++) { assert.ok(i < 100, 'the name stays'); await wait(50); } await p.click('#strict'); for (let i = 0; /strict: true/.test(conf()); i++) { assert.ok(i < 100, 'it stays on'); await wait(50); } await step(p, 'and goes off again');
  await p.eval("void (location.hash = '#/look')"); await p.until("document.querySelector('#offers .offer')"); const offers = await p.eval("document.querySelector('#offers').textContent"); assert.ok(offers.includes('Footer') && offers.includes('The file has a list here.')); assert.ok(!offers.includes('Browser tab icon')); await p.until("document.querySelector('iframe') && !document.querySelector('iframe.next')"); await wait(1500); await step(p, 'a theme of its own offers what it reads');
  await p.eval("void (location.hash = '#/write/blog/first-post.md')"); await p.click('#bitb'); await p.until("document.querySelector('.offers .offer')"); const own = await p.eval("document.querySelector('.offers').textContent"); assert.ok(own.includes('Height of the water') && !own.includes('A line about the wind')); assert.ok((await p.eval(where)).includes('Not published with Alola yet')); await step(p, 'and so for a post');
} finally { await browser?.close(); await app?.stop(); fs.rmSync(home, { recursive: true, force: true }); }
