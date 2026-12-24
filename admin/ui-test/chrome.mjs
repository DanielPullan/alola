// Drives a headless Chrome of its own over its debugging port, with a new profile that is thrown away afterwards.
import { spawn } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';

const PATHS = [process.env.CHROME, '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome', '/usr/bin/google-chrome', '/usr/bin/chromium'].filter(Boolean);
export const wait = ms => new Promise(ok => setTimeout(ok, ms));
export async function chrome() {
  const profile = fs.mkdtempSync(path.join(os.tmpdir(), 'alola-admin-test-')), bin = PATHS.find(p => fs.existsSync(p)); if (!bin) throw new Error('No Chrome found. Set CHROME.');
  const proc = spawn(bin, ['--headless=new', '--remote-debugging-port=0', `--user-data-dir=${profile}`, '--no-first-run', '--no-default-browser-check', '--disable-background-networking', '--disable-component-update', '--disable-sync', '--disable-extensions', '--disable-backgrounding-occluded-windows', '--disable-renderer-backgrounding', '--disable-background-timer-throttling', '--disable-features=CalculateNativeWinOcclusion,MacWebContentsOcclusion', '--password-store=basic', '--use-mock-keychain', '--host-resolver-rules=MAP * ~NOTFOUND , EXCLUDE 127.0.0.1', 'about:blank'], { stdio: ['ignore', 'ignore', 'pipe'] });
  let said = ''; proc.stderr.on('data', d => { said = (said + d).slice(-2000); }); proc.on('error', e => { said += e; });
  const file = path.join(profile, 'DevToolsActivePort'); const ready = () => fs.existsSync(file) && fs.readFileSync(file, 'utf8').includes('\n');
  // The first start on a fresh machine of GitHub takes about ten seconds.
  for (let i = 0; i < 600 && !ready() && proc.exitCode === null && !proc.signalCode; i++) await wait(100);
  if (!ready()) { proc.kill(); throw new Error(`Chrome didn't start (${proc.exitCode ?? proc.signalCode ?? 'no answer for a minute'}): ${said}`); }
  const [port, where] = fs.readFileSync(file, 'utf8').split('\n'), ws = new WebSocket(`ws://127.0.0.1:${port}${where}`); await new Promise((ok, no) => { ws.onopen = ok; ws.onerror = no; });
  let n = 0; const open = new Map(), on = new Map();
  ws.onmessage = m => { const d = JSON.parse(m.data); if (d.id) { const [ok, no] = open.get(d.id); open.delete(d.id); if (d.error) no(new Error(d.error.message)); else ok(d.result); } else on.get(d.sessionId)?.(d); };
  const send = (method, params = {}, sessionId) => new Promise((ok, no) => { const id = ++n, late = setTimeout(() => { open.delete(id); no(new Error('No answer from Chrome to ' + method)); }, 60000); open.set(id, [v => { clearTimeout(late); ok(v); }, e => { clearTimeout(late); no(e); }]); ws.send(JSON.stringify({ id: n, method, params, sessionId })); });
  async function page() {
    const { browserContextId } = await send('Target.createBrowserContext'), { targetId } = await send('Target.createTarget', { url: 'about:blank', browserContextId }), { sessionId } = await send('Target.attachToTarget', { targetId, flatten: true });
    const p = { errors: [], asked: [], dialogs: 0, call: (m, a) => send(m, a, sessionId) };
    on.set(sessionId, d => {
      if (d.method === 'Runtime.exceptionThrown') p.errors.push(d.params.exceptionDetails.exception?.description || d.params.exceptionDetails.text);
      if (d.method === 'Runtime.consoleAPICalled' && d.params.type === 'error') p.errors.push(d.params.args.map(a => a.value || a.description).join(' '));
      if (d.method === 'Log.entryAdded' && d.params.entry.source === 'security') p.errors.push(d.params.entry.text);
      if (d.method === 'Network.requestWillBeSent') p.asked.push(d.params.request.url);
      if (d.method === 'Page.javascriptDialogOpening') { p.dialogs++; send('Page.handleJavaScriptDialog', { accept: true }, sessionId); }
    });
    for (const x of ['Page', 'Runtime', 'Log', 'Network']) await p.call(x + '.enable');
    await p.call('Emulation.setFocusEmulationEnabled', { enabled: true }); // a hidden page gets slow timers, and no answer to a click
    p.eval = async code => { const r = await p.call('Runtime.evaluate', { expression: code, awaitPromise: true, returnByValue: true, userGesture: true }); if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description || r.exceptionDetails.text); return r.result.value; };
    p.until = async (code, what = code, ms = 15000) => { const end = Date.now() + ms; let v; for (;;) { try { v = await p.eval(code); } catch (e) { v = undefined; if (Date.now() > end) throw e; } if (v) return v; if (Date.now() > end) throw new Error('Waited in vain for: ' + what + '\n  toast: ' + await p.eval('document.querySelector("#toast")?.textContent + " | " + document.querySelector("h1")?.textContent')); await wait(25); } };
    p.goto = async url => { await p.call('Page.navigate', { url }); await p.until('document.readyState === "complete"'); };
    /* A real click with the mouse, on what a person would read: a selector, or "text=Save" */
    const find = s => s.startsWith('text=') ? `[...document.querySelectorAll('button,a,label,summary')].filter(e => e.checkVisibility() && (!document.querySelector('dialog[open]') || e.closest('dialog,#toast'))).find(e => e.textContent.trim() === ${JSON.stringify(s.slice(5))} || e.textContent.trim().startsWith(${JSON.stringify(s.slice(5))}))` : `document.querySelector(${JSON.stringify(s)})`;
    p.click = async s => {
      await p.until(`!!(${find(s)})`, 'click on ' + s);
      const b = await p.eval(`(async () => { const at = () => { const e = ${find(s)}; e.scrollIntoView({ block: 'center', behavior: 'instant' }); const r = e.getBoundingClientRect(); return [r.x + Math.min(r.width / 2, 40), r.y + r.height / 2]; }, frame = () => new Promise(ok => setTimeout(ok, 15)); let a = at(), b; for (let i = 0; i < 30; i++) { await frame(); await frame(); b = at(); if (b[1] === a[1]) break; a = b; } return b; })()`);
      for (const type of ['mousePressed', 'mouseReleased']) await p.call('Input.dispatchMouseEvent', { type, x: b[0], y: b[1], button: 'left', clickCount: 1 });
    };
    p.type = text => p.call('Input.insertText', { text });
    p.key = async (key, { mod = 0, code = key, vk = { Escape: 27, Enter: 13, Tab: 9 }[key] || 0 } = {}) => { for (const type of ['rawKeyDown', 'keyUp']) await p.call('Input.dispatchKeyEvent', { type, key, code, windowsVirtualKeyCode: vk, modifiers: mod }); };
    /* Letters as keys of a keyboard, and the pointer by itself */
    p.press = async text => { for (const c of text) { const k = { key: c, code: 'Key' + c.toUpperCase(), windowsVirtualKeyCode: c.toUpperCase().charCodeAt(0) }; await p.call('Input.dispatchKeyEvent', { type: 'keyDown', text: c, ...k }); await p.call('Input.dispatchKeyEvent', { type: 'keyUp', ...k }); } };
    p.move = (x, y) => p.call('Input.dispatchMouseEvent', { type: 'mouseMoved', x, y });
    p.wheel = (x, y, deltaY) => p.call('Input.dispatchMouseEvent', { type: 'mouseWheel', x, y, deltaX: 0, deltaY });
    p.tap = async (x, y) => { await p.move(x, y); for (const type of ['mousePressed', 'mouseReleased']) await p.call('Input.dispatchMouseEvent', { type, x, y, button: 'left', clickCount: 1 }); };
    p.set = async (s, v) => { await p.until(`!!document.querySelector(${JSON.stringify(s)})`, s); await p.eval(`(() => { const e = document.querySelector(${JSON.stringify(s)}); e.focus(); e.value = ${JSON.stringify(v)}; e.dispatchEvent(new Event('input', { bubbles: true })); e.dispatchEvent(new Event('change', { bubbles: true })); })()`); };
    p.size = (width, height = 900) => p.call('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: false });
    p.dark = on => p.call('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-color-scheme', value: on ? 'dark' : 'light' }, { name: 'prefers-reduced-motion', value: 'reduce' }] });
    p.shot = async (file, full) => { const { data } = await p.call('Page.captureScreenshot', { format: 'png', captureBeyondViewport: !!full, ...(full ? { clip: { x: 0, y: 0, width: await p.eval('innerWidth'), height: await p.eval('Math.min(document.documentElement.scrollHeight, 3000)'), scale: 1 } } : {}) }); fs.writeFileSync(file, Buffer.from(data, 'base64')); };
    p.close = () => send('Target.disposeBrowserContext', { browserContextId });
    return p;
  }
  return { page, pid: proc.pid, close: async () => { const gone = new Promise(ok => proc.once('exit', ok)); send('Browser.close').catch(() => {}); await Promise.race([gone, wait(3000)]); if (proc.exitCode === null) proc.kill(); fs.rmSync(profile, { recursive: true, force: true, maxRetries: 5 }); } };
}
