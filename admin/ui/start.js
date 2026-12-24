/* 1. First start, and choosing a folder */
import { $, h, icon, plain, put, rich } from './dom.js';
import { W } from './words.js';
import { S, joinPath, lastPart, shortPath, slug } from './state.js';
import { get, post } from './api.js';
import { button, cancel, closeDialog, dialog, h1, toast, tried, why } from './parts.js';

let newIn = '', enter = async () => {};
export const onEnter = f => { enter = f; };

export function startView() {
  document.title = W.app.name; newIn ||= S.app.new_in || S.app.home || '';
  const w = W.start, name = h('input#nn', { type: 'text', autocomplete: 'off', 'aria-describedby': 'nh', oninput: () => { where.textContent = target(name.value); } });
  const where = h('span#nf', target('')), err = h('p.other-err', { role: 'status' }), make = h('button.b.go.big', w.go);
  const form = h('form', { onsubmit: async e => {
    e.preventDefault(); make.disabled = true; make.textContent = w.making; err.textContent = '';
    try { const title = name.value.trim() || w.myBlog; const r = await post('new', { folder: joinPath(newIn, slug(name.value) || w.slug), title }); await enter(r.site, title); }
    catch (x) { err.textContent = why(x); } finally { make.disabled = false; make.textContent = w.go; }
  } }, h('div.field', h('label', { for: 'nn' }, w.called), name, h('p.hint#nh', rich(w.later, { folder: where }), ' ', button(w.another, () => chooseFolder('new'), 'q'))), make, err);
  const others = (S.app.recent || []).filter(r => r.folder !== S.site?.folder);
  return [h('main#main.sea.all', h('div.shore', h('div.wrap', h1(w.title, 'hero'), h('p.lede.first-lede', w.lead),
    h('div.first', h('div', h('h2', w.make), form),
      h('div', h('h2', w.open), h('div.dropbox', h('p', w.choose), button(w.chooseButton, () => chooseFolder('open'), 'b big')), h('p.hint.start-hint', w.safe),
        others.length ? h('div.recent', h('h3.lab', w.recent), h('ul.folders', others.slice(0, 6).map(r => h('li', h('button', { type: 'button', onclick: tried(() => open(r.folder)) }, icon.folder(), r.title || lastPart(r.folder), h('span.soft', shortPath(r.folder))))))) : null)))),
  h('div.wrap', icon.boat()), h('div.wave'), h('div.water', h('div.wrap', h('div.place', h('h2', w.below)), h('p.first-water', w.belowText))))];
}
const target = title => shortPath(joinPath(newIn, slug(title) || W.start.slug));
async function open(folder) { const r = await post('open', { folder }); closeDialog(); await enter(r.site); }

/* The browser can't show the system's own window for folders, so this is a list to walk through */
export async function chooseFolder(why_, done, at = why_ === 'new' ? newIn : S.app.last_in) {
  const w = W.folders; let r;
  try { r = await get('folders', { in: at || undefined }); } catch (e) { if (at) { try { r = await get('folders'); } catch { /* said below */ } } if (!r) return toast(why(e), { stay: true }); }
  S.app.last_in = r.folder;
  const walk = f => chooseFolder(why_, done, f), name = lastPart(r.folder), site = r.site;
  if (why_ === 'open' && site) return dialog(siteIntro(r, name, () => walk(r.parent)));
  const err = h('p.other-err', { role: 'status' });
  const use = tried(async () => {
    if (why_ === 'new') { newIn = r.folder; if ($('#nf')) $('#nf').textContent = target($('#nn').value); closeDialog(); $('#nn')?.focus(); return; }
    try { await done(r.folder); closeDialog(); } catch (e) { err.textContent = why(e); }
  });
  const empty = !r.folders.length;
  dialog([h('h2', w[why_]), h('p.soft', shortPath(r.folder) || r.folder), why_ === 'theme' && h('p.hint', w.noTheme),
    h('ul.folders', r.parent && h('li', h('button', { type: 'button', onclick: () => walk(r.parent) }, icon.back(), w.up)),
      r.folders.map(f => h('li', h('button', { type: 'button', onclick: () => walk(f.folder) }, icon.folder(), f.name, h('span.soft', why_ === 'open' && f.site ? w.hasSite : ''))))),
    empty && h('p.hint.gap-s', why_ === 'open' ? plain(w.noSite, { name }) : w.none), err,
    h('div.acts', why_ !== 'open' && button(why_ === 'new' ? w.useIn : w.use, use, 'b save'), cancel())]);
  $('.folders button', $('#dlg'))?.focus();
}
function siteIntro(r, name, another) {
  const w = W.folders, s = r.site, err = h('p.other-err', { role: 'status' }), notes = s.warnings || [];
  const openIt = async () => { put(err); try { await open(r.folder); } catch (e) { err.textContent = why(e); } };
  return [h('h2', s.title || name), s.posts !== undefined && h('p', rich(w.has(s.posts, s.pages), { theme: s.theme_title || s.theme || '' }), notes.length ? '' : ' ' + w.works),
    notes.length ? [h('p.gap-s', w.know), h('ul', notes.map(n => h('li', n)))] : null, h('p.hint', w.nothing), err,
    h('div.acts', button(w.openIt, openIt, 'b go'), button(w.another, another), cancel())];
}
