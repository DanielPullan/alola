// Makes web/dist: the whole page as one file. Plain Node, no packages.
//
//     node web/build.mjs [--source URL] [--wasm FILE] [--notices FILE]
//
// --source is the public address of the source. Without it the page doesn't
// say that it is open source or that you can build it yourself, as that is only
// true once people can get at it. Without the others it takes
// web/dist/alola.wasm, which web/build-engine.sh makes, and
// THIRD-PARTY-LICENSES.txt at the top of the repository.
//
// The same sources and the same .wasm give the same bytes on every computer:
// nothing here depends on the time, the place or the version of Node.

import { createHash } from 'node:crypto';
import { mkdirSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join, relative, resolve, sep } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { parseArgs } from 'node:util';
import { Script } from 'node:vm';
import { isClutter } from './src/names.js';
import { deflateSync, zipSync } from './vendor/fflate/browser.js';

const web = dirname(fileURLToPath(import.meta.url));
const WASM = join(web, 'dist/alola.wasm');
const NOTICES = join(web, '../THIRD-PARTY-LICENSES.txt');
/// The site for those who have none of their own to try.
const EXAMPLE = join(web, '../examples/journal');

/// Everything the page may do. All that isn't named is refused, requests above
/// all. What it can't refuse is in web/README.md. The worker and the preview are bound by it as well.
export function policy(scriptHash) {
  return [
    "default-src 'none'",
    // The one script in the page, by its hash, and WebAssembly.
    `script-src 'sha256-${scriptHash}' 'wasm-unsafe-eval'`,
    'worker-src blob:',
    // The preview shows the site's own pictures and fonts, from the page
    // itself. It takes the policy over from the page.
    "style-src 'unsafe-inline'",
    'img-src data:',
    'font-src data:',
    "connect-src 'none'",
    "frame-src 'none'",
    "form-action 'none'",
    "base-uri 'none'",
  ].join('; ');
}

/// One script out of a module and all that it imports.
export function bundle(entry) {
  const done = new Map();
  const parts = [];
  const add = (path) => {
    if (done.has(path)) return done.get(path);
    const id = `m${done.size}`;
    done.set(path, id);
    const source = readFileSync(path, 'utf8');
    const names = [];
    const from = (relative) => add(resolve(dirname(path), relative));
    const start = String.raw`(?<=^|[;}\n])[ \t]*`;
    const code = source
      .replace(new RegExp(`${start}import\\s*([^;'"]+?)\\s*from\\s*['"](\\.[^'"]+)['"];?`, 'g'), (_, what, relative) => {
        const id = from(relative);
        const space = /^\*\s*as\s+(\w+)$/.exec(what);
        if (space) return `const ${space[1]} = ${id};`;
        const [, byDefault, named = ''] = /^(\w+)?\s*,?\s*(?:\{([^}]*)\})?$/.exec(what);
        const list = listOf(named).map(([name, as]) => (name === as ? name : `${name}: ${as}`));
        if (byDefault) list.unshift(`default: ${byDefault}`);
        return `const { ${list.join(', ')} } = ${id};`;
      })
      .replace(new RegExp(`${start}export\\s*\\{([^}]*)\\};?`, 'g'), (_, list) => {
        names.push(...listOf(list));
        return '';
      })
      .replace(new RegExp(`${start}export\\s+((?:async\\s+)?(?:function|class|const|let|var)\\s+(\\w+))`, 'g'), (_, rest, name) => {
        names.push([name, name]);
        return rest;
      });
    const left = /(?<=^|[;}\n])[ \t]*(?:import|export)\b[^\n]{0,60}/.exec(code);
    if (left) throw new Error(`${path}: the build script doesn't know this form: ${left[0].trim()}`);
    const exported = names.map(([name, as]) => (name === as ? name : `${as}: ${name}`)).join(', ');
    parts.push(`// ${path.slice(web.length + 1).replaceAll('\\', '/')}\nconst ${id} = (() => {\n${code.trim()}\nreturn { ${exported} };\n})();\n`);
    return id;
  };
  add(entry);
  const script = `'use strict';\n${parts.join('\n')}`;
  new Script(script); // Stops here if it isn't valid.
  return script;
}

function listOf(names) {
  return names
    .split(',')
    .map((name) => name.trim())
    .filter(Boolean)
    .map((name) => {
      const [first, as = first] = name.split(/\s+as\s+/);
      return [first, as];
    });
}

/// Text inside <script> or <style> can't be escaped, so it must not end it.
export function inside(tag, text) {
  if (new RegExp(`</${tag}|<!--`, 'i').test(text)) throw new Error(`</${tag} or <!-- in the text for <${tag}>`);
  return text;
}

