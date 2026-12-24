/* All calls to the program on this computer. The secret comes in the address of the page and leaves it at once. */
const KEY = 'alola-admin', SITE = 'alola-admin-site';
{
  const given = location.hash.slice(1);
  if (given && !given.startsWith('/')) {
    history.replaceState(null, '', location.pathname);
    /* The program opens the browser with a code that works once, as others on this computer can see that address */
    const secret = given.startsWith('once-') ? await fetch('/code', { method: 'POST', headers: { 'X-Alola-Code': given.slice(5) }, cache: 'no-store', credentials: 'omit' }).then(r => r.ok ? r.text() : '', () => '') : given;
    if (secret) sessionStorage.setItem(KEY, secret);
  }
}
export const hasSecret = () => !!sessionStorage.getItem(KEY);

export class Trouble extends Error {
  constructor(status, body) {
    super(body?.error || '');
    this.status = status; this.hint = body?.hint || ''; this.code = body?.code || ''; this.body = body || {};
  }
}
export const watch = { lost() {}, back() {} };

/* After the program has ended, another one can listen where it was. So before a text or the secret goes out, the other side
   has to show that it knows the secret: it signs the address and a number that is new each time. */
const FRESH = 500, hex = b => [...new Uint8Array(b)].map(x => x.toString(16).padStart(2, '0')).join('');
let provenAt = 0, proving = null;
const prove = () => proving ||= (async () => {
  const n = hex(crypto.getRandomValues(new Uint8Array(32))), bytes = t => new TextEncoder().encode(t), how = { name: 'HMAC', hash: 'SHA-256' };
  const r = await fetch('/proof?n=' + n, { cache: 'no-store', credentials: 'omit' }), said = await r.text();
  const key = await crypto.subtle.importKey('raw', bytes(sessionStorage.getItem(KEY)), how, false, ['sign']);
  if (said !== hex(await crypto.subtle.sign('HMAC', key, bytes(location.host + '\n' + n)))) throw new Trouble(403);
  provenAt = Date.now();
})().finally(() => { proving = null; });
/* Two windows can have the same page, and neither may lose what the other has kept */
const WINDOW = hex(crypto.getRandomValues(new Uint8Array(8)));
/* Half of a sign that needs two can't be saved */
const whole = (_, v) => typeof v === 'string' && v.toWellFormed ? v.toWellFormed() : v;

async function ask(method, path, body, more = {}) {
  const headers = { 'X-Alola-Admin': sessionStorage.getItem(KEY) || '', 'X-Alola-Window': WINDOW }, site = sessionStorage.getItem(SITE);
  if (site) headers['X-Alola-Site'] = site;
  if (body !== undefined && !(body instanceof Blob)) { headers['Content-Type'] = 'application/json'; body = JSON.stringify(body, whole); }
  let r;
  try {
    if (Math.abs(Date.now() - provenAt) > FRESH) await prove();
    /* Without cookies, as a theme in the preview can set as many as it likes */
    r = await fetch('/api/' + path, { method, headers, body, cache: 'no-store', credentials: 'omit', ...more });
  } catch (e) {
    if (more.signal?.aborted) throw e;
    provenAt = 0; if (e instanceof Trouble) { watch.lost('other'); throw e; }
    watch.lost('stopped'); throw new Trouble(0);
  }
  if (r.status === 403) { watch.lost('other'); throw new Trouble(403); }
  watch.back();
  if (!r.ok) throw new Trouble(r.status, await r.json().catch(() => null));
  return r;
}
/* Each window says which site it is about, as two of them can have two sites */
const keepSite = site => { if (site?.id) sessionStorage.setItem(SITE, site.id); };
const json = async (...a) => { const r = await ask(...a), t = await r.text(), all = t ? JSON.parse(t) : {}; if (['start', 'open', 'new'].includes(a[1])) keepSite(all.site || all.open); return all; };
const query = o => { const s = new URLSearchParams(Object.entries(o || {}).filter(([, v]) => v !== undefined && v !== null)).toString(); return s ? '?' + s : ''; };

export const get = (path, o) => json('GET', path + query(o));
export const post = (path, body = {}, o, more) => json('POST', path + query(o), body, more);
export const send = (path, body, more) => json('PUT', path, body, more);
export const drop = (path, o) => json('DELETE', path + query(o));

/* Pictures need the secret too, so an <img> can't ask for them by itself */
const blobs = new Map();
export function picture(path) {
  if (!blobs.has(path)) {
    const p = ask('GET', path).then(r => r.blob()).then(b => URL.createObjectURL(b));
    p.catch(() => blobs.delete(path));
    blobs.set(path, p);
  }
  return blobs.get(path);
}
export function forgetPictures() {
  for (const p of blobs.values()) p.then(URL.revokeObjectURL, () => {});
  blobs.clear();
}
