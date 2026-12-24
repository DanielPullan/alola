/* 6. Publishing: what would change, then doing it */
import { $, h, icon, plain, put, rich } from './dom.js';
import { W } from './words.js';
import { S, bare, byDate, clock, label, loadPages, loadSettings, longDate, pageOf, shortPath, today, waitsFor, when, isToday, idOf } from './state.js';
import { get, post, send } from './api.js';
import { button, diffView, go, h1, hrefOf, openSite, page, refreshPub, reveal, setState, siteAddress, toast, topBar, trouble, tried, why } from './parts.js';
import { inBrackets, assetOf } from './ink.js';
import { nameIn, pictureDialog } from './pictures.js';
import { later } from './write.js';
import { askServer, isServer, loadWay, wayReady } from './settings.js';

const w = W.publish;
let plan = null, timer = null;
const here = () => $('#pub');

/* ---------- What will change, by page ---------- */
function rows() {
  const out = [];
  for (const p of S.pages.filter(waitsFor)) {
    const a = S.along.has(p.file);
    if (p.state === 'draft') out.push({ p, k: 'off', off: true, t: w.isDraft });
    else if (p.state === 'scheduled') out.push({ p, k: 'off', off: true, t: plain(w.isWaiting, { date: longDate(p.date) }) });
    else if (p.state === 'archived') out.push({ p, k: p.online ? 'archived' : 'new', off: p.online, t: p.online ? w.leaves : w.inNoList });
    else if (p.online) out.push({ p, k: 'changed', t: w.newer, diff: p.has_before });
    else out.push({ p, k: 'new', t: a ? w.wasDraft : p.kind === 'post' ? w.aPost : w.aPage, along: a });
  }
  for (const g of S.gone) out.push({ name: g.title || idOf(g.file), k: 'off', off: true, t: w.isGone });
  for (const s of S.waits) { const [name, t] = w.site[s] || [s, '']; out.push({ name, k: s === 'theme' ? 'look' : 'changed', t }); }
  return out;
}
let n = 0;
function row(r, done) {
  const name = r.name || label(r.p), id = 'd' + ++n, box = h('div.full', { id, hidden: true });
  const link = !r.p || (done && r.off) ? h('b', name) : done ? r.p.address ? h('a.linkish', { href: r.p.address, target: '_blank', rel: 'noopener' }, name) : h('b', name) : h('a.linkish', { href: hrefOf(r.p.file) }, name);
  const show = r.diff && !done && h('button.q', { type: 'button', 'aria-expanded': 'false', 'aria-controls': id, onclick: tried(async e => {
    const b = e.currentTarget, open = box.hidden;
    if (open) { const [a, c] = await Promise.all([get('publish/before', { file: r.p.file }), get('page', { file: r.p.file })]); put(box, diffView(a.text, c.text, [w.onlineNow], [w.after])); }
    box.hidden = !open; b.setAttribute('aria-expanded', open); b.textContent = open ? w.hide : w.show;
  }) }, w.show);
  const leave = r.along && !done && button(w.leaveHere, tried(async () => { await setState(r.p, 'draft'); S.along.delete(r.p.file); go('publish'); }), 'q');
  return h('li', h('span.k', { class: r.off ? 'off' : '' }, done && r.k === 'new' && S.way.way !== 'folder' ? w.k.out : done && r.k === 'off' ? w.k.gone : w.k[r.k]), h('div', link, h('div.soft', r.t)), h('span', show, leave), box);
}

