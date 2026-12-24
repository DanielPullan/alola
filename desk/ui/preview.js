/* The page as the engine makes it, in a frame from another address. The theme in it can't reach this page.
   But a script in a frame can take the focus, and then it gets what is typed; some browsers even say that the text still has
   it. Neither `inert` nor anything else here stops that in all of them. So the scripts of a theme run only while there is
   nothing on show to write in: at full width, and while trying a theme. Else the program lets none of them run. */
import { $, h, plain, put } from './dom.js';
import { W } from './words.js';
import { send } from './api.js';
import { why } from './parts.js';

export const SANDBOX = 'allow-scripts allow-same-origin allow-forms allow-popups';
const FIELDS = 'textarea,input:not([type=checkbox],[type=radio],[type=range],[type=color],[type=file]),[contenteditable]';
const writable = () => [...document.querySelectorAll(FIELDS)].some(e => e.checkVisibility());
export function previewer(paper, { title, inert, onEscape, warns, busy } = {}) {
  let next = null, latest = null, wanted = false, scripts = false, running = false, frame = null, origin = '', y = 0, stop = false;
  const tell = what => { try { frame?.contentWindow?.postMessage(what, origin); } catch { /* it is on its way */ } };
  /* The preview may tell where it stands. It comes from the theme's side, so only a few numbers of it are used */
  const heard = e => {
    if (!frame || e.source !== frame.contentWindow || e.origin !== origin || typeof e.data !== 'object' || !e.data) return;
    const { alola, y: at } = e.data;
    if (alola === 'at' && Number.isFinite(at)) y = at;
    else if (alola === 'escape' && document.activeElement === frame) onEscape?.();
  };
  /* As soon as there is something to write in, a frame with scripts goes, before anything can be typed */
  const check = () => {
    if (!latest || inert) return;
    const quiet = writable();
    if (quiet && frame && scripts) { frame.remove(); frame = null; paper.querySelectorAll('iframe').forEach(f => f.remove()); }
    if (quiet === wanted) { wanted = !quiet; api.draw(latest); }
  };
  const seen = new MutationObserver(check), EVENTS = ['beforetoggle', 'toggle', 'focusin', 'resize'];
  addEventListener('message', heard); for (const x of EVENTS) addEventListener(x, check, true);
  seen.observe(document.documentElement, { subtree: true, childList: true, attributes: true });
  function show(url) {
    origin = new URL(url).origin;
    const old = frame, f = h('iframe', { title, sandbox: SANDBOX, inert: !!inert, tabIndex: inert ? -1 : 0, class: old ? 'next' : '' });
    let done = false;
    const swap = there => { if (done) return; done = true; if (frame !== f) return f.remove(); if (there) tell({ alola: 'go', y }); setTimeout(() => { f.classList.remove('next'); old?.remove(); }, old ? 40 : 0); };
    f.addEventListener('load', () => swap(true)); setTimeout(swap, 4000, false);
    frame = f; f.src = url; paper.append(f); $('.msg', paper)?.remove();
  }
  function failed(e) { $('.msg', paper)?.remove(); paper.append(h('div.msg.bad', { role: 'status' }, plain(W.preview.failed, { why: why(e) }))); }
  async function run() {
    running = true;
    while (next && !stop) {
      const ask = next, live = wanted; next = null; busy?.(true);
      try { const r = await send('preview', { ...(typeof ask === 'function' ? await ask() : ask), scripts: live }); if (stop) break; if (live && (!wanted || writable())) { check(); continue; } if (!next || !frame) { scripts = live; show(r.url); } if (warns) put(warns, notes(r.warnings || [])); } catch (e) { if (!stop) failed(e); }
      busy?.(false);
    }
    running = false;
  }
  const api = {
    draw(ask) { next = latest = ask; wanted = !inert && !writable(); if (!running) run(); },
    top() { y = 0; },
    close() { stop = true; seen.disconnect(); removeEventListener('message', heard); for (const x of EVENTS) removeEventListener(x, check, true); frame?.remove(); frame = null; },
  };
  return api;
}
const notes = list => list.length ? h('details', h('summary', W.preview.notes(list.length)), h('ul', list.map(t => h('li', typeof t === 'string' ? t : t.text)))) : null;
