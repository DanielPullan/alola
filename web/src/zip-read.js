// Reads zips that nobody has checked. Every number in one may be a lie, so
// each is checked before it is used, and the sizes before memory is taken.

import { inflateSync } from '../vendor/fflate/browser.js';
import { Failure } from './failure.js';
import { MOST_BYTES, MOST_FILES, sizeInWords } from './limits.js';
import { cleanName, isClutter } from './names.js';

const END = 0x06054b50;
const ENTRY = 0x02014b50;
const LOCAL = 0x04034b50;
/// Deflate can't do better than this, so a larger claim is a lie.
const BEST_RATIO = 1032;

const damaged = (details) =>
  new Failure(
    'This zip is damaged, or it isn’t a zip.',
    'Make it again, or drop the folder instead.',
    details,
  );

/// What is in the zip: `files` as path → entry, `folders`, `links`, which are
/// left out, and `guessed`, the names whose letters may be wrong. Nothing is unpacked yet: `readEntry` does that.
export function listZip(bytes) {
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const end = findEnd(view);
  const count = view.getUint16(end + 10, true);
  let at = view.getUint32(end + 16, true);
  if (count === 0xffff || at === 0xffffffff) {
    throw new Failure('This is a kind of zip that the page can’t read.', 'Drop the folder instead.', 'Zip64');
  }
  const files = new Map();
  const folders = new Set();
  const links = [];
  const guessed = [];
  for (let i = 0; i < count; i++) {
    if (at + 46 > end || view.getUint32(at, true) !== ENTRY) throw damaged('The list of files breaks off.');
    const entry = {
      flags: view.getUint16(at + 8, true),
      method: view.getUint16(at + 10, true),
      crc: view.getUint32(at + 16, true),
      packed: view.getUint32(at + 20, true),
      size: view.getUint32(at + 24, true),
      local: view.getUint32(at + 42, true),
    };
    const nameEnd = at + 46 + view.getUint16(at + 28, true);
    const next = nameEnd + view.getUint16(at + 30, true) + view.getUint16(at + 32, true);
    if (next > end) throw damaged('The list of files breaks off.');
    const { name, isGuess } = decodeName(bytes.subarray(at + 46, nameEnd));
    const madeOnUnix = view.getUint8(at + 5) === 3;
    const isLink = madeOnUnix && view.getUint32(at + 38, true) >>> 28 === 0xa;
    at = next;

    if (name === './' || name === '/') continue;
    const path = cleanName(name);
    if (isClutter(path)) continue;
    if (isGuess) guessed.push(path);
    if (isLink) {
      links.push(path);
    } else if (/[\\/]$/.test(name)) {
      folders.add(path);
    } else {
      if (files.has(path)) {
        throw new Failure(
          'This zip has two files with the same name.',
          'The page can’t tell which is right. Unpack the zip and drop the folder instead.',
          path,
        );
      }
      files.set(path, entry);
    }
  }
  return { files, folders, links, guessed };
}

/// Refuses more than a tab can take. `sizes` are of the files to be read.
export function checkSizes(sizes) {
  const total = sizes.reduce((sum, size) => sum + size, 0);
  if (sizes.length > MOST_FILES || total > MOST_BYTES) {
    throw new Failure(
      'This site is too big for a browser tab.',
      `The page takes ${MOST_FILES.toLocaleString('en-GB')} files and ${sizeInWords(MOST_BYTES)} at most. Leave out large files such as videos, or run Alola on your computer.`,
      `${sizes.length.toLocaleString('en-GB')} files, ${sizeInWords(total)}`,
    );
  }
}

/// One file, unpacked and checked.
export function readEntry(bytes, path, entry) {
  if (entry.flags & 1) {
    throw new Failure('This zip has a password.', 'Make one without a password, or drop the folder instead.');
  }
  if (entry.method !== 0 && entry.method !== 8) {
    throw new Failure(
      'This zip is packed in a way that the page can’t read.',
      'Make it again with the usual settings, or drop the folder instead.',
      `${path}: method ${entry.method}`,
    );
  }
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  if (entry.local + 30 > bytes.length || view.getUint32(entry.local, true) !== LOCAL) throw damaged(path);
  const start = entry.local + 30 + view.getUint16(entry.local + 26, true) + view.getUint16(entry.local + 28, true);
  const packed = bytes.subarray(start, start + entry.packed);
  const possible = entry.method === 0 ? entry.size === entry.packed : entry.size <= entry.packed * BEST_RATIO;
  if (packed.length !== entry.packed || !possible) throw damaged(path);
  let data;
  try {
    data = entry.method === 0 ? packed.slice() : inflateSync(packed, { out: new Uint8Array(entry.size) });
  } catch {
    throw damaged(path);
  }
  if (data.length !== entry.size || crc32(data) !== entry.crc) throw damaged(path);
  return data;
}

function findEnd(view) {
  // The end record has 22 bytes, and a comment of up to 65,535 after it.
  for (let at = view.byteLength - 22; at >= 0 && at >= view.byteLength - 22 - 0xffff; at--) {
    if (view.getUint32(at, true) === END) return at;
  }
  throw damaged('It has no list of files.');
}

/// The upper half of code page 437, the alphabet of zips without UTF-8.
const CP437 =
  'ÇüéâäàåçêëèïîìÄÅÉæÆôöòûùÿÖÜ¢£¥₧ƒáíóúñÑªº¿⌐¬½¼¡«»░▒▓│┤╡╢╖╕╣║╗╝╜╛┐└┴┬├─┼╞╟╚╔╩╦╠═╬╧╨╤╥╙╘╒╓╫╪┘┌█▄▌▐▀αßΓπΣσµτΦΘΩδ∞φε∩≡±≥≤⌠⌡÷≈°∙·√ⁿ²■\u00a0';

/// Most zips have their names in UTF-8, though Macs don't say so in them. For
/// the rest the zip doesn't say which alphabet it is, so it is the usual one.
function decodeName(bytes) {
  try {
    return { name: new TextDecoder('utf-8', { fatal: true }).decode(bytes), isGuess: false };
  } catch {
    const name = Array.from(bytes, (byte) => (byte < 128 ? String.fromCharCode(byte) : CP437[byte - 128])).join('');
    return { name, isGuess: true };
  }
}

let table;

function crc32(data) {
  table ??= Uint32Array.from({ length: 256 }, (_, n) => {
    for (let bit = 0; bit < 8; bit++) n = n & 1 ? 0xedb88320 ^ (n >>> 1) : n >>> 1;
    return n;
  });
  let crc = 0xffffffff;
  for (let i = 0; i < data.length; i++) crc = table[(crc ^ data[i]) & 0xff] ^ (crc >>> 8);
  return (crc ^ 0xffffffff) >>> 0;
}
