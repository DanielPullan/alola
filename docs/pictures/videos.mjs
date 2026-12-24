// Makes the two videos of the app for the README: node docs/pictures/videos.mjs target/release/alola-admin
//
// "new-site" makes a blog from nothing and publishes it. "own-editor" changes a post in another editor while the app is open.
// The app is the real program, used by clicks and keys, and each step is a real screenshot. The pointer, the words below and
// the window of the other editor are drawn by this script. What that editor saves is really written to the file.
// Needs Node 22 or later, Chrome (set CHROME if it isn't found) and `img2webp` of libwebp, on a Mac or Linux. With
// FRAMES=folder it leaves the single frames there.
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { browserIn, kB, run } from './tools.mjs';

const [admin] = process.argv.slice(2);
if (!admin) throw new Error('Usage: node docs/pictures/videos.mjs target/release/alola-admin');
const WIDTH = 1040, HEIGHT = 640, FOOT = 46, SCALE = 1.25, STEP = 80;
const wait = ms => new Promise(ok => setTimeout(ok, ms));

const TITLE = 'The seal has moved in';
const TEXT = 'There is a seal on the slipway. We looked at each other for a while.\n\nI have agreed to use the ladder.';
const ADDED = 'It has not said thank you.';

const STAGE = `<!DOCTYPE html><meta charset="utf-8"><style>
  *{box-sizing:border-box}body{margin:0;overflow:hidden;font-family:Seravek,"Avenir Next","Segoe UI",Ubuntu,Cantarell,"Noto Sans",sans-serif}
  #app{position:absolute;inset:0 auto auto 0;width:${WIDTH}px;height:${HEIGHT}px}
  #foot{position:absolute;z-index:4;top:${HEIGHT}px;left:0;right:0;height:${FOOT}px;background:#215264;color:#fff;font-size:21px;font-weight:600;display:flex;align-items:center;justify-content:center}
  #hand{position:absolute;z-index:3;left:0;top:0;width:26px;height:26px;filter:drop-shadow(0 1px 2px #0008)}
  #ring{position:absolute;z-index:2;width:40px;height:40px;margin:-20px;border-radius:50%;background:#a3195b55;border:2px solid #a3195b;visibility:hidden}
  #ed{position:absolute;z-index:1;left:70px;top:44px;width:900px;height:560px;border-radius:9px;overflow:hidden;background:#2a3038;color:#d6dbe2;box-shadow:0 18px 60px #000a;visibility:hidden;font:16px/27px ui-monospace,"SF Mono",Consolas,"DejaVu Sans Mono",monospace}
  #ed .bar{height:36px;background:#1f242a;display:flex;align-items:end;padding-left:222px}#ed .bar i{position:absolute;top:12px;width:12px;height:12px;border-radius:50%;background:#59636f}
  #ed .tab{background:#2a3038;border-radius:7px 7px 0 0;padding:3px 16px 0;height:30px;font-size:14px;line-height:24px}#ed .tab b{color:#e6b36a;margin-left:12px;font-weight:400}
  #ed .side{position:absolute;left:0;top:36px;bottom:0;width:222px;background:#22272e;padding:10px 0;font-size:14px;line-height:24px;color:#9aa5b1;white-space:pre}#ed .side div{padding-left:14px}#ed .side .on{background:#353d47;color:#fff}
  #ed .code{position:absolute;left:222px;top:46px;right:0}#ed .l{display:flex}#ed .n{width:46px;flex:none;text-align:right;padding-right:16px;color:#5f6b78}#ed .t{white-space:pre-wrap;padding-right:20px;min-height:27px}
  .k{color:#7fc1d6}.v{color:#e6b36a}.d{color:#76828f}.c{display:inline-block;width:2px;height:20px;margin:0 -1px -4px;background:#f3b54a}
</style><img id="app"><div id="ring"></div><svg id="hand" viewBox="0 0 26 26"><path d="M4 2v18l4.6-4.2 3 7 3.4-1.5-3-6.8H18z" fill="#17212b" stroke="#fff" stroke-width="1.6" stroke-linejoin="round"/></svg>
<div id="ed"><div class="bar"><i style="left:14px"></i><i style="left:34px"></i><i style="left:54px"></i><div class="tab"></div></div><div class="side"></div><div class="code"></div></div><div id="foot"></div>`;

