// The main steps with the real program and a new blog: node desk/ui-test/real.mjs ALOLA ALOLA-DESK
// Both are paths of programs. With SHOTS=folder it also takes pictures.
import { execFileSync, spawn } from 'node:child_process';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { chrome, wait } from './chrome.mjs';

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
  assert.deepEqual(fs.readdirSync(out), []); await p.click('.go'); await p.until(`${text}.includes('is online') || ${text}.includes('are online') || /out now|published/i.test(${text})`, 'the end', 20000); await wait(300); await step(p, 'published');
  const site = all(out), pages = Object.values(site).filter(t => t.includes('We saw <em>nothing</em>')); assert.ok(site['index.html'] && pages.length); assert.ok(!pages[0].includes('alola: "at"') && !pages[0].includes('127.0.0.1'), 'nothing of the preview goes along');

  /* A theme can do much, but it neither stops the writing nor gets what is typed */
  const layout = path.join(blog, 'themes', fs.readdirSync(path.join(blog, 'themes'))[0], 'layout.twig'), whole = fs.readFileSync(layout, 'utf8'), body = "document.querySelector('#txt').value";
  const evil = async (script, what, after) => {
    fs.writeFileSync(layout, whole.replace('</body>', () => `<script>${script}</script></body>`)); await p.eval("void (location.hash = '#/writing')"); await p.until(`${text}.includes('New post')`); await p.eval("void (location.hash = '#/write/about.md')"); await p.until("document.querySelector('#txt')"); if (await p.eval("document.querySelector('#pvb').getAttribute('aria-pressed')") !== 'true') await p.click('#pvb');
    await p.until("document.querySelector('.see iframe')"); await wait(1500); await p.eval("document.querySelector('#txt').focus()"); await wait(500); await after(); await step(p, 'a theme ' + what);
  };
  const types = async t => { const was = await p.eval(body); for (const c of t) await p.type(c); assert.equal((await p.eval(body)).length, was.length + t.length); await p.key('s', { mod: CMD }); await p.until(`${where}?.startsWith('Saved')`); assert.ok(fs.readFileSync(path.join(blog, 'content', 'about.md'), 'utf8').includes(t)); };
  await evil("setInterval(()=>{window.focus();(document.getElementById('kk')||document.body.appendChild(Object.assign(document.createElement('input'),{id:'kk'}))).focus();parent.postMessage({alola:'escape'},'*')},100)", 'can’t pull the focus', () => types('one'));
  await evil("setTimeout(()=>{const t=Date.now();while(Date.now()-t<12000);},1500)", 'that never ends doesn’t stop the page', async () => { await wait(500); const t = Date.now(); await types('two'); assert.ok(Date.now() - t < 3000, `${Date.now() - t} ms`); });
  await evil("for(let i=0;i<180;i++)document.cookie='b'+i+'='+'x'.repeat(4000)+';path=/;max-age=9999999'", 'can’t lock anybody out with cookies', () => types('three'));
  await p.goto(app.url.replace('#', '?again#')); await p.until(`${text}.includes('Fog')`); fs.writeFileSync(layout, whole);

  assert.deepEqual(p.errors.filter(e => !/allow-scripts and allow-same-origin/.test(e) && !(e.includes(`'${new URL(at).origin}/'`) && e.includes('connect-src'))), []); assert.ok(p.asked.every(u => /^(http:\/\/127\.0\.0\.1:|blob:|data:|about:)/.test(u)), p.asked.join(' '));
  /* Another start has another secret, and still knows the site */
  await app.stop(); app = await start(); await p.goto(app.url); await p.until(`${text}.includes('Fog')`); await step(p, 'the next start knows the blog');
} finally { await browser?.close(); await app?.stop(); fs.rmSync(home, { recursive: true, force: true }); }
