/* 3. Writing. `cur` is what is on the screen; `cur.saved` is what is in the file. Only Save makes them the same.
   Nothing here throws a text away: a call that fails leaves the screen as it is, and what stays unsaved goes to the
   safety copy after a second of rest. */
import { $, $$, glyph, h, icon, plain, put, rich } from './dom.js';
import { W } from './words.js';
import { S, allTags, bare, clock, empty, idOf, loadPages, loadSettings, loadThemes, longDate, pageOf, plugin, published, flushSettings, isToday, setSetting, shorten, slug, split, tagsOf, themeNow, themeOf, today, tomorrow, label, when } from './state.js';
import { drop, get, picture, post, send } from './api.js';
import { button, cancel, closeDialog, dialog, diffView, dlg, go, more, placePop, popup, say, siteAddress, toBin, toast, topBar, trouble, why, back } from './parts.js';
import { assetOf, caretInView, enterInList, ghost, inBrackets, inkAgain, insert, insertPicture, lineSign, putIn, urlIn } from './ink.js';
import { previewer } from './preview.js';
import { findName, guessText, headerName, headerValue, imageIsOne, loadOffers, offerFields, pageOptions, summary } from './offers.js';
import { loadPictures, pictureDialog, shot, takeFile } from './pictures.js';

const w = W.write;
let cur = null, view = null, safeT, moved = () => {};
export const onMoved = f => { moved = f; }; // the address of the page changes with the file's name
export const current = () => cur;

/* ---------- What is on the screen ---------- */
const FIELDS = ['Title', 'Date', 'Tags', 'Description', 'Image'];
const textNow = () => cur.head + cur.body;
const waiting = () => Object.keys(cur.pend).length > 0 || cur.other !== cur.otherSeen;
export const dirty = () => !!cur && !cur.gone && (waiting() || textNow() !== cur.saved || !!cur.want || !!cur.name);
const field = name => cur.pend[name] !== undefined ? cur.pend[name] ?? '' : cur.fields[name.toLowerCase()] ?? '';
const tags = () => tagsOf(field('Tags'));
const all = () => { const o = { ...cur.headers }; for (const [k, v] of Object.entries(cur.pend)) if (v === null) delete o[k]; else o[k] = v; return o; };
const isPost = () => cur.kind === 'post';
const kindNow = () => cur.want?.to || cur.is;
const isOf = p => p.state === 'draft' ? 'draft' : p.state === 'scheduled' ? 'scheduled' : p.state === 'archived' ? 'archived' : 'live';
const titleNow = () => cur.id === 'index' ? W.list.front : field('Title') || W.list.noTitle;

function from(g) {
  const p = pageOf(g.file) || {}, [head, body] = split(g.text);
  return { file: g.file, id: idOf(g.file), seen: g.seen, saved: head + body, head, body, fields: g.fields || {}, headers: g.headers || {}, other: g.other || '', otherSeen: g.other || '', pend: {}, want: null, name: '',
    is: isOf(g), online: p.online ?? ['online', 'changed'].includes(g.state), same: g.state === 'online' || (g.state === 'archived' && !p.waits), address: g.address, kind: p.kind || 'page', auto: p.auto, modified: g.modified, offer: g.safety && split(g.safety.text).join('') !== head + body ? g.safety : null, copied: !!g.safety };
}
function blank(kind) {
  return { file: '', id: kind === 'post' ? S.posts + '/' : '', seen: null, saved: '', head: '', body: '', fields: kind === 'post' ? { date: today() } : {}, headers: {}, other: '', otherSeen: '', pend: {}, want: null, name: '', is: 'draft', online: false, same: false, kind, fresh: true, copied: false };
}
export function closeWriting() { clearTimeout(safeT); view?.close(); view = null; cur = null; S.only = false; }

/* ---------- Lines at the top of the file ----------
   The program changes them, one call after the other, so that all else in them stays byte for byte. */
let heading = null;
function setHeader(name, value) { cur.pend[name] = value === '' ? null : value; touched(); clearTimeout(setHeader.t); setHeader.t = setTimeout(() => flushHead().catch(otherTrouble), 300); }
async function flushHead() {
  if (heading) await heading.catch(() => {});
  const c = cur; if (!c || c.fresh || !waiting()) return; // a new post has no file yet, so its lines wait
  heading = (async () => {
    while (c === cur && waiting()) {
      const set = { ...c.pend }, other = c.other !== c.otherSeen ? c.other : undefined;
      const r = await post('page/fields', { text: c.head, set, ...(other !== undefined ? { other } : {}) });
      if (c !== cur) return;
      take(c, r); for (const k of Object.keys(set)) if (c.pend[k] === set[k]) delete c.pend[k];
      if (other !== undefined) { if (c.other === other) c.other = r.other; c.otherSeen = c.other === r.other ? r.other : other; } else if (c.other === c.otherSeen) c.other = c.otherSeen = r.other; else c.otherSeen = r.other;
      const fo = $('#fo'); if (fo && fo !== document.activeElement) fo.value = c.other;
      if ($('#othererr')) $('#othererr').textContent = '';
    }
  })();
  try { await heading; } finally { heading = null; }
  if (c === cur) look();
}
function take(c, r) {
  let head = r.text.replace(/\r\n?/g, '\n'); if (!c.head && head && !/\n\n$/.test(head)) head = head.replace(/\n*$/, '\n\n');
  c.head = head; c.fields = r.fields; c.headers = r.headers;
}
const otherTrouble = e => { const o = $('#othererr'); if (o && e.status >= 400 && cur?.other !== cur?.otherSeen) o.textContent = why(e); else trouble(e); };

