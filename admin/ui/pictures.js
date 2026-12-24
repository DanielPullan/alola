/* Pictures: choosing one, adding one, and cleaning those that are there */
import { $, h, plain, put, rich } from './dom.js';
import { W } from './words.js';
import { S, size } from './state.js';
import { forgetPictures, get, picture, post } from './api.js';
import { assetOf } from './ink.js';
import { back, button, cancel, closeDialog, dialog, dlg, h1, page, refreshed, toast, tried, why } from './parts.js';

const w = W.pics;
export async function loadPictures() { const r = await get('pictures'), l = Array.isArray(r) ? r : r.pictures; S.pictures = new Map(l.map(p => [p.name, p])); return S.pictures; }
/* An <img> for a picture of the site, by its address in a file */
export const nameIn = v => { const n = v.replace(/^%assets_url%\//, ''); try { return decodeURIComponent(n); } catch { return n; } };
export function shot(v) {
  const i = h('img', { alt: '' }), n = nameIn(v);
  if (!v.startsWith('%assets_url%/') && !S.pictures?.has(n)) return null;
  const load = () => picture('pictures/file?name=' + encodeURIComponent(n)).then(u => { i.src = u; }, () => i.replaceWith(h('span.none')));
  new IntersectionObserver((e, o) => { if (e.some(x => x.isIntersecting)) { o.disconnect(); load(); } }).observe(i);
  return i;
}
const pixels = p => p.width ? `${p.width} × ${p.height}` : '';

/* o: title, use(name, alt), noAlt, replacing, alt, note, chosen, full */
let current = null;
export async function pictureDialog(o) {
  try { await loadPictures(); } catch (e) { return toast(why(e), { stay: true }); }
  current = o;
  const names = [...S.pictures.keys()].reverse(), chosen = o.chosen || names[0], full = o.full;
  const alt = h('input#alt', { type: 'text', autocomplete: 'off', value: o.alt || '' });
  const form = h('form', { onsubmit: tried(async e => {
    e.preventDefault(); let n = $('input[name=pic]:checked', dlg)?.value; if (!n) return;
    if (full && n === full.name && $('#fullsize')?.checked) { n = (await upload(full.file, true, full.name)).name; forgetPictures(); }
    closeDialog(); await loadPictures(); await o.use(n, alt.value.trim());
  }) },
  h('fieldset.plainset', h('legend.soft', !names.length ? w.none : o.noAlt || o.replacing ? w.helpNoText : w.help), h('div.picgrid', names.map(n => h('label', h('input', { type: 'radio', name: 'pic', value: n, checked: n === chosen }), shot(assetOf(n)), n)))),
  button(w.choose, () => $('#file').click(), 'b small'), o.note, h('p.other-err#picerr', { role: 'status' }),
  !o.noAlt && h('div.field.gap', h('label', { for: 'alt' }, w.alt), alt, h('p.hint', w.altHelp)),
  h('div.acts', h('button.b.save', { disabled: !names.length }, o.noAlt ? w.use : w.go), cancel()));
  dialog([h('h2', o.title || w.put), form]);
  if (o.note) (o.noAlt ? $('input[name=pic]:checked', dlg) : alt)?.focus();
}
const upload = (file, keep, instead) => post('pictures', file, { name: file.name || 'picture.png', keep_size: keep ? 1 : 0, instead });

/* The site gets a copy; the program cleans it. The person's own file is never touched. */
export async function takeFile(file, o) {
  o ||= current; if (!file || !o) return;
  const fail = t => { const e = $('#picerr'); if (dlg.open && e) e.textContent = t; else toast(t, { stay: true }); };
  if (!file.type.startsWith('image/')) return fail(w.notOne);
  if (file.size > 50 * 1024 * 1024) return fail(w.tooBig);
  if (dlg.open && $('#picerr')) $('#picerr').textContent = w.adding; else toast(w.adding, { stay: true });
  let r; try { r = await upload(file); } catch (e) { return fail(e.message ? why(e) : w.cant); }
  put($('#toast')); forgetPictures();
  const grew = r.converted && r.after.bytes > r.before.bytes, less = r.after && r.before && r.after.width < r.before.width;
  await pictureDialog({ ...o, alt: (dlg.open && $('#alt')?.value) || o.alt, chosen: r.name, full: less ? { file, name: r.name } : null,
    note: h('div.unused.gap', rich(w.own), less ? [' ', plain(grew ? w.fewer : w.smaller, { before: pixels(r.before), after: pixels(r.after), size: size(r.before.bytes), newSize: size(r.after.bytes) }), h('label.pick', h('input#fullsize', { type: 'checkbox' }), w.full)] : null, grew && [' ', plain(w.asJpeg, { size: size(r.before.bytes), newSize: size(r.after.bytes) })]) });
}

/* Those that were there already */
export async function myPicturesView() {
  const m = W.mypics, all = [...(await loadPictures()).values()], bad = all.filter(p => p.place || p.too_large || p.details), chosen = new Set(bad.map(p => p.name));
  document.title = plain(W.app.in, { page: m.title, site: S.site.title });
  const go = button(m.clean(chosen.size), tried(async () => {
    go.disabled = true; go.textContent = m.cleaning;
    try {
      const r = await post('pictures/clean', { files: [...chosen] }); forgetPictures(); refreshed();
      const failed = (r.failed || []).map(f => plain(m.failed, { name: f.name, why: [f.error, f.hint].filter(Boolean).join(' ') }));
      toast([m.done(r.cleaned.length), ...failed].join(' '), { stay: !!failed.length });
    } finally { go.disabled = false; go.textContent = m.clean(chosen.size); }
  }), 'b save');
  const row = p => h('label.shotrow', h('input', { type: 'checkbox', checked: true, onchange: e => { if (e.target.checked) chosen.add(p.name); else chosen.delete(p.name); go.textContent = m.clean(chosen.size); go.disabled = !chosen.size; } }), shot(assetOf(p.name)),
    h('span', h('b', p.name), h('span.hint', [p.place && m.place, !p.place && p.details && m.details, p.too_large && plain(m.large, { size: [pixels(p), size(p.bytes)].filter(Boolean).join(', ') })].filter(Boolean).join('. '))));
  return page('settings', [h('p', back('#/settings', W.settings.title)), h1(m.title), h('p.soft.below', !all.length ? m.none : bad.length ? m.lead : m.fine),
    bad.length ? [bad.map(row), h('div.acts.gap', go)] : null, bad.length && all.length > bad.length ? h('p.hint.gap', m.others(all.length - bad.length)) : null], 'pubgrid');
}
