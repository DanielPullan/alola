// An update from its beginning to its end, with real archives: node admin/ui-test/update.mjs ALOLA OLD NEW [BROKEN]
// ALOLA is the path of that program, and the others are archives of the app that scripts/release.py made, each with a higher
// version than the one before. OLD can be one that is out: so it is tried before each release. BROKEN has a program that says its version and does nothing else. For a Mac or Linux. By hand,
// as it needs programs of two versions.
import { execFileSync, spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import http from 'node:http';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { chrome, wait } from './chrome.mjs';

const [alola, old, ...newer] = process.argv.slice(2).map(f => path.resolve(f)), MAC = process.platform === 'darwin', SHOTS = process.env.SHOTS;
const versionOf = f => /-(\d+\.\d+\.\d+)-/.exec(path.basename(f))[1], real = f => fs.realpathSync(f);
const home = real(fs.mkdtempSync(path.join(os.tmpdir(), 'alola-admin-update-'))), apps = path.join(home, 'Applications'), bin = path.join(home, 'bin'), blog = path.join(home, 'boats');
for (const d of [apps, bin]) fs.mkdirSync(d);
execFileSync(alola, ['new', blog]);

/* What stands for GitHub: a server on this computer, and a curl that leads there. The program itself can't be told to go elsewhere. */
let release = '';
const github = http.createServer(async (q, r) => {
  const [, version, file] = /^\/download\/v([\d.]+)\/(.+)$/.exec(q.url) || [];
  if (q.url === '/latest') { r.writeHead(302, { Location: `/tag/v${versionOf(release)}` }); return r.end(); }
  if (version !== versionOf(release)) { r.writeHead(404); return r.end(); }
  const bytes = fs.readFileSync(release); if (file !== 'SHA256SUMS') await wait(1500); r.end(file === 'SHA256SUMS' ? `${createHash('sha256').update(bytes).digest('hex')}  ${path.basename(release)}\n` : bytes);
});
await new Promise(ok => { github.listen(0, '127.0.0.1', ok); });
const near = `http://127.0.0.1:${github.address().port}/`, far = 'https://github.com/DanielPullan/alola/releases/', curl = execFileSync('sh', ['-c', 'command -v curl'], { encoding: 'utf8' }).trim();
fs.writeFileSync(path.join(bin, 'curl'), `#!/bin/sh\nsed 's|${far}|${near}|' > "${home}/asked.$$"\ncase "$*" in *--head*) '${curl}' "$@" --proto '=http' < "${home}/asked.$$" | sed 's|${near}|${far}|';; *) exec '${curl}' "$@" --proto '=http' < "${home}/asked.$$";; esac\n`, { mode: 0o755 });

const env = { ...process.env, HOME: home, PATH: `${bin}:${process.env.PATH}`, ALOLA_ADMIN_STATE: path.join(home, 'state') };
execFileSync('tar', ['-x', ...(MAC ? [] : ['-z']), '-f', old, '-C', home]);
const unpacked = path.join(home, path.basename(old).replace(/\.(zip|tar\.gz)$/, '')), what = MAC ? 'Alola Admin.app' : 'alola-admin', place = path.join(apps, what), program = MAC ? path.join(place, 'Contents/MacOS/alola-admin') : place;
fs.renameSync(path.join(unpacked, what), place);
const running = () => JSON.parse(fs.readFileSync(path.join(home, 'state', 'running.json'), 'utf8')), says = () => execFileSync(program, ['--version'], { encoding: 'utf8' }).trim();
const isAlive = id => { try { process.kill(id, 0); return true; } catch { return false; } };
const until = async (f, what) => { for (let i = 0; ; i++) { try { if (f()) return; } catch { /* not yet */ } assert.ok(i < 400, what); await wait(50); } };

let browser, first; const ids = new Set();
try {
  first = MAC ? spawn('open', ['-n', '-g', place, '--args', '--no-browser'], { env, stdio: 'ignore' }) : spawn(program, ['--no-browser'], { env, stdio: 'ignore' });
  await until(() => running().process, 'the app doesn’t start'); ids.add(running().process);
  // A second start says an address that works once.
  const address = () => execFileSync(program, ['--no-browser', '--folder', blog], { env, encoding: 'utf8' }).match(/http:\S+/)[0];
  browser = await chrome(); const p = await browser.page(), other = await browser.page(); await p.size(1300); await p.goto(address()); await other.goto(address());
  const news = "document.querySelector('#news')?.textContent", text = "document.querySelector('#app').innerText", h1 = "document.querySelector('h1')?.textContent";
  await p.until(`${text}.includes('New post')`); await other.until(`${text}.includes('New post')`);
  for (const [at, archive] of newer.entries()) {
    const broken = at === 1, before = says(), was = running(), to = versionOf(archive); release = archive;
    await p.eval("void (location.hash = '#/settings')"); await p.click('text=Look for a new version now'); await p.until(`${news}?.startsWith('Alola Admin ${to} is out.')`); if (SHOTS) await p.shot(path.join(SHOTS, `update-${at}-out.png`));
    const start = Date.now(); await p.click('#upb');
    if (!broken) {
      /* Somebody goes on writing meanwhile */
      await p.eval("void (location.hash = '#/write/index.md')"); await p.until("document.querySelector('#txt')"); await p.eval("(() => { const t = document.querySelector('#txt'); t.focus(); t.setSelectionRange(t.value.length, t.value.length); })()"); await p.type(' NOT SAVED');
      await p.until(`${h1} === 'Alola is starting again'`, 'it starts again', 60e3); await p.click('text=Bring them back'); await p.until("document.querySelector('#txt').value.endsWith(' NOT SAVED')");
      assert.equal(await p.eval('location.hash'), '#/write/index.md'); assert.ok(!fs.readFileSync(path.join(blog, 'content/index.md'), 'utf8').includes('NOT SAVED')); await p.key('s', { mod: MAC ? 4 : 2 }); await p.until("document.querySelector('#where').textContent.startsWith('Saved')"); assert.ok(fs.readFileSync(path.join(blog, 'content/index.md'), 'utf8').includes('NOT SAVED'));
      assert.equal(says(), `alola-admin ${to}`); assert.equal(running().host, was.host); assert.notEqual(running().process, was.process); if (MAC) await until(() => !isAlive(was.process), 'the old one still runs');
      await other.eval("void dispatchEvent(new Event('focus'))"); await other.eval("void (location.hash = '#/settings')"); await other.until(`${text}.includes('You have version ${to}.')`);
    } else {
      await p.until(`${news}?.includes('you still have the old one')`, 'the old one is back', 90e3); if (SHOTS) await p.shot(path.join(SHOTS, `update-${at}-back.png`));
      assert.equal(says(), before); assert.equal(running().host, was.host); assert.equal(running().process, was.process); assert.ok(await p.eval(`${text}.includes('You have version')`));
    }
    await until(() => fs.readdirSync(apps).length === 1, 'something is left'); ids.add(running().process); assert.deepEqual(fs.readdirSync(apps), [what]); assert.ok(!fs.existsSync(path.join(home, 'state', 'taking-over.json')));
    if (MAC) { execFileSync('codesign', ['--verify', '--strict', '--deep', place]); const marks = execFileSync('xattr', ['-r', place], { encoding: 'utf8' }); assert.ok(!marks.includes('quarantine'), marks); }
    assert.deepEqual(p.errors.filter(e => !/Failed to load|ERR_/.test(e)), []);
    console.log(`ok   ${broken ? `${to} doesn’t start, so it is ${before} again` : `${before} is now ${to}`}, after ${((Date.now() - start) / 1000).toFixed(1)} s`);
  }
  /* Somebody else takes the address while a version that doesn't start is tried: the old one goes on at another */
  if (newer.length > 1) {
    const was = running(), thief = http.createServer((q, r) => r.end()), take = setInterval(() => { if (!thief.listening) thief.listen(+was.host.split(':')[1], '127.0.0.1'); }, 5); thief.on('error', () => {});
    await p.click('text=Look for a new version now'); await p.click('#upb'); await until(() => running().host !== was.host, 'it doesn’t go on'); clearInterval(take); thief.close(); assert.equal(running().process, was.process);
    await p.goto(address()); await p.until(`${text}.includes('New post')`); console.log('ok   it goes on at another address');
  }
  /* On Linux the first program waits for the others, and passes on that they are to end */
  if (MAC) { await p.eval("void (location.hash = '#/settings')"); await p.until(`${h1} === 'Settings'`); await p.click('.site'); await p.click('text=Quit Alola'); await p.until(`${h1} === 'Alola has ended'`); } else process.kill(first.pid);
  await until(() => [...ids].every(id => !isAlive(id)), 'it doesn’t end'); console.log('ok   it ends');
} finally {
  await browser?.close(); github.close(); for (const id of ids) if (isAlive(id)) process.kill(id);
  await wait(500); fs.rmSync(home, { recursive: true, force: true, maxRetries: 5 });
}