/* ---------- The safety copy ---------- */
function touched() {
  if (!cur) return;
  cur.failed = null; clearTimeout(safeT); safeT = setTimeout(() => keepSafe().then(() => { if (cur) cur.unsafe = false; bands(); }, e => { if (cur) { cur.unsafe = e; bands(); } }), 1000);
  look(); redraw();
}
let keeping = Promise.resolve();
export const keepSafe = () => (keeping = keeping.catch(() => {}).then(keepNow));
async function keepNow() {
  const c = cur; if (!c || c.gone) return;
  if (c.fresh) { if (!dirty()) return; await make(); }
  await flushHead().catch(() => {}); // a line that can't be written must not keep the text from being kept
  if (c !== cur) return;
  const text = textNow(); if (text === c.copy) return;
  if (text === c.saved) { if (c.copied && !c.offer) { await drop('safety', { file: c.file }); c.copied = false; c.copy = null; } return; }
  await offerToBin(c);
  await send('safety', { file: c.file, text, seen: c.seen }); c.copied = true; c.copy = text; c.copyAt = clock();
}
/* The older copy would be written over, or go with a save */
async function offerToBin(c) { if (!c.offer) return; const o = c.offer; await post('bin/keep', { file: c.file, text: o.text }); if (c.offer === o) c.offer = null; }
/* A new post gets its file with the first words, not before */
let making = null;
function make() {
  const c = cur;
  return making ||= (async () => {
    const folder = c.id.includes('/') ? c.id.slice(0, c.id.lastIndexOf('/')) : '';
    const r = await post('page/new', { folder, title: field('Title'), template: c.kind }), g = await get('page', { file: r.file });
    const n = from({ ...g, state: 'draft' }), mine = c.other === c.otherSeen ? '' : c.other;
    Object.assign(c, { file: n.file, id: n.id, seen: n.seen, saved: n.saved, head: n.head, fields: n.fields, headers: n.headers, otherSeen: n.other, address: n.address, modified: n.modified, fresh: false, young: true });
    c.other = [n.other, mine].filter(Boolean).join('\n');
    if (n.body.trim() && !c.body) { c.body = n.body; if ($('#txt')) $('#txt').value = c.body; ghost(); }
    if (c === cur) moved(c.file);
    await loadPages().catch(() => {});
  })().finally(() => { making = null; });
}

/* ---------- Save ---------- */
let saving = null;
export function save() {
  if (!cur) return Promise.resolve(false);
  if (cur.conflict) { compare(); return Promise.resolve(false); }
  if (!dirty()) { say(w.nothing); look(); return Promise.resolve(true); }
  return saving ||= saveNow().finally(() => { saving = null; const b = $('#svb'); if (b) b.textContent = w.save; });
}
async function saveNow() {
  const c = cur, b = $('#svb'); clearTimeout(safeT); if (b) b.textContent = w.saving; let scheduled = false;
  try {
    await keeping.catch(() => {});
    if (c.fresh) await make();
    await offerToBin(c);
    /* A post held back until its date needs the extra that does so */
    if (kindNow() === 'scheduled' && plugin('ScheduledPosts') && !plugin('ScheduledPosts').on) { setSetting({ plugins: { ScheduledPosts: true } }); await flushSettings(); scheduled = true; }
    const title = slug(field('Title')); if (c.young && !c.name && title && c.id.split('/').pop() !== title) c.name = freeName(title);
    if (c.name && c.online && c.id !== 'index') { // the old address leads to the new one
      const old = tagsOf(all().Aliases); if (!old.includes(c.id)) c.pend.Aliases = [...old, c.id].join(', ');
      if (plugin('Redirects') && !plugin('Redirects').on) { setSetting({ plugins: { Redirects: true } }); await flushSettings(); }
    }
    await flushHead();
    const text = textNow();
    if (text !== c.saved) { const r = await send('page', { file: c.file, text, seen: c.seen }); c.saved = text; c.seen = r.seen; }
    c.copied = false; c.copy = null; c.offer = null; c.young = false; c.modified = Date.now() / 1000; c.same = false;
    let after = false;
    if (c.want) { const want = c.want, r = await post('page/state', { file: c.file, seen: c.seen, to: want.to === 'draft' || want.to === 'archived' ? want.to : 'ready', ...(want.to === 'scheduled' ? { date: field('Date') } : {}) }); c.file = r.file; c.seen = r.seen; c.is = want.to; if (c.want === want) c.want = null; after = true; }
    if (c.name) { const was = c.id, r = await post('page/rename', { file: c.file, seen: c.seen, name: c.name }); c.file = r.file; c.seen = r.seen; c.name = ''; c.id = idOf(r.file); after = true; await menuFollows(was, c.id); }
    if (after) { // the program may have changed lines at the top
      const g = await get('page', { file: c.file }), [head, body] = split(g.text), same = textNow() === c.saved;
      c.seen = g.seen; c.saved = head + body; c.head = head; c.fields = g.fields; c.headers = g.headers; if (c.other === c.otherSeen) c.other = g.other; c.otherSeen = g.other; c.address = g.address; if (same) c.body = body;
      if (c === cur) { moved(c.file); if ($('#fo')) $('#fo').value = c.other; if ($('#txt') && same && $('#txt').value !== body) { $('#txt').value = body; inkAgain(); } }
    }
    await loadPages().catch(() => {});
    const p = pageOf(c.file); if (p && c === cur) { c.same = p.state === 'online' || (p.state === 'archived' && !p.waits); c.online = p.online; c.is = isOf(p); c.modified = p.modified || c.modified; }
    if (c === cur) { bands(); look(); addressHint(); if (dirty()) touched(); }
    if (scheduled) toast(w.scheduleOn); say(c.online ? w.savedHere : published() ? w.savedOff : w.savedFirst);
    return true;
  } catch (e) {
    if (c !== cur) return false;
    if (e.status === 409) { c.conflict = { text: e.body.text ?? '', seen: e.body.seen, at: clock(e.body.modified) }; await loadSettings(true).catch(() => {}); }
    else if (e.status === 404) c.lost = true;
    else if (e.status) c.failed = why(e);
    bands(); look(); keepSafe().catch(() => {});
    if (e.status >= 400 && c.other !== c.otherSeen) otherTrouble(e);
    return false;
  }
}
async function menuFollows(was, now) {
  const s = await loadSettings(), menu = s.menu || [];
  if (menu.some(m => m.page === was)) { setSetting({ menu: menu.map(m => m.page === was ? { ...m, page: now } : m) }); await flushSettings(); }
}
function freeName(name) { const base = cur.id.slice(0, cur.id.lastIndexOf('/') + 1); let n = 2, x = name; while (S.pages.some(p => p.file !== cur.file && p.id === base + x)) x = name + '-' + n++; return x === cur.id.slice(base.length) ? '' : x; }

