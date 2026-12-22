// Makes web/dist/sea.html, a background for a screen: one file, like the page.
//
//     node web/extras/build-sea.mjs

import { createHash } from 'node:crypto';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { bundle, inside } from '../build.mjs';

const path = (name) => fileURLToPath(new URL(name, import.meta.url));
const read = (name) => readFileSync(path(name), 'utf8');

export function makeSea() {
  const script = `\n${inside('script', bundle(path('sea.js')))}`;
  const hash = createHash('sha256').update(script).digest('base64');
  const fill = {
    policy: `default-src 'none'; script-src 'sha256-${hash}'; style-src 'unsafe-inline'; form-action 'none'; base-uri 'none'`,
    licence: read('../../LICENSE').trim(),
    style: inside('style', `${read('../src/style.css')}\n${read('sea.css')}`),
    script,
  };
  return read('sea.html').replace(/\{\{(\w+)\}\}/g, (_, name) => fill[name]);
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const page = makeSea();
  mkdirSync(path('../dist'), { recursive: true });
  writeFileSync(path('../dist/sea.html'), page);
  console.log(`web/dist/sea.html  ${Buffer.byteLength(page).toLocaleString('en-GB')} bytes`);
  console.log(`SHA-256  ${createHash('sha256').update(page).digest('hex')}`);
}
