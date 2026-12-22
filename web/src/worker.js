// The work, away from the page so that the page stays quick. It gets files
// and sends back files. It is bound by the page's policy: no connections.

import { strFromU8, zipSync } from '../vendor/fflate/browser.js';
import { build } from './engine.js';
import { Failure } from './failure.js';
import { findSite, foldersInUse, isSettings, isWanted, rulesAbove } from './find-site.js';
import { sizeInWords } from './limits.js';
import { checkSizes, listZip, readEntry } from './zip-read.js';

/// Files that are packed already, so packing them again only takes time.
const PACKED = /\.(jpe?g|png|gif|webp|avif|woff2?|mp[34]|m4[av]|webm|ogg|zip|gz|pdf)$/i;
/// The same each time, so that the same site gives the same zip.
const NO_DATE = new Date(1980, 0, 1);
/// As zips are made on Unix: ordinary files that everyone may read. Without it
/// `unzip` on a Mac takes names with accents for an old alphabet, and fails.
const MADE_ON_UNIX = { os: 3, attrs: 0o100644 << 16 };

self.onmessage = async ({ data: job }) => {
  try {
    await work(job);
  } catch (error) {
    const failure =
      error instanceof Failure
        ? error
        : new Failure(
            'Something went wrong that the page didn’t expect.',
            error instanceof RangeError
              ? 'The browser may have run out of memory. Close other tabs, or leave out large files, and try again.'
              : 'Try again. If it stays, please report it with the details below.',
            String(error),
          );
    self.postMessage({ kind: 'failure', what: failure.what, next: failure.next, details: failure.details });
  }
};

async function work({ engine, address, zip, site }) {
  const step = (text) => self.postMessage({ kind: 'step', text });
  step(zip ? 'Opening the zip' : 'Reading your files');
  const { files, folders, links, guessed, rulesAbove } = zip ? await fromZip(zip) : await fromFolder(site);
  step(`Making pages from ${files.size.toLocaleString('en-GB')} ${files.size === 1 ? 'file' : 'files'}`);
  // Pico comes with this file. It is hidden, so it is easily left behind.
  const hasRules = files.has('.htaccess');
  const module = await WebAssembly.compile(await unpackEngine(engine));
  const made = await build(module, { files, folders, address });
  files.clear();
  step('Packing the zip');
  const packed = zipSync(
    Object.fromEntries([...made.files].map(([path, data]) => [path, [data, { level: PACKED.test(path) ? 0 : 6 }]])),
    { mtime: NO_DATE, ...MADE_ON_UNIX },
  );
  const total = [...made.files.values()].reduce((sum, data) => sum + data.length, 0);
  self.postMessage({
    kind: 'done',
    report: made.report,
    files: made.files,
    zip: new Blob([packed], { type: 'application/zip' }),
    size: sizeInWords(total),
    links,
    guessed,
    hasRules,
    rulesAbove,
  });
}

async function unpackEngine(base64) {
  const bytes = Uint8Array.from(atob(base64), (character) => character.charCodeAt(0));
  return new Response(new Blob([bytes]).stream().pipeThrough(new DecompressionStream('deflate-raw'))).arrayBuffer();
}

async function fromZip(file) {
  checkSizes([file.size]);
  const bytes = new Uint8Array(await file.arrayBuffer());
  const zip = listZip(bytes);
  const root = findSite([...zip.files.keys(), ...[...zip.folders].map((path) => `${path}/`)]);
  const settings = [...zip.files].filter(([path]) => isSettings(path, root));
  checkSizes(settings.map(([, entry]) => entry.size));
  const inUse = foldersInUse(settings.map(([path, entry]) => strFromU8(readEntry(bytes, path, entry))));
  const wanted = [...zip.files].filter(([path]) => isWanted(path, root, inUse));
  checkSizes(wanted.map(([, entry]) => entry.size));
  const inSite = (path) => path.length > root.length && isWanted(path, root, inUse);
  return {
    files: new Map(wanted.map(([path, entry]) => [path.slice(root.length), readEntry(bytes, path, entry)])),
    folders: [...zip.folders].filter(inSite).map((path) => path.slice(root.length)),
    links: zip.links.filter(inSite).map((path) => path.slice(root.length)),
    guessed: zip.guessed.filter(inSite).map((path) => path.slice(root.length)),
    // One that is a link counts too, as a web server follows it.
    rulesAbove: rulesAbove([...zip.files.keys(), ...zip.links], root),
  };
}

async function fromFolder({ files, folders, rulesAbove }) {
  checkSizes(files.map(([, file]) => file.size));
  const read = new Map();
  for (const [path, file] of files) {
    try {
      read.set(path, new Uint8Array(await file.arrayBuffer()));
    } catch (error) {
      throw new Failure(
        'One of the files can’t be read.',
        'Look whether it is still there and whether you may open it, then drop the site again.',
        `${path}: ${error.message}`,
      );
    }
  }
  return { files: read, folders, links: [], guessed: [], rulesAbove };
}
