/* 4. Look, and trying a theme */
import { $, h, plain, put } from './dom.js';
import { W } from './words.js';
import { flushSettings, S, byDate, label, loadPages, loadSettings, loadThemes, near, setSetting, shorten, themeNow, themeOf } from './state.js';
import { picture, post } from './api.js';
import { back, button, go, h1, page, refreshPub, toast, trouble, tried } from './parts.js';
import { chooseFolder } from './start.js';
import { guessText, headerName, headerValue, loadOffers, offerFields, siteOptions } from './offers.js';
import { loadPictures } from './pictures.js';
import { previewer } from './preview.js';
import { phoneButton } from './write.js';

const w = W.look;
let mini = null, tried_ = null;
export function closeLook() { mini?.close(); tried_?.close(); mini = tried_ = null; }
const front = () => S.pages.find(p => p.id === 'index')?.file || S.pages[0]?.file || 'index.md';

/* Theme options are written in one of three places. `put_` is what was chosen here and is still on its way */
let put_ = {};
const keyOf = x => [x.store, x.file, x.name].join(' ');
const stored = x => { const s = S.settings; return x.store === 'header' ? headerValue(s.header?.[x.file], x) : near(s[x.store], x.name); };
const getOption = x => keyOf(x) in put_ ? put_[keyOf(x)] : stored(x);
function setOption(x, v) {
  put_[keyOf(x)] = v;
  const name = x.store === 'header' ? headerName(S.settings.header?.[x.file], x) : x.name;
  setSetting(x.store === 'header' ? { header: { [x.file]: { [name]: v } } } : { [x.store]: { [name]: v } }, failed, changed);
}
const failed = e => { if (e.status) { put_ = {}; if (e.status === 409) toast(W.settings.reread, { stay: true }); else trouble(e); if (e.status === 409) drawOptions(); } };
export async function changed() { mini?.draw({ file: front() }); await loadPages().catch(() => {}); refreshPub(); }
let offers = null;
function drawOptions() { const t = themeOf(themeNow()), list = siteOptions(offers); put($('#offers'), guessText(offers, t.title), list.length ? offerFields(list, { get: getOption, set: setOption }) : h('p.hint.gap-s', w.noOptions)); }