/* ---------- Things to put right ---------- */
function problem(x) {
  const p = pageOf(x.file), fix = x.kind === 'picture' && x.name && p;
  return h('li', h('p', p || x.file ? rich(w.problem, { title: p ? label(p) : x.file, text: x.text }) : x.text), x.hint && h('p.hint', x.hint), p && h('div.acts.gap-s', fix && button(w.another, () => otherPicture(x), 'b small'),
    button(w.openThere, () => { S.goto = x.kind === 'description' ? { details: true } : { line: x.line ?? 0 }; go('write/' + encodeURI(x.file)); }, fix ? 'q' : 'b small')));
}
/* Puts another picture where the missing one is named. Only that place in the file changes. */
function otherPicture(x) {
  pictureDialog({ title: W.pics.instead, replacing: true, use: async (name, alt) => {
    const g = await get('page', { file: x.file }); let found = false;
    const text = g.text.replace(/!\[([^\]\n]*)\]\((%assets_url%\/[^)\s]+)\)/g, (m, words, u) => { if (found || nameIn(u) !== x.name) return m; found = true; return `![${inBrackets(alt) || words}](${assetOf(name)})`; });
    if (!found) return toast(W.pics.notFound, { stay: true });
    await send('page', { file: x.file, text, seen: g.seen });
    await publishShown(); toast(plan && !plan.problems.some(o => o.grave) ? W.pics.clear : W.pics.isIn);
  } });
}

