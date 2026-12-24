/* Pieces that several screens use */
import { $, $$, glyph, h, icon, plain, put, rich } from './dom.js';
import { W } from './words.js';
import { S, changeCount, label, lastPart, pageOf, published, stateOf, when } from './state.js';
import { get, post } from './api.js';

export const go = to => { if (location.hash === '#/' + to) dispatchEvent(new HashChangeEvent('hashchange')); else location.hash = '#/' + to; };
export const hrefOf = file => '#/write/' + encodeURIComponent(file).replaceAll('%2F', '/');
/* What went wrong, as one text */
export const why = e => { if (!(e?.message || e?.hint) && e?.status === undefined) console.error(e); return [e?.message || W.app.plainTrouble, e?.hint].filter(Boolean).join(' '); };

let sayT;
export function say(t) { clearTimeout(sayT); $('#say').textContent = ''; sayT = setTimeout(() => { $('#say').textContent = t; }, 40); }

let toastT, toastAt;
/* A message goes with the page that it belongs to, as it could cover a button of the next one */
export function leaveToast() { if (toastAt !== location.hash) { clearTimeout(toastT); put($('#toast')); } }
export function toast(text, { undo, stay } = {}) {
  clearTimeout(toastT); toastAt = location.hash;
  const box = $('#toast'), close = () => { clearTimeout(toastT); put(box); };
  put(box, h('div.toast', h('span', text), undo && h('button', { type: 'button', onclick: () => { close(); undo(); } }, W.app.undo),
    h('button', { type: 'button', 'aria-label': undo ? W.app.closeMessage : null, onclick: close }, undo ? icon.x() : W.app.ok)));
  const hide = () => { if ($('#toast:hover, #toast :focus-visible')) toastT = setTimeout(hide, 4000); else close(); };
  if (!stay) toastT = setTimeout(hide, 12000);
}
/* The stopped program has a message of its own */
export const trouble = e => { if (e?.status !== 0 && e?.status !== 403) toast(why(e), { stay: true }); };
/* For what a button does: says it if it fails */
export const tried = f => async (...a) => { try { return await f(...a); } catch (e) { trouble(e); } };

export const dlg = $('#dlg');
export function dialog(kids, wide) {
  closePop();
  dlg.className = wide ? 'wide' : '';
  put(dlg, h('div.in', kids));
  const head = $('h2', dlg); if (head) head.id = 'dlgh';
  if (!dlg.open) dlg.showModal();
  dlg.scrollTop = 0;
  for (const l of $$('.lines', dlg)) { const f = $('.add,.del', l); if (f) l.scrollTop = f.getBoundingClientRect().top - l.getBoundingClientRect().top - 60; } // to the first difference
}
export const closeDialog = () => { if (dlg.open) dlg.close(); };
export const button = (text, onclick, cls = 'b', more = {}) => h('button', { type: 'button', class: cls, onclick, ...more }, text);
export const cancel = (text = W.app.cancel) => button(text, closeDialog);

const pop = $('#pop');
let from;
export const closePop = () => { if (pop.matches(':popover-open')) pop.hidePopover(); };
export function popup(b, kids, cls = 'menu') {
  if (pop.matches(':popover-open') && from === b) return closePop();
  closePop(); from = b; pop.className = cls; put(pop, kids);
  if (cls === 'menu') { pop.setAttribute('role', 'menu'); pop.removeAttribute('aria-label'); $$('button,a', pop).forEach(x => x.setAttribute('role', 'menuitem')); }
  else { pop.setAttribute('role', 'dialog'); pop.setAttribute('aria-label', b.textContent.trim()); }
  pop.showPopover(); b.setAttribute('aria-expanded', 'true');
  placePop();
  ($('input:checked', pop) || $('button,a,input', pop))?.focus();
}
export function placePop() {
  const r = from.getBoundingClientRect(), w = pop.offsetWidth, t = pop.offsetHeight;
  pop.style.left = Math.max(12, Math.min(r.left, innerWidth - w - 12)) + 'px';
  pop.style.top = (r.bottom + t + 12 > innerHeight && r.top > t ? r.top - t - 6 : Math.min(r.bottom + 6, Math.max(12, innerHeight - t - 12))) + 'px';
}
/* The press on the button closes the popover before the click arrives; without this it would open again */
document.addEventListener('pointerdown', e => { if (pop.matches(':popover-open') && from?.contains(e.target)) { e.preventDefault(); const b = from; closePop(); b.addEventListener('click', x => x.stopImmediatePropagation(), { once: true, capture: true }); } }, true);
pop.addEventListener('toggle', e => { if (e.newState === 'closed') { from?.setAttribute('aria-expanded', 'false'); if (document.activeElement === document.body && from?.isConnected && !dlg.open) from.focus(); } });
pop.addEventListener('click', e => { if (pop.className === 'menu' && e.target.closest('a,button')) { closePop(); } });
pop.addEventListener('keydown', e => {
  if (pop.className !== 'menu' || !['ArrowDown', 'ArrowUp', 'Home', 'End'].includes(e.key)) return;
  const b = $$('button,a', pop), i = b.indexOf(document.activeElement); e.preventDefault();
  b[e.key === 'Home' ? 0 : e.key === 'End' ? b.length - 1 : (i + (e.key === 'ArrowDown' ? 1 : -1) + b.length) % b.length].focus();
});

