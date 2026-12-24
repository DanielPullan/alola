/* 5b. Settings, the part on security: one switch, and what it would stop */
import { $, h, plain, put, rich } from './dom.js';
import { W } from './words.js';
import { S, flushSettings, setSetting } from './state.js';
import { post } from './api.js';
import { button, hrefOf, say, toast, trouble } from './parts.js';

const w = W.security, KINDS = ['frames', 'scripts', 'styles', 'fonts'];
/* Some hints name code in backticks, which would only be signs here */
const bare = t => t.replace(/`/g, ''), upper = t => t[0].toUpperCase() + t.slice(1);
const names = () => { const s = S.settings.security || {}; return Object.fromEntries(KINDS.map(k => [k, s[k] || []])); };
const allows = (all, x) => { const l = Object.entries(x.allow || {}); return l.length > 0 && l.every(([k, n]) => all[k].includes(n)); };

/* The same thing in many places is one line */
function together(found) {
  const all = new Map();
  for (const x of found) { const k = JSON.stringify([x.kind, x.what, x.hint, x.allow]); if (all.has(k)) all.get(k).places.push(x); else all.set(k, { ...x, places: [x] }); }
  return [...all.values()].sort((a, b) => Object.keys(b.allow).length - Object.keys(a.allow).length);
}
function place(x) {
  const page = S.pages.find(p => 'content/' + p.file === x.file), line = x.line ? ', ' + plain(w.line, { n: x.line }) : '';
  if (page) return [h('a.linkish', { href: hrefOf(page.file) }, page.title || page.file), line];
  const on = x.pages.length ? x.pages.length > 1 ? w.onPages(x.pages.length) : plain(w.onPage, { page: x.pages[0] }) : '';
  return x.file ? [x.file.startsWith('themes/') ? w.inTheme : '', h('span.mono', x.file), line, on && ' (' + on + ')'] : on;
}

export function securityPart(failed, saved) {
  const panel = h('div#stops'), allowed = h('div#allowed'), look = h('p.gap-s'), isOn = () => !!S.settings.security?.strict;
  const box = h('input', { type: 'checkbox', id: 'strict', onchange: () => box.checked ? turnOn() : turnOff() });
  let turn = 0;
  const change = (set, done) => {
    setSetting({ security: set }, e => { draw(); failed(e); }, () => { draw(); saved(); done?.(); }); flushSettings().catch(() => {});
  };
  function draw() {
    if (!box.isConnected && $('#strict')) return;
    box.checked = isOn(); box.disabled = false; const all = names(), list = KINDS.flatMap(k => all[k].map(n => [k, n]));
    put(look, isOn() && button(w.look, () => find(true), 'b small', { id: 'looksec' }));
    put(allowed, list.length ? [h('h3.h-s.gap', w.allowedTitle), h('ul.rows', list.map(([k, n]) => h('li.row.binrow', h('div', h('b.wrapany', n), h('div.meta', w.kinds[k])),
      button([w.takeOut, h('span.vh', ': ' + n + ', ' + w.kinds[k])], () => {
        const put_ = l => change({ [k]: l.length ? l : null });
        put(panel); put_(names()[k].filter(o => o !== n)); toast(plain(w.isOut, { name: n }), { undo: () => put_([...names()[k].filter(o => o !== n), n]) }); box.focus();
      }, 'b small'))))] : null);
  }
  const close = () => { turn++; put(panel); draw(); };
  /* `now`: the switch is on already, so each answer counts at once */
  async function find(now) {
    const mine = ++turn; box.disabled = true; put(panel, h('p.soft.gap-s', { role: 'status' }, w.looking));
    try {
      await flushSettings(); const r = await post('security', { set: now ? {} : { security: { strict: true } } });
      if (mine !== turn || !panel.isConnected) return;
      const list = together(r.blocked); box.disabled = false;
      if (!list.length) { put(panel, h('p.gap-s', { role: 'status' }, now ? w.cleanNow : w.clean)); if (!now) { change({ strict: true }); box.checked = true; } return; }
      show(list, now);
    } catch (e) { if (mine !== turn) return; close(); trouble(e); }
  }
  function show(list, now) {
    const all = names(), title = h('h3.h-s', { tabIndex: -1 }), go = button('', () => {
      const added = KINDS.filter(k => all[k].length > names()[k].length); put(panel); change({ strict: true, ...Object.fromEntries(added.map(k => [k, all[k]])) }); box.checked = true; box.focus(); say(w.isOn);
    }, 'b go');
    const count = () => {
      const n = list.filter(x => !allows(all, x)).length; title.textContent = n ? now ? w.stopped(n) : w.stops(n) : w.nothingLeft; go.textContent = n ? w.anyway : w.turnOn;
    };
    const one = x => {
      const [can] = Object.entries(x.allow), host = can?.[1], fonts = x.kind === 'styles' && x.allow.fonts, state = h('span.soft');
      const what = can ? plain(w.from[x.kind], { name: x.allow[x.kind] || host }) : upper(bare(x.what));
      const b = can && button('', () => {
        const yes = !allows(all, x); for (const [k, n] of Object.entries(x.allow)) all[k] = yes ? [...new Set([...all[k], n])] : all[k].filter(o => o !== n);
        if (now) change(Object.fromEntries(Object.keys(x.allow).map(k => [k, all[k].length ? all[k] : null]))); redraw(); say(plain(yes ? w.stays : w.staysNot, { what }));
      }, 'b small');
      const label = () => { if (!b) return; const yes = allows(all, x); put(b, yes ? w.dont : w.allow, h('span.vh', ': ' + what)); state.textContent = yes ? w.works : ''; };
      const el = h('li.stop', h('div', h('b', what), h('ul.places', x.places.slice(0, 5).map(y => h('li', place(y)))), x.places.length > 5 && h('p.hint', w.morePlaces(x.places.length - 5)),
        can ? [fonts && fonts !== host && h('p.hint', plain(w.fontsToo, { name: fonts })), x.kind === 'scripts' && h('p.hint', plain(w.trust, { name: host }))] : h('p.hint', h('b', w.never), ' ', w.how[x.kind] || upper(bare(x.hint)) + '.')), b && h('div.acts', state, b));
      return { el, label };
    };
    const rows = list.map(one), redraw = () => { rows.forEach(r => r.label()); count(); };
    redraw(); put(panel, h('section.stops', title, h('p.hint', now ? w.stopsNow : w.stopsHelp), h('ul.rows', rows.map(r => r.el)),
      h('div.acts.gap-s', now ? button(w.close, () => { close(); box.focus(); }, 'b') : [go, button(w.leaveOff, () => { close(); box.focus(); }, 'b')])));
    title.focus();
  }
  function turnOn() { box.checked = false; find(false); }
  function turnOff() { turn++; put(panel); change({ strict: null }); say(w.isOff); }
  draw();
  return [h('p.below', w.lead), h('label.pick', box, h('span', h('b', w.own), h('span.hint', w.help))), panel, look, allowed,
    h('p.hint.gap-s', S.way?.way === 'sftp' && S.way.what === 'site' ? w.basicServer : w.basicHost)];
}
