/* Going about: which screen is shown, and what the whole window listens to */
import { $, h, put, rich } from './dom.js';
import { W } from './words.js';
import { S, flushSettings, loadSettings, settingsWait } from './state.js';
import { get, hasSecret, watch } from './api.js';
import { button, closeDialog, closePop, dlg, h1, leaveToast, loading, page, trouble, why } from './parts.js';
import { onEnter, startView, chooseFolder } from './start.js';
import { binView, listView } from './list.js';
import { askLeave, closeWriting, current, dirty, dropPicture, focusMode, keepSafe, lookAgain, onMoved, refit, save, wholeText, writeShown, writeView } from './write.js';
import { closeLook, lookShown, lookView, sizeMini, tryShown, tryView } from './look.js';
import { copy, setMode, settingsView, whereView } from './settings.js';
import { myPicturesView, takeFile } from './pictures.js';
import { fresh, news } from './update.js';
import { leaveRun, publishShown, publishView } from './publish.js';

const app = $('#app');
const VIEWS = {
  start: [startView, null, 'start'], writing: [listView, null, 'writing'], bin: [binView, null, 'writing'], write: [writeView, writeShown, 'writing'], look: [lookView, lookShown, 'look'], try: [tryView, tryShown, 'look'],
  settings: [settingsView, null, 'settings'], pictures: [myPicturesView, null, 'settings'], where: [whereView, null, 'settings'], publish: [publishView, publishShown, null],
};
let route = '', turn = 0, started = false, leaveOk = false;
const wanted = () => location.hash.slice(2);
const read = r => { try { return decodeURIComponent(r); } catch { return r; } };

async function render(keep) {
  if (S.ended) return;
  const now = wanted() || (S.site ? 'writing' : 'start'), [name, ...rest] = now.split('/'), arg = read(rest.join('/')), first = route !== now, mine = ++turn;
  const [view, shown, here] = VIEWS[S.site ? name : 'start'] || VIEWS.writing, had = document.activeElement?.id, y = scrollY;
  if (name !== 'write') closeWriting();
  if (name !== 'publish') leaveRun(); if (!['publish', 'write', 'try', 'where'].includes(name)) S.along.clear();
  if (name !== 'writing') { S.q = S.tag = ''; S.show = 'all'; S.found = null; }
  closeLook(); closePop(); if (first) { route = now; leaveToast(); }
  const wait = setTimeout(() => { if (mine === turn && first) put(app, S.site ? loading(here) : null); }, 250);
  let kids;
  try { if (settingsWait()) await flushSettings().catch(trouble); kids = await view(arg); }
  catch (e) { if (mine !== turn) return; if (!e.status && e.status !== 0) console.error(e); kids = S.site ? page(here, [h1(W.app.plainTrouble), h('p.big-soft.gap-s', why(e)), h('p.gap', button(W.app.again, () => render()))]) : null; }
  finally { clearTimeout(wait); }
  if (mine !== turn) return;
  put(app, kids); news(); if (first && !keep) scrollTo(0, 0); else scrollTo(0, y);
  if (kids && shown) shown(name === 'write' ? first && !keep : arg);
  const fresh = !started; started = true; if (fresh && name !== 'write') return; // the first Tab leads to the skip link
  if (first && !keep ? name !== 'write' : !had || !document.getElementById(had)) $('h1', app)?.focus({ preventScroll: true });
  else if (!first || keep) document.getElementById(had)?.focus({ preventScroll: true });
}

const leaveTo = to => () => { leaveOk = true; if (location.hash === to) { leaveOk = false; render(); } else location.hash = to; };
addEventListener('hashchange', () => {
  const c = current();
  if (c && dirty() && !leaveOk && wanted() !== route) { const to = location.hash; history.replaceState(null, '', '#/' + route); askLeave(leaveTo(to)); return; }
  leaveOk = false; if (dlg.open) closeDialog(); render();
});
/* The file has another name now, and so has the page */
onMoved((file, again) => { const to = 'write/' + encodeURI(file); if (location.hash !== '#/' + to) history.replaceState(null, '', '#/' + to); route = to; if (again) render(true); });
addEventListener('alola-refresh', () => render());
addEventListener('alola-published', () => { if (!current()) render(); });
addEventListener('beforeunload', e => { if (dirty() || settingsWait()) e.preventDefault(); });
addEventListener('resize', () => { sizeMini(); refit(); });
document.addEventListener('visibilitychange', () => { if (document.hidden) { if (current() && dirty()) keepSafe().catch(() => {}); if (settingsWait()) flushSettings().catch(() => {}); } });
addEventListener('focus', () => { if (!S.app.version || S.ended) return; if (current()) lookAgain(); else fresh(); });

