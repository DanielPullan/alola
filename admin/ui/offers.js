/* What a theme offers. The same fields for the whole site, a page and a post. */
import { $, h, icon, plain, put } from './dom.js';
import { W, and } from './words.js';
import { S, empty, isYes, longDate, near, upper } from './state.js';
import { get as ask } from './api.js';
import { button, say } from './parts.js';
import { pictureDialog, shot } from './pictures.js';

const w = W.offers, LISTS = ['rows', 'map', 'values', 'table'];
const shapeOf = x => x.kind === 'list' ? x.shape : LISTS.includes(x.kind) ? x.kind : null;
export const nameOf = x => x.label || x.name;

/* ---------- Which ones ---------- */
export async function loadOffers(name) {
  if (!S.offers.has(name)) S.offers.set(name, await ask('theme/offers', { name }));
  return S.offers.get(name);
}
/* The details and the settings have fields of their own for these */
const isOne = (x, ...names) => [x.name, ...(x.also || [])].some(n => names.includes(n.toLowerCase()));
const hasOwn = (x, post) => isOne(x, 'title', 'date', 'tags', 'template', 'hidden') || (isOne(x, 'description') && !shapeOf(x)) || (post && isOne(x, 'image') && x.kind === 'picture');
export const siteOptions = o => (o?.options || []).filter(x => x.places.includes('site') && !(x.store === 'theme_config' && ['menu', 'language'].includes(x.name)));
export function pageOptions(o, kind, template) {
  const t = String(template || '').replace(/\.twig$/, '');
  return (o?.options || []).filter(x => x.places.includes(kind) && !hasOwn(x, kind === 'post') && (!x.templates?.length || x.templates.includes(t)));
}
/* Whether a post's Image is what the details take it for: one picture */
export const imageIsOne = o => !(o?.options || []).some(x => x.places.includes('post') && isOne(x, 'image') && shapeOf(x));

/* A header's name in a file may be written another way */
export const findName = (all, x) => { const names = [x.name, ...(x.also || [])].map(n => n.toLowerCase()); return Object.keys(all || {}).find(k => names.includes(k.toLowerCase())); };
export const headerValue = (all, x) => { const k = findName(all, x); return k !== undefined ? all[k] : near(all, x.name); };
export const headerName = (all, x) => findName(all, x) || x.also?.[0] || x.name;

/* ---------- The fields ---------- */
/* get(x), set(x, value or null) */
export function offerFields(list, { get, set }, calm = 7) {
  const one = x => offer(x, () => get(x), v => set(x, v));
  if (list.length <= calm) return list.map(one);
  return grouped(list).map(([title, xs]) => {
    const n = xs.filter(x => !empty(get(x))).length;
    return h('details.group', h('summary', title, h('span.soft', n ? w.setCount(n) : and(xs.slice(0, 3).map(nameOf)) + (xs.length > 3 ? '…' : ''))), xs.map(one));
  });
}
/* By the first part of the name where there is one, as in contact.form.title, else by what they are */
function grouped(list) {
  const first = x => x.name.includes('.') ? x.name.split('.')[0] : '', most = list.filter(x => first(x)).length && new Set(list.map(first).filter(Boolean)).size === 1 ? 1 : 0, out = new Map();
  for (const x of list) {
    const p = x.name.split('.'), by = p.length > most + 1 ? upper(p[most].replace(/[-_]/g, ' ')) : ['picture', 'colour'].includes(x.kind) ? w.groups.looks : x.kind === 'link' || shapeOf(x) ? w.groups.links : ['text', 'long'].includes(x.kind) ? w.groups.words : w.groups.others;
    if (!out.has(by)) out.set(by, []); out.get(by).push(x);
  }
  return [...out];
}