/* Another program may have changed the file while this window was away */
export async function lookAgain() {
  const c = cur; if (!c || c.fresh || c.conflict || saving || making) return;
  let g; try { g = await get('page', { file: c.file }); } catch (e) { if (e.status === 404 && c === cur) { c.lost = true; bands(); } return; }
  if (c !== cur || saving || g.seen === c.seen) return;
  if (!dirty()) { cur = from(g); moved(cur.file, true); toast(w.reread); return; }
  c.conflict = { text: g.text, seen: g.seen, at: clock(g.modified) }; bands(); look();
}

/* ---------- The screen ---------- */
export async function writeView(file) {
  const jobs = [S.pages.length ? null : loadPages(), loadSettings(), loadThemes().catch(() => {}), loadPictures().catch(() => {}), S.way ? null : get('publish').then(r => { S.way = r; }).catch(() => {}), get('theme/headers').then(r => { S.known = r; }).catch(() => {})];
  if (!(cur && cur.file === file)) {
    closeWriting();
    if (file === 'new-post' || file === 'new-page') { await Promise.all(jobs); cur = blank(file.slice(4)); S.open = S.more = false; }
    else {
      let g; try { [g] = await Promise.all([get('page', { file }), ...jobs]); } catch (e) { if (e.status !== 404) throw e; return [topBar('writing'), h('main#main.page', h('div.wrap', h('h1', { tabIndex: -1 }, w.goneTitle), h('p.gap', w.gone), h('p.acts.gap', h('a.b', { href: '#/writing' }, w.all), h('a.q', { href: '#/bin' }, w.lookBin))))]; }
      cur = from(g);
    }
    if (innerWidth < 860) S.prev = 'off';
  } else { view?.close(); view = null; await Promise.all(jobs); }
  cur.offers = await loadOffers(themeNow()).catch(() => null);
  document.title = plain(W.app.in, { page: titleNow(), site: S.site.title });
  const tool = (k, f, more) => h('button', { type: 'button', onclick: f, ...more }, W.tools[k]), seg = (k, t) => h('button', { type: 'button', 'data-place': k, 'aria-pressed': S.prev === k, onclick: () => { S.prev = k; setPrev(); } }, t);
  const dots = h('button.icon', { type: 'button', 'aria-haspopup': 'menu', 'aria-expanded': 'false', 'aria-label': plain(W.list.more, { title: titleNow() }), onclick: e => { if (!cur.file) return; more(e.currentTarget, { file: cur.file, id: cur.id, online: cur.online, address: cur.address, title: field('Title') }, { focus: () => focusMode(true), bin: moveToBin }); } }, icon.dots());
  const title = h('textarea.ttl#ttl', { rows: 1, 'aria-label': w.title, placeholder: w.title, value: field('Title'), oninput: e => { const t = e.target; if (/\n/.test(t.value)) t.value = t.value.replace(/\n/g, ' '); setHeader('Title', t.value); fit(); addressHint(); document.title = plain(W.app.in, { page: titleNow(), site: S.site.title }); }, onkeydown: e => { if (e.key === 'Enter') { e.preventDefault(); $('#txt').focus(); } } });
  const text = h('textarea#txt', { 'aria-label': w.text, spellcheck: 'true', placeholder: w.here, value: cur.body, oninput: e => { cur.body = e.target.value; ghost(); touched(); view?.at(lineNow()); }, onkeydown: keys });
  return [h('div.ed', { 'data-prev': S.prev, class: S.only ? 'only' : '' },
    h('header.top', back('#/writing', w.back), h('div.where#where'), h('div.end',
      h('button.b.small.hideonly.hidesmall', { type: 'button', title: w.focusHelp, onclick: () => focusMode(true) }, w.focus), h('button.b.small#allb', { type: 'button', hidden: !S.only, title: w.leaveHelp, onclick: () => focusMode(false) }, w.leaveFocus),
      h('button.b.small.hideonly#stb', { type: 'button', 'aria-haspopup': 'dialog', 'aria-expanded': 'false', onclick: e => popup(e.currentTarget, stateForm(), 'pop') }), h('button.b.small.hideonly#pvb', { type: 'button', 'aria-pressed': S.prev !== 'off', onclick: () => { S.prev = S.prev === 'off' ? 'side' : 'off'; setPrev(); } }, S.prev === 'off' ? w.preview : w.closePreview),
      h('button.b.small.save#svb', { type: 'button', title: w.saveHelp, onclick: save }, w.save), h('span.hideonly', dots))),
    h('div#band'),
    h('main#main.panes', h('section.write', { 'aria-label': w.writing }, h('div.sheet', title,
      h('button.det#detb', { type: 'button', 'aria-expanded': S.open, 'aria-controls': 'details', onclick: () => openDetails(!S.open) }), h('div.details#details', { hidden: !S.open }, detailsForm()), h('div#bits', bits()),
      h('div.tools', { role: 'group', 'aria-label': W.tools.group }, tool('h', () => lineSign('## ')), tool('b', () => putIn('**', '**', W.tools.boldWords), { class: 'bold', title: W.tools.keyB }), tool('i', () => putIn('*', '*', W.tools.words), { class: 'ital', title: W.tools.keyI }), tool('link', linkDialog, { title: W.tools.keyK }), tool('list', () => lineSign('- ')), tool('quote', () => lineSign('> ')), tool('pic', () => pictureDialog(intoText())),
        h('button.r', { type: 'button', 'aria-haspopup': 'dialog', 'aria-expanded': 'false', onclick: e => popup(e.currentTarget, [h('p', W.tools.signsText), h('table.signs', h('tbody', W.tools.signsList.map(([a, b]) => h('tr', h('td.mono', a), h('td', b)))))], 'pop') }, W.tools.signs)),
      h('div.ink', { 'data-drop': W.pics.drop }, h('pre#ghost', { 'aria-hidden': 'true' }), text))),
    h('section.see', { 'aria-label': W.preview.label, class: S.phone ? 'narrow' : '' }, h('div.seebar', h('b', W.preview.label), h('span.soft.addr', W.preview.only), h('div.end', h('div.seg.placing', { role: 'group', 'aria-label': W.preview.where }, seg('side', W.preview.side), seg('full', W.preview.full)), phoneButton())), h('div.warns'), h('div.paper'))))];
}
export const phoneButton = (cls = '') => { const b = h('button.b.small', { type: 'button', class: cls, 'aria-pressed': S.phone, onclick: () => { S.phone = !S.phone; $('.see').classList.toggle('narrow', S.phone); b.setAttribute('aria-pressed', S.phone); b.textContent = (S.phone ? '✓ ' : '') + W.preview.phone; } }, (S.phone ? '✓ ' : '') + W.preview.phone); return b; };
export const intoText = () => ({ use: (n, alt) => { insertPicture(n, alt); if (!alt) toast(W.pics.noAlt); } });

