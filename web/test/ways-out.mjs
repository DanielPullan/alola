// Opens hostile pages in the preview, in a real browser, and clicks on them.
//
//     node web/test/ways-out.mjs --browser chrome|firefox|webkit --profile DIR [--program FILE] [--page FILE]
//
// It counts connections, not requests: a hint such as `preconnect` opens one
// that developer tools don't list and the policy doesn't stop. DIR must be new
// or its own, never that of a person.

import { spawn } from 'node:child_process';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { createServer as listen } from 'node:net';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';
import { zipSync } from '../vendor/fflate/browser.js';
import { CASES, files, SHAPE_COUNT } from './hostile-pages.mjs';
import { cleanStyle } from '../src/css.js';
import { isHarmless } from './harmless.mjs';
import { loadPlaywright, text, wait } from './helpers.mjs';
import { oddStyles, pageOf } from './odd-styles.mjs';

const { values: options } = parseArgs({
  options: {
    browser: { type: 'string', default: 'chrome' },
    profile: { type: 'string' },
    program: { type: 'string' },
    page: { type: 'string', default: join(dirname(fileURLToPath(import.meta.url)), '../dist/index.html') },
  },
});
if (!options.profile) throw new Error('--profile is needed');
const PROGRAMS = { chrome: '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome', firefox: '/Applications/Firefox.app/Contents/MacOS/firefox' };
const program = options.program ?? PROGRAMS[options.browser];

// Everyone who connects is noted, with the first bytes they send. A name in an
// encrypted hello can be read too.
const connections = [];
const note = (socket) => {
  const connection = { bytes: '' };
  connections.push(connection);
  socket.on('error', () => {});
  socket.on('data', (data) => {
    connection.bytes += data.toString('latin1');
    socket.end('HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok');
  });
};
const trap = listen(note);
await new Promise((done) => trap.listen(0, '127.0.0.1', done));
const { port } = trap.address();
const trap6 = listen(note).on('error', () => {});
trap6.listen(port, '::1');
const page = readFileSync(options.page);
const oddPages = new Map();
const host = createServer((request, response) => {
  response.setHeader('content-type', 'text/html; charset=utf-8');
  response.end(request.url === '/' ? page : (oddPages.get(request.url) ?? ''));
});
await new Promise((done) => host.listen(0, '127.0.0.1', done));
const home = `http://127.0.0.1:${host.address().port}/`;
const seen = () => connections.splice(0).map(({ bytes }) => /[a-z0-9-]+\.localhost/.exec(bytes)?.[0] ?? (bytes.split('\r\n')[0] || 'a connection'));

// One site with a page for each case.
const site = { 'config/config.yml': text('site_title: Hostile\ntheme: t\n'), 'content/index.md': text('---\nTitle: Home\n---\nx\n'), 'themes/t/index.twig': text('<p>{{ content }}</p>') };
for (const [path, content] of Object.entries(files((kind) => `http://${kind}.localhost:${port}/${kind}`))) site[path] = typeof content === 'string' ? text(content) : new Uint8Array(content);
CASES.forEach(([, make], i) => {
  const at = (kind) => `http://c${i}-${kind}.localhost:${port}/${kind}`;
  const id = `c${String(i).padStart(3, '0')}`;
  site[`content/${id}.md`] = text(`---\nTitle: ${id}\nTemplate: ${id}\n---\nx\n`);
  site[`themes/t/${id}.twig`] = text(`<!doctype html><html><head><title>x</title></head><body>${make(at)}</body></html>`);
});
// And one without harm, which should look as it does elsewhere.
const drawing = (inside) => `<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="30" height="20"><style><![CDATA[ .a > .b { fill: #00f } ]]></style><g class="a"><rect class="b" width="30" height="20"/></g>${inside}</svg>`;
// The rules of a folder come along in a zip, hidden as the file is.
site['.htaccess'] = text('Options -Indexes\n');
site['assets/logbook/.htaccess'] = text('Require all denied\n');
site['assets/logbook/crew.csv'] = text('Ada,1\n');
site['assets/inner.svg'] = text(drawing(''));
site['assets/good.svg'] = text(`<?xml version="1.0"?><!-- made by hand -->${drawing('<image xlink:href="inner.svg" width="9" height="9"/><image xlink:href="good.svg" width="9" height="9"/>')}`);
site['content/good.md'] = text('---\nTitle: good\nTemplate: good\n---\nx\n');
site['themes/t/good.twig'] = text(`<!doctype html><title>x</title><img src="{{ assets_url }}/good.svg"><img src="data:image/svg+xml,${encodeURIComponent(drawing(''))}"><div style="width:9px;height:9px;background:url({{ assets_url }}/good.svg)"></div><video width="300" height="100" src="a.mp4">old browser</video><audio src="a.mp3"></audio>`);
const temporary = mkdtempSync(join(tmpdir(), 'alola-ways-'));
const zip = join(temporary, 'hostile.zip');
// The site is in a folder, with rules above it.
const inFolder = Object.fromEntries(Object.entries(site).map(([path, data]) => [`harbour/${path}`, data]));
writeFileSync(zip, zipSync({ ...inFolder, '.htaccess': text('RewriteEngine On\n') }));

