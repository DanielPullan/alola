/* 2. The list, and the bin */
import { $, h, icon, plain, put, rich } from './dom.js';
import { W } from './words.js';
import { S, bare, byDate, label, loadPages, longDate, published, split, stateOf, waitsFor, when, inFolder, shortPath } from './state.js';
import { get, post } from './api.js';
import { back, button, dots, go, h1, hrefOf, page, refreshed, say, siteAddress, stateLine, toast, topBar, tried, unsaved } from './parts.js';

const w = W.list;
export const newPost = kind => go('write/new-' + kind);
const words = () => S.q.trim().toLowerCase();
const filtering = () => !!(words() || S.tag || S.show !== 'all');
/* The text with what was looked for marked in it */
function hit(t) {
  const q = words(), i = q ? t.toLowerCase().indexOf(q) : -1;
  return i < 0 ? t : [t.slice(0, i), h('mark', t.slice(i, i + q.length)), t.slice(i + q.length)];
}
function row(p, below, extra) {
  const live = below && stateOf(p)[0] === 'live';
  return h('li.row', h('div', h('a.t', { href: hrefOf(p.file) }, hit(label(p))), extra && h('p.soft', hit(extra)),
    h('div.meta', live ? unsaved(p) : stateLine(p), p.tags.map(t => h('button.tg', { type: 'button', 'aria-label': plain(w.tag, { tag: t }), onclick: () => { S.tag = t; S.q = ''; S.show = 'all'; refreshed(); scrollTo(0, 0); $('#res button')?.focus(); } }, t)))),
  h('span.when', p.state === 'scheduled' ? '' : p.state === 'draft' && !p.online ? plain(w.written, { when: when(p.modified) }) : longDate(p.date)), dots(p));
}
const SHOW = { all: () => true, draft: p => p.state === 'draft', scheduled: p => p.state === 'scheduled', changed: waitsFor, live: p => p.online && p.state !== 'archived', archived: p => p.state === 'archived' };
function results() {
  const q = words(), inText = new Map((S.found || []).map(f => [f.file, f.excerpt]));
  return S.pages.filter(p => (!p.auto || S.show === 'changed') && SHOW[S.show](p) && (!S.tag || p.tags.includes(S.tag)) && (!q || inText.has(p.file) || [label(p), p.title, p.description, p.tags.join(' ')].join('\n').toLowerCase().includes(q)))
    .sort(byDate).map(p => [p, q && !label(p).toLowerCase().includes(q) ? inText.get(p.file) : '']);
}
function resultsView() {
  const r = results(), n = w.matches(r.length);
  return [h('div.place', h('h2', S.tag ? plain(w.withTag, { matches: n, tag: S.tag }) : n), button(w.everything, () => { S.q = S.tag = ''; S.show = 'all'; S.found = null; refreshed(); $('#q')?.focus(); }, 'q')),
    h('ul.rows', r.map(([p, x]) => row(p, false, x))), !r.length && h('p.soft', w.searched)];
}
/* Titles and tags at once; the texts as soon as the program has looked through them */
let findT, turn = 0;
function draw() {
  const f = filtering();
  $('#res').hidden = !f; $('#up').hidden = f; $('#down').hidden = f; put($('#res'), f && resultsView());
}
function search(v) {
  S.q = v; S.tag = ''; S.found = null; draw(); clearTimeout(findT);
  const mine = ++turn; if (!words()) return;
  findT = setTimeout(async () => {
    try { const r = await get('find', { words: S.q.trim() }); if (mine !== turn || !$('#res')) return; S.found = r.found; draw(); } catch { /* titles are there already */ }
    if (mine === turn && $('#res')) say(w.matches(results().length));
  }, 250);
}

