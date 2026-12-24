/* All calls to the program on this computer. The secret comes in the address of the page and leaves it at once. */
const KEY = 'alola-desk';
{
  const given = location.hash.slice(1);
  if (given && !given.startsWith('/')) {
    sessionStorage.setItem(KEY, given);
    history.replaceState(null, '', location.pathname);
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

async function ask(method, path, body, more = {}) {
  const headers = { 'X-Alola-Desk': sessionStorage.getItem(KEY) || '' };
  if (body !== undefined && !(body instanceof Blob)) { headers['Content-Type'] = 'application/json'; body = JSON.stringify(body); }
  let r;
  try { r = await fetch('/api/' + path, { method, headers, body, cache: 'no-store', ...more }); }
  catch (e) { if (more.signal?.aborted) throw e; watch.lost('stopped'); throw new Trouble(0); }
  if (r.status === 403) { watch.lost('other'); throw new Trouble(403); }
  watch.back();
  if (!r.ok) throw new Trouble(r.status, await r.json().catch(() => null));
  return r;
}
const json = async (...a) => { const r = await ask(...a), t = await r.text(); return t ? JSON.parse(t) : {}; };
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
