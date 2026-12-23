// Finds the Pico site among the files, and says which of them to read.

import { Failure } from './failure.js';
import { isClutter } from './names.js';

/// Folders at the top of a site that hold programs, not the site.
export const LEFT_OUT = ['.git', 'node_modules', 'vendor', 'lib'];

/// Composer's list of the site's plugins. Alola reads the names in it, as it does
/// the work of some, so this one file is taken all the same.
export const PLUGIN_LIST = 'vendor/pico-plugin.php';

const DEEPEST = 2;

/// The folder that has `content/` or `config/`: `''`, `a/` or `a/b/`.
export function findSite(paths) {
  const found = new Map();
  for (const path of paths) {
    if (isClutter(path)) continue;
    const parts = path.split('/');
    for (let depth = 0; depth <= DEEPEST && depth < parts.length - 1; depth++) {
      if (depth > 0 && (LEFT_OUT.includes(parts[depth - 1]) || parts[depth - 1].startsWith('.'))) break;
      const name = parts[depth];
      if (name !== 'content' && name !== 'config') continue;
      const root = parts.slice(0, depth).map((part) => `${part}/`).join('');
      if (!found.has(root)) found.set(root, new Set());
      found.get(root).add(name);
    }
  }
  if (found.size === 0) {
    const deeper = paths.map((path) => /^(.+?)\/(?:content|config)\//.exec(path)?.[1]).find((folder) => folder && !isProgram(folder));
    if (deeper) {
      throw new Failure('The site is too far down in there.', 'It seems to be in the folder below. Drop that one.', deeper);
    }
    throw new Failure(
      'There is no Pico site in there.',
      'Drop the folder that has “content” and “config” in it. It may be in a folder, or in a folder in one.',
    );
  }
  const depthOf = (root) => root.split('/').length;
  const highest = Math.min(...[...found.keys()].map(depthOf));
  let roots = [...found.keys()].filter((root) => depthOf(root) === highest);
  const whole = roots.filter((root) => found.get(root).size === 2);
  if (whole.length > 0) roots = whole;
  if (roots.length > 1) {
    throw new Failure(
      'There is more than one site in there.',
      'Drop one of them at a time.',
      roots.sort().map((root) => root.slice(0, -1)).join('\n'),
    );
  }
  return roots[0];
}

const isProgram = (folder) => isClutter(folder) || folder.split('/').some((part) => LEFT_OUT.includes(part) || part.startsWith('.'));

/// The .htaccess files in the folders above the site at `root`. A web server
/// follows them for the site too, but Alola only gets the site.
export function rulesAbove(paths, root) {
  const parts = root.split('/').slice(0, -1);
  const above = parts.map((_, depth) => [...parts.slice(0, depth), '.htaccess'].join('/'));
  const all = new Set(paths);
  return above.filter((path) => all.has(path));
}

/// Whether `path` is a settings file of the site at `root`.
export function isSettings(path, root) {
  return path.startsWith(`${root}config/`) && /^[^/.][^/]*\.yml$/.test(path.slice(root.length + 'config/'.length));
}

/// The names in LEFT_OUT that the site's settings use as a folder.
export function foldersInUse(settings) {
  const used = new Set();
  for (const text of settings) {
    for (const line of text.split(/\r?\n/)) {
      const setting = /^\s*["']?\w+_(?:dir|url)["']?\s*:\s*(.*)$/.exec(line);
      if (!setting) continue;
      for (const part of setting[1].replace(/\s#.*$/, '').split(/[\s"'/\\]+/)) {
        if (LEFT_OUT.includes(part) && part !== '.git') used.add(part);
      }
    }
  }
  return used;
}

/// Whether the engine gets this file or folder of the site at `root`.
export function isWanted(path, root, inUse) {
  if (!path.startsWith(root) || isClutter(path)) return false;
  const parts = path.slice(root.length).split('/');
  if (parts.includes('.git')) return false;
  return !LEFT_OUT.includes(parts[0]) || inUse.has(parts[0]) || path === root + PLUGIN_LIST;
}