/* Once it stands on the page */
export function writeShown(first) {
  if (!cur || !$('#txt')) return;
  ghost(); fit(); look(); bands(); addressHint(); if (S.prev !== 'off') setPrev();
  if (!first) return;
  const t = $('#txt'), n = S.goto; S.goto = null;
  if (n?.state) $('#stb').click();
  else if (n?.details) { openDetails(true); $('#fs').focus(); }
  else if (n?.line >= 0) { const ls = cur.body.split('\n'), i = Math.min(n.line, ls.length - 1), end = ls.slice(0, i + 1).join('\n').length; t.focus(); t.setSelectionRange(end - ls[i].length, end); ghost(); caretInView(); }
  else if (!field('Title') && cur.id !== 'index') $('#ttl').focus();
  else if (cur.is === 'draft' && innerWidth > 860) { t.focus({ preventScroll: true }); t.setSelectionRange(cur.body.length, cur.body.length); ghost(); }
  else $('.back').focus({ focusVisible: false });
}
const fit = () => { const e = $('#ttl'); if (e && !CSS.supports('field-sizing', 'content')) { e.style.height = 'auto'; e.style.height = e.scrollHeight + 'px'; } };
export const refit = fit;
const lineNow = () => { const t = $('#txt'); return t.value.slice(0, t.selectionStart).split('\n').length - 1; };
function keys(e) {
  const k = e.key.toLowerCase(), mod = e.ctrlKey || e.metaKey;
  if (mod && !e.shiftKey && !e.altKey && 'bik'.includes(k)) { e.preventDefault(); ({ b: () => putIn('**', '**', W.tools.boldWords), i: () => putIn('*', '*', W.tools.words), k: linkDialog })[k](); }
  else if (e.key === 'Enter' && !e.isComposing && !mod && !e.shiftKey) enterInList(e);
}