/* ---------- The bar ---------- */
function pubButton() {
  const n = changeCount();
  if (S.run?.phase === 'send') return h('a.b.small', { href: '#/publish' }, W.bar.publishing);
  if (!published()) return S.pages.some(p => p.kind === 'post' && p.waits) ? h('a.b.go', { href: '#/publish' }, W.bar.publishSite) : h('a.q', { href: '#/publish' }, W.bar.notYet);
  return n ? h('a.b.go', { href: '#/publish' }, W.bar.publish(n)) : h('a.q', { href: '#/publish' }, W.bar.allDone);
}
export const refreshPub = () => { const e = $('#pubb'); if (e && !e.dataset.off) put(e, pubButton()); const t = $('#sitename'); if (t) t.textContent = S.site.title; };
export const topBar = here => [h('header.top',
  h('button.site', { type: 'button', 'aria-haspopup': 'menu', 'aria-expanded': 'false', onclick: e => sites(e.currentTarget) }, icon.app(), h('span#sitename', S.site?.title || W.app.name), icon.down()),
  h('nav', { 'aria-label': W.app.main }, ['writing', 'look', 'settings'].map(k => h('a', { href: '#/' + k, 'aria-current': here === k ? 'page' : null }, W.bar[k]))),
  h('div.end#pubb', { 'data-off': here ? null : '1' }, here && pubButton())), here && h('div#news')];
const sites = b => popup(b, [h('a', { href: '#/writing' }, plain(W.bar.openNow, { title: S.site.title })), h('hr'),
  h('button', { type: 'button', onclick: async () => (await import('./start.js')).chooseFolder('open') }, W.bar.openOther), h('a', { href: '#/start' }, W.bar.makeNew), h('hr'),
  h('button', { type: 'button', onclick: async () => (await import('./quit.js')).quit() }, W.quit.menu)]);
export const back = (href, text) => h('a.back', { href }, icon.back(), text);
export const loading = here => [topBar(here), h('main#main.page', h('div.wrap', h('p.loading', W.app.loading)))];
export const page = (here, kids, cls = '') => [topBar(here), h('main#main.page', h('div.wrap', { class: cls }, kids))];
export const h1 = (text, cls = '') => h('h1', { tabIndex: -1, class: cls }, text);

/* ---------- One page in a list ---------- */
export const unsaved = p => p.safety ? h('span.st.hot', plain(W.states.unsaved, { when: when(p.safety) })) : null;
export const stateLine = p => { const [k, t, hot] = stateOf(p); return [t && h('span.st', { class: hot ? 'hot' : '' }, glyph(k), t), unsaved(p)]; };
export const dots = p => h('span.dots', h('button.icon', { type: 'button', 'aria-haspopup': 'menu', 'aria-expanded': 'false', 'aria-label': plain(W.list.more, { title: label(p) }), onclick: e => more(e.currentTarget, p) }, icon.dots()));

/* The list knows no `seen`, so the file is read first */
const act = async (path, p, more) => post(path, { file: p.file, seen: (await get('page', { file: p.file })).seen, ...more });
export const setState = (p, to, date) => act('page/state', p, { to, ...(date ? { date } : {}) });
export const refreshed = () => dispatchEvent(new Event('alola-refresh'));