/* The sentence somebody stopped at */
const lastLine = body => {
  const t = body.trim().split('\n').filter(l => l.trim() && !/^\s*[#>|`!-]/.test(l)).pop() || '', s = t.replace(/[*`]|\]\([^)]*\)|\[/g, '');
  return s.length > 190 ? '…' + s.slice(Math.max(s.indexOf(' ', s.length - 190), s.length - 190)) : s;
};
export async function listView() {
  await Promise.all([loadPages(), S.way || get('publish').then(y => { S.way = y; }, () => {})]);
  document.title = plain(W.app.in, { page: W.bar.writing, site: S.site.title });
  const out = published(), posts = S.pages.filter(p => !p.auto), above = posts.filter(p => !p.online && p.state !== 'archived' && (p.kind === 'post' || out));
  const time = p => +new Date(typeof p.modified === 'number' ? p.modified * 1000 : p.modified || 0), drafts = above.filter(p => p.state === 'draft').sort((a, b) => time(b) - time(a)), lead = drafts[0];
  const rest = [...above.filter(p => p.state !== 'draft' && p.state !== 'scheduled').sort(byDate), ...above.filter(p => p.state === 'scheduled').sort((a, b) => byDate(b, a)), ...drafts.slice(1)];
  const below = posts.filter(p => p.kind === 'post' && p.online && !(p.state === 'archived' && !p.waits)).sort(byDate), arch = posts.filter(p => p.state === 'archived');
  const none = !posts.some(p => p.kind === 'post'), f = filtering(), missed = S.pages.find(p => p.missed), pages = posts.filter(p => p.kind === 'page' && (p.online || !out));
  let stopped = '';
  if (lead) try { stopped = lastLine(split((await get('page', { file: lead.file })).text)[1]); } catch { /* the list is there without it */ }
  const folder = out && inFolder(), online = siteAddress(), unknown = !out && above.concat(posts).some(p => p.state === 'not_online');
  return [topBar('writing'),
    missed && h('div.band', h('p', rich(w.missed, { title: missed.title, date: longDate(missed.date) })), h('a.b.small', { href: '#/publish' }, w.missedNow), h('button.q', { type: 'button', onclick: () => { S.goto = { state: true }; go('write/' + encodeURI(missed.file)); } }, w.missedLater)),
    h('main#main.sea', h('div.shore', h('div.wrap',
      !none && h('div.finder', button(w.newPost, () => newPost('post')), button(w.newPage, () => newPost('page'), 'q'),
        h('div.find', icon.find(), h('input#q', { type: 'search', 'aria-label': w.search, placeholder: w.search, value: S.q, oninput: e => search(e.target.value) })),
        h('select#show', { 'aria-label': w.which, onchange: e => { S.show = e.target.value; draw(); }, value: S.show }, Object.entries(w.show).map(([k, t]) => h('option', { value: k }, t)))),
      h('div#res', { hidden: !f }, f && resultsView()),
      h('div#up', { hidden: f }, unknown && h('p.note.below', rich(w.firstTime)),
        none ? [h1(posts.length ? w.noPosts : w.noneTitle, 'hero'), h('p.lede.below', w.none), h('div.acts', button(w.first, () => newPost('post'), 'b go big'))]
          : lead ? h('div.lead', h('div', h('h1', { tabIndex: -1 }, h('a', { href: hrefOf(lead.file) }, label(lead))), stopped ? h('p.last', stopped, h('span.caret')) : h('p.last.soft', w.noText), h('div.meta', stateLine(lead), h('span', plain(w.saved, { when: when(lead.modified) })))),
            h('div.acts', h('a.b.big', { href: hrefOf(lead.file) }, w.carryOn), dots(lead)))
            : [h1(w.heading, 'vh'), !rest.length && h('p.soft.big-soft', folder ? w.noDraftsFolder : w.noDrafts)],
        out ? rest.length ? [h('h2.vh', w.also), h('ul.rows', rest.map(p => row(p)))] : null
          : beside(rest.length ? h('section.posts', { 'aria-labelledby': 'hr' }, h('h2#hr', w.posts), h('ul.rows', rest.map(p => row(p)))) : null, rest.length, pages)))),
    h('div#down.down', { hidden: f }, h('div.wave'), h('div.water', h('div.wrap', beside(h('section', { 'aria-labelledby': 'hs' },
      h('div.place', h('h2#hs', folder ? W.publish.inTheFolder : w.online), out && !folder && online && h('a', { href: online, target: '_blank', rel: 'noopener' }, bare(online)), h('span.soft', folder ? plain(w.whatFolder, { folder: shortPath(S.way.folder) }) : unknown ? w.whatFirst : w.what)),
      below.length ? h('ul.rows', below.map(p => row(p, true))) : h('p.soft', none ? w.nothingBelow : w.noPostsBelow)), below.length, out ? pages : null),
      h('div.more', arch.length ? button(plain(w.archived, { n: arch.length }), () => { S.show = 'archived'; $('#show').value = S.show; draw(); scrollTo(0, 0); $('#show').focus(); }, 'q') : null, h('a.q', { href: '#/bin' }, S.inBin === undefined ? w.bin : plain(w.binOf, { n: S.inBin })))))))];
}
/* Pages stand beside the posts as long as both are about as long. If the column would be clearly longer, its
   groups go under both, and if the loose pages alone are too many, all of them do. So there is no gap */
const POST = 70, PAGE = 47, HEAD = 50, MORE = 110;
function beside(posts, n, pages) {
  if (!pages) return posts;
  const top = pages.filter(p => !p.group), groups = new Set(pages.map(p => p.group).filter(Boolean)).size, fits = height => height <= n * POST + MORE;
  if (n && pages.length && fits(pages.length * PAGE + groups * HEAD)) return h('div.two', posts, pagesView(pages, 'all'));
  if (n && top.length && groups && fits(top.length * PAGE)) return h('div.over', h('div.two', posts, pagesView(pages, 'top')), pagesView(pages, 'groups', true));
  const all = pagesView(pages, 'all', true); return all ? h('div.over', posts, all) : posts;
}
function pagesView(list, part, wide) {
  const one = p => h('li.row', h('div', h('a.t', { href: hrefOf(p.file) }, label(p)), (p.waits && published()) || p.safety || p.state === 'draft' || p.state === 'archived' ? h('div.meta', stateLine(p)) : null), dots(p));
  const groups = [...new Set(list.map(p => p.group).filter(Boolean))].sort(), autos = S.pages.filter(p => p.auto), index = g => S.pages.find(p => p.file === g + '/index.md')?.title || g[0].toUpperCase() + g.slice(1);
  const first = p => p.id === 'index' ? 0 : 1, rows = l => h('ul.rows', { class: l.length === 3 || l.length > 4 ? 'three' : '' }, l.map(one));
  const top = list.filter(p => !p.group).sort((a, b) => first(a) - first(b)); if (!list.length && !autos.length) return null;
  const loose = part !== 'groups' && [h('h2#hp', w.pages), top.length ? rows(top) : null];
  const rest = part !== 'top' && [groups.map(g => [h('h3', index(g)), rows(list.filter(p => p.group === g))]),
    autos.length ? h('details', h('summary', w.auto(autos.length)), h('dl', autos.map(p => [h('dt', h('a.linkish', { href: hrefOf(p.file) }, p.title || p.id)), h('dd', plain(w.autos[p.auto], { name: p.title }))]))) : null];
  return h(part === 'groups' ? 'div.pages' : 'section.pages', { class: wide ? 'wide' : '', ...(part === 'groups' ? {} : { 'aria-labelledby': 'hp' }) }, loose, rest);
}

export async function binView() {
  const r = await get('bin'), list = Array.isArray(r) ? r : r.files, b = W.bin, name = p => p.title || w.noTitle;
  document.title = plain(W.app.in, { page: b.title, site: S.site.title }); const lost = list.some(p => p.unsaved), thrown = list.some(p => !p.unsaved);
  return page('writing', [h('p', back('#/writing', W.bar.writing)), h1(b.title), h('p.soft.below', list.length ? [b.some, lost && ' ' + b.lost, ' ', thrown && r.folder && rich(b.where, { folder: h('span.mono', r.folder) })] : b.none),
    h('ul.rows', list.map(p => h('li.row.binrow', h('div', h('b.t', name(p)), h('div.meta', plain(p.unsaved ? b.unsaved : b.since, { date: when(p.when) }), p.online && ' ' + b.online)),
      h('div.acts', button([p.unsaved ? b.make : b.back, h('span.vh', ': ' + name(p))], tried(async () => { await post('bin/back', { id: p.id }); refreshed(); toast(plain(p.unsaved ? b.isMade : b.isBack, { title: name(p) })); }), 'b small')))))], 'pubgrid');
}