/* Two lines: what is on this computer, and what is online */
function look() {
  if (!cur || !$('#where')) return;
  const d = dirty(), t = cur.modified, here = cur.conflict ? h('span.bad', w.changedElsewhere) : d ? h('span.bad', w.notSaved) : cur.fresh ? w.fresh : plain(isToday(t) ? w.savedAt : w.savedOn, { when: when(t) });
  put($('#where'), h('div', here), h('div', !cur.online ? published() ? w.notOnline : w.notYet : cur.is === 'archived' && !d ? w.noList : d || !cur.same ? w.older : w.same));
  const k = kindNow(); put($('#stb'), glyph(k === 'live' && !cur.online ? 'ready' : k), k === 'scheduled' ? longDate(field('Date')) : k === 'live' ? cur.online ? W.state.live : W.state.ready : W.state[k], icon.down());
  put($('#detb'), detailLine()); if ($('#bits1')) $('#bits1').textContent = bitLine(); if ($('#fp')) $('#fp').textContent = 'content/' + cur.file; if ($('#on')) $('#on').textContent = lines(cur.other);
}
const lines = t => t.split('\n').filter(l => l.trim()).length;
function bands() {
  const b = $('#band'); if (!b || !cur) return;
  const c = cur, band = (text, ...x) => h('div.band', { role: 'status' }, h('p', text), x);
  put(b, c.conflict ? band(rich(w.conflict, { time: c.conflict.at }), button(w.compare, compare, 'b small'))
    : c.lost ? band(rich(w.lost), button(w.again, again, 'b small'))
      : c.failed ? band(rich(w.failed, { why: c.failed }), button(W.app.again, save, 'b small'))
        : c.offer ? band(rich(w.offer, { when: when(c.offer.at) }), button(w.bring, bring, 'b small'), button(w.different, different, 'q'), button(w.throw, throwAway, 'q'))
          : c.unsafe && c.unsafe.status ? band([w.copyOff, ' ', why(c.unsafe)]) : null);
}

/* ---------- The preview ---------- */
let drawT;
function redraw() { if (!view) return; clearTimeout(drawT); drawT = setTimeout(() => view?.draw(async () => { if (cur.fresh) { if (!dirty()) return Promise.reject(new Error(w.fresh + '.')); await make(); } await flushHead().catch(() => {}); return { file: cur.file, text: textNow() }; }), 250); }
function setPrev() {
  const ed = $('.ed'); ed.dataset.prev = S.prev; const b = $('#pvb'); b.textContent = S.prev === 'off' ? w.preview : w.closePreview; b.setAttribute('aria-pressed', S.prev !== 'off');
  $$('[data-place]').forEach(x => x.setAttribute('aria-pressed', x.dataset.place === S.prev));
  if (S.prev === 'off') { view?.close(); view = null; put($('.see .warns')); $('.msg')?.remove(); }
  else if (!view) {
    view = previewer($('.see .paper'), { title: W.preview.frame, warns: $('.see .warns'), onEscape: () => b.focus(),
      onLine(n) { if (S.prev === 'full' || innerWidth < 860) { S.prev = innerWidth < 860 ? 'off' : 'side'; setPrev(); } if (n < 0) return $('#ttl').focus(); const t = $('#txt'), p = t.value.split('\n').slice(0, n + 1).join('\n').length; t.focus(); t.setSelectionRange(p, p); ghost(); caretInView(); } });
    clearTimeout(drawT); redraw();
  }
  fit();
}

/* ---------- Focus mode ---------- */
export function focusMode(on) {
  S.only = on; $('.ed').classList.toggle('only', on); $('#allb').hidden = !on; $('#txt').focus(); ghost(); caretInView(); say(on ? w.focusOn : w.focusOff);
}