/* ---------- The program has stopped, or was started again ---------- */
watch.lost = what => {
  const box = $('#stopped'), text = !!current(), w = W.app; if (box.firstChild && box.dataset.what === what + text) return; box.dataset.what = what + text;
  put(box, h('div.band', h('p', rich(what === 'other' ? text ? w.otherText : w.other : text ? w.stoppedText : w.stopped)), text && button(w.copyText, e => copy(wholeText(), e.currentTarget), 'b small'), button(w.again, () => get('start').then(() => { if (!current()) render(); else keepSafe().catch(() => {}); }, () => {}), 'b small')));
};
watch.back = () => { const box = $('#stopped'); if (box.firstChild) { put(box); fresh(); } };

/* ---------- Keys and dropping ---------- */
document.addEventListener('keydown', e => {
  const k = e.key.toLowerCase(), mod = e.ctrlKey || e.metaKey, a = document.activeElement;
  if (mod && !e.altKey && !e.shiftKey && k === 's') { e.preventDefault(); if (!dlg.open && current()) save(); return; }
  if (e.key === 'Escape' && S.only && !dlg.open && !$('#pop:popover-open')) return focusMode(false);
  if (e.key === '/' && !mod && $('#q') && !/INPUT|TEXTAREA|SELECT/.test(a?.tagName) && !dlg.open) { e.preventDefault(); $('#q').focus(); }
});
const files = e => [...e.dataTransfer?.types || []].includes('Files');
const over = on => { $('.write')?.classList.toggle('drop', on); $('.dropbox')?.classList.toggle('over', on); };
document.addEventListener('dragover', e => { if (files(e)) { e.preventDefault(); over(true); } });
document.addEventListener('dragleave', e => { if (!e.relatedTarget) over(false); });
/* A browser gives a page no path of what is dropped, so a folder has to be chosen */
document.addEventListener('drop', e => { if (!files(e)) return; e.preventDefault(); over(false); if ($('.dropbox')) chooseFolder('open'); else if (dlg.open && $('#picerr')) takeFile(e.dataTransfer.files[0]); else dropPicture(e.dataTransfer.files[0]); });
$('#file').addEventListener('change', e => { const f = e.target.files[0]; e.target.value = ''; takeFile(f); });
$('#skip').textContent = W.app.skip;
$('#skip').addEventListener('click', e => { e.preventDefault(); const m = $('h1', app) || $('#ttl') || $('#main'); if (m && !m.matches('textarea')) m.tabIndex = -1; m?.focus(); });
matchMedia('(prefers-color-scheme: dark)').addEventListener('change', () => setMode(S.app.mode));

/* ---------- Start ---------- */
onEnter(async site => {
  Object.assign(S, { site, pages: [], settings: null, way: null, themes: null, pictures: null, run: null, known: null, prev: 'off', open: false, more: false }); S.offers.clear(); S.along.clear();
  await loadSettings().catch(() => {}); if (wanted() === 'writing') render(); else location.hash = '#/writing';
});
(async () => {
  setMode('');
  if (!hasSecret()) return put(app, h('main#main.page', h('div.wrap', h1(W.app.noSecretTitle), h('p.big-soft.gap-s', W.app.noSecret))));
  try { S.app = await get('start'); } catch (e) { return put(app, h('main#main.page', h('div.wrap', h1(W.app.noSecretTitle), h('p.big-soft.gap-s', e.status >= 400 && e.status !== 403 ? why(e) : W.app.noSecret)))); }
  setMode(S.app.mode); S.site = S.app.open || null;
  if (S.site) await loadSettings().catch(() => {});
  if (S.site && !wanted()) history.replaceState(null, '', '#/writing');
  await render(); setTimeout(fresh, 60e3); // the program looks half a minute after its start
})();
