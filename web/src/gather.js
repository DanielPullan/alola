// Collects the files of a folder that was dropped or chosen. It opens only
// what the site needs, so a large `node_modules` costs nothing.

import { findSite, foldersInUse, isSettings, isWanted, LEFT_OUT, PLUGIN_LIST, rulesAbove } from './find-site.js';
import { Failure } from './failure.js';
import { MOST_FILES } from './limits.js';
import { cleanName, isClutter } from './names.js';

/// From a folder chosen with the button: a list of all its files.
export async function gatherList(list) {
  return pick([...list].map((file) => [cleanName(file.webkitRelativePath || file.name), file]), []);
}

/// From a drop: `entries` are the files and folders let go over the page.
export async function gatherDropped(entries) {
  const found = { files: [], folders: [], unopened: [] };
  for (const entry of entries) await walk(entry, entry.name, found, 0);

  const root = findSite([...found.files.map(([path]) => path), ...found.folders.map((path) => `${path}/`)]);
  const inUse = foldersInUse(await readSettings(found.files, root));
  for (const [path, entry] of found.unopened) {
    if (isWanted(path, root, inUse)) await walk(entry, path, found, Infinity);
    else if (PLUGIN_LIST.startsWith(`${path.slice(root.length)}/`) && path.startsWith(root)) {
      const list = (await childrenOf(entry, path)).find(({ name }) => `${path}/${name}` === root + PLUGIN_LIST);
      if (list) await walk(list, root + PLUGIN_LIST, found, Infinity);
    }
  }
  return pick(found.files, found.folders);
}

/// The files and folders among what was dropped. It asks for all of them before
/// it waits, as the list is empty after the event. If the page was opened from
/// the disk, Chrome can't look into its own entries, so handles take their place.
/// Text has neither. A file without a handle keeps its entry: reading it may
/// fail, and that is said, while a file left out here would be lost unseen.
export async function entriesOf(items, isFromDisk) {
  const given = [...items].map((item) => [item.webkitGetAsEntry?.(), isFromDisk ? item.getAsFileSystemHandle?.() : null]);
  const entries = given.map(async ([entry, asked]) => {
    const handle = await Promise.resolve(asked).catch(() => null);
    return handle ? entryOf(handle) : entry;
  });
  return (await Promise.all(entries)).filter(Boolean);
}

/// A handle, the newer way to read what was dropped, in the shape of an entry.
function entryOf(handle) {
  if (handle.kind === 'file') return { isFile: true, name: handle.name, file: (done, stop) => handle.getFile().then(done, stop) };
  const children = async () => {
    const all = [];
    for await (const child of handle.values()) all.push(entryOf(child));
    return all;
  };
  const createReader = () => {
    let isRead = false;
    return {
      readEntries(done, stop) {
        if (isRead) return done([]);
        isRead = true;
        return children().then(done, stop);
      },
    };
  };
  return { isFile: false, name: handle.name, createReader };
}

async function pick(files, folders) {
  const root = findSite([...files.map(([path]) => path), ...folders.map((path) => `${path}/`)]);
  const inUse = foldersInUse(await readSettings(files, root));
  const short = (path) => path.slice(root.length);
  return {
    files: files.filter(([path]) => isWanted(path, root, inUse)).map(([path, file]) => [short(path), file]),
    folders: folders.filter((path) => path.length > root.length && isWanted(path, root, inUse)).map(short),
    rulesAbove: rulesAbove(files.map(([path]) => path), root),
  };
}

function readSettings(files, root) {
  return Promise.all(files.filter(([path]) => isSettings(path, root)).map(([, file]) => file.text()));
}

/// Down to where a site can begin, folders with one of the LEFT_OUT names are
/// put aside until it is known whether the site uses them.
async function walk(entry, name, found, depth) {
  const path = cleanName(name);
  if (isClutter(path)) return;
  if (entry.isFile) {
    if (found.files.length >= MOST_FILES) {
      throw new Failure(
        'There are too many files in there.',
        `The page takes ${MOST_FILES.toLocaleString('en-GB')} at most. Drop only the folder of the site.`,
      );
    }
    found.files.push([path, await fileOf(entry, path)]);
    return;
  }
  if (entry.name === '.git') return;
  if (depth > 0 && depth <= 3 && LEFT_OUT.includes(entry.name)) {
    found.unopened.push([path, entry]);
    return;
  }
  found.folders.push(path);
  for (const child of await childrenOf(entry, path)) await walk(child, `${path}/${child.name}`, found, depth + 1);
}

function fileOf(entry, path) {
  return new Promise((resolve, reject) => entry.file(resolve, () => reject(unreadable(path))));
}

async function childrenOf(folder, path) {
  const reader = folder.createReader();
  const all = [];
  // Each call gives a part of the list, and an empty one at the end.
  for (;;) {
    const some = await new Promise((resolve, reject) => reader.readEntries(resolve, () => reject(unreadable(path))));
    if (some.length === 0) return all;
    all.push(...some);
  }
}

const unreadable = (path) =>
  new Failure(
    'One of the files or folders can’t be read.',
    'Look whether it is still there and whether you may open it, then drop the site again.',
    path,
  );