/* ---------- Details ---------- */
function openDetails(on) { S.open = on; $('#details').hidden = !on; $('#detb').setAttribute('aria-expanded', on); look(); }
function detailLine() {
  const d = W.details, one = t => h('span', t);
  return [isPost() && [one(longDate(field('Date')) || d.noDate), one(tags().join(', ') || d.noTags)], one(field('Description') ? d.description : d.noDescription), isPost() && one(field('Image') ? d.picture : d.noPicture), h('u', S.open ? d.close : d.open)];
}
function detailsForm() {
  const d = W.details, post_ = isPost(), date = field('Date'), day = /^(\d{4}-\d\d-\d\d)([ T].*)?$/.exec(date), fixed = cur.auto || ['index', '404', 'search'].includes(cur.id);
  const dated = post_ && h('div.field', h('label', { for: 'fd' }, d.date), day || !date ? h('input#fd', { type: 'date', value: day?.[1] || '', oninput: e => { setHeader('Date', e.target.value ? e.target.value + (day?.[2] || '') : ''); $('#dh').textContent = longDate(field('Date')); } }) : h('input#fd', { type: 'text', value: date, oninput: e => setHeader('Date', e.target.value) }), h('p.hint#dh', longDate(date)));
  return [dated, h('div.field', { class: post_ ? '' : 'full' }, h('label', { for: 'fa' }, d.address), h('input#fa', { type: 'text', 'aria-describedby': 'ah', disabled: !!fixed, spellcheck: 'false', autocapitalize: 'off', value: cur.name || cur.id.split('/').pop(), onchange: rename }), h('p.hint#ah')),
    post_ && h('div.field.full', h('label', { for: 'ft' }, d.tags), h('input#ft', { type: 'text', autocomplete: 'off', value: tags().join(', '), oninput: e => { setHeader('Tags', e.target.value); pressTags(); } }), h('div.sugg#sugg', { role: 'group', 'aria-label': d.used }, allTags().map(t => h('button', { type: 'button', 'data-t': t, 'aria-pressed': tags().includes(t), onclick: () => { const now = tags(); setHeader('Tags', (now.includes(t) ? now.filter(x => x !== t) : [...now, t]).join(', ')); $('#ft').value = tags().join(', '); pressTags(); } }, t)))),
    h('div.field.full', h('label', { for: 'fs' }, d.desc), h('textarea.f#fs', { rows: 2, value: field('Description'), oninput: e => setHeader('Description', e.target.value.replace(/\s*\n\s*/g, ' ')) }), h('p.hint', d.descHelp)),
    post_ && imageIsOne(cur.offers) && h('div.field.full', h('span.lab', d.cover), h('div.cover#cover', cover())),
    h('details.full.field', h('summary', rich(d.other, { n: h('span#on', String(lines(cur.other))) })), h('p.hint', d.otherHelp), h('textarea.f.mono#fo', { rows: 4, 'aria-label': d.otherLabel, spellcheck: 'false', value: cur.other, oninput: e => { cur.other = e.target.value; touched(); clearTimeout(setHeader.t); setHeader.t = setTimeout(() => flushHead().then(refreshBits, otherTrouble), 600); } }), h('p.other-err#othererr', { role: 'status' }), h('p.hint', rich(d.file, { file: h('span.mono#fp', cur.file) })))];
}
const pressTags = () => $$('#sugg button').forEach(b => b.setAttribute('aria-pressed', tags().includes(b.dataset.t)));
function cover() {
  const v = String(field('Image')), use = name => { setHeader('Image', name && assetOf(name)); put($('#cover'), cover()); $('#cover button').focus(); };
  return [v && shot(v), button(v ? W.details.change : W.details.choose, () => pictureDialog({ title: W.pics.cover, noAlt: true, use }), 'b small'), v && button(W.details.out, () => use(''), 'q')];
}
function rename(e) {
  const v = slug(e.target.value), id = cur.id.slice(0, cur.id.lastIndexOf('/') + 1) + v, bad = !v ? W.details.needs : S.pages.some(p => p.file !== cur.file && p.id === id) ? W.details.taken : '';
  if (bad) { $('#ah').textContent = bad; e.target.setAttribute('aria-invalid', 'true'); return; }
  e.target.removeAttribute('aria-invalid'); e.target.value = v; cur.young = false; cur.name = v === cur.id.split('/').pop() ? '' : v; touched(); addressHint();
}
function addressHint() {
  const a = $('#ah'); if (!a || !cur) return; const f = $('#fa');
  const base = cur.id.slice(0, cur.id.lastIndexOf('/') + 1), auto = cur.fresh || cur.young ? slug(field('Title')) : '', name = cur.name || (auto && freeName(auto)) || cur.id.slice(base.length);
  if (f && f !== document.activeElement) f.value = name;
  const full = (bare(siteAddress()) || '') + '/' + (cur.id === 'index' ? '' : base + name);
  a.textContent = cur.name && cur.online ? plain(W.details.leads, { address: full }) : full;
}