/* ---------- Ready to publish ---------- */
export async function publishView() {
  document.title = plain(W.app.in, { page: w.title, site: S.site.title });
  await Promise.all([loadPages(), loadSettings(), loadWay()]);
  if (!S.run) { const r = await get('publish/progress').catch(() => null); if (r && r.state === 'running') { S.run = { phase: 'send', ...r, list: rows() }; follow(); } }
  if (S.run) return runView(S.run);
  if (!wayReady()) return page(null, [h1(w.where), h('p.big-soft.pagelead.gap-s', w.once), h('a.b.go.big', { href: '#/where' }, w.setUp)], 'pubgrid');
  return page(null, [h('div#pub', h1(w.title, 'vh'), h('p.loading', { role: 'status' }, w.looking))], 'pubgrid');
}
const target = () => { const y = S.way, a = bare(siteAddress()) || w.yourSite; return plain({ sftp: w.toServer, git: w.toGit, folder: w.toFolder }[y.way], { address: a, server: y.host, folder: shortPath(y.folder) }); };
/* Looking at the server can take a minute, so the person can stop waiting */
export async function publishShown(old) {
  if (!here()) return; plan = null; const wait = new AbortController(), box = here(), gone = () => here() !== box || wait.signal.aborted;
  put(box, h1(w.title, 'vh'), h('p.loading', { role: 'status' }, w.looking), S.way.way !== 'folder' && h('div.acts.gap-s', button(w.stopWaiting, () => { wait.abort(); go('writing'); toast(w.unchanged); }), h('span.soft', w.slow)));
  try { const [p, c] = await Promise.all([post('publish/plan', {}, null, { signal: wait.signal }), get('check').catch(() => ({ problems: [] }))]); if (gone()) return; await loadPages(); if (gone()) return; plan = { new: [], changed: [], removed: [], by_hand: [], waiting: 0, ...p, notes: p.problems || [], problems: c.problems }; }
  catch (e) { if (!gone()) cant(e); return; }
  put(box, old === true && h('p.note.below', { role: 'status' }, w.planOld), ready()); $('h1', box).focus({ preventScroll: true });
}
function cant(e) {
  if (isServer(e)) put(here(), h1(w.cant), h('div.gap-s', askServer(e, publishShown, () => { go('writing'); toast(w.unchanged); })));
  else put(here(), h1(w.cant), h('p.big-soft.gap-s', why(e)), h('p.soft.gap-s', w.cantHint), h('div.acts.gap', button(w.again, publishShown, 'b save'), h('a.q', { href: '#/where' }, w.changeWhere)));
  $('h1', here()).focus();
}
const pathOf = f => typeof f === 'string' ? f : f.file;
function ready() {
  const list = rows(), bad = plan.problems.filter(x => x.grave), small = plan.problems.filter(x => !x.grave), files = ['new', 'changed', 'removed', 'by_hand'].flatMap(k => plan[k].map(f => plain(w.file[k], { path: pathOf(f) }))), y = S.way, address = siteAddress(), fold = y.way === 'folder';
  const loose = S.pages.filter(p => p.safety), drafts = S.pages.filter(p => p.state === 'draft' && !p.online), waits = S.pages.filter(p => p.state === 'scheduled' && !p.online);
  const stays = [loose.length ? h('p.note.gap', plain(w.unsaved, { titles: loose.map(label).join(', ') })) : null, drafts.length + waits.length ? h('section.gap-l', h('h2.h-s', w.stays), h('ul.chg', [...drafts, ...waits].map(p => h('li', h('span.k.off', p.state === 'draft' ? w.draft : w.waits), h('div', h('a.linkish', { href: hrefOf(p.file) }, label(p)), p.state === 'scheduled' && h('div.soft', plain(y.way !== 'git' && y.what !== 'site' ? w.untilAgain : w.until, { date: longDate(p.date) }))),
    h('span', p.state === 'draft' && button([w.along, h('span.vh', ': ' + label(p))], tried(async () => { const r = await setState(p, 'ready', p.date > today() ? today() : undefined); S.along.add(r.file); go('publish'); toast(w.goesAlong, { undo: tried(async () => { await setState({ file: r.file }, 'draft'); S.along.delete(r.file); go('publish'); }) }); }), 'q')))))) : null];
  const notes = plan.notes.length || plan.waiting ? h('section.gap-l', h('h2.h-s', w.notes), plan.waiting ? h('p.gap-s', w.waiting(plan.waiting)) : null, plan.notes.map(t => h('p.gap-s', t))) : null;
  if (!files.length && !plan.waiting) return [h1(w.upToDate), h('p.big-soft.pagelead.gap-s', w.nothing), fold ? button(w.openFolder, () => reveal('out')) : address && button(plain(w.open, { address: bare(address) }), () => openSite(address)), notes, stays];
  return [h1(bad.length ? w.nearly : w.ready), h('p.soft', target(), ' ', h('a', { href: '#/where', 'aria-label': w.changeWhere }, w.change)),
    bad.length ? h('section.prob', { 'aria-labelledby': 'ph' }, h('h2#ph', w.fix(bad.length)), h('ul', bad.map(problem))) : null,
    h('h2.h-s.gap', w.changes), h('ul.chg', list.length ? list.map(r => row(r)) : h('li', h('span.k', w.k.changed), h('div', h('b', w.files), h('div.soft', w.filesText)))), h('p.soft.gap-s', w.follow),
    h('details.gap-s', h('summary', w.all(files.length)), h('ul.files.mono', files.map(f => h('li', f)))),
    notes, small.length ? h('details.lookat.gap-s', h('summary', w.smaller(small.length)), h('div.prob', h('ul', small.map(problem)))) : null,
    h('div.acts.gap', button(bad.length ? fold ? w.makeAnyway : w.goAnyway : fold ? w.make : w.go, () => plan.by_hand.length ? hand() : start('stop'), bad.length ? 'b big' : 'b go big'), button(w.seeFirst, () => { S.tryPage = ''; go('try/' + encodeURIComponent(S.settings.theme)); }, 'q')), stays];
}

/* ---------- Something was changed by hand where the site is ---------- */
function hand() {
  const list = plan.by_hand, early = list.filter(f => f.adopted).length, all = early === list.length, fold = S.way.way === 'folder', choice = (id, name, text, v) => h('section.hand', h('p', { id }, text), h('div.acts.gap-s', button(name, () => start(v), 'b', { 'aria-describedby': id })));
  put(here(), h1(all ? w.beforeTitle(list.length) : fold ? w.handFolder(list.length) : w.handTitle(list.length)), h('p.big-soft.gap-s', all ? w.before(list.length) : w.hand), h('ul.chg.gap-s', list.map(f => h('li.wide', h('div', h('b.mono', f.file), h('div.soft', f.adopted ? w.strangeAway : f.strange ? w.strange : f.would === 'remove' ? w.removed : w.replaced))))),
    choice('hk', w.leaveTheirs, all ? w.leaveBefore : early ? w.leaveSome : w.leaveText, 'keep'), choice('hr', w.putMine, w.putText, 'replace'), h('p.hand', button(w.stop, () => { go('writing'); toast(w.unchanged); }, 'q')));
  scrollTo(0, 0); $('h1', here()).focus({ preventScroll: true });
}

