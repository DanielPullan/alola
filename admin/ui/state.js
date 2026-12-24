/* What the page knows, and small functions about it */
import { get, send } from './api.js';
import { MONTHS, W } from './words.js';
import { plain } from './dom.js';

export const S = {
  app: {}, site: null, pages: [], waits: [], gone: [], publishedOn: null, settings: null, way: null, themes: null, offers: new Map(), pictures: null,
  q: '', show: 'all', tag: '', found: null, prev: 'off', phone: false, only: false, open: false, more: false, along: new Set(), run: null, goto: null,
};

/* ---------- Dates and texts ---------- */
export const longDate = d => { const m = /^(\d{4})-(\d\d)-(\d\d)/.exec(d || ''); return m ? `${+m[3]} ${MONTHS[m[2] - 1] || m[2]} ${m[1]}` : d || ''; };
const two = n => String(n).padStart(2, '0');
export const dayOf = d => `${d.getFullYear()}-${two(d.getMonth() + 1)}-${two(d.getDate())}`;
export const today = () => dayOf(new Date());
export const tomorrow = () => { const d = new Date(); d.setDate(d.getDate() + 1); return dayOf(d); };
const moment = t => new Date(typeof t === 'number' ? t * 1000 : t);
export const clock = (t = Date.now() / 1000) => { const d = moment(t); return `${two(d.getHours())}:${two(d.getMinutes())}`; };
export const isToday = t => !!t && dayOf(moment(t)) === today();
export const when = t => !t ? '' : isToday(t) ? plain(W.app.todayAt, { time: clock(t) }) : longDate(dayOf(moment(t)));
/* The six ways of writing a date, as Pico's date_format has them */
export const DATES = {
  '%d.%m.%Y': (y, m, d) => `${d}.${m}.${y}`, '%d/%m/%Y': (y, m, d) => `${d}/${m}/${y}`, '%-d %B %Y': (y, m, d) => `${+d} ${MONTHS[m - 1]} ${y}`,
  '%B %-d, %Y': (y, m, d) => `${MONTHS[m - 1]} ${+d}, ${y}`, '%m/%d/%Y': (y, m, d) => `${m}/${d}/${y}`, '%Y-%m-%d': (y, m, d) => `${y}-${m}-${d}`,
};
export const dateAs = (d, format) => { const m = /^(\d{4})-(\d\d)-(\d\d)/.exec(d || ''); return m && DATES[format] ? DATES[format](m[1], m[2], m[3]) : longDate(d); };
export const slug = t => t.toLowerCase().normalize('NFD').replace(/[\u0300-\u036f’']/g, '').replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '').slice(0, 60).replace(/-$/, '');
export const shorten = (s, n) => s.length > n ? (s.lastIndexOf(' ', n) > n / 2 ? s.slice(0, s.lastIndexOf(' ', n)) : s.slice(0, n)) + '…' : s;
export const bare = u => (u || '').replace(/^https?:\/\//, '').replace(/\/$/, '');
export const size = n => n > 1e6 ? (n / 1e6).toFixed(1) + ' MB' : Math.max(1, Math.round(n / 1e3)) + ' KB';
export const tagsOf = t => (Array.isArray(t) ? t : String(t || '').split(',')).map(x => String(x).trim()).filter(Boolean);
export const upper = t => t.charAt(0).toUpperCase() + t.slice(1);
export const empty = v => v === undefined || v === null || v === '';
export const isYes = v => v === true || /^(true|yes|on|1)$/i.test(String(v));
/* The value at a name such as form.title */
export const near = (o, name) => !o || typeof o !== 'object' ? undefined : Object.hasOwn(o, name) ? o[name] : name.includes('.') ? near(o[name.split('.')[0]], name.slice(name.indexOf('.') + 1)) : undefined;

/* ---------- Folders of this computer ---------- */
export const slash = p => /^[A-Za-z]:\\|^\\\\/.test(p || '') ? '\\' : '/';
export const joinPath = (a, b) => a.replace(/[\\/]$/, '') + slash(a) + b;
export const lastPart = p => (p || '').split(/[\\/]/).filter(Boolean).pop() || p || '';
export const shortPath = p => { const home = S.app.home; return home && (p || '').startsWith(home + slash(p)) ? p.slice(home.length + 1) : p || ''; };

/* ---------- Pages ---------- */
/* blog/_fog.md and blog/fog.md are both blog/fog, and blog/index.md is blog */
export const idOf = file => file.replace(/\.md$/, '').replace(/(^|\/)_([^/]*)$/, '$1$2').replace(/\/index$/, '');
const topFolder = f => f.includes('/') ? f.slice(0, f.indexOf('/')) : '';
function postFolder(list) {
  if (list.some(p => p.file.startsWith('blog/'))) return 'blog';
  const n = {};
  for (const p of list) if (p.date && topFolder(p.file)) n[topFolder(p.file)] = (n[topFolder(p.file)] || 0) + 1;
  return Object.keys(n).sort((a, b) => n[b] - n[a])[0] || 'blog';
}
function grown(p, posts) {
  const id = idOf(p.file), top = topFolder(p.file), index = /\/index\.md$/.test(p.file);
  const q = { ...p, id, tags: tagsOf(p.tags), title: p.title || '', kind: 'page', auto: '', group: '' };
  q.online ??= ['online', 'changed'].includes(p.state);
  q.waits ??= ['not_online', 'changed'].includes(p.state);
  if (top === posts && !index) q.kind = 'post';
  else if (id === '404') q.auto = 'missing';
  else if (id === 'search') q.auto = 'search';
  else if (index) q.auto = id === posts ? 'posts' : id === 'tags' ? 'tags' : 'group';
  else if (top === 'tags') q.auto = 'tag';
  else if (p.fills_itself && p.state !== 'draft') q.auto = 'template';
  else if (top) q.group = top;
  return q;
}
export const label = p => p.id === 'index' ? W.list.front : p.title || W.list.noTitle;
export const pageOf = file => S.pages.find(p => p.file === file);
export const allTags = () => [...new Set(S.pages.filter(p => p.kind === 'post').flatMap(p => p.tags))].sort((a, b) => a.localeCompare(b));
export const published = () => !!S.publishedOn || S.pages.some(p => p.online);
/* Published into a folder only: whether that is online, only the person knows */
export const inFolder = () => S.way?.way === 'folder';
export const byDate = (a, b) => (b.date || '').localeCompare(a.date || '');
export const changeCount = () => S.pages.filter(waitsFor).length + S.gone.length + S.waits.length;
/* Before the first Publish, pages that fill themselves aren't counted, as nobody wrote them */
export const waitsFor = p => p.waits && (p.online || !p.auto);

/* Which sign, which words, and whether Publish would change it */
export function stateOf(p) {
  const w = W.states;
  if (p.state === 'draft') return ['draft', p.online ? w.draftOff : w.draft, p.online];
  if (p.state === 'scheduled') return ['scheduled', plain(w.scheduled, { date: longDate(p.date) }), p.online];
  if (p.state === 'archived') return ['archived', p.online && p.waits ? w.leaves : w.archived, p.online && p.waits];
  if (p.missed) return ['scheduled', plain(w.due, { date: longDate(p.date) }), true];
  return p.state === 'changed' ? ['changed', inFolder() ? w.changedFolder : w.changed, true] : p.state === 'not_online' ? ['ready', published() ? w.ready : '', true] : ['live', w.live, false];
}

export async function loadPages() {
  const r = await get('pages'), list = Array.isArray(r) ? r : r.pages, posts = postFolder(list);
  S.posts = posts;
  S.pages = list.map(p => grown(p, posts));
  S.waits = r.site_waits || []; S.gone = r.gone || []; S.publishedOn = r.published_on || null; S.inBin = r.in_bin;
  for (const f of S.along) if (!pageOf(f)) S.along.delete(f);
}

/* ---------- Settings: collected for a moment, then sent one after the other ---------- */
let pending = null, timer, running = null, told = [];
export const settingsWait = () => !!pending || !!running;
export async function loadSettings(fresh) { if (fresh || !S.settings) S.settings = await get('settings'); return S.settings; }
export const plugin = name => S.settings?.plugins?.find(p => p.name === name);
/* What belongs to one name each is put together, so that nothing sent before is sent again or lost */
const DEEP = ['security', 'theme_config', 'config', 'plugins', 'header'];
function merge(a, b) {
  const out = { ...a };
  for (const [k, v] of Object.entries(b || {})) out[k] = k === 'header' ? Object.fromEntries([...new Set([...Object.keys(a?.header || {}), ...Object.keys(v)])].map(f => [f, { ...a?.header?.[f], ...v[f] }])) : DEEP.includes(k) ? { ...a?.[k], ...v } : v;
  return out;
}
/* set: title, base_url, date_format, menu, and theme_config, config, header: {file: …} and plugins by name; null takes a line out */
export function setSetting(set, failed, saved) {
  pending = merge(pending, set);
  if (saved || failed) told.push([saved, failed]);
  clearTimeout(timer); timer = setTimeout(() => flushSettings().catch(() => {}), 500);
}
export async function flushSettings() {
  clearTimeout(timer);
  if (running) await running.catch(() => {});
  if (!pending) return;
  const set = pending, tell = told; pending = null; told = [];
  running = send('settings', { set, seen: S.settings.seen });
  try { S.settings = merge2(await running); if (set.title !== undefined && S.site) S.site.title = set.title; running = null; new Set(tell.map(t => t[0])).forEach(f => f?.()); }
  catch (e) {
    if (e.status === 409) S.settings = await get('settings');
    else if (e.status === 0 || e.status >= 500) pending = merge(set, pending);
    running = null; new Set(tell.map(t => t[1])).forEach(f => f?.(e));
    throw e;
  } finally { running = null; }
}
const merge2 = r => ({ ...S.settings, ...r });

/* ---------- Themes ---------- */
export async function loadThemes(fresh) { if (fresh || !S.themes) { const r = await get('themes'); S.themes = (Array.isArray(r) ? r : r.themes).map(t => ({ ...t, title: t.title || t.name })); } return S.themes; }
export const themeOf = name => S.themes?.find(t => t.name === name) || { name, title: name, line: '' };
export const themeNow = () => S.settings?.theme || S.site?.theme || '';
/* A file is its head, the lines between two --- or in a comment as Pico has it, and its text */
export function split(text) {
  text = text.replace(/\r\n?/g, '\n');
  const m = /^\uFEFF?(?:---[ \t]*\n(?:[\s\S]*?\n)??---|\/\*[ \t]*\n(?:[\s\S]*?\n)??\*\/)[ \t]*(?:\n+|$)/.exec(text), n = m ? m[0].length : 0;
  return [text.slice(0, n), text.slice(n)];
}