/* ---------- What the theme offers here ---------- */
const mine = () => pageOptions(cur.offers, isPost() ? 'post' : 'page', all().Template);
const read = x => headerValue(all(), x);
/* Lines that only other themes use. The program knows which themes read which names */
function unused() {
  if (!S.known) return []; const here = cur.offers?.options || [], known = Object.fromEntries(Object.entries(S.known).map(([k, v]) => [k.toLowerCase(), v]));
  return Object.entries(all()).filter(([k, v]) => !empty(v) && known[k.toLowerCase()] && !['template', 'image', 'description', 'title', 'date', 'tags', 'hidden', 'aliases'].includes(k.toLowerCase()) && !here.some(x => x.store === 'header' && !x.file && findName({ [k]: v }, x) !== undefined)).map(([name, value]) => ({ name, value, theme: themeOf(known[name.toLowerCase()][0]).title }));
}
const bitLine = () => mine().length ? summary(mine(), read, cur.offers.guessed) : plain(W.offers.dontUse, { theme: themeOf(themeNow()).title });
function bits() {
  const list = mine(), un = unused(), t = themeOf(themeNow()); if (cur.auto === 'missing' || (!list.length && !un.length)) return null;
  const pic = h('img', { alt: '' }); if (t.picture) picture(t.picture.replace(/^\/?api\//, '')).then(u => { pic.src = u; }, () => {});
  const b = h('button.bit#bitb', { type: 'button', 'aria-expanded': S.more, 'aria-controls': 'offers', onclick: () => { S.more = !S.more; $('#offers').hidden = !S.more; b.setAttribute('aria-expanded', S.more); if (S.more) put($('#offers'), offersForm()); } },
    t.picture && pic, h('span', h('b', list.length ? plain(isPost() ? W.offers.post : W.offers.page, { theme: t.title }) : W.offers.otherThemes), h('span.soft#bits1', bitLine())), icon.down());
  return [b, h('div.offers#offers', { hidden: !S.more }, S.more && offersForm())];
}
function refreshBits() { if ($('#bits') && !$('#bits').contains(document.activeElement)) put($('#bits'), bits()); }
function offersForm() {
  const un = unused(), t = themeOf(themeNow()).title;
  return [guessText(cur.offers, t), offerFields(mine(), { get: read, set: (x, v) => setHeader(headerName(all(), x), v) }, 9),
    un.length ? h('div.unused', h('b', W.offers.kept), h('p', plain(un.length === 1 ? W.offers.keptOne : W.offers.keptMany, { theme: t })), h('ul', un.map(u => h('li', h('span', plain(W.offers.of, { name: u.name, value: typeof u.value === 'object' ? '…' : u.value, theme: u.theme })), button([W.offers.takeOut, h('span.vh', ': ' + u.name)], () => { setHeader(u.name, null); put($('#bits'), bits()); ($('#bitb') || $('#txt')).focus(); }, 'q'))))) : null];
}

/* ---------- Draft, on a date, for readers, archived ---------- */
const later = date => { const s = W.state, y = S.way || {}; return plain(y.way === 'git' ? s.git : y.way === 'sftp' && y.what === 'site' ? s.site : y.way === 'folder' ? s.folder : s.plain, { date }); };
export { later };
function stateForm() {
  const s = W.state, now = kindNow(), one = (k, t, d) => h('label.pick', h('input', { type: 'radio', name: 'st', value: k, checked: now === k, onchange: () => setKind(k) }), h('span', h('b', t), h('span.hint', d)));
  return h('fieldset.plainset.statepop', h('legend.vh', s.what), one('draft', s.draft, cur.online ? s.draftOff : s.draftOnly), one('live', cur.online ? s.live : s.ready, s.goes), isPost() && one('scheduled', s.scheduled, s.waits),
    now === 'scheduled' && h('div.when', h('label.vh', { for: 'sd' }, s.dateOut), h('input#sd', { type: 'date', min: tomorrow(), value: String(field('Date')).slice(0, 10), onchange: e => { if (e.target.value > today()) { setDate(e.target.value); $('#pop .note').textContent = later(longDate(e.target.value)); } } }), h('p.note', later(longDate(field('Date'))))),
    cur.id !== 'index' && one('archived', s.archived, s.leaves));
}
function setDate(d) { setHeader('Date', d); if ($('#fd')) { $('#fd').value = d; $('#dh').textContent = longDate(d); } if (kindNow() === 'scheduled') cur.want = { to: 'scheduled' }; look(); }
function setKind(k) {
  cur.want = k === cur.is ? null : { to: k };
  if (k === 'scheduled' && !(String(field('Date')).slice(0, 10) > today())) setDate(tomorrow());
  if (k === 'live' && !cur.online && isPost() && String(field('Date')).slice(0, 10) > today()) setDate(today());
  touched(); put($('#pop'), stateForm()); placePop(); $('#pop input:checked').focus();
}

/* ---------- Links and the bin ---------- */
function linkDialog() {
  const t = $('#txt'), s = t.selectionStart, e = t.selectionEnd, sel = t.value.slice(s, e), l = W.link;
  const words = h('input#lw', { type: 'text', value: sel, autocomplete: 'off' }), address = h('input#la', { type: 'text', placeholder: 'https://', spellcheck: 'false' }), web = h('div.field', h('label', { for: 'la' }, l.address), address);
  const to = h('select#lp', { onchange: () => { web.hidden = !!to.value; } }, h('option', { value: '' }, l.another), S.pages.filter(p => p.id !== '404' && p.file !== cur.file).map(p => h('option', { value: p.id }, shorten(label(p), 60))));
  dialog([h('h2', l.title), h('form', { onsubmit: ev => {
    ev.preventDefault(); const a = address.value.trim(), url = to.value ? '%base_url%' + (to.value === 'index' ? '' : '?' + to.value) : /^(\w[\w+.-]*:|\/|#|%)/.test(a) ? a : 'https://' + a;
    closeDialog(); t.focus(); t.setSelectionRange(s, e); insert(`[${inBrackets(words.value) || l.word}](${urlIn(url)})`); caretInView();
  } }, h('div.field', h('label', { for: 'lw' }, l.words), words), h('div.field', h('label', { for: 'lp' }, l.where), to), web, h('div.acts', h('button.b.save', l.go), cancel()))]);
  (sel ? to : words).focus();
}
async function moveToBin() {
  const c = cur; if (!c.file) return;
  if (dirty()) { try { await keepSafe(); await post('bin/keep', { file: c.file, text: textNow() }); } catch (e) { return trouble(e); } }
  await toBin({ file: c.file, online: c.online, title: field('Title'), id: c.id }, () => { closeWriting(); go('writing'); });
}

/* ---------- Two versions ---------- */
function compare() {
  const c = W.compare, x = cur.conflict;
  dialog([h('h2', c.title), h('p', c.lead), diffView(textNow(), x.text.replace(/\r\n?/g, '\n'), [c.here, c.notSaved], [c.file, plain(c.changedAt, { time: x.at })]), h('p.other-err#cerr', { role: 'status' }),
    h('div.acts', button(c.mine, () => solve('mine')), button(c.take, () => solve('file')), button(c.both, () => solve('both')))], true);
}
let solving = false;
async function solve(how) {
  if (solving) return; solving = true; const c = cur, x = c.conflict;
  try {
    await flushHead().catch(() => {}); const mineText = textNow();
    if (how === 'mine') await post('bin/keep', { file: c.file, text: x.text });
    if (how === 'file') await post('bin/keep', { file: c.file, text: mineText });
    if (how === 'both') {
      const folder = c.file.includes('/') ? c.file.slice(0, c.file.lastIndexOf('/')) : '', title = plain(W.compare.fromFile, { title: field('Title') || W.list.noTitle });
      const r = await post('page/new', { folder, title, template: c.kind }), g = await get('page', { file: r.file }), [head, body] = split(x.text), f = await post('page/fields', { text: head, set: { Title: title } });
      await send('page', { file: r.file, text: f.text + body, seen: g.seen });
    }
    if (how === 'file') { await drop('safety', { file: c.file }); cur = from(await get('page', { file: c.file })); cur.offer = null; closeDialog(); moved(cur.file, true); }
    else { c.conflict = null; c.seen = x.seen; c.saved = '\u0000'; closeDialog(); if (!await save()) return; }
    toast({ mine: W.compare.didMine, file: W.compare.didFile, both: W.compare.didBoth }[how]);
  } catch (e) { if ($('#cerr') && dlg.open) $('#cerr').textContent = why(e); else trouble(e); } finally { solving = false; }
}
/* The file is gone: a new one takes the text */
async function again() {
  const c = cur, text = textNow();
  try {
    const r = await post('page/new', { folder: c.file.includes('/') ? c.file.slice(0, c.file.lastIndexOf('/')) : '', title: field('Title'), template: c.kind }), g = await get('page', { file: r.file });
    const s = await send('page', { file: r.file, text, seen: g.seen });
    Object.assign(c, { file: r.file, id: idOf(r.file), seen: s.seen, saved: text, lost: false, want: null, name: '', is: 'draft', young: false }); moved(c.file); await loadPages().catch(() => {}); bands(); look();
  } catch (e) { trouble(e); }
}
async function bring() {
  const o = cur.offer, at = when(o.at), [head, body] = split(o.text);
  try { if (dirty()) await post('bin/keep', { file: cur.file, text: textNow() }); const r = await post('page/fields', { text: head, set: {} }); cur.head = head; cur.body = body; cur.pend = {}; cur.fields = r.fields; cur.headers = r.headers; cur.other = cur.otherSeen = r.other; cur.offer = null; cur.copy = null; } catch (e) { return trouble(e); }
  closeDialog(); moved(cur.file, true); toast(plain(w.brought, { when: at }));
}
async function throwAway() { try { await drop('safety', { file: cur.file }); cur.offer = null; cur.copied = false; bands(); $('#txt').focus(); toast(w.thrown); } catch (e) { trouble(e); } }
function different() { const o = cur.offer; dialog([h('h2', W.safety.title), diffView(textNow(), o.text.replace(/\r\n?/g, '\n'), [W.safety.file], [plain(W.safety.yours, { when: when(o.at) })]), h('div.acts', button(w.bring, bring, 'b save'), cancel(W.app.close))], true); }

/* ---------- Leaving ---------- */
export function askLeave(to) {
  dialog([h('h2', w.leaveTitle), h('p', plain(w.leave, { title: titleNow() })), h('p.other-err#lerr', { role: 'status' }), h('div.acts', button(w.leaveSave, async () => { if (await save()) { closeDialog(); to(); } else closeDialog(); }, 'b save'),
    button(w.leaveNot, async () => { try { await keepSafe(); closeDialog(); to(); } catch (e) { $('#lerr').textContent = plain(w.noCopy, { why: why(e) }); } }), cancel(w.stay))]);
}
export const wholeText = () => cur ? textNow() : '';
export const dropPicture = f => { if (cur && $('#txt')) takeFile(f, intoText()); };
document.addEventListener('selectionchange', () => { if (S.only && document.activeElement?.id === 'txt') ghost(); });