export const toBin = tried(async (p, after = refreshed) => {
  const r = await act('page/bin', p); await after();
  toast(plain(p.online ? W.list.inBinOnline : W.list.inBin, { title: label(p) }), { undo: tried(async () => { const b = await post('bin/back', { id: r.id }); after === refreshed ? refreshed() : go('write/' + encodeURI(b.file)); }) });
});
const archive = tried(async (p, on) => {
  await setState(p, on ? 'archived' : 'ready'); refreshed();
  toast(plain(on ? p.online ? W.list.isArchived : W.list.isArchivedOff : p.online ? W.list.isBack : W.list.isBackOff, { title: label(p) }), { undo: () => archive(pageOf(p.file) || p, !on) });
});
export const reveal = tried((what, file) => post('reveal', { what, ...(file ? { file } : {}) }));
export const openSite = path => window.open(path, '_blank', 'noopener');
export const siteAddress = () => S.settings?.base_url || S.site?.address || '';

/* `here` has what the page being written does differently */
export function more(b, p, here) {
  const item = (t, f) => h('button', { type: 'button', onclick: f }, t), w = W.list;
  popup(b, [
    here ? [item(W.write.focus, here.focus), item(w.other, () => reveal('page', p.file))] : h('a', { href: hrefOf(p.file) }, w.open),
    p.online && p.address && item(w.see, () => openSite(p.address)),
    p.id !== 'index' && !here && (p.state === 'archived' ? item(w.unarchive, () => archive(p, false)) : p.online ? item(w.archive, () => archive(p, true)) : null),
    p.id !== 'index' && [h('hr'), item(w.toBin, () => here ? here.bin() : toBin(p))],
  ]);
}

/* ---------- Two versions of a text, side by side ---------- */
const MOST = 3000;
export function lineDiff(a, b) {
  const lines = t => t.split('\n').filter(l => l.trim()).slice(0, MOST), A = lines(a), B = lines(b);
  let s = 0; while (s < A.length && s < B.length && A[s] === B[s]) s++;
  let e = 0; while (e < A.length - s && e < B.length - s && A[A.length - 1 - e] === B[B.length - 1 - e]) e++;
  const X = A.slice(s, A.length - e), Y = B.slice(s, B.length - e), n = X.length, m = Y.length, T = Array.from({ length: n + 1 }, () => new Uint16Array(m + 1));
  for (let i = n - 1; i >= 0; i--) for (let j = m - 1; j >= 0; j--) T[i][j] = X[i] === Y[j] ? T[i + 1][j + 1] + 1 : Math.max(T[i + 1][j], T[i][j + 1]);
  const same = l => [l, false], L = A.slice(0, s).map(same), R = B.slice(0, s).map(same); let i = 0, j = 0;
  while (i < n || j < m) {
    if (i < n && j < m && X[i] === Y[j]) { L.push(same(X[i++])); R.push(same(Y[j++])); }
    else if (j >= m || (i < n && T[i + 1][j] >= T[i][j + 1])) L.push([X[i++], true]); else R.push([Y[j++], true]);
  }
  const end = A.slice(A.length - e).map(same);
  return [[...L, ...end], [...R, ...end]];
}
export function diffView(a, b, [ha, sa], [hb, sb]) {
  const [L, R] = lineDiff(a, b), long = [a, b].some(t => t.split('\n').length > MOST);
  const side = (lines, cls, head, small, name) => h('div', h('h3', head, small && h('small', small)), h('div.lines', { tabIndex: 0, role: 'group', 'aria-label': name },
    lines.map(([t, k]) => h('p', { class: k ? cls : '' }, k && h('span', W.diff.onlyHere), t))));
  return [h('div.diff', side(L, 'del', ha, sa, W.diff.first), side(R, 'add', hb, sb, W.diff.second)), long && h('p.hint', W.diff.long)];
}
export const field = (id, name, input, hint, cls = '') => h('div.field', { class: cls }, h('label', { for: id }, name), input, hint && h('p.hint', { id: id + '-h' }, hint));
export { lastPart, rich };
