/* The page as the engine makes it, in a frame from another address. The theme in it can't reach this page. */
import { $, h, plain, put } from './dom.js';
import { W } from './words.js';
import { send } from './api.js';
import { why } from './parts.js';

export const SANDBOX = 'allow-scripts allow-same-origin allow-forms allow-popups';
export function previewer(paper, { title, inert, onEscape, warns, busy } = {}) {
  let next = null, running = false, frame = null, address = '', origin = '', y = 0, stop = false;
  const tell = what => { try { frame?.contentWindow?.postMessage(what, origin); } catch { /* it is on its way */ } };
  /* The preview may tell where it stands. It comes from the theme's side, so only a few numbers of it are used */
  const heard = e => {
    if (!frame || e.source !== frame.contentWindow || e.origin !== origin || typeof e.data !== 'object' || !e.data) return;
    const { alola, y: at } = e.data;
    if (alola === 'at' && Number.isFinite(at)) y = at;
    else if (alola === 'escape' && document.activeElement === frame) { if (touched?.isConnected) renew(); onEscape?.(); }
  };
  /* A theme can pull the focus into itself, and then it would get what is typed. Browsers keep a frame from that, but only
     until somebody has clicked or pressed a key in it. So when the person goes from the preview back to a field, a fresh
     frame takes the place of the old one, before the first letter. The same if the focus goes there without a Tab, or
     without a mouse that came after the last key: a theme can hide a click. */
  let last = null, keyAt = 0, tabAt = 0, overAt = 0, touched = null, grabs = [];
  const isField = e => e?.matches?.('textarea,input,select,[contenteditable]');
  const clear = () => { touched = frame = null; paper.querySelectorAll('iframe').forEach(f => f.remove()); }, renew = () => { clear(); show(address); };
  const typed = e => { keyAt = e.timeStamp; if (e.key === 'Tab') tabAt = keyAt; if (touched?.isConnected && isField(e.target)) renew(); };
  const over = e => { overAt = e.timeStamp; }, left = () => { overAt = 0; };
  const moved = e => { if (e.target.tagName === 'IFRAME') return; last = e.target; if (isField(last)) { keyAt = e.timeStamp; if (touched?.isConnected) renew(); } };
  const pulled = e => {
    const f = document.activeElement; if (inert || !frame || f?.parentNode !== paper || f.tagName !== 'IFRAME') return; // the last one stays until the next is there
    if (overAt > keyAt || (tabAt === keyAt && tabAt && e.timeStamp - tabAt < 500)) { touched = f; return; }
    /* Old browsers let a fresh frame do it too, so after a few times there is no preview until the text changes */
    grabs = [...grabs.filter(t => e.timeStamp - t < 3000), e.timeStamp];
    if (grabs.length < 5) renew(); else { clear(); paper.append(h('div.msg.bad', { role: 'status' }, W.preview.grabs)); }
    if (last?.isConnected) last.focus({ preventScroll: true });
  };
  const listen = f => { f('keydown', typed, true); f('focusin', moved, true); f('pointerdown', moved, true); f('blur', pulled); f('message', heard); };
  listen(addEventListener); for (const x of ['pointerenter', 'pointermove']) paper.addEventListener(x, over); paper.addEventListener('pointerleave', left);
  function show(url) {
    address = url; origin = new URL(url).origin;
    const old = frame, f = h('iframe', { title, sandbox: SANDBOX, inert: !!inert, tabIndex: inert ? -1 : 0, class: old ? 'next' : '' });
    let done = false;
    const swap = () => { if (done) return; done = true; if (frame !== f) return f.remove(); tell({ alola: 'go', y }); setTimeout(() => { f.classList.remove('next'); old?.remove(); }, old ? 40 : 0); };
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
    top() { y = 0; },
    close() { stop = true; listen(removeEventListener); for (const x of ['pointerenter', 'pointermove']) paper.removeEventListener(x, over); paper.removeEventListener('pointerleave', left); frame?.remove(); frame = null; },
  };
}
const notes = list => list.length ? h('details', h('summary', W.preview.notes(list.length)), h('ul', list.map(t => h('li', typeof t === 'string' ? t : t.text)))) : null;