/* ---------- On its way ---------- */
async function start(choice) {
  try { await post('publish/go', { id: plan.id, hand: choice }); }
  catch (e) { failed(e); return; }
  S.run = { phase: 'send', state: 'running', step: '', done: 0, of: 0, list: rows(), before: S.publishedOn }; S.along.clear(); go('publish'); follow();
}
/* Some troubles have an answer of their own. The others are shown as they are. */
function failed(e) { if (['old_plan', 'by_hand'].includes(e.code)) publishShown(true); else if (isServer(e) && here()) cant(e); else trouble(e); }
/* What readers have now can be another site than before, so the words of the program come first, and stay */
function again(t) {
  const here = location.hash.startsWith('#/publish'), says = t && ['old_plan', 'stopped'].includes(t.code) && why({ message: t.error, hint: t.hint }); S.run = null;
  if (says) toast(says, { stay: true }); else if (!here) toast(w.toastFail);
  if (here) go('publish'); else refreshPub();
}
function follow() {
  clearTimeout(timer); let misses = 0;
  const step = async () => {
    const r = S.run; if (!r || r.phase !== 'send') return; let a;
    try { a = await get('publish/progress'); misses = 0; } catch (e) { if (e.status === 0 && ++misses > 5) return; timer = setTimeout(step, 1000); return; }
    if (S.run !== r) return;
    const old = r.state + r.step; Object.assign(r, a);
    if (a.state === 'running') timer = setTimeout(step, 300);
    else { r.phase = a.state === 'done' ? 'done' : a.state === 'failed' ? 'fail' : ''; if (['old_plan', 'by_hand', 'new_server', 'changed_server'].includes(a.trouble?.code)) r.phase = ''; r.at = Date.now() / 1000; if (!r.phase) return again(a.trouble); await loadPages().catch(() => {}); }
    if (!location.hash.startsWith('#/publish')) { if (r.phase !== 'send') { S.run = null; refreshPub(); toast(r.phase === 'done' ? S.way.way === 'folder' ? w.toastFolder : w.toastDone : w.toastFail); dispatchEvent(new Event('alola-published')); } return; }
    if (old !== r.state + r.step) { if (r.phase !== 'send' || !nextStep(r)) go('publish'); } else { const b = $('#bar'); if (b) { b.max = r.of || 1; b.value = r.done; } if ($('#cnt')) $('#cnt').textContent = plain(w.of, r); }
  };
  timer = setTimeout(step, 150);
}
const stop = tried(async () => { await post('publish/stop'); clearTimeout(timer); S.run = null; go('publish'); toast(w.stopped); });
export function leaveRun() { if (S.run && S.run.phase !== 'send') S.run = null; }

