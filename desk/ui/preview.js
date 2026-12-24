/* The page as the engine makes it, in a frame from another address. The theme in it can't reach this page. */
import { $, h, plain, put } from './dom.js';
import { W } from './words.js';
import { send } from './api.js';
import { why } from './parts.js';

export const SANDBOX = 'allow-scripts allow-same-origin allow-forms allow-popups';
export function previewer(paper, { title, inert, onEscape, onLine, warns, busy } = {}) {
  let next = null, running = false, frame = null, origin = '', y = 0, line = null, stop = false;
  const tell = what => { try { frame?.contentWindow?.postMessage(what, origin); } catch { /* it is on its way */ } };
  /* The preview may tell where it stands. It comes from the theme's side, so only a few numbers of it are used */
  const heard = e => {
    if (!frame || e.source !== frame.contentWindow || e.origin !== origin || typeof e.data !== 'object' || !e.data) return;
    const { alola, y: at, line: n } = e.data;
    if (alola === 'at' && Number.isFinite(at)) y = at;
    else if (alola === 'escape') onEscape?.();
    else if (alola === 'line' && Number.isInteger(n)) onLine?.(n);
  };
  addEventListener('message', heard);
  function show(url) {
    origin = new URL(url).origin;
    const old = frame, f = h('iframe', { title, sandbox: SANDBOX, inert: !!inert, tabIndex: inert ? -1 : 0, class: old ? 'next' : '' });
    let done = false;
    const swap = () => { if (done) return; done = true; if (frame !== f) return f.remove(); tell({ alola: 'go', y, line }); setTimeout(() => { f.classList.remove('next'); old?.remove(); }, old ? 40 : 0); };
    f.addEventListener('load', swap); setTimeout(swap, 4000);
    frame = f; f.src = url; paper.append(f); $('.msg', paper)?.remove();
  }
  function failed(e) { $('.msg', paper)?.remove(); paper.append(h('div.msg.bad', { role: 'status' }, plain(W.preview.failed, { why: why(e) }))); }
  async function run() {
    running = true;
    while (next && !stop) {
      const ask = next; next = null; busy?.(true);
      try { const r = await send('preview', typeof ask === 'function' ? await ask() : ask); if (stop) break; if (!next || !frame) show(r.url); if (warns) put(warns, notes(r.warnings || [])); } catch (e) { if (!stop) failed(e); }
      busy?.(false);
    }
    running = false;
  }
  return {
    draw(ask) { next = ask; if (!running) run(); },
    at(n) { line = n; tell({ alola: 'show', line: n }); }, top() { y = 0; line = null; },
    close() { stop = true; removeEventListener('message', heard); frame?.remove(); frame = null; },
  };
}
const notes = list => list.length ? h('details', h('summary', W.preview.notes(list.length)), h('ul', list.map(t => h('li', typeof t === 'string' ? t : t.text)))) : null;
