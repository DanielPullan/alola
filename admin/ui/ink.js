/* The text field. Behind it lies the same text with its signs in grey; the field's own letters are clear. */
import { $, h } from './dom.js';
import { S } from './state.js';

const SIGNS = /(!?\[)([^\]\n]*)(\]\()([^)\n]*)(\))|\*\*|`/g, dim = t => h('i', t);
const missing = u => { if (!S.pictures || !u.startsWith('%assets_url%/')) return false; let n = u.slice(13); try { n = decodeURIComponent(n); } catch { /* as it is */ } return !S.pictures.has(n); };

function words(t) {
  const out = []; let at = 0;
  for (const m of t.matchAll(SIGNS)) {
    out.push(t.slice(at, m.index)); at = m.index + m[0].length;
    if (m[1]) out.push(dim(m[1]), m[2], h('i', m[3], missing(m[4]) ? h('span.miss', m[4]) : m[4], m[5])); else out.push(dim(m[0]));
  }
  return [...out, t.slice(at)];
}
function line(l, kind) {
  if (kind === 'sign') return dim(l);
  if (kind === 'code') return l;
  const head = /^#{1,6} /.exec(l); if (head) return h('span.h', dim(head[0]), words(l.slice(head[0].length)));
  const start = /^(\s*(?:[-*+]|\d+\.) |> ?)/.exec(l); return start ? [dim(start[0]), words(l.slice(start[0].length))] : words(l);
}

/* Only lines that changed are made again, so a long text stays quick */
let shown = [], box = null;
export function ghost() {
  const t = $('#txt'), g = $('#ghost'); if (!t || !g) return;
  if (box !== g) { box = g; shown = []; g.replaceChildren(); }
  const lines = t.value.split('\n'), n = t.value.slice(0, t.selectionStart).split('\n').length - 1; let a = 0, b = lines.length, fence = false;
  for (let i = n - 1; i >= 0; i--) if (!lines[i].trim()) { a = i + 1; break; }
  for (let i = n; i < lines.length; i++) if (!lines[i].trim()) { b = i; break; }
  const want = lines.map((l, i) => { const sign = l.startsWith('```'); if (sign) fence = !fence; const now = S.only && i >= a && i < b; return { l, now, key: (sign ? 'sign' : fence ? 'code' : 'text') + (now ? '1' : '0') + l }; });
  let s = 0; while (s < want.length && s < shown.length && want[s].key === shown[s].key) s++;
  let e = 0; while (e < want.length - s && e < shown.length - s && want[want.length - 1 - e].key === shown[shown.length - 1 - e].key) e++;
  const before = shown[shown.length - e]?.el || null;
  for (const x of shown.slice(s, shown.length - e)) x.el.remove();
  const fresh = want.slice(s, want.length - e);
  for (const x of fresh) { x.el = h('span', { class: x.now ? 'now' : '' }, line(x.l, x.key.slice(0, 4)), '\n'); g.insertBefore(x.el, before); }
  shown = [...shown.slice(0, s), ...fresh, ...shown.slice(shown.length - e)];
}
export function inkAgain() { shown = []; $('#ghost')?.replaceChildren(); ghost(); }

export function caretInView() {
  const t = $('#txt'), g = $('#ghost'), w = $('.write'), r = document.createRange(), upto = t.selectionStart, it = document.createTreeWalker(g, NodeFilter.SHOW_TEXT); let n = 0, node;
  while ((node = it.nextNode())) { if (n + node.length >= upto) { r.setStart(node, upto - n); r.collapse(true); break; } n += node.length; }
  let c = r.getBoundingClientRect(); if (!c.height && r.startContainer.parentElement) c = r.startContainer.parentElement.getBoundingClientRect();
  const b = w.getBoundingClientRect(); if (!c.height) return;
  if (c.top < b.top + 90 || c.bottom > b.bottom - 90) w.scrollTop += c.top - b.top - b.height / 2.4;
}

/* execCommand is old, but it is the only way that Undo in a text field goes on working */
export const insert = t => document.execCommand('insertText', false, t);
export function putIn(before, after = '', sample = '') {
  const t = $('#txt'); t.focus(); const s = t.selectionStart, x = t.value.slice(s, t.selectionEnd) || sample;
  insert(before + x + after); t.setSelectionRange(s + before.length, s + before.length + x.length); caretInView();
}
export function lineSign(sign) {
  const t = $('#txt'); t.focus(); const v = t.value, s = v.lastIndexOf('\n', t.selectionStart - 1) + 1; let e = v.indexOf('\n', t.selectionEnd); if (e < 0) e = v.length;
  const ls = v.slice(s, e).split('\n'), on = ls.every(l => l.startsWith(sign)); t.setSelectionRange(s, e);
  const next = ls.map(l => on ? l.slice(sign.length) : sign + l.replace(/^(#+ |- |> )/, '')).join('\n');
  if (next) insert(next); else document.execCommand('delete');
}
export function insertPicture(name, alt) {
  const t = $('#txt'); t.focus(); const v = t.value, s = t.selectionStart;
  insert((s && v[s - 1] !== '\n' ? '\n\n' : s && v[s - 2] !== '\n' ? '\n' : '') + `![${inBrackets(alt)}](${assetOf(name)})\n` + (v[s] === '\n' ? '' : '\n')); caretInView();
}
/* What would end the brackets early goes out of the words, and is written as %28 in an address */
export const inBrackets = t => t.replace(/[[\]]/g, '').replace(/\s+/g, ' ').trim();
export const urlIn = u => u.replace(/[\s()<>]/g, c => '%' + c.charCodeAt(0).toString(16).toUpperCase().padStart(2, '0'));
export const assetOf = name => '%assets_url%/' + urlIn(name);

/* Enter goes on with a list, or ends it on an empty point */
export function enterInList(e) {
  const t = e.target; if (t.selectionStart !== t.selectionEnd) return;
  const l = t.value.slice(t.value.lastIndexOf('\n', t.selectionStart - 1) + 1, t.selectionStart), m = /^(\s*)([-*+]|\d+\.) (.*)$/.exec(l); if (!m) return;
  e.preventDefault();
  if (m[3]) insert(`\n${m[1]}${/\d/.test(m[2]) ? parseInt(m[2], 10) + 1 + '.' : m[2]} `); else { t.setSelectionRange(t.selectionStart - l.length, t.selectionStart); document.execCommand('delete'); }
}