const canStop = r => !['swapping', 'removing', 'pushing'].includes(r.step);
function stepsOf(r) {
  const y = S.way.way, git = y === 'git', fold = y === 'folder', made = !git && S.way.what !== 'site', did = git ? ['committing', 'pushing'] : [made && 'making', 'sending', 'swapping', 'removing'].filter(Boolean), at = Math.max(made ? 1 : 0, did.indexOf(r.step));
  const steps = git ? [w.committing, w.toGitHub] : [made && w.making, fold ? w.writing : w.sending, w.swapping, w.clearing].filter(Boolean);
  return steps.map((s, i) => h('li', { class: i < at ? 'ok' : i === at ? 'on' : '', 'aria-current': i === at ? 'step' : null }, h('span', { 'aria-hidden': 'true' }, i < at ? '✓' : i === at ? '›' : ''), i === at && r.of > 1 && !git ? h('div', s, ': ', h('span#cnt.n', plain(w.of, r))) : s));
}
/* In place, as a press on Stop is lost if the button is made anew before it is let go */
function nextStep(r) {
  const list = $('.steps'), bar = $('#bar'); if (!list || !bar) return false;
  put(list, stepsOf(r)); bar.max = r.of || 1; bar.value = r.done; if (!canStop(r)) $('#stopb')?.remove();
  return true;
}
function runView(r) {
  const y = S.way.way, git = y === 'git', fold = y === 'folder', day = t => (isToday(t) ? '' : w.onDay) + when(t);
  const layout = (above, below, { cls = '', boat } = {}) => [topBar(), h('main#main.sea', { class: cls }, h('div.shore', h('div.wrap', above)), boat && h('div.wrap', icon.boat()), h('div.wave'), h('div.water', h('div.wrap', h('div.pubgrid', below))))];
  if (r.phase === 'send') {
    return layout([h1(w.publishing), h('ol.steps', stepsOf(r)),
      h('progress#bar.sendbar', { max: r.of || 1, 'aria-label': w.sentBar }), h('div.acts.gap', canStop(r) && button(w.stopIt, stop, 'b', { id: 'stopb' }), !fold && h('span.soft', w.oldUntil))],
    [h('div.place', h('h2', w.online)), h('p.soft', r.before ? plain(w.asOn, { date: day(r.before) }) : w.nothingYet)]);
  }
  if (r.phase === 'fail') { const t = r.trouble || {}; return layout([h1(w.broke), h('p.big-soft.gap-s', why({ message: t.error, hint: t.hint })), r.done && y === 'sftp' && r.step === 'sending' ? h('p.soft.gap-s', plain(w.arrived, { n: plain(w.of, r) })) : null,
    h('div.acts.gap', button(W.app.again, () => { S.run = null; go('publish'); }, 'b go big'), button(w.leaveIt, () => { S.run = null; go('writing'); }, 'b big')), y === 'sftp' && h('p.soft.gap-s', rich(w.goesOn, { test: h('a', { href: '#/where' }, w.testLink) }))],
  [h('div.place', h('h2', fold ? w.inTheFolder : w.online)), h('p', ['swapping', 'removing'].includes(r.step) ? w.partly : !r.before ? w.nothingYet : git ? plain(w.asBefore, { date: day(r.before) }) : rich(w.oldWhole))]); }
  const next = S.pages.filter(p => p.state === 'scheduled').sort((a, b) => byDate(b, a))[0], address = r.address || siteAddress();
  return h('div.done', layout([h1(fold ? w.filesReady : w.isOut), h('p.lede.below.gap-s', fold ? plain(w.inFolder(r.result?.sent ?? r.of), { folder: shortPath(S.way.folder) }) : git ? w.gitWait : plain(w.since, { when: clock(r.at) })),
    h('div.acts', fold ? button(w.openFolder, () => reveal('out'), 'b go big') : address && button(plain(w.open, { address: bare(address) }), () => openSite(address), 'b go big'), h('a.q', { href: '#/writing' }, w.toWriting)), r.result?.kept ? h('p.soft.gap-s', w.keptTheirs) : null, next && h('p.soft.gap-s', plain(w.nextOne, { title: next.title, later: later(longDate(next.date)) }))],
  h('div.in-water', h('div.place', h('h2', fold ? w.inTheFolder : w.online)), h('ul.chg', r.list.map(x => row({ ...x, p: x.p && (pageOf(x.p.file) || x.p) }, true)))), { cls: 'rise', boat: true }));
}
