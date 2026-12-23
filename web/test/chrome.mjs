// A headless Chrome for browser.mjs.

import { spawn } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { listZip } from '../src/zip-read.js';
import { wait } from './helpers.mjs';

export async function startChrome(options, log) {
  const chrome = spawn(
    options.chrome,
    [
      '--headless=new',
      `--user-data-dir=${resolve(options.profile)}`,
      '--remote-debugging-port=0',
      '--no-first-run',
      '--no-default-browser-check',
      '--disable-extensions',
      '--disable-background-networking',
      '--disable-component-update',
      'about:blank',
    ],
    { stdio: ['ignore', 'ignore', 'pipe'] },
  );
  const socket = await new Promise((done, stop) => {
    let text = '';
    chrome.stderr.on('data', (data) => {
      const found = /DevTools listening on (ws:\S+)/.exec((text += data));
      if (found) done(new WebSocket(found[1]));
    });
    chrome.on('exit', () => stop(new Error(`Chrome ended: ${text}`)));
  });
  await new Promise((done) => (socket.onopen = done));

  const waiting = new Map();
  let number = 0;
  socket.onmessage = ({ data }) => {
    const message = JSON.parse(data);
    if (message.id) {
      const { done, stop } = waiting.get(message.id);
      waiting.delete(message.id);
      if (message.error) stop(new Error(JSON.stringify(message.error)));
      else done(message.result);
    } else {
      take(message);
      if (message.method === 'Target.attachedToTarget' && message.params.waitingForDebugger) begin(message.params);
    }
  };
  const send = (method, params = {}, sessionId) =>
    new Promise((done, stop) => {
      waiting.set(++number, { done, stop });
      socket.send(JSON.stringify({ id: number, method, params, sessionId }));
    });

  function take({ method, params, sessionId }) {
    if (method === 'Network.requestWillBeSent') log.push({ kind: 'request', url: params.request.url, text: `${params.type} ${params.request.url}` });
    else if (method === 'Runtime.exceptionThrown') log.push({ kind: 'fault', tab: sessionId, text: JSON.stringify(params) });
    else if (method === 'Log.entryAdded') log.push({ kind: 'complaint', tab: sessionId, text: params.entry.text });
  }

  /// The worker that the page starts is watched too.
  async function begin({ sessionId }) {
    send('Network.enable', {}, sessionId).catch(() => {});
    send('Runtime.enable', {}, sessionId).catch(() => {});
    await send('Runtime.runIfWaitingForDebugger', {}, sessionId).catch(() => {});
  }

  async function open(url, { width = 1440, height = 900, dark = false, mobile = false, still = true } = {}) {
    const { targetId } = await send('Target.createTarget', { url: 'about:blank' });
    const { sessionId } = await send('Target.attachToTarget', { targetId, flatten: true });
    const tab = (method, params) => send(method, params, sessionId);
    await Promise.all(['Page', 'Network', 'Runtime', 'DOM', 'Log'].map((domain) => tab(`${domain}.enable`)));
    await tab('Target.setAutoAttach', { autoAttach: true, waitForDebuggerOnStart: true, flatten: true });
    await tab('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile });
    await tab('Emulation.setEmulatedMedia', {
      features: [
        { name: 'prefers-color-scheme', value: dark ? 'dark' : 'light' },
        { name: 'prefers-reduced-motion', value: still ? 'reduce' : 'no-preference' },
      ],
    });
    const run = async (expression) => {
      const { result, exceptionDetails } = await tab('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true });
      if (exceptionDetails) throw new Error(`${expression.slice(0, 80)}: ${exceptionDetails.exception?.description ?? exceptionDetails.text}`);
      return result.value;
    };
    const until = async (expression, what, ms = 60000) => {
      for (const end = Date.now() + ms; Date.now() < end; await wait(50)) if (await run(expression)) return;
      throw new Error(`Not in time: ${what}`);
    };
    await tab('Page.navigate', { url });
    await until(`document.readyState === 'complete' && !!document.querySelector('#sea path')`, `the page at ${url}`);
    const choose = async (id, files) => {
      const { root } = await tab('DOM.getDocument');
      const { nodeId } = await tab('DOM.querySelector', { nodeId: root.nodeId, selector: `#${id}` });
      await tab('DOM.setFileInputFiles', { nodeId, files });
    };
    const drop = async (files, items = []) => {
      const { x, y } = await run(`(() => { const box = landing.getBoundingClientRect(); return { x: box.x + box.width / 2, y: box.y + box.height / 2 }; })()`);
      for (const type of ['dragEnter', 'dragOver', 'drop']) await tab('Input.dispatchDragEvent', { type, x, y, data: { items, files, dragOperationsMask: 1 } });
      await wait(50);
    };
    /// The names in the zip that the button saves.
    const save = async (folder, name) => {
      mkdirSync(folder, { recursive: true });
      await send('Browser.setDownloadBehavior', { behavior: 'allow', downloadPath: folder });
      await run(`document.getElementById('download').click()`);
      for (let i = 0; i < 100 && !existsSync(join(folder, name)); i++) await wait(50);
      return existsSync(join(folder, name)) ? [...listZip(new Uint8Array(readFileSync(join(folder, name)))).files.keys()] : [];
    };
    const shot = async (name, whole = false, clip = undefined) => {
      const { data } = await tab('Page.captureScreenshot', { format: 'png', captureBeyondViewport: whole, clip: clip && { ...clip, scale: 5 } });
      writeFileSync(join(options.shots, `${name}.png`), Buffer.from(data, 'base64'));
    };
    const settle = () => until(`!result.hidden || !failure.hidden`, 'a result');
    const enter = async () => {
      for (const type of ['keyDown', 'keyUp']) await tab('Input.dispatchKeyEvent', { type, key: 'Enter', code: 'Enter', windowsVirtualKeyCode: 13, text: type === 'keyDown' ? '\r' : undefined });
    };
    const size = (width, height) => tab('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: false });
    const goOffline = () => tab('Network.emulateNetworkConditions', { offline: true, latency: 0, downloadThroughput: 0, uploadThroughput: 0 });
    /// The seconds that the page has been at work.
    const work = async () => {
      await tab('Performance.enable');
      return (await tab('Performance.getMetrics')).metrics.find(({ name }) => name === 'TaskDuration').value;
    };
    return { run, until, choose, drop, save, shot, settle, enter, size, goOffline, work, id: sessionId, close: () => send('Target.closeTarget', { targetId }) };
  }

  return { open, stop: () => send('Browser.close').catch(() => {}) };
}
