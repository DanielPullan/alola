// A newer version that somebody starts by hand while an older one runs: node admin/ui-test/takeover.mjs ALOLA OLD NEW
// All three are programs: `alola`, and `alola-admin` in two versions. OLD can be one that is out. By hand, as it needs both.
import { execFileSync, spawn } from 'node:child_process';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { chrome, wait } from './chrome.mjs';

const [alola, old, newer] = process.argv.slice(2).map(f => path.resolve(f)), says = f => execFileSync(f, ['--version'], { encoding: 'utf8' }).trim().split(' ').pop();
const home = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'alola-admin-takeover-'))), blogs = ['boats', 'trains'].map(n => path.join(home, n)), state = path.join(home, 'state');
for (const b of blogs) execFileSync(alola, ['new', b]);
const env = { ...process.env, HOME: home, ALOLA_ADMIN_STATE: state }, running = () => JSON.parse(fs.readFileSync(path.join(state, 'running.json'), 'utf8')), all = [];
const start = f => { const c = spawn(f, ['--no-browser'], { env, stdio: 'ignore' }); all.push(c); c.over = new Promise(ok => { c.on('exit', ok); }); return c; };
const until = async (f, what) => { for (let i = 0; ; i++) { try { if (f()) return; } catch { /* not yet */ } assert.ok(i < 400, what); await wait(50); } };
const address = (f, blog) => execFileSync(f, ['--no-browser', '--folder', blog], { env, encoding: 'utf8' }).match(/http:\S+/)[0];

let browser;
try {
  const first = start(old); await until(() => running().process === first.pid, 'the old one doesn’t start'); const { host } = running();
  browser = await chrome(); const text = "document.querySelector('#app').innerText", pages = [];
  for (const b of blogs) { const p = await browser.page(); await p.size(1300); await p.goto(address(old, b)); await p.until(`${text}.includes('New post')`); pages.push(p); }
  const [p, q] = pages; await p.eval("void (location.hash = '#/write/index.md')"); await p.until("document.querySelector('#txt')"); await p.eval("(() => { const t = document.querySelector('#txt'); t.focus(); t.setSelectionRange(t.value.length, t.value.length); })()"); await p.type(' NOT SAVED');
  const began = Date.now(), second = start(newer); assert.equal(await first.over, 0); await until(() => running().process === second.pid, 'the new one doesn’t go on'); const took = Date.now() - began; assert.equal(running().host, host);
  await p.type(' MORE'); await p.key('s', { mod: process.platform === 'darwin' ? 4 : 2 }); await p.until("document.querySelector('#where').textContent.startsWith('Saved')");
  assert.ok(fs.readFileSync(path.join(blogs[0], 'content/index.md'), 'utf8').trimEnd().endsWith(' NOT SAVED MORE'));
  await q.eval("void (location.hash = '#/write/index.md')"); await q.until("document.querySelector('#txt')"); assert.ok(!(await q.eval("document.querySelector('#txt').value")).includes('SAVED'));
  const r = await browser.page(); await r.goto(address(newer, blogs[1])); await r.until(`${text}.includes('New post')`); await r.eval("void (location.hash = '#/settings')"); await r.until(`${text}.includes('You have version ${says(newer)}.')`);
  /* And never the other way round */
  execFileSync(old, ['--no-browser'], { env }); assert.equal(running().process, second.pid);
  console.log(`${says(old)} to ${says(newer)} in ${took / 1000} s, with two sites and a text that wasn’t saved`);
} finally { await browser?.close(); for (const c of all) c.kill(); await Promise.all(all.map(c => c.over)); fs.rmSync(home, { recursive: true, force: true }); }
