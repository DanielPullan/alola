/* Builds the page from nodes. Nothing here, or anywhere in the app, turns a string into HTML. */
export const $ = (s, r = document) => r.querySelector(s);
export const $$ = (s, r = document) => [...r.querySelectorAll(s)];

const PROPS = new Set(['value', 'checked', 'disabled', 'hidden', 'indeterminate', 'inert', 'selected', 'tabIndex']);

function fill(el, props, kids) {
  for (const [k, v] of Object.entries(props || {})) {
    if (v === undefined || v === null || k === 'value') continue;
    if (k.startsWith('on')) el.addEventListener(k.slice(2), v);
    else if (k === 'css') for (const [n, x] of Object.entries(v)) el.style.setProperty(n, x);
    else if (k === 'class') el.classList.add(...String(v).split(' ').filter(Boolean));
    else if (PROPS.has(k)) el[k] = v;
    else if (v !== false || k.startsWith('aria-')) el.setAttribute(k, v === true && !k.startsWith('aria-') ? '' : v);
  }
  add(el, kids);
  if (props?.value !== undefined && props.value !== null) el.value = props.value; // after the options of a select
  return el;
}
function add(el, kids) {
  for (const k of kids) {
    if (Array.isArray(k)) add(el, k);
    else if (k !== null && k !== undefined && k !== false && k !== true && k !== '') el.append(k);
  }
}

/* h('button.b.small#save', { onclick }, 'Save') */
export function h(what, props, ...kids) {
  const [, tag, rest] = /^([a-z0-9]*)(.*)$/.exec(what), el = document.createElement(tag || 'div');
  for (const [, sign, name] of rest.matchAll(/([.#])([\w-]+)/g)) if (sign === '.') el.classList.add(name); else el.id = name;
  if (props instanceof Node || typeof props === 'string' || Array.isArray(props)) return fill(el, null, [props, ...kids]);
  return fill(el, props, kids);
}
export const put = (el, ...kids) => { if (el) { el.replaceChildren(); add(el, kids); } return el; };

/* A text of words.js: **bold**, `file names`, and {names} for what comes from outside. The values go in last and as they
   are, so nothing in them counts as a sign. */
export function rich(text, values = {}) {
  const out = [];
  for (const m of text.matchAll(/\*\*(.+?)\*\*|`(.+?)`|\{(\w+)\}|[^*`{]+|[*`{]/g)) {
    if (m[1]) out.push(h('b', rich(m[1], values)));
    else if (m[2]) out.push(h('span.mono', rich(m[2], values)));
    else if (m[3]) out.push(values[m[3]] ?? '');
    else out.push(m[0]);
  }
  return out;
}
export const plain = (text, values = {}) => text.replace(/\{(\w+)\}/g, (_, k) => values[k] ?? '');

const NS = 'http://www.w3.org/2000/svg';
function shape(tag, props, kids = []) {
  const el = document.createElementNS(NS, tag);
  for (const [k, v] of Object.entries(props)) el.setAttribute(k, v);
  for (const [t, p] of kids) el.append(shape(t, p));
  return el;
}
const LINE = { fill: 'none', stroke: 'currentColor', 'stroke-width': 2 };
const svg = (w, hh, kids, more = LINE) => shape('svg', { width: w, height: hh, viewBox: `0 0 ${w} ${hh}`, 'aria-hidden': 'true', ...more }, kids);
const path = (d, more) => ['path', { d, ...more }], dot = (cx, cy, r, more) => ['circle', { cx, cy, r, ...more }];

export const icon = {
  dots: () => svg(20, 20, [dot(4, 10, 1.7), dot(10, 10, 1.7), dot(16, 10, 1.7)], { fill: 'currentColor' }),
  find: () => svg(17, 17, [dot(7, 7, 5), path('M11 11l5 5')]),
  back: () => svg(16, 16, [path('M10 2L4 8l6 6')]),
  down: () => svg(11, 11, [path('M1.5 3.5l4 4 4-4')]),
  up: () => svg(14, 14, [path('M2 9l5-5 5 5')]),
  dn: () => svg(14, 14, [path('M2 5l5 5 5-5')]),
  x: () => svg(14, 14, [path('M2 2l10 10M12 2L2 12')]),
  folder: () => svg(20, 17, [path('M1 15V2h6l2 2.5h10V15z', { 'stroke-linejoin': 'round' })]),
  app: () => shape('svg', { width: 28, height: 28, viewBox: '0 0 32 32', 'aria-hidden': 'true' }, [path('M0 0h32v32H0z', { fill: '#a3195b' }), path('M15 5v14H6zM17 8l8 11h-8zM4 21h24l-4 6H8z', { fill: '#fbfcfa' })]),
  boat: () => shape('svg', { class: 'boat', width: 86, height: 66, viewBox: '0 0 86 66', 'aria-hidden': 'true' }, [path('M39 4v40H8z', { class: 'sail' }), path('M45 12v32h24z', { class: 'jib' }), path('M42 1v50', { class: 'mast' }), path('M3 48h80L71 64H14z', { class: 'hull' })]),
};

/* Where a thing is: above or below the water's line */
const RING = { fill: 'none', stroke: 'currentColor', 'stroke-width': 1.6 }, FULL = { fill: 'currentColor' };
const GLYPHS = {
  draft: [dot(9, 5, 3.1, RING)], scheduled: [dot(9, 5, 3.1, RING), path('M9 1.9a3.1 3.1 0 0 1 0 6.2z', FULL)], ready: [dot(9, 5, 3.9, FULL)],
  live: [dot(9, 15, 3.6, FULL)], changed: [dot(9, 15, 3.6, FULL), dot(9, 5, 2.6, FULL)], archived: [dot(9, 15.4, 2.9, RING)],
};
export const glyph = k => svg(18, 20, [path('M0 10.4c2.2 0 2.2-1.2 4.5-1.2S6.8 10.4 9 10.4s2.2-1.2 4.5-1.2 2.3 1.2 4.5 1.2', { ...RING, 'stroke-width': 1.3 }), ...GLYPHS[k]], {});
