/* A newer version of the app: that there is one, and putting it in the place of this one. Which one, and from where, only the
   program knows. */
import { $, h, plain, put } from './dom.js';
import { W } from './words.js';
import { S, flushSettings, settingsWait } from './state.js';
import { get, post } from './api.js';
import { button, say, trouble, why } from './parts.js';
import { current, dirty, keepSafe } from './write.js';
import { over } from './quit.js';

const w = W.update, HALF = 500, LONGEST = 120e3;
let getting = false, refused = null;
const known = () => S.app.update || {};
/* One quiet line below the bar. It isn't there while somebody writes. */
export const news = () => put($('#news'), line());
function line() {
  const { newest, notes, failed } = known(), no = refused || failed && { message: failed.error, hint: failed.hint };
  if (!newest) return null;
  return h('p', h('span', getting ? plain(w.getting, { version: newest }) : no ? why(no) : plain(w.out, { version: newest })),
    !getting && button(no ? W.app.again : w.go, update, 'q', { id: 'upb' }), h('a', { href: notes, target: '_blank', rel: 'noreferrer' }, no ? w.yourself : w.notes));
}

async function update() {
  const app = $('#app'); let had; getting = true; refused = null; news(); say($('#news')?.textContent || '');
  try {
    if (!(await post('update')).version) { S.app.update = { ...known(), newest: null }; return; }
    /* What is typed from now on would be lost */
    had = document.activeElement; app.inert = true;
    if (current()) await keepSafe();
    if (settingsWait()) await flushSettings();
    await post('update/go');
  } catch (e) { refused = e; if (!$('#news')) trouble(e); else say(why(e)); return; }
  finally { getting = false; news(); app.inert = false; if (refused && had?.isConnected) had.focus({ preventScroll: true }); }
  over(w.title, h('p.big-soft.gap-s', w.text));
  /* The new one, or the old one again if that didn't start, answers at the same address. Nothing else gets the secret. */
  for (const start = Date.now(); Date.now() - start < LONGEST;) {
    await new Promise(ok => { setTimeout(ok, HALF); });
    if (await get('start').catch(() => null)) return location.reload();
  }
  over(w.title, h('p.big-soft.gap-s', w.gone));
}

/* What the program knows by now. A window that was open during an update still has the page of the old version. */
export async function fresh() {
  const app = await get('start').catch(() => null); if (!app || S.ended) return;
  if (app.version !== S.app.version && !(current() && dirty()) && !settingsWait()) return location.reload();
  S.app.update = app.update; if (!getting) news();
}

/* For the settings */
export function versionPart(change) {
  const said = h('span.hint', { role: 'status' }), look = async e => {
    const b = e.currentTarget; b.disabled = true; said.textContent = w.looking; refused = null;
    try { S.app.update = await post('update/look'); said.textContent = known().newest ? plain(w.out, { version: known().newest }) : w.none; news(); $('#upb')?.focus(); }
    catch (x) { said.textContent = why(x); } finally { b.disabled = false; }
  };
  return [h('p.gap', plain(w.version, { version: S.app.version })), h('p.acts', button(w.look, look, 'b small'), said),
    h('label.pick', h('input#looks', { type: 'checkbox', checked: known().looks !== false, onchange: e => change({ looks: e.target.checked }) }), h('span', h('b', w.looks), h('span.hint', w.looksHelp)))];
}
