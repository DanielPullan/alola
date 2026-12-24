import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';
import { inflateSync } from '../vendor/fflate/browser.js';
import { headers, makePage, nginx } from '../build.mjs';
import { HTML, HTML_ATTRIBUTES, SVG, SVG_ATTRIBUTES } from '../src/allowed.js';
import { listZip, readEntry } from '../src/zip-read.js';
import { filesUnder, text } from './helpers.mjs';

const wasm = new Uint8Array(5000).map((_, i) => i % 7);
const { page, csp } = makePage(wasm, 'Notices of <others>');
const block = (start) => page.slice(page.indexOf(start) + start.length, page.indexOf('</script>', page.indexOf(start)));

test('the same sources give the same bytes', () => {
  assert.equal(makePage(wasm, 'Notices of <others>').page, page);
});

test('the policy lets in one script, by its hash, and no connections', () => {
  const rules = new Map(csp.split('; ').map((rule) => [rule.split(' ')[0], rule.split(' ').slice(1).join(' ')]));
  const hash = createHash('sha256').update(block('\n<script>')).digest('base64');
  assert.equal(rules.get('script-src'), `'sha256-${hash}' 'wasm-unsafe-eval'`);
  for (const name of ['default-src', 'connect-src', 'form-action', 'base-uri', 'frame-src']) assert.equal(rules.get(name), "'none'", name);
  assert.equal(rules.get('worker-src'), 'blob:');
  assert.doesNotMatch(csp, /https?:|\*|'unsafe-eval'|'self'/);
  // Before anything that it has to hold for.
  assert.ok(page.indexOf(`content="${csp}"`) > 0);
  assert.ok(page.indexOf('Content-Security-Policy') < page.search(/<(style|link|script)/));
});

test('the headers have the same policy, and keep the page out of frames', () => {
  for (const file of [headers(csp), nginx(csp)]) {
    assert.ok(file.includes(`${csp}; frame-ancestors 'none'`));
    assert.match(file, /no-transform/);
  }
  assert.ok(headers(csp).split('\n').every((line) => line.length < 2000), 'Cloudflare reads no longer lines');
});