async function film(dark) {
  const mode = dark ? 'dark' : 'light', home = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'alola-video-')));
  const blog = path.join(home, 'Documents', 'low-tide'), out = path.join(home, 'Documents', 'website');
  fs.mkdirSync(out, { recursive: true });
  let app, browser, seen;
  try {
    app = await run(admin, ['--no-browser'], { HOME: home, USERPROFILE: home, ALOLA_ADMIN_STATE: path.join(home, 'state') }, /#\w{64}/);
    browser = await browserIn(home, `--force-device-scale-factor=${SCALE}`);
    const p = await browser.page(), stage = await browser.page();
    const size = (page, width, height) => page.call('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 0, mobile: false });
    seen = p.shot;
    await size(p, WIDTH, HEIGHT);
    await size(stage, WIDTH, HEIGHT + FOOT);
    await p.dark(dark);
    await stage.eval(`document.open(), document.write(${JSON.stringify(STAGE)}), document.close()`);

    /* ---------- The film ---------- */
    let frames = [], stills = {}, hand = [620, 420];
    const set = code => stage.eval(`(() => { const $ = s => document.querySelector(s); ${code} })()`);
    const frame = async (ms = STEP) => {
      const { data } = await stage.call('Page.captureScreenshot', { format: 'png' }), last = frames.at(-1);
      if (last?.data === data) last.ms += ms; else frames.push({ data, ms });
    };
    const look = async () => {
      const { data } = await p.call('Page.captureScreenshot', { format: 'png' });
      await stage.eval(`(async () => { const i = document.querySelector('#app'); i.src = 'data:image/png;base64,${data}'; await i.decode(); })()`);
    };
    const show = async (ms = STEP) => { await look(); await frame(ms); };
    const say = text => set(`$('#foot').textContent = ${JSON.stringify(text)}`);
    const place = ([x, y]) => set(`$('#hand').style.transform = 'translate(${x - 4}px,${y - 2}px)'; $('#ring').style.left = '${x}px'; $('#ring').style.top = '${y}px'`);
    const move = async to => {
      const from = hand, far = Math.hypot(to[0] - from[0], to[1] - from[1]), n = Math.max(4, Math.min(9, Math.round(far / 65)));
      for (let i = 1; i <= n; i++) { const t = i / n, e = t * t * (3 - 2 * t); hand = [from[0] + (to[0] - from[0]) * e, from[1] + (to[1] - from[1]) * e].map(Math.round); await place(hand); await frame(50); }
    };
    const find = s => s.startsWith('#') || s.startsWith('.') ? `document.querySelector(${JSON.stringify(s)})`
      : `[...document.querySelectorAll('button,a,label,summary')].filter(e => e.checkVisibility() && (!document.querySelector('dialog[open]') || e.closest('dialog'))).find(e => e.textContent.trim().startsWith(${JSON.stringify(s)}))`;
    /* Scrolls to it as a wheel would, goes there and clicks */
    const click = async (s, after = 500) => {
      await p.until(`!!(${find(s)})`, s, 20000);
      const way = await p.eval(`(() => { const r = ${find(s)}.getBoundingClientRect(); return r.top >= 60 && r.bottom <= innerHeight - 8 ? 0 : Math.round(r.top + r.height / 2 - innerHeight * .55); })()`);
      if (way) for (let i = 1, was = 0; i <= 8; i++) { const t = i / 8, e = Math.round(way * t * t * (3 - 2 * t)); await p.eval(`scrollBy({ top: ${e - was}, behavior: 'instant' })`); was = e; if (i === 8) await wait(500); await show(70); }
      const [x, y] = await p.eval(`(() => { const r = ${find(s)}.getBoundingClientRect(); return [r.x + Math.min(r.width / 2, 150), r.y + r.height / 2].map(Math.round); })()`);
      await move([x, y]);
      await p.call('Input.dispatchMouseEvent', { type: 'mouseMoved', x, y });
      await wait(60);
      await set(`$('#ring').style.visibility = 'visible'`);
      await show(170);
      for (const type of ['mousePressed', 'mouseReleased']) await p.call('Input.dispatchMouseEvent', { type, x, y, button: 'left', clickCount: 1 });
      await set(`$('#ring').style.visibility = 'hidden'`);
      await wait(after);
      if (after) await look();
    };
    const type = async text => {
      const parts = text.match(/\n+|.{1,2}/g);
      for (const [i, part] of parts.entries()) { await p.type(part); await wait(20); await show(/[.,\n]/.test(part) ? 200 : 60 + (i * 37) % 40); }
    };
    const drawn = async () => { await p.until("document.querySelector('iframe') && !document.querySelector('iframe.next')", 'the preview', 30000); await wait(900); };
    const until = (what, ms = 30000) => p.until(`document.querySelector('#app').innerText.includes(${JSON.stringify(what)})`, what, ms);
    const save = (name, small) => {
      const folder = fs.mkdtempSync(path.join(home, 'frames-')), args = ['-loop', '0', '-min_size'];
      frames.forEach(({ data, ms }, i) => { const file = path.join(folder, `${String(i).padStart(4, '0')}.png`); fs.writeFileSync(file, Buffer.from(data, 'base64')); args.push('-d', String(ms), '-lossy', '-q', String(small), '-m', '4', file); });
      const file = path.join(import.meta.dirname, `${name}-${mode}.webp`);
      execFileSync('img2webp', [...args, '-o', file], { stdio: 'ignore' });
      fs.writeFileSync(path.join(import.meta.dirname, `${name}-still-${mode}.webp`), Buffer.from(stills[name], 'base64'));
      console.log(`${kB(file)}, ${frames.length} frames, ${(frames.reduce((sum, f) => sum + f.ms, 0) / 1000).toFixed(1)} s`);
      if (process.env.FRAMES) { const to = path.join(process.env.FRAMES, `${name}-${mode}`); fs.rmSync(to, { recursive: true, force: true }); fs.cpSync(folder, to, { recursive: true }); fs.writeFileSync(path.join(to, 'times.txt'), frames.map(f => f.ms).join('\n')); }
      frames = [];
    };
    const still = async name => { stills[name] = (await stage.call('Page.captureScreenshot', { format: 'webp', quality: 84 })).data; };

    /* ---------- A site from nothing ---------- */
    await p.goto(app.said.match(/http:\S+/)[0]);
    await until('Make a new blog');
    await wait(400);
    await say('Give your blog a name');
    await place(hand);
    await show(1100);
    await click('#nn', 150);
    await type('Low tide');
    await click('Make the blog', 0);
    await until('New post');
    /* The app would get this theme from GitHub. From here, it is the one of this very version, and no internet is needed. */
    fs.cpSync(new URL('../../themes/moonlight', import.meta.url), path.join(blog, 'themes', 'moonlight'), { recursive: true, filter: f => !f.endsWith('screenshot.jpg') });
    fs.copyFileSync(new URL('../../LICENSE', import.meta.url), path.join(blog, 'themes', 'moonlight', 'LICENSE'));
    /* An address, so that the page before publishing doesn't say what is missing without one */
    const config = path.join(blog, 'config', 'config.yml'), before = fs.readFileSync(config, 'utf8');
    fs.writeFileSync(config, before.replace(/^#? ?base_url:.*$/m, '').trimEnd() + '\nbase_url: https://low-tide.example/\n');
    await wait(500);
    await say('It is a folder of text files, and ready to write in');
    await show(1700);

    await click('New post', 0);
    await p.until("!!document.querySelector('#ttl')");
    await wait(500);
    await say('Write a post');
    await p.eval("document.querySelector('#ttl').focus()");
    await show(400);
    await type(TITLE);
    await click('#txt', 150);
    await type(TEXT);
    await show(500);
    await say('See the real page beside your text');
    await click('#pvb', 300);
    await drawn();
    await show(2300);
    await still('new-site');

    await say('Say that it is ready for readers');
    await click('#stb', 300);
    await show(700);
    await click('Ready for readers', 300);
    await show(500);
    await p.key('Escape');
    await click('#svb', 0);
    await p.until("document.querySelector('#where').textContent.startsWith('Saved')");
    await wait(400);
    await show(600);
    await click('Writing', 0);
    await until('New post');
    await wait(400);

    await say('Try another theme on your own posts');
    await show(400);
    await click('Look', 0);
    await until('Theme options');
    await drawn();
    await show(600);
    await click('Try Moonlight', 0);
    await p.until("[...document.querySelectorAll('button')].some(b => b.textContent.startsWith('Use Moonlight'))", 'the theme', 30000);
    await drawn();
    await show(1900);
    await click('Use Moonlight', 0);
    await until('Your theme now');
    await drawn();
    await show(1100);
    await click('#toast button:last-child', 200);

    await say('Publish: to your server, to GitHub or into a folder');
    await click('Publish', 0);
    await until('Set it up');
    await wait(400);
    await show(500);
    await click('Set it up', 0);
    await until('Where should your site go?');
    await wait(400);
    await show(600);
    await click('Into a folder', 300);
    await show(300);
    /* The list of folders starts at the one that was open last. Here that is Documents, as the home of this film has no nice name. */
    await p.eval(`import('/state.js').then(({ S }) => { S.app.last_in = ${JSON.stringify(path.dirname(blog))}; })`);
    await click('Choose a folder', 400);
    await show(350);
    await click('website', 400);
    await show(300);
    await click('Use this folder', 400);
    await show(300);
    await click('#testb', 0);
    await wait(1200);
    await show(600);
    await click('Publish', 0);
    await until('Make the files');
    await wait(400);
    await show(1200);
    await click('Make the files', 0);
    await until('The files are ready');
    await wait(1200);
    await say('Done. Your web host only gets the finished pages');
    await show(3200);
    save('new-site', 64);

    /* ---------- The same post in another editor ---------- */
    const file = path.join(blog, 'content', 'blog', 'the-seal-has-moved-in.md');
    await p.eval("void (location.hash = '#/write/blog/the-seal-has-moved-in.md')");
    await p.until("!!document.querySelector('#txt')");
    await drawn();
    await say('A post that is open in the app');
    hand = [560, 470];
    await place(hand);
    await show(1200);
    const esc = t => t.replace(/&/g, '&amp;').replace(/</g, '&lt;');
    const editor = async (text, dirty, caret) => {
      let head = 0;
      const lines = text.trimEnd().split('\n').map((line, i, all) => {
        const at = caret && i === all.length - 1 ? '<span class="c"></span>' : '';
        if (line === '---') { head++; return `<span class="d">---</span>${at}`; }
        const m = head === 1 && line.match(/^(\w+:)(.*)$/);
        return (m ? `<span class="k">${m[1]}</span><span class="v">${esc(m[2])}</span>` : esc(line)) + at;
      });
      const side = [['low-tide'], ...fs.readdirSync(blog).filter(f => !f.startsWith('.')).sort().flatMap(f => f !== 'content' ? [['  ▸ ' + f]] : [['  ▾ content'], ['    ▾ blog'],
        ...fs.readdirSync(path.join(blog, 'content/blog')).sort().map(n => ['      ' + (n.length > 19 ? n.slice(0, 18) + '…' : n), n === path.basename(file)])])];
      await set(`$('#ed .tab').innerHTML = ${JSON.stringify(path.basename(file) + (dirty ? '<b>●</b>' : ''))};
        $('#ed .side').innerHTML = ${JSON.stringify(side.map(([t, on]) => `<div class="${on ? 'on' : ''}">${esc(t)}</div>`).join(''))};
        $('#ed .code').innerHTML = ${JSON.stringify(lines.map((l, i) => `<div class="l"><span class="n">${i + 1}</span><span class="t">${l}</span></div>`).join(''))}`);
    };
    const slide = async (from, to) => {
      await set("$('#ed').style.visibility = 'visible'");
      for (let i = 1; i <= 8; i++) { const t = i / 8, e = t * t * (3 - 2 * t); await set(`$('#ed').style.transform = 'translateY(${Math.round(from + (to - from) * e)}px)'`); await frame(50); }
    };
    let text = fs.readFileSync(file, 'utf8');
    await editor(text, false, true);
    await set("$('#hand').style.visibility = 'hidden'");
    await say('Or in your own editor: it is a text file');
    await slide(HEIGHT, 0);
    await frame(1500);
    text = text.trimEnd() + '\n\n';
    for (const part of ADDED.match(/.{1,2}/g)) { text += part; await editor(text, true, true); await frame(90); }
    await frame(500);
    await still('own-editor');
    fs.writeFileSync(file, text + '\n');
    await editor(text, false, true);
    await say('Save it there');
    await frame(1300);
    await slide(0, HEIGHT);
    await set("$('#ed').style.visibility = 'hidden'; $('#hand').style.visibility = 'visible'");
    /* What a browser says when one comes back to its window. The app looks at the file then. */
    await p.eval("void dispatchEvent(new Event('focus'))");
    await p.until(`document.querySelector('#txt').value.includes(${JSON.stringify(ADDED)})`, 'the new sentence');
    await wait(400);
    await drawn();
    await say('The app has it too, in the text and on the page');
    await show(2400);
    await click('#toast button', 200);
    await move([780, 430]);
    for (let i = 0; i < 6; i++) { await p.call('Input.dispatchMouseEvent', { type: 'mouseWheel', x: 780, y: 430, deltaX: 0, deltaY: 50 }); await wait(200); await show(60); }
    await wait(300);
    await show(3000);
    save('own-editor', 68);
    if (p.errors.length) console.log(p.errors.join('\n'));
  } catch (e) {
    if (process.env.FRAMES && seen) await seen(path.join(process.env.FRAMES, 'trouble.png')).catch(() => {});
    throw e;
  } finally {
    await browser?.close();
    await app?.stop();
    fs.rmSync(home, { recursive: true, force: true });
  }
}
await film(false);
if (!process.env.ONLY_LIGHT) await film(true);