export async function lookView() {
  put_ = {};
  await Promise.all([loadThemes(), loadSettings(true), loadPages(), loadPictures().catch(() => {})]);
  document.title = plain(W.app.in, { page: w.title, site: S.site.title });
  const t = themeOf(themeNow()); offers = await loadOffers(t.name).catch(() => null);
  const has = k => (offers?.options || []).some(x => x.places.includes(k)), others = S.themes.filter(x => x.name !== t.name), ours = others.filter(x => !x.pico), pico = others.filter(x => x.pico), words = { theme: t.title };
  const list = h('div#picos'), show = pico.length ? button(w.showPico(pico.length), e => { put(list, h('h3.h-s.gap-l', w.picoTitle), thumbs(pico)); e.target.remove(); $('button', list).focus(); }, 'q') : null;
  return page('look', [h1(w.title), h('p.soft.pagelead', w.lead),
    h('div.now-look', h('div.mini'), h('div', h('p.soft', w.now), h('h2', t.title), h('p.line', t.line), button(w.walk, () => { S.tryPage = front(); go('try/' + encodeURIComponent(t.name)); }, 'b small'),
      h('h3', plain(w.options, words)), h('p.soft', w.whole), h('div#offers.offers.open-site'), has('post') || has('page') ? h('p.hint.gap-s', plain(has('post') && has('page') ? w.both : has('post') ? w.posts : w.pages, words)) : null)),
    h('h2.h-l.gap-xl', w.another), h('p.soft', w.anotherLead), thumbs(ours),
    h('p.gap-l', w.pico, ' ', show, show && ' ', button(w.add, () => chooseFolder('theme', async folder => { const r = await post('theme/add', { folder }); await loadThemes(true); toast(plain(w.added, { theme: themeOf(r.name).title })); go('look'); }), 'q')), list]);
}
function thumbs(list) {
  return h('ul.thumbs', list.map(t => {
    const pic = t.picture ? h('img', { alt: '' }) : h('span.none', t.title);
    if (t.picture) new IntersectionObserver((e, o) => { if (e.some(x => x.isIntersecting)) { o.disconnect(); picture(t.picture.replace(/^\/?api\//, '')).then(u => { pic.src = u; }, () => pic.replaceWith(h('span.none', t.title))); } }).observe(pic);
    return h('li', h('button.th', { type: 'button', onclick: () => { S.tryPage = front(); go('try/' + encodeURIComponent(t.name)); } }, pic, h('b', plain(w.try, { theme: t.title })), h('span.hint', t.line, t.here === false && ' ' + w.gets)));
  }));
}
export function lookShown() {
  const box = $('.mini'); if (!box) return; drawOptions();
  mini = previewer(box, { title: plain(w.frame, { theme: themeOf(themeNow()).title }), inert: true }); mini.draw({ file: front() }); sizeMini();
}
export function sizeMini() { const m = $('.mini'); if (!m) return; const W_ = innerWidth < 860 ? 760 : 1080; m.style.setProperty('--w', W_ + 'px'); m.style.setProperty('--h', W_ / 1.55 + 'px'); m.style.setProperty('--k', m.clientWidth / W_); }

export async function tryView(name) {
  await Promise.all([loadThemes(), loadSettings(), S.pages.length ? null : loadPages()]);
  const x = W.try, t = themeOf(name), own = name === themeNow(), names = S.themes.filter(o => !o.pico || o.name === name || o.name === themeNow()).map(o => o.name), i = names.indexOf(name), to = d => go('try/' + encodeURIComponent(names[(i + d + names.length) % names.length]));
  document.title = plain(W.app.in, { page: plain(own ? x.own : x.trying, { theme: t.title }), site: S.site.title });
  const newest = S.pages.filter(p => p.kind === 'post' && p.state !== 'draft').sort(byDate)[0] || S.pages.find(p => p.kind === 'post'), about = S.pages.find(p => p.id === 'about') || S.pages.find(p => p.kind === 'page' && !p.auto && p.id !== 'index');
  const some = [[front(), x.front], [S.pages.find(p => p.auto === 'posts')?.file, x.all], [newest?.file, x.post], [about?.file, x.page]].filter(([f]) => f);
  S.tryPage ||= front();
  const which = h('select#trypage', { 'aria-label': x.which, onchange: e => { S.tryPage = e.target.value; tried_?.top(); drawTry(name); } }, some.map(([f, n]) => h('option', { value: f }, n)), !some.some(([f]) => f === S.tryPage) && h('option', { value: S.tryPage }, shorten(label(S.pages.find(p => p.file === S.tryPage) || {}), 28)));
  which.value = S.tryPage;
  const use = own ? null : button(plain(x.use, { theme: t.title }), tried(async () => {
    use.disabled = true; const old = themeNow();
    /* The answer to a setting on its way would bring the old theme back */
    try { await flushSettings(); await post('theme', { name }); } finally { use.disabled = false; }
    await loadSettings(true); S.site.theme = name; await loadThemes(true); go('look');
    toast([plain(w.isYours, { theme: t.title }), plain(w.unused, { theme: themeOf(old).title })].join(' '), { undo: tried(async () => { await flushSettings(); await post('theme', { name: old }); await loadSettings(true); S.site.theme = old; go('look'); }) });
  }), 'b save');
  return [h('div.try', h('header.top', back('#/look', own ? x.look : x.stop), h('div', h1(plain(own ? x.own : x.trying, { theme: t.title })), h('p.hint', own ? x.after : x.unchanged, !own && t.pico && '. ' + x.strange)),
    h('div.acts', h('button.b.small#prevt', { type: 'button', 'aria-label': x.previous, onclick: () => to(-1) }, x.prev1), h('button.b.small#nextt', { type: 'button', 'aria-label': x.next, onclick: () => to(1) }, x.next1)),
    h('div.end', which, phoneButton('hidesmall'), use)),
  h('main#main.paper.see', { class: S.phone ? 'narrow' : '' }, h('p.msg.soft', { role: 'status' }, t.here === false ? x.getting : x.making)))];
}
const drawTry = name => tried_?.draw({ file: S.tryPage, ...(name === themeNow() ? {} : { theme: name }) });
export function tryShown(name) { tried_ = previewer($('.try .paper'), { title: plain(w.frame, { theme: themeOf(name).title }), onEscape: () => $('.try .back')?.focus() }); drawTry(name); }