test('there is nothing in the page that loads something', () => {
  const markup = page.replace(/<(script|style|pre)[^>]*>[\s\S]*?<\/\1>/g, '');
  assert.doesNotMatch(markup, /\ssrc=|<link(?![^>]*href="data:)|<iframe|<object|<embed|\son\w+=/);
  assert.deepEqual(markup.match(/https?:\/\/[^\s"'<)>]+/g).filter((address) => !address.includes('w3.org')), ['https://example.com/']);
  assert.doesNotMatch(readFileSync(new URL('../src/style.css', import.meta.url), 'utf8'), /url\(|@import/);
});

test('the page speaks of its source only if there is a public one', () => {
  assert.doesNotMatch(page, /open source|Build it from the source|\{\{|SHA-256 with/);
  const open = makePage(wasm, 'x', 'https://example.com/alola').page;
  for (const words of ['<a href="https://example.com/alola" rel="noreferrer">open source</a>', 'Build it from the source', 'It is free and open source.']) assert.ok(open.includes(words), words);
  assert.doesNotMatch(open, /\{\{/);
  for (const address of ['http://example.com/', 'javascript:x', 'https://a/"onclick="x']) assert.throws(() => makePage(wasm, 'x', address), /https address/);
});

test('our scripts have no way out and put nothing in as HTML', () => {
  const folder = new URL('../src/', import.meta.url).pathname;
  for (const name of readdirSync(folder).filter((name) => name.endsWith('.js'))) {
    const code = readFileSync(join(folder, name), 'utf8').replace(/^\s*\/\/.*$/gm, '');
    assert.doesNotMatch(code, /\bfetch\(|XMLHttpRequest|WebSocket|sendBeacon|EventSource|RTCPeer|localStorage|sessionStorage|indexedDB|\.cookie|serviceWorker|window\.open/, name);
    assert.doesNotMatch(code, /(inner|outer)HTML\s*[+]?=[^=]|insertAdjacentHTML|document\.write|\beval\(|new Function/, name);
  }
});

test('the program is in the page as it was', () => {
  const packed = Buffer.from(block('<script type="text/plain" id="engine">'), 'base64');
  assert.deepEqual(inflateSync(packed), wasm);
});

test('the example in the page is the folder examples/journal, without what is about it', () => {
  const bytes = new Uint8Array(Buffer.from(block('<script type="text/plain" id="example">'), 'base64'));
  const packed = [...listZip(bytes).files].map(([path, entry]) => [path, Buffer.from(readEntry(bytes, path, entry))]);
  const folder = [...filesUnder(new URL('../../examples/journal', import.meta.url).pathname)]
    .filter(([path]) => !/(^|\/)(README\.md|screenshot\.jpg)$/.test(path) && !path.split('/').some((part) => part.startsWith('.')))
    .map(([path, data]) => [path, Buffer.from(data)]);
  const inOrder = (files) => files.sort(([a], [b]) => (a < b ? -1 : 1));
  assert.ok(folder.length > 0);
  assert.deepEqual(inOrder(packed), inOrder(folder));
});

test('the licences are in the page, as text', () => {
  for (const words of ['Notices of &lt;others>', 'Copyright (c) 2026 Arjun Barrett', 'browser_wasi_shim', 'MIT License']) assert.ok(page.includes(words), words);
  assert.throws(() => makePage(wasm, ' \n'), /no notices/);
});

test('a program that tells where it was built is refused', () => {
  for (const path of ['/Users/somebody/x.rs', '/home/somebody/x.rs']) assert.throws(() => makePage(text(`abc${path}`), 'x'), /remap-path-prefix/);
});

test('a preview frame never has scripts', () => {
  const code = readFileSync(new URL('../src/preview.js', import.meta.url), 'utf8');
  assert.match(code, /setAttribute\('sandbox', 'allow-same-origin'\)/);
});

test('nothing of a site is ever read as HTML twice', () => {
  const code = readFileSync(new URL('../src/preview.js', import.meta.url), 'utf8').replace(/^\s*\/\/.*$/gm, '');
  assert.doesNotMatch(code, /(inner|outer)HTML|importNode|adoptNode|cloneNode|setHTML/);
  assert.equal(code.match(/srcdoc = /g).length, 1);
  // Pictures are written as XML, into bytes of their own.
  assert.equal(code.match(/XMLSerializer/g).length, 1);
  assert.match(code, /return new TextEncoder\(\)\.encode\(new XMLSerializer\(\)\.serializeToString\(made\)\);/);
  assert.match(code, /srcdoc = `<!doctype html><meta [^$]*\$\{FRAME_POLICY\}[^$]*`;/);
});

test('the preview takes no element that loads, moves or runs something', () => {
  for (const name of ['script', 'link', 'meta', 'base', 'iframe', 'object', 'embed', 'template', 'set', 'animate', 'animateMotion', 'animateTransform', 'foreignObject', 'math', 'video', 'audio', 'track']) {
    assert.ok(!HTML.has(name) && !SVG.has(name), name);
  }
  for (const list of [HTML_ATTRIBUTES, SVG_ATTRIBUTES]) {
    for (const name of list) assert.doesNotMatch(name, /^on|href|src$|srcset|srcdoc|^(form)?action$|ping|^target$|poster|background|^data$|^is$|^slot$/, name);
  }
});

test('the vendored libraries are those that were read', () => {
  const list = readFileSync(new URL('../vendor/SHA256SUMS', import.meta.url), 'utf8').trim().split('\n').filter((line) => !line.startsWith('#'));
  assert.equal(list.length, 9);
  for (const line of list) {
    const [sum, file] = line.split('  ');
    assert.equal(createHash('sha256').update(readFileSync(new URL(`../vendor/${file}`, import.meta.url))).digest('hex'), sum, file);
  }
});
