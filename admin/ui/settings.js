/* 5. Settings, and where the site goes */
import { $, h, icon, plain, put, rich } from './dom.js';
import { W } from './words.js';
import { DATES, S, byDate, dateAs, loadPages, loadSettings, loadThemes, setSetting, shortPath, themeNow, themeOf } from './state.js';
import { get, post, send } from './api.js';
import { back, button, cancel, dialog, field, go, h1, page, refreshPub, reveal, say, toast, trouble, why } from './parts.js';
import { chooseFolder } from './start.js';
import { securityPart } from './security.js';
import { versionPart } from './update.js';

const w = W.settings;
const failed = e => { if (e.status === 409) { toast(w.reread, { stay: true }); go('settings'); } else trouble(e); };
const saved = () => loadPages().then(refreshPub).catch(() => {});
const change = set => setSetting(set, failed, saved);

export function setMode(m) { S.app.mode = m || ''; if (m) document.documentElement.dataset.mode = m; else document.documentElement.dataset.mode = matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light'; }
export async function loadWay() { S.way = await get('publish'); return S.way; }
/* One to publish with: chosen, and tested if it is a server */
export const wayReady = () => !!S.way?.way;
const wayLine = () => { const y = S.way; return plain({ sftp: w.toServer, git: w.toGit, folder: w.toFolder }[y.way], { server: y.host, folder: shortPath(y.folder) }); };

export async function settingsView() {
  await Promise.all([loadSettings(true), loadPages(), loadWay(), loadThemes().catch(() => {})]);
  document.title = plain(W.app.in, { page: w.title, site: S.site.title });
  const s = S.settings, theme = themeOf(themeNow()), newest = S.pages.filter(p => p.kind === 'post' && p.date && p.online).sort(byDate)[0] || S.pages.filter(p => p.kind === 'post' && p.date).sort(byDate)[0];
  const nothing = plain(w.datesUnset, { date: s.date_example || '' });
  const dateLine = f => !f && !theme.own_dates ? s.date_format ? '' : nothing : f && !DATES[f] ? '' : theme.own_dates ? plain(w.datesOwn, { theme: theme.title }) : newest ? plain(w.datesOn, { title: newest.title, date: dateAs(newest.date, f) }) : '', hint = h('p.hint#dhint', dateLine(s.date_format));
  const text = (id, name, v, on, help, more) => field(id, name, h('input', { type: 'text', id, value: v ?? '', oninput: e => on(e.target.value), ...more }), help), lang = s.theme_config?.language ?? '';
  const select = (id, v, all, on) => h('select', { id, value: v, onchange: e => on(e.target.value) }, all.map(([k, t]) => h('option', { value: k }, t)), !all.some(([k]) => k === v) && h('option', { value: v }, v));
  return page('settings', [h1(w.title), h('p.soft.pagelead', w.lead),
    h('section.set', h('h2', w.site), h('div', text('s1', w.name, s.title, v => { change({ title: v }); $('#sitename').textContent = v; }), text('s2', w.address, s.base_url, v => change({ base_url: v.trim() || null }), w.addressHelp, { spellcheck: 'false', placeholder: 'https://' }),
      h('div.field', h('label', { for: 's3' }, w.dates), select('s3', s.date_format || '', [['', w.datesTheme], ...Object.keys(DATES).map(f => [f, dateAs('2026-12-24', f)]), ...(s.date_format && !DATES[s.date_format] ? [[s.date_format, s.date_example || s.date_format]] : [])], v => { change({ date_format: v || null }); hint.textContent = dateLine(v); }), hint),
      field('s4', w.language, select('s4', lang, [...(lang ? [] : [['', '']]), ...Object.entries(w.languages), ...(lang && !w.languages[lang] ? [[lang, languageName(lang)]] : [])], v => change({ theme_config: { language: v || null } })), w.languageHelp))),
    h('section.set', h('h2', w.menu), h('div', h('p.hint.below', w.menuHelp), menuField())),
    h('section.set', h('h2', w.extras), h('div', extras())),
    h('section.set', h('h2', W.security.title), h('div', securityPart(failed, saved))),
    h('section.set', h('h2', w.pictures), h('div', h('p.below', w.picturesHelp), h('a.b.small', { href: '#/pictures' }, W.mypics.title))),
    h('section.set', h('h2', w.where), h('div', h('p.below', wayReady() ? wayLine() : w.notSet), h('a.b.small', { href: '#/where' }, wayReady() ? w.change : w.setUp))),
    h('section.set', h('h2', w.app), h('div', field('s5', w.mode, h('select#s5', { value: S.app.mode || '', onchange: e => { setMode(e.target.value); send('app', { mode: e.target.value }).catch(trouble); } }, w.modes.map(([k, t]) => h('option', { value: k }, t)))),
      h('p', rich(w.folder, { folder: h('span.mono', shortPath(S.site.folder)) })), h('p.acts.gap-s', button(w.openFolder, () => reveal('site'), 'b small'), h('a.q', { href: '#/start' }, w.openOther))),
      versionPart(set => send('app', set).then(() => { Object.assign(S.app.update ||= {}, set); }, trouble))),
  ]);
}

function menuField() {
  const menu = (S.settings.menu || []).map(m => ({ ...m })), box = h('div#menu'), pages = S.pages.filter(p => p.kind === 'page' && !p.group && p.auto !== 'tag' && !['404', 'index'].includes(p.id));
  const send_ = () => change({ menu: menu.map(m => ({ ...m })) }), nameOf = m => m.name || m.page || m.url || '';
  const btn = (k, ic, i, t, f, off) => h('button.icon', { type: 'button', id: `m${k}${i}`, 'aria-label': plain(t, { name: nameOf(menu[i]) }), disabled: !!off, onclick: f }, ic());
  function move(i, d) { [menu[i], menu[i + d]] = [menu[i + d], menu[i]]; send_(); draw(); const e = $(`#m${d < 0 ? 'u' : 'd'}${i + d}`); (e.disabled ? $(`#m${d < 0 ? 'd' : 'u'}${i + d}`) : e).focus(); say(plain(w.isNow, { name: nameOf(menu[i + d]), n: i + d + 1 })); }
  const row = (m, i) => h('div.mrow', h('input', { type: 'text', 'aria-label': plain(w.wordsOf, { n: i + 1 }), value: m.name || '', oninput: e => { m.name = e.target.value; send_(); } }),
    m.url && !m.page ? h('input', { type: 'text', 'aria-label': plain(w.addressOf, { n: i + 1 }), spellcheck: 'false', value: m.url, oninput: e => { m.url = e.target.value; send_(); } })
      : h('select', { 'aria-label': plain(w.pageOf, { n: i + 1 }), value: m.page, onchange: e => { m.page = e.target.value; send_(); } }, pages.map(p => h('option', { value: p.id }, p.title || W.list.noTitle)), !pages.some(p => p.id === m.page) && h('option', { value: m.page }, w.notFound)),
    h('span.btns', btn('u', icon.up, i, W.offers.up, () => move(i, -1), !i), btn('d', icon.dn, i, W.offers.down, () => move(i, 1), i === menu.length - 1),
      btn('x', icon.x, i, w.menuOut, () => { const [gone] = menu.splice(i, 1); send_(); draw(); add.focus(); toast(plain(w.isOut, { name: nameOf(gone) }), { undo: () => { menu.splice(i, 0, gone); send_(); draw(); } }); })));
  const draw = () => put(box, menu.map(row)), add = button(w.add, () => {
    const p = pages.find(p => !menu.some(m => m.page === p.id)) || pages[0]; if (!p) return;
    menu.push({ page: p.id, name: p.title }); send_(); draw(); box.lastElementChild.querySelector('input').select();
  }, 'b small', { id: 'madd' });
  draw(); return [box, add];
}

/* What Alola does of Pico's plugins, and its own */
function extras() {
  const all = S.settings.plugins || [], find = n => all.find(p => p.name === n), main = Object.keys(w.main), older = all.filter(p => p.known !== false && !main.includes(p.name)), unknown = all.filter(p => p.known === false);
  const one = (p, title, help) => {
    const id = 'x-' + p.name, needs = h('span.needs'), draw = q => put(needs, [q.on && q.needs, q.fixed && plain(w.cant, { why: q.fixed }), !q.fixed && q.on && q.because && q.folder && plain(w.on, { because: q.because })].filter(Boolean).join(' '));
    draw(p);
    return h('label.pick', h('input', { type: 'checkbox', id, checked: !!p.on, disabled: !!p.fixed, onchange: e => setSetting({ plugins: { [p.name]: e.target.checked } }, x => { e.target.checked = !!find(p.name)?.on; failed(x); }, () => { const q = S.settings.plugins.find(o => o.name === p.name); if (q) { e.target.checked = !!q.on; draw(q); } saved(); }) }),
      h('span', h('b', title), h('span.hint', help, help && ' ', title !== p.name && h('span.mono', p.name)), needs));
  };
  return [h('p.hint', w.extrasHelp), main.map(find).filter(Boolean).map(p => one(p, ...w.main[p.name])),
    older.length ? h('details.gap-s', h('summary', w.others), older.map(p => one(p, p.name, w.older[p.name] || ''))) : null,
    unknown.length ? h('div.unused', h('b', w.unknown), h('p', w.unknownHelp), h('ul', unknown.map(p => h('li.mono', p.name)))) : null];
}

/* In words, also for one with a country, such as en-gb */
function languageName(code) { try { return new Intl.DisplayNames(['en-GB'], { type: 'language', languageDisplay: 'standard' }).of(String(code).replace(/_/g, '-')); } catch { return String(code); } }

/* ---------- Where it goes ---------- */
export async function whereView() {
  await loadWay(); const x = W.where; document.title = plain(W.app.in, { page: x.title, site: S.site.title });
  const y = { way: S.way.way || 'sftp', what: S.way.what || 'files' }, body = h('div'), tested = h('div#tested.gap', { role: 'status' });
  /* Each way keeps its own answers while the person looks at the others, as "folder" means two things */
  const kept = { sftp: { port: 22 }, git: {}, folder: {} }; if (S.way.way) Object.assign(kept[S.way.way], Object.fromEntries(Object.entries(S.way).filter(([, v]) => v !== null)));
  const radio = (n, v, t, d, cls = '') => h('label.pick', { class: cls }, h('input', { type: 'radio', name: n, value: v, checked: y[n] === v, onchange: () => { y[n] = v; put(tested); if (n === 'way') draw(); } }), h('span', d ? [h('b', t), h('span.hint', rich(d))] : t));
  const inp = (k, name, help, more) => { const o = kept[y.way]; return field('w-' + k, name, h('input', { type: 'text', id: 'w-' + k, spellcheck: 'false', autocapitalize: 'off', value: String(o[k] ?? ''), oninput: e => { o[k] = e.target.value.trim(); put(tested); }, ...more }), help); };
  const store = async () => {
    const { way } = y, o = kept[way], or = v => v || null;
    S.way = { ...await send('publish', { sftp: { way, host: or(o.host), port: Number(o.port) || null, user: or(o.user), folder: or(o.folder), key: or(o.key), what: y.what }, git: { way, remote: or(o.remote), branch: or(o.branch), message: or(o.message) }, folder: { way, folder: or(o.folder) } }[way]) };
  };
  const seen = h('p.gap-s', h('a.b', { href: '#/publish' }, x.seeWhat));
  async function test() {
    const b = $('#testb'), label = b.textContent; b.disabled = true; b.textContent = x.testing; put(tested, y.way === 'folder' ? null : h('p.soft', W.publish.slow));
    try { await store(); const t = await post('publish/test'); put(tested, h('h2.h-s', x.works), steps(3), t.text && h('p', t.text), (t.notes || []).map(n => h('p.note.gap-s', n)), h('p.gap-s', x.worksText), seen); }
    catch (e) { broke(e); }
    finally { if (b.isConnected) { b.disabled = false; b.textContent = label; b.focus({ preventScroll: true }); tested.scrollIntoView({ block: 'nearest' }); } }
  }
  /* What worked, what didn't, and what to do */
  const steps = at => y.way === 'sftp' && at >= 0 ? h('ul.checks', ['server', 'key', 'folder'].map((k, i) => { const [yes, no, not] = x.steps[k]; return i > at ? h('li.soft', h('span', { 'aria-hidden': 'true' }, '·'), not) : h('li', h('span', { 'aria-hidden': 'true' }, i < at ? '✓' : '✕'), i < at ? yes : h('b', no)); })) : null;
  function broke(e) {
    if (isServer(e)) return put(tested, askServer(e, test, () => put(tested, h('p', x.refused))));
    const at = [['no_such_host', 'refused', 'no_answer', 'old_server'], ['sign_in', 'no_key', 'open_key', 'bad_key', 'locked_key'], ['no_folder', 'no_right', 'disk_full']].findIndex(l => l.includes(e.code));
    put(tested, h('div.prob.plain', h('h2', x.not), steps(at), h('p', e.message || why(e)), e.hint && h('p.gap-s', rich(x.todo, { hint: e.hint })), at === 1 && S.way.public_key && h('p.acts.gap-s', button(x.keyHow, keyDialog, 'b small')), y.way === 'sftp' && h('p.soft.gap-s', x.then)));
  }
  const pagesFile = () => { const daily = h('input', { type: 'checkbox' }), said = h('p.gap-s', { role: 'status' }); return h('section.gap-l', h('h2.h-m', x.pages), h('p', x.pagesHelp), h('label.pick.below', daily, h('span', h('b', x.daily), h('span.hint', x.dailyHelp))), h('div.acts', button(x.pagesAdd, async e => { const b = e.currentTarget; b.disabled = true; try { await store(); await post('publish/pages-file', { daily: daily.checked }); said.textContent = x.pagesDone; } catch (z) { said.textContent = why(z); } finally { b.disabled = false; } }, 'b small')), said); };
  const forms = {
    sftp: () => [h('h2.h-m', x.server), inp('host', x.serverName, x.serverHelp), inp('user', x.user), inp('folder', x.path, x.pathHelp), inp('port', x.port, x.portHelp, { inputmode: 'numeric' }),
      h('div.field', h('span.lab', x.key), h('p', x.keyUses, S.way.public_key && [' ', button(x.keyHow, keyDialog, 'q')]), h('p.hint', x.noPassword)), h('details.below', { open: !!kept.sftp.key }, h('summary', x.otherKey), inp('key', x.keyFile, x.keyFileHelp)),
      h('fieldset.plainset.below', h('legend.lab', x.what), radio('what', 'files', x.plain, x.plainHelp), radio('what', 'site', x.site, x.siteHelp)), h('div.acts', button(x.test, test, 'b save', { id: 'testb' }), h('span.hint', x.nothingSent))],
    git: () => [h('h2.h-m', x.repo), h('p', x.repoNeeds), h('p.note.gap-s', rich(x.publicNote)), h('details.gap-s', { open: ['remote', 'branch', 'message'].some(k => kept.git[k]) }, h('summary', x.gitMore), inp('remote', x.remote, x.remoteHelp), inp('branch', x.branch, x.branchHelp), inp('message', x.message, x.messageHelp)),
      h('div.acts.gap', button(x.test, test, 'b save', { id: 'testb' }), h('span.hint', x.nothingSent)), pagesFile()],
    folder: () => { const o = kept.folder; return [h('h2.h-m', x.theFolder), h('div.field', h('span.lab', x.writeTo), h('p.mono.where-out', o.folder ? shortPath(o.folder) : x.noFolder), button(o.folder ? x.another : x.chooseOne, () => chooseFolder('out', async f => { o.folder = f; put(tested); draw(); }), 'b small')), h('p.hint.below', x.thenUpload), h('div.acts', button(x.useFolder, test, 'b save', { id: 'testb', disabled: !o.folder }))]; },
  };
  const draw = () => put(body, forms[y.way]()); draw();
  return page('settings', [h('p', back('#/settings', w.title)), h1(x.title), h('fieldset.ways.plainset', h('legend.vh', x.title), radio('way', 'sftp', x.sftp, x.sftpHelp, 'way'), radio('way', 'git', x.git, x.gitHelp, 'way'), radio('way', 'folder', x.folder, x.folderHelp, 'way')), body, tested], 'narrowpage');
}
/* A server that is met for the first time, or that has another key than before. The second is made harder on purpose. */
export const isServer = e => ['new_server', 'changed_server'].includes(e.code);
export function askServer(e, then, refuse) {
  const x = W.where, print = e.body.fingerprint || '', changed = e.code === 'changed_server', err = h('p.other-err', { role: 'status' }), end = print.replace(/=+$/, '').slice(-6);
  const yes = async ev => { const b = ev.currentTarget; b.disabled = true; err.textContent = ''; try { await post('publish/accept', { fingerprint: print, ...(changed ? { changed: true } : {}) }); } catch (z) { b.disabled = false; if (isServer(z) && z.body.fingerprint !== print) box.replaceWith(askServer(z, then, refuse)); else err.textContent = why(z); return; } then(); };
  const shown = h('p.mono.keyline', print), no = button(changed ? x.dontTrust : x.refuse, refuse, 'b');
  let box;
  if (!changed) box = h('div.prob.plain', h('h2', x.newServer), h('p', x.newServerText), shown, err, h('div.acts.gap-s', button(x.accept, yes, 'b save'), no));
  else {
    const go = button(x.acceptChanged, yes, 'b', { disabled: true }), sure = h('input', { type: 'checkbox', onchange: () => free() }), typed = h('input', { type: 'text', id: 'fp', autocomplete: 'off', spellcheck: 'false', autocapitalize: 'off', oninput: () => free() }), free = () => { go.disabled = !(sure.checked && typed.value.trim() === end); };
    box = h('div.prob', { role: 'alert' }, h('h2', x.changedServer), h('p', x.changedText), h('p.gap-s', x.changedAsk), h('div.acts.gap-s', no),
      h('details.gap-s', h('summary', x.changedMore), h('p.gap-s', x.changedNow), shown, h('label.pick', sure, h('span', x.changedSure)), field('fp', x.changedType, typed), err, h('div.acts.gap-s', go)));
  }
  return box;
}
function keyDialog() {
  const k = W.key, line = S.way.public_key; if (!line) return;
  dialog([h('h2', k.title), h('p', k.lead), h('ol.keysteps', k.steps.map(t => h('li', t))), h('p.mono.keyline', line), h('p.hint.gap-s', k.instead),
    h('div.acts', button(k.copy, e => copy(line, e.currentTarget), 'b save'), cancel(W.app.close))]);
}
export const copy = (t, b) => navigator.clipboard.writeText(t).then(() => { b.textContent = W.app.copied; }, () => toast(W.app.notCopied));
