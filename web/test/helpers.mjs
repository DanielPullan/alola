import { readdirSync, readFileSync } from 'node:fs';
import { join, relative, resolve, sep } from 'node:path';
import { pathToFileURL } from 'node:url';

/// The files under a folder as path → bytes.
export function filesUnder(folder) {
  return new Map(
    readdirSync(folder, { recursive: true, withFileTypes: true })
      .filter((entry) => entry.isFile())
      .map((entry) => join(entry.parentPath, entry.name))
      .map((path) => [relative(folder, path).split(sep).join('/').normalize('NFC'), new Uint8Array(readFileSync(path))]),
  );
}

export const wait = (ms) => new Promise((done) => setTimeout(done, ms));

export const text = (string) => new TextEncoder().encode(string);

/// `playwright-core` from the folder it was installed in. It is no part of this
/// repository, and only the tests in WebKit need it.
export async function loadPlaywright(folder) {
  if (!folder) throw new Error('WebKit needs the folder of playwright-core: see web/README.md');
  return import(pathToFileURL(join(resolve(folder), 'index.mjs')).href);
}
