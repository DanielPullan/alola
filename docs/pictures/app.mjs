// Makes the pictures of the app in this folder anew, from the real program and an example site:
//
//     cargo build --locked --release --workspace
//     node docs/pictures/app.mjs target/release/alola-desk [NAME...]
//
// With names, such as `app-writing`, only those. It needs Node 22 or later and Chrome (set CHROME if it isn't found),
// on a Mac or Linux.
// All of it happens in a temporary folder that is the program's home for that time, so no picture shows a real path.
import { spawn } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';

const [desk, ...names] = process.argv.slice(2);
if (!desk) throw new Error('Say where the program alola-desk is.');
const top = path.join(import.meta.dirname, '..', '..');
const home = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'alola-pictures-')));
const documents = path.join(home, 'Documents');
const blog = path.join(documents, 'slack-water');
const out = path.join(documents, 'website');
const entries = path.join(blog, 'content', 'entries');

const day = days => {
  const date = new Date();
  date.setDate(date.getDate() + days);
  return `${date.getFullYear()}-${String(date.getMonth() + 1).padStart(2, '0')}-${String(date.getDate()).padStart(2, '0')}`;
};
/* Three pixels for two, so that text is sharp on good screens. The preview is a process of its own, which only follows
   what Chrome is started with. */
const real = [process.env.CHROME, '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome', '/usr/bin/google-chrome', '/usr/bin/chromium'].find(file => file && fs.existsSync(file));
if (!real) throw new Error('No Chrome found. Set CHROME.');
process.env.CHROME = path.join(home, 'chrome');
fs.writeFileSync(process.env.CHROME, `#!/bin/sh\nexec "${real}" --force-device-scale-factor=1.5 --hide-scrollbars "$@"\n`, { mode: 0o755 });
const { chrome, wait } = await import('../../desk/ui-test/chrome.mjs');

const entry = (title, date, about, tide, text) =>
  `---\nTitle: ${title}\nDescription: ${about}\nDate: ${date}\nTemplate: post\ntide: ${tide}\nturning: half past nine\nwind: West, a little\n---\n\n${text}\n`;

const HERON = `Somebody has been standing on my landing stage at night. I know because he leaves footprints, and *three toes* is not a boot.

This morning I got up early to have it out with him. He was there. So was the tide, halfway up the staff and in no hurry.

## What he does

- He looks at the water.
- He looks at me.
- He goes back to the water, which is **more interesting**.

> Nobody ever got rich standing still, said the ferryman. The heron had a fish by then.
`;

/* An invented journal that is online, with a few things that aren't */
function makeBlog() {
  fs.cpSync(path.join(top, 'examples', 'journal'), blog, { recursive: true });
  fs.rmSync(path.join(blog, 'README.md'));
  fs.mkdirSync(out);
  const config = path.join(blog, 'config', 'config.yml');
  const text = fs.readFileSync(config, 'utf8');
  fs.writeFileSync(config, `${text}\nbase_url: https://slack-water.example/\ndate_format: "%-d %B %Y"\nalola_plugins: [ScheduledPosts]\n`);
}
function writeMore() {
  const heron = path.join(entries, '_the-heron-pays-no-rent.md');
  fs.writeFileSync(heron, entry('The heron pays no rent', day(0), 'A lodger on the landing stage, and what he thinks of me.', 1.9, HERON));
  fs.writeFileSync(path.join(entries, '_a-bell-without-a-buoy.md'), entry('A bell without a buoy', day(-3), 'Heard twice, seen never.', 2.6, 'It rang again last night, from where there is nothing to ring.'));
  fs.writeFileSync(path.join(entries, 'the-longest-low-water.md'), entry('The longest low water', day(9), 'You could walk to the other side. I nearly did.', 0.3, 'The river went out this morning and forgot to come back.'));
  /* What was written last stands at the top */
  const hour = Date.now() / 1000 - 3600;
  for (const name of ['_a-bell-without-a-buoy.md', 'the-longest-low-water.md']) fs.utimesSync(path.join(entries, name), hour, hour);
  const old = path.join(entries, 'the-staff.md');
  fs.appendFileSync(old, '\nThe paint is dry now.\n');
}

async function start() {
  const env = { ...process.env, HOME: home, USERPROFILE: home, ALOLA_DESK_STATE: path.join(home, 'state') };
  const proc = spawn(path.resolve(desk), ['--no-browser', '--folder', blog], { env, stdio: ['ignore', 'pipe', 'inherit'] });
  let said = '';
  proc.stdout.on('data', part => { said += part; });
  for (let i = 0; !/#\w{64}/.test(said); i++) {
    if (i > 200 || proc.exitCode !== null) throw new Error('The program doesn’t start.');
    await wait(50);
  }
  return { url: said.match(/http:\S+/)[0], stop: () => new Promise(ok => { proc.once('exit', ok); proc.kill(); }) };
}

let app, browser;
try {
  makeBlog();
  app = await start();
  browser = await chrome();
  const p = await browser.page();
  const go = async to => { await p.eval(`void (location.hash = '#/${to}')`); await wait(600); };
  const text = "document.querySelector('#app').innerText";
  const drawn = () => p.until("document.querySelector('iframe') && !document.querySelector('iframe.next')", 'the preview', 20000);
  const size = (width, height) => p.call('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 0, mobile: false });
  /* WebP, as it is by far the smallest for this */
  const shot = async (name, width, height) => {
    if (names.length && !names.includes(name)) return;
    await size(width, height);
    for (const dark of [false, true]) {
      await p.dark(dark);
      await wait(1200);
      const { data } = await p.call('Page.captureScreenshot', { format: 'webp', quality: 82 });
      const file = path.join(import.meta.dirname, `${name}-${dark ? 'dark' : 'light'}.webp`);
      fs.writeFileSync(file, Buffer.from(data, 'base64'));
      console.log(`${path.basename(file)}: ${Math.round(fs.statSync(file).size / 1024)} kB`);
    }
    await p.dark(false);
  };

  await size(1280, 800);
  await p.dark(false);
  await p.goto(app.url);
  await p.until(`${text}.includes('New post')`);

  /* The first publishing, into a folder */
  await p.eval(`(async () => {
    const { send, post, get } = await import('/api.js'), rest = ms => new Promise(ok => setTimeout(ok, ms));
    await send('publish', { way: 'folder', folder: ${JSON.stringify(out)}, address: 'https://slack-water.example/' });
    const plan = await post('publish/plan', {});
    await post('publish/go', { id: plan.id, hand: 'stop' });
    for (let i = 0; i < 200; i++) { const { state, trouble } = await get('publish/progress'); if (state === 'done') return; if (state === 'failed') throw new Error(trouble.error); await rest(50); }
    throw new Error('It never ended.');
  })()`);
  writeMore();
  await p.goto(app.url.replace('/#', '/?again#'));
  await p.until(`${text}.includes('The heron pays no rent')`);

  await shot('app-list', 1200, 812);

  await go('write/entries/_the-heron-pays-no-rent.md');
  await p.until("document.querySelector('#txt')");
  await p.click('#pvb');
  await drawn();
  await shot('app-writing', 1340, 838);

  await go('look');
  await drawn();
  await shot('app-look', 1200, 800);

  if (p.errors.length) console.log(p.errors.join('\n'));
} finally {
  await browser?.close();
  await app?.stop();
  fs.rmSync(home, { recursive: true, force: true });
}