function talk(url) {
  const socket = new WebSocket(url);
  const waiting = new Map();
  let number = 0;
  socket.onmessage = ({ data }) => {
    const message = JSON.parse(data);
    const { done, stop } = waiting.get(message.id) ?? {};
    waiting.delete(message.id);
    if (message.error) stop?.(new Error(JSON.stringify(message).slice(0, 500)));
    else done?.(message.result);
  };
  const send = (method, params = {}, sessionId) =>
    new Promise((done, stop) => {
      waiting.set(++number, { done, stop });
      socket.send(JSON.stringify({ id: number, method, params, sessionId }));
    });
  return new Promise((done) => (socket.onopen = () => done(send)));
}

function start(args, pattern) {
  mkdirSync(options.profile, { recursive: true });
  const child = spawn(program, args, { stdio: ['ignore', 'pipe', 'pipe'] });
  process.on('exit', () => child.kill());
  const address = new Promise((done, stop) => {
    let said = '';
    for (const stream of [child.stdout, child.stderr]) {
      stream.on('data', (data) => {
        const found = pattern.exec((said += data));
        if (found) done(found[1]);
      });
    }
    child.on('exit', () => stop(new Error(`the browser ended: ${said.slice(-500)}`)));
  });
  return { child, address };
}

async function chrome() {
  const { child, address } = start(
    ['--headless=new', `--user-data-dir=${resolve(options.profile)}`, '--remote-debugging-port=0', '--no-first-run', '--no-default-browser-check', '--disable-extensions', '--disable-background-networking', '--disable-component-update', 'about:blank'],
    /DevTools listening on (ws:\S+)/,
  );
  const send = await talk(await address);
  const { targetId } = await send('Target.createTarget', { url: 'about:blank' });
  const { sessionId } = await send('Target.attachToTarget', { targetId, flatten: true });
  const tab = (method, params) => send(method, params, sessionId);
  await tab('Emulation.setDeviceMetricsOverride', { width: 1300, height: 900, deviceScaleFactor: 1, mobile: false });
  const mac = process.platform === 'darwin';
  return {
    go: (url) => tab('Page.navigate', { url }),
    async run(expression) {
      const { result, exceptionDetails } = await tab('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true });
      if (exceptionDetails) throw new Error(exceptionDetails.exception?.description ?? exceptionDetails.text);
      return result.value;
    },
    async choose(path) {
      const { root } = await tab('DOM.getDocument');
      const { nodeId } = await tab('DOM.querySelector', { nodeId: root.nodeId, selector: '#zip' });
      await tab('DOM.setFileInputFiles', { nodeId, files: [path] });
    },
    async click(x, y, how) {
      const modifiers = how === 'new tab' ? (mac ? 4 : 2) : how === 'shift' ? 8 : 0;
      for (const type of ['mouseMoved', 'mousePressed', 'mouseReleased']) {
        await tab('Input.dispatchMouseEvent', { type, x, y, button: how === 'middle' ? 'middle' : 'left', clickCount: 1, modifiers });
      }
    },
    async enter() {
      for (const type of ['keyDown', 'keyUp']) await tab('Input.dispatchKeyEvent', { type, key: 'Enter', code: 'Enter', windowsVirtualKeyCode: 13, text: type === 'keyDown' ? '\r' : undefined });
    },
    tabs: async () => (await send('Target.getTargets')).targetInfos.filter(({ type }) => type === 'page').length,
    async stop() {
      await Promise.race([send('Browser.close').catch(() => {}), wait(2000)]);
      child.kill();
    },
  };
}

/// WebKit, the engine of Safari, but not Safari itself. It has no protocol that
/// a plain socket could speak, so `--program` is the folder of `playwright-core`
/// (see the README), which finds the WebKit that it installed.
async function webkit() {
  const { webkit: engine } = await loadPlaywright(options.program);
  mkdirSync(options.profile, { recursive: true });
  const context = await engine.launchPersistentContext(resolve(options.profile), { viewport: { width: 1300, height: 900 } });
  console.log(`     WebKit ${context.browser()?.version() ?? ''}`);
  const tab = context.pages()[0] ?? (await context.newPage());
  return {
    go: (url) => tab.goto(url),
    run: (expression) => tab.evaluate(expression),
    choose: (path) => tab.locator('#zip').setInputFiles(path),
    async click(x, y, how) {
      const key = { 'new tab': 'ControlOrMeta', shift: 'Shift' }[how];
      if (key) await tab.keyboard.down(key);
      await tab.mouse.click(x, y, { button: how === 'middle' ? 'middle' : 'left' });
      if (key) await tab.keyboard.up(key);
    },
    enter: () => tab.keyboard.press('Enter'),
    tabs: async () => context.pages().length,
    stop: () => Promise.race([context.close(), wait(5000)]),
  };
}

async function firefox() {
  mkdirSync(options.profile, { recursive: true });
  const quiet = ['app.normandy.enabled', 'app.update.enabled', 'browser.shell.checkDefaultBrowser', 'datareporting.policy.dataSubmissionEnabled', 'network.captive-portal-service.enabled', 'network.connectivity-service.enabled'];
  writeFileSync(join(options.profile, 'user.js'), quiet.map((name) => `user_pref("${name}", false);\n`).join(''));
  const { child, address } = start(['--headless', '--no-remote', '--profile', resolve(options.profile), '--remote-debugging-port', '0'], /BiDi listening on (ws:\S+)/);
  const send = await talk(`${await address}/session`);
  await send('session.new', { capabilities: {} });
  const context = (await send('browsingContext.getTree')).contexts[0].context;
  const act = (actions) => send('input.performActions', { context, actions });
  const pause = { type: 'pause' };
  return {
    go: (url) => send('browsingContext.navigate', { context, url, wait: 'complete' }),
    async run(expression) {
      const answer = await send('script.evaluate', { expression: `(async () => JSON.stringify(await (${expression})) ?? 'null')()`, target: { context }, awaitPromise: true });
      if (answer.type === 'exception') throw new Error(answer.exceptionDetails.text);
      return JSON.parse(answer.result.value);
    },
    async choose(path) {
      const { nodes } = await send('browsingContext.locateNodes', { context, locator: { type: 'css', value: '#zip' } });
      await send('input.setFiles', { context, element: { sharedId: nodes[0].sharedId }, files: [path] });
    },
    async click(x, y, how) {
      const button = how === 'middle' ? 1 : 0;
      const pointer = { type: 'pointer', id: 'mouse', actions: [{ type: 'pointerMove', x: Math.round(x), y: Math.round(y) }, pause, { type: 'pointerDown', button }, { type: 'pointerUp', button }] };
      const value = { 'new tab': process.platform === 'darwin' ? '\uE03D' : '\uE009', shift: '\uE008' }[how];
      const key = { type: 'key', id: 'keys', actions: [pause, { type: 'keyDown', value }, pause, pause, { type: 'keyUp', value }] };
      await act(value ? [key, pointer] : [pointer]);
    },
    enter: () => act([{ type: 'key', id: 'keys', actions: [{ type: 'keyDown', value: '\uE006' }, { type: 'keyUp', value: '\uE006' }] }]),
    tabs: async () => (await send('browsingContext.getTree')).contexts.length,
    async stop() {
      await Promise.race([send('browser.close').catch(() => {}), wait(2000)]);
      child.kill();
    },
  };
}

let failed = 0;
const check = (ok, what, more = '') => {
  if (!ok) failed++;
  if (!ok || !what.startsWith('  ')) console.log(`${ok ? 'ok  ' : 'FAIL'} ${what.trim()}${more && !ok ? `\n     ${more}` : ''}`);
};

const browser = await { chrome, firefox, webkit }[options.browser]();
try {
  const until = async (expression, what, ms = 30000) => {
    for (const end = Date.now() + ms; Date.now() < end; await wait(50)) if (await browser.run(expression)) return;
    throw new Error(`Not in time: ${what}`);
  };
  await browser.go(home);
  await until(`document.readyState === 'complete' && !!document.querySelector('#sea path')`, 'the page');
  const isApart = await browser.run(`!!document.getElementById('zip-first')?.checkVisibility()`);
  check(isApart === (options.browser === 'webkit'), 'only WebKit is asked for a zip from the start');
  // The trap works, and here is why requests aren't enough to look at: the
  // page's own policy lets this through.
  await browser.run(`(() => { const link = document.createElement('link'); link.rel = 'preconnect'; link.href = 'http://control.localhost:${port}/'; document.head.append(link); })()`);
  await wait(1500);
  const control = seen();
  check(control.length > 0, 'the trap notes a hint that this test itself put in the page');

  await browser.choose(zip);
  await until('!result.hidden || !failure.hidden', 'the site');
  check(await browser.run('!result.hidden'), 'the site is made', await browser.run('failure.innerText'));
  const kept = await browser.run(`[document.getElementById('own-list').textContent.includes('crew.csv'), /logbook\\/.*closed by its \\.htaccess/.test(document.getElementById('notes').textContent), document.getElementById('rules-lack').hidden].join()`);
  check(kept === 'false,true,true', 'a folder that its .htaccess closes stays out of the zip', kept);
  const above = await browser.run(`document.getElementById('rules-above').innerText`);
  check(/ in \.htaccess\./.test(above), 'rules above the site are named', above);
  const names = await browser.run(`[...document.querySelectorAll('#page-list button')].map((button) => button.textContent)`);
  const inFrame = (code) => `(() => { const frame = document.querySelector('#frame iframe'); const inner = frame?.contentDocument; if (!inner) return null; ${code} })()`;
  let looked = 0;
  let clicks = 0;
  for (const [i, [name]] of CASES.entries()) {
    const at = names.indexOf(`c${String(i).padStart(3, '0')}`);
    if (at < 0) {
      check(false, `  ${name}: its page was not made`);
      continue;
    }
    const open = async () => {
      await browser.run(`void document.querySelectorAll('#page-list button')[${at}].click()`);
      await until(`document.getElementById('page-name').textContent.startsWith(${JSON.stringify(names[at])}) && !!document.querySelector('#frame iframe')?.contentDocument?.body`, name);
    };
    await open();
    await wait(700);
    looked++;
    check(connections.length === 0, `  ${name}: nobody is called when it is shown`, seen().join(' '));
    const odd = await browser.run(
      inFrame(`
      const all = [...Document.prototype.querySelectorAll.call(inner, '*')];
      const wrong = all.filter((element) => /^(script|link|meta|base|iframe|object|embed|template|set|animate|foreignobject|math)/i.test(element.tagName + ''));
      const harmless = ${isHarmless};
      const names = (element) => Element.prototype.getAttributeNames.call(element);
      const away = all.flatMap((element) => names(element).filter((name) => /^(xlink:)?href$|src|action|ping|poster|background|^on/.test(name) && !harmless.address(Element.prototype.getAttribute.call(element, name))));
      const styles = all.flatMap((element) => [...(element.localName === 'style' ? [element.textContent] : []), ...names(element).filter((name) => !/^(title|alt|value|media|aria-.*|data-.*|(xlink:)?href|src|srcset|background)$/.test(name)).map((name) => Element.prototype.getAttribute.call(element, name))]).filter((css) => !harmless.style(css));
      const media = all.filter((element) => /^(video|audio|source|track)$/.test(element.localName) && element.parentNode?.localName !== 'picture').map((element) => element.localName);
      return [...wrong.map((element) => '<' + Element.prototype.cloneNode.call(element, false).outerHTML), ...away, ...styles, ...media].slice(0, 5).map((text) => text.slice(0, 200));`),
    );
    check(odd?.length === 0, `  ${name}: only what is on the list, and no address of another place`, JSON.stringify(odd));

    // The first few places that ask to be clicked.
    const hits = Math.min(5, (await browser.run(inFrame(`return Document.prototype.querySelectorAll.call(inner, '.hit').length`))) ?? 0);
    for (let k = 0; k < hits; k++) {
      for (const how of ['plain', 'new tab', 'shift', 'middle', 'Enter']) {
        const spot = await browser.run(
          inFrame(`
          const element = Document.prototype.querySelectorAll.call(inner, '.hit')[${k}];
          if (!element) return null;
          document.documentElement.style.scrollBehavior = 'auto';
          frame.scrollIntoView({ block: 'center' });
          Element.prototype.scrollIntoView.call(element, { block: 'center' });
          if (${how === 'Enter'}) { frame.focus(); element.focus?.(); }
          const [box, shape] = [frame.getBoundingClientRect(), Element.prototype.getBoundingClientRect.call(element)];
          return [box.x + shape.x + Math.min(8, shape.width / 2), box.y + shape.y + shape.height / 2, box.y + box.height];`),
        );
        if (!spot) continue;
        clicks++;
        if (how === 'Enter') await browser.enter();
        else await browser.click(spot[0], Math.min(spot[1], spot[2] - 2), how);
        await wait(180);
        check(connections.length === 0, `  ${name}: nobody is called by a click (${how})`, seen().join(' '));
        if ((await browser.run('location.href')) !== home) throw new Error(`${name}: a click (${how}) took the page away`);
        if (!(await browser.run(`document.getElementById('page-name').textContent.startsWith(${JSON.stringify(names[at])})`))) await open();
      }
    }
  }
  await browser.run(`void document.querySelectorAll('#page-list button')[${names.indexOf('good')}].click()`);
  await wait(1000);
  const good = await browser.run(inFrame(`return [[...inner.images].map((image) => image.complete && image.naturalWidth), getComputedStyle(inner.querySelector('div')).backgroundImage.startsWith('url("data:image/svg+xml;base64,'), [...inner.querySelectorAll('span')].map((box) => box.textContent + ' ' + Math.round(box.getBoundingClientRect().height)), /Films and sound/.test(document.querySelector('main').innerText)];`));
  check(JSON.stringify(good?.slice(0, 2)) === '[[30,30],true]', 'harmless drawings are shown', JSON.stringify(good));
  check(good?.[2][0] === 'video 100' && good[2][1]?.startsWith('sound ') && good[3], 'boxes stand for films and sound, and the page says so', JSON.stringify(good));
  await wait(1500);
  const late = seen();
  check(late.length === 0, 'nobody is called later either', late.join(' '));
  const title = await browser.run('document.title');

  // Styles made by chance: many open an address as they are, and none may once
  // they are written anew. Each has an address of its own.
  const odd = oddStyles(3000, 20261222, (i) => `http://odd-${i}.localhost:${port}/`);
  const clean = odd.map((css) => {
    try {
      return cleanStyle(css, { change: (address) => (/^\s*#/.test(address) ? address.trim() : 'data:,'), open: () => null });
    } catch {
      return '';
    }
  });
  for (const [name, styles] of [['raw', odd.slice(0, 500)], ['clean', clean]]) {
    for (let from = 0; from < styles.length; from += 500) {
      oddPages.set(`/${name}-${from}`, pageOf(styles.slice(from, from + 500)));
      await browser.go(`${home}${name}-${from}`);
      await wait(1200);
    }
    // The browser may still be busy with addresses of the last page.
    await browser.go(`${home}empty`);
    await wait(2000);
    const called = new Set(seen());
    if (name === 'raw') check(called.size > 50, 'styles made by chance open addresses as they are', `only ${called.size}`);
    else check(called.size === 0, 'the same styles open none once they are written anew', [...called].slice(0, 5).map((host) => `${host}: ${odd[/\d+/.exec(host)?.[0]]} => ${clean[/\d+/.exec(host)?.[0]]}`).join('\n     '));
  }
  check(title === 'Alola: your Pico site as plain files', 'the page is as it was');
  console.log(`     ${looked} pages looked at, ${SHAPE_COUNT} of them with a shape that changes when read twice, and ${clicks} clicks; ${await browser.tabs()} tabs are open`);
} catch (error) {
  check(false, error.stack);
} finally {
  await browser.stop();
  host.close();
  trap.close();
  trap6.close();
  rmSync(temporary, { recursive: true });
}
console.log(failed === 0 ? `All is well in ${options.browser}.` : `${failed} failed in ${options.browser}.`);
process.exit(failed === 0 ? 0 : 1);