/// The example as a zip, so that the page takes it like a zip that is dropped.
/// Its README, and that of its theme with a picture, are for readers of the source and
/// would be files in the result.
/// The names are sorted and the date is fixed, for the same bytes each time.
function packExample() {
  const files = readdirSync(EXAMPLE, { recursive: true, withFileTypes: true })
    .filter((entry) => entry.isFile())
    .map((entry) => relative(EXAMPLE, join(entry.parentPath, entry.name)).split(sep).join('/').normalize('NFC'))
    .filter((path) => !/(^|\/)(README\.md|screenshot\.jpg)$/.test(path) && !isClutter(path) && !path.split('/').some((part) => part.startsWith('.')))
    .sort();
  return zipSync(Object.fromEntries(files.map((path) => [path, new Uint8Array(readFileSync(join(EXAMPLE, path)))])), { level: 9, mtime: new Date(1980, 0, 1) });
}

/// The page and its policy. `notices` are those of all that is in the .wasm,
/// `source` is the address of the source, or '' if it isn't public.
export function makePage(wasm, notices, source = '') {
  if (source && !/^https:\/\/[^\s"'<>&{}]+$/.test(source)) throw new Error('--source must be a plain https address');
  for (const folder of ['/Users/', '/home/']) {
    if (Buffer.from(wasm).includes(folder)) {
      throw new Error(`the .wasm holds "${folder}", so it tells where it was built; build it with --remap-path-prefix`);
    }
  }
  if (!notices.trim()) throw new Error('there are no notices of others in THIRD-PARTY-LICENSES.txt');
  const read = (name) => readFileSync(join(web, name), 'utf8');
  const script = `\n${inside('script', bundle(join(web, 'src/page.js')))}`;
  const csp = policy(createHash('sha256').update(script).digest('base64'));
  const fill = {
    policy: csp,
    repository: source,
    style: inside('style', read('src/style.css')),
    // The page is a copy of the program, so the licences go with it.
    licence: escapeText(read('../LICENSE').trim()),
    notices: escapeText(withOwn(notices.trim(), read('vendor/LICENSES.txt').trim())),
    worker: inside('script', bundle(join(web, 'src/worker.js'))),
    engine: Buffer.from(deflateSync(wasm, { level: 9 })).toString('base64'),
    example: Buffer.from(packExample()).toString('base64'),
    script,
  };
  const text = read('src/index.html').replace(/\{\{#source\}\}([\s\S]*?)\{\{\/source\}\}/g, source ? '$1' : '');
  const page = text.replace(/\{\{(\w+)\}\}/g, (_, name) => {
    if (!(name in fill)) throw new Error(`index.html asks for ${name}`);
    return fill[name];
  });
  return { page, csp };
}

/// The list for the whole program may have those of web/vendor in it already.
const withOwn = (notices, own) => (notices.includes(own) ? notices : `${notices}\n\n\n${own}`);

const escapeText = (text) => text.replaceAll('&', '&amp;').replaceAll('<', '&lt;');

/// Cloudflare Pages and Netlify read this file. `no-transform` keeps a host
/// from adding its own scripts, which would change the SHA-256.
export function headers(csp) {
  return [
    '/*',
    `  Content-Security-Policy: ${csp}; frame-ancestors 'none'`,
    '  Referrer-Policy: no-referrer',
    '  X-Content-Type-Options: nosniff',
    '  Cross-Origin-Opener-Policy: same-origin',
    '  Cache-Control: no-cache, no-transform',
    '',
  ].join('\n');
}

export function nginx(csp) {
  return [
    '# Goes inside the server block. The policy is the one that is in the page,',
    '# and has to be copied anew when the page changes.',
    'location ~ ^/(index\\.html)?$ {',
    '    root /var/www/alola;',
    '    try_files /index.html =404;',
    `    add_header Content-Security-Policy "${csp}; frame-ancestors 'none'" always;`,
    '    add_header Referrer-Policy "no-referrer" always;',
    '    add_header X-Content-Type-Options "nosniff" always;',
    '    add_header Cross-Origin-Opener-Policy "same-origin" always;',
    '    add_header Cache-Control "no-cache, no-transform" always;',
    '}',
    '',
  ].join('\n');
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const { values } = parseArgs({ options: { source: { type: 'string', default: '' }, wasm: { type: 'string', default: WASM }, notices: { type: 'string', default: NOTICES } } });
  const { page, csp } = makePage(readFileSync(values.wasm), readFileSync(values.notices, 'utf8'), values.source);
  const dist = join(web, 'dist');
  mkdirSync(dist, { recursive: true });
  writeFileSync(join(dist, 'index.html'), page);
  writeFileSync(join(dist, '_headers'), headers(csp));
  writeFileSync(join(dist, 'nginx.conf'), nginx(csp));
  console.log(`web/dist/index.html  ${Buffer.byteLength(page).toLocaleString('en-GB')} bytes`);
  console.log(values.source ? `source  ${values.source}` : 'without a link to the source (see --source)');
  console.log(`SHA-256  ${createHash('sha256').update(page).digest('hex')}`);
}
