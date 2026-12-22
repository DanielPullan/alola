// Pictures of a page: node shoot.mjs dorset.html out.png 1920 1080 2 [#day] [seconds] [css to press]
import { spawn } from 'node:child_process';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
export async function open(width, height, dense, extra = []) {
  const profile = mkdtempSync(`${here}/profile-`);
  const chrome = spawn('/Applications/Google Chrome.app/Contents/MacOS/Google Chrome', ['--headless=new', `--user-data-dir=${profile}`, '--remote-debugging-pipe', '--no-first-run', '--disable-background-networking', '--disable-component-update', '--disable-sync', '--no-default-browser-check', '--use-mock-keychain', `--window-size=${width},${height}`, ...extra, 'about:blank'], { stdio: ['ignore', 'ignore', 'ignore', 'pipe', 'pipe'] });
  let [id, rest] = [0, ''];
  const waiting = new Map();
  chrome.stdio[4].on('data', (data) => {
    rest += data;
    const parts = rest.split('\0');
    rest = parts.pop();
    for (const part of parts) {
      const message = JSON.parse(part);
      if (message.id) waiting.get(message.id)?.(message.result ?? message);
      else browser.events.push(message);
    }
  });
  const send = (method, params = {}, sessionId) => new Promise((done) => {
    waiting.set(++id, done);
    chrome.stdio[3].write(`${JSON.stringify({ id, method, params, sessionId })}\0`);
  });
  const browser = { events: [], pid: chrome.pid };
  const { targetId } = await send('Target.createTarget', { url: 'about:blank' });
  const { sessionId } = await send('Target.attachToTarget', { targetId, flatten: true });
  browser.root = send;
  browser.send = (method, params) => send(method, params, sessionId);
  await browser.send('Page.enable');
  await browser.send('Runtime.enable');
  await browser.send('Network.enable');
  await browser.send('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: dense, mobile: false });
  browser.run = async (code) => (await browser.send('Runtime.evaluate', { expression: code, returnByValue: true, awaitPromise: true })).result?.value;
  browser.go = async (file, hash = '') => { await browser.send('Page.navigate', { url: `file://${resolve(file)}${hash}` }); await browser.wait(1.5); };
  browser.wait = (seconds) => new Promise((done) => setTimeout(done, seconds * 1000));
  browser.key = (key, code) => browser.send('Input.dispatchKeyEvent', { type: 'keyDown', key, code: code ?? `Key${key.toUpperCase()}`, text: key });
  browser.picture = async (file, clip) => writeFileSync(file, Buffer.from((await browser.send('Page.captureScreenshot', { format: 'png', ...(clip && { clip }) })).data, 'base64'));
  browser.close = async () => {
    const gone = new Promise((done) => chrome.on('exit', done));
    send('Browser.close');
    await gone;
    rmSync(profile, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 });
  };
  return browser;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const [file, out, width, height, dense, hash = '', seconds = 1, key] = process.argv.slice(2);
  const browser = await open(+width, +height, +dense);
  await browser.go(file, hash);
  await browser.wait(+seconds);
  if (key) { await browser.key(key); await browser.wait(0.3); }
  await browser.picture(out);
  for (const event of browser.events) {
    if (event.method === 'Runtime.exceptionThrown') console.log(JSON.stringify(event.params.exceptionDetails).slice(0, 600));
    if (event.method === 'Network.requestWillBeSent') console.log('request', event.params.request.url.slice(0, 80));
  }
  await browser.close();
}