const idFor = x => 'o-' + (x.file || x.store || '').replace(/\W/g, '') + x.name.replace(/[^\w-]/g, '_');
const text = v => typeof v === 'object' ? JSON.stringify(v) : String(v);
function offer(x, get, set) {
  const box = h('div.offer'), id = idFor(x), value = () => { const v = get(); return empty(v) ? '' : v; };
  const redraw = () => { const had = box.contains(document.activeElement) && document.activeElement.id; put(box, inside()); if (had !== false) (had && box.querySelector('#' + CSS.escape(had)) || $('input,select,button', box))?.focus(); };
  function inside() {
    const v = value(), auto = v === '', lab = id + '-l', shape = shapeOf(x);
    if (x.kind === 'yesno') return h('label.pick.flush', h('input', { type: 'checkbox', id, checked: auto ? !!x.default : isYes(v), onchange: e => set(e.target.checked === !!x.default ? null : e.target.checked) }), h('span', h('b', nameOf(x)), h('span.hint', x.help)));
    if (shape) {
      if (!auto && !fits(shape, v)) return [h('span.lab', nameOf(x)), h('p.hint', x.help), h('p.hint', other(v))];
      return [h('div.oh', h('span.lab', { id: lab }, nameOf(x))), h('p.hint', x.help), listField(x, id, v || null, l => set(l))];
    }
    if (typeof v === 'object') return [h('span.lab', nameOf(x)), h('p.hint', x.help), h('p.hint', other(v))];
    const autoBox = h('input', { type: 'checkbox', id: id + '-a', checked: auto, onchange: e => {
      if (e.target.checked) { set(null); redraw(); } else if (isSlider(x)) { set(middle(x)); redraw(); } else { box.querySelector('#' + CSS.escape(id))?.focus(); e.target.checked = auto; }
    } });
    const out = h('output', text(v)), again = x.kind === 'picture' || x.kind === 'colour' || x.kind === 'choice';
    return [h('div.oh', h('span.lab', { id: lab }, nameOf(x), isSlider(x) && !auto && [': ', out]), h('label.pick', autoBox, h('span', w.leave, h('span.vh', ': ' + nameOf(x))))), x.help && h('p.hint', x.help),
      input(x, id, lab, v, n => { const was = value() === ''; set(empty(n) ? null : n); if (isSlider(x)) { if (was) return redraw(); out.textContent = n; } if (again) redraw(); else autoBox.checked = empty(n); })];
  }
  put(box, inside());
  return box;
}
/* A slider only where each step can be hit. The descriptions have no steps: 0 to 5 is a measure such as metres, others count */
const isSlider = x => x.kind === 'number' && x.min !== null && x.max !== null && x.max !== undefined && x.max - x.min <= 20;
const middle = x => Math.round((x.min + x.max) / 2);
/* The field for one value. `lab` is the id of its label */
function input(x, id, lab, v, give) {
  const more = { id, 'aria-labelledby': lab }, val = text(v), typed = { oninput: e => give(e.target.value) };
  if (isSlider(x)) return h('input', { type: 'range', ...more, min: x.min, max: x.max, step: x.min === 0 && x.max <= 5 ? .1 : 1, value: v === '' ? middle(x) : v, oninput: e => give(Number(e.target.value)) });
  if (x.kind === 'number') return h('input', { type: 'text', inputmode: 'decimal', ...more, value: val, oninput: e => { const n = e.target.value.trim(); give(n !== '' && !isNaN(n) ? Number(n) : n); } });
  if (x.kind === 'yesno') return h('input', { type: 'checkbox', ...more, checked: isYes(v), onchange: e => give(e.target.checked) });
  if (x.kind === 'long') return h('textarea.f', { rows: 2, ...more, value: val, ...typed });
  if (x.kind === 'date') return /^(\d{4}-\d\d-\d\d)?$/.test(val) ? h('input', { type: 'date', ...more, value: val, title: longDate(val), ...typed }) : h('input', { type: 'text', ...more, value: val, ...typed });
  if (x.kind === 'link') return h('input', { type: 'text', inputmode: 'url', spellcheck: 'false', ...more, value: val, placeholder: 'https://', ...typed });
  if (x.kind === 'choice') return h('select', { ...more, value: val, onchange: e => give(e.target.value) }, h('option', { value: '' }, w.upToTheme), !x.choices.includes(val) && val && h('option', { value: val }, val), x.choices.map(c => h('option', { value: c }, c)));
  if (x.kind === 'colour') return h('p.mix', h('input', { type: 'color', ...more, value: /^#[0-9a-f]{6}$/i.test(val) ? val : '#888888', onchange: e => give(e.target.value) }), h('span', val));
  if (x.kind === 'picture') return h('div.cover', val && shot(val), button(val ? W.details.change : W.details.choose, () => pictureDialog({ title: nameOf(x), noAlt: true, use: n => { give('%assets_url%/' + n); document.getElementById(id)?.focus(); } }), 'b small', more));
  return h('input', { type: 'text', ...more, value: val, ...typed });
}

/* ---------- Lists ----------
   Four ways to write one in YAML. Here each is a list of rows, and a row has a value for each field. What a row
   has besides its fields is kept. */
const isMap = v => typeof v === 'object' && v !== null && !Array.isArray(v);
/* The file has another kind of thing here than the field can show */
const other = v => plain(w.otherwise, { what: Array.isArray(v) ? w.aList : isMap(v) ? w.aGroup : w.aText });
const fits = (shape, v) => shape === 'map' ? isMap(v) || (Array.isArray(v) && !v.length) : shape === 'values' ? Array.isArray(v) ? v.every(i => !isMap(i)) : typeof v !== 'object' : Array.isArray(v) && v.every(shape === 'table' ? Array.isArray : isMap);
export function toRows(shape, fields, v) {
  if (empty(v)) return [];
  if (shape === 'rows') return v.map(r => ({ rest: r, of: fields.map(f => near(r, f.name)) }));
  if (shape === 'table') return v.map(r => ({ rest: r, of: fields.map((f, i) => r[i]) }));
  if (shape === 'values') return (Array.isArray(v) ? v : [v]).map(r => ({ rest: null, of: [r] }));
  return Object.entries(v).map(([k, r]) => ({ rest: r, of: [k, ...(fields.length === 2 ? [isMap(r) ? near(r, fields[1].name) : r] : fields.slice(1).map(f => near(r, f.name)))] }));
}
export function fromRows(shape, fields, rows) {
  const full = rows.filter(r => shape === 'map' ? !empty(r.of[0]) : r.of.some(v => !empty(v)));
  if (!full.length) return null;
  const into = (r, from) => fields.slice(from).reduce((o, f, i) => withDot(o, f.name, empty(r.of[i + from]) ? null : r.of[i + from]), isMap(r.rest) ? r.rest : {});
  if (shape === 'rows') return full.map(r => into(r, 0));
  if (shape === 'table') return full.map(r => [...r.of.map(v => empty(v) ? '' : v), ...(Array.isArray(r.rest) ? r.rest.slice(fields.length) : [])]);
  if (shape === 'values') return full.map(r => r.of[0]);
  return Object.fromEntries(full.map(r => [String(r.of[0]), fields.length === 2 && !isMap(r.rest) ? r.of[1] ?? '' : into(r, 1)]));
}
/* A copy of `o` with the value at a name such as form.title, or without it */
export function withDot(o, name, v) {
  const out = { ...o }, [first, ...rest] = Object.hasOwn(out, name) ? [name] : name.split('.');
  const n = rest.length ? withDot(isMap(out[first]) ? out[first] : {}, rest.join('.'), v) : v;
  if (n === null || (rest.length && !Object.keys(n).length)) delete out[first]; else out[first] = n;
  return out;
}

function listField(x, id, value, give) {
  const shape = shapeOf(x), fields = x.fields || [], rows = toRows(shape, fields, value), box = h('div'), big = fields.length > 2 || fields.some(f => shapeOf(f) || ['picture', 'long', 'colour'].includes(f.kind));
  const send = () => give(fromRows(shape, fields, rows)), title = i => { const v = rows[i].of.find(v => typeof v === 'string' && v); return v ? v.replace('%assets_url%/', '').slice(0, 40) : plain(w.line, { n: i + 1 }); };
  const at = (k, i) => box.querySelector('#' + CSS.escape(`${id}-${k}${i}`));
  const btn = (k, ic, i, t, f, off) => h('button.icon', { type: 'button', id: `${id}-${k}${i}`, 'aria-label': plain(t, { name: title(i) }), disabled: !!off, onclick: f }, ic());
  function move(i, d) { [rows[i], rows[i + d]] = [rows[i + d], rows[i]]; send(); draw(); const [a, b] = d < 0 ? 'ud' : 'du'; (at(a, i + d).disabled ? at(b, i + d) : at(a, i + d)).focus(); say(plain(w.isNow, { name: title(i + d), n: i + d + 1 })); }
  const buttons = i => h('span.btns', btn('u', icon.up, i, w.up, () => move(i, -1), !i), btn('d', icon.dn, i, w.down, () => move(i, 1), i === rows.length - 1), btn('x', icon.x, i, w.out, () => { rows.splice(i, 1); send(); draw(); add.focus(); }));
  function cell(i, j) {
    const f = fields[j], cid = `${id}-${i}-${j}`, v = empty(rows[i].of[j]) ? '' : rows[i].of[j], set = n => { rows[i].of[j] = n; send(); if (['picture', 'colour'].includes(f.kind)) draw(); };
    const label = h('span', { id: cid + '-l', class: big ? 'mini-lab' : 'vh' }, nameOf(f), h('span.vh', ' ' + plain(w.ofLine, { n: i + 1 })));
    if (shapeOf(f)) return h('div.inner', label, fits(shapeOf(f), v || []) || v === '' ? listField(f, cid, v || null, set) : h('p.hint', other(v)));
    if (typeof v === 'object') return h('div', label, h('p.hint', other(v)));
    const el = input(f, cid, cid + '-l', v, set);
    if (!big && el.tagName === 'INPUT' && el.type === 'text') el.placeholder = nameOf(f);
    return h('div', label, el);
  }
  const draw = () => put(box, rows.map((r, i) => big ? h('div.card', h('div.oh', h('b', title(i)), buttons(i)), h('div.cells', fields.map((f, j) => cell(i, j)))) : h('div.mrow', { class: fields.length === 1 ? 'single' : '' }, fields.map((f, j) => cell(i, j)), buttons(i))));
  const add = button(fields.some(f => f.kind === 'link') ? w.addLink : w.addLine, () => { rows.push({ rest: null, of: fields.map(() => '') }); draw(); $('input,select,textarea,button:not(.icon)', box.lastElementChild)?.focus(); }, 'b small', { id });
  draw();
  return [box, add];
}

/* One line on what is chosen, for the closed box */
export function summary(list, get, guessed) {
  const set = list.filter(x => !empty(get(x)));
  if (set.length) return set.slice(0, 4).map(x => { const v = get(x), n = Array.isArray(v) ? v.length : isMap(v) ? Object.keys(v).length : 0, t = n ? String(n) : text(v).replace('%assets_url%/', ''); return plain(w.named, { name: nameOf(x), value: t.length > 26 ? t.slice(0, 26) + '…' : t }); }).join(' · ') + (set.length > 4 ? ' …' : '');
  const names = list.slice(0, 4).map((x, i) => i ? nameOf(x).replace(/^[A-Z](?=[a-z])/, c => c.toLowerCase()) : nameOf(x)), all = list.length > 4 ? names.join(', ') + '…' : and(names);
  return plain(guessed ? w.may : w.ifYouLike, { names: all });
}
export const guessText = (o, theme) => o?.guessed && o.options.length ? h('p.guess', plain(w.guess, { theme })) : null;
