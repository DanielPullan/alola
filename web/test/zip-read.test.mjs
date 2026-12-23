import assert from 'node:assert/strict';
import { test } from 'node:test';
import { zipSync } from '../vendor/fflate/browser.js';
import { checkSizes, MOST_BYTES } from '../src/limits.js';
import { listZip, readEntry } from '../src/zip-read.js';
import { text } from './helpers.mjs';

const zip = (files, options) => zipSync(files, options);
const readAll = (bytes) => new Map([...listZip(bytes).files].map(([path, entry]) => [path, readEntry(bytes, path, entry)]));

/// Where the list entry of the file with this place in the zip begins.
function listEntry(bytes, index = 0) {
  const view = new DataView(bytes.buffer);
  for (let at = 0, seen = 0; at < bytes.length - 4; at++) {
    if (view.getUint32(at, true) === 0x02014b50 && seen++ === index) return [view, at];
  }
  throw new Error('no such entry');
}

/// The same zip with other names of the same length.
function rename(bytes, from, to) {
  assert.equal(from.length, to.length);
  const [old, wanted] = [text(from), text(to)];
  for (let at = 0; at <= bytes.length - old.length; at++) {
    if (old.every((byte, i) => bytes[at + i] === byte)) bytes.set(wanted, at);
  }
  return bytes;
}

test('files come out as they went in, packed or not', () => {
  const files = { 'content/index.md': text('# Hi\n'.repeat(500)), 'content/café.md': text('é'), 'empty.txt': text('') };
  for (const level of [0, 6]) {
    const read = readAll(zip(files, { level }));
    assert.deepEqual(Object.fromEntries(read), files);
  }
});

test('a comment at the end does no harm', () => {
  assert.equal(readAll(zip({ 'a.txt': text('a') }, { comment: 'made by hand' })).size, 1);
  const bytes = zip({ 'a.txt': text('a') });
  const longer = new Uint8Array(bytes.length + 300);
  longer.set(bytes);
  assert.equal(readAll(longer).size, 1);
});

test('names that lead outside are refused', () => {
  const names = [['aa/b.txt', '../b.txt'], ['ab/b.txt', '/b/b.txt'], ['ab/b.txt', 'C:/b.txt'], ['aaa/b.txt', '..\\b\\.txt'], ['aa/aa/b.txt', 'aa/../b.txt']];
  for (const [from, to] of names) {
    const bytes = rename(zip({ [from]: text('x') }), from, to);
    assert.throws(() => listZip(bytes), /outside its folder/, to);
  }
});

test('a backslash is read as a slash', () => {
  const bytes = rename(zip({ 'content/index.md': text('x') }), 'content/index.md', 'content\\index.md');
  assert.deepEqual([...listZip(bytes).files.keys()], ['content/index.md']);
});

test('the same name twice is refused, also when written in two ways', () => {
  const twice = rename(zip({ 'a.txt': text('1'), 'b.txt': text('2') }), 'b.txt', 'a.txt');
  assert.throws(() => listZip(twice), /two files with the same name/);
  const slashes = rename(zip({ 'a/b.txt': text('1'), 'a-b.txt': text('2') }), 'a-b.txt', 'a\\b.txt');
  assert.throws(() => listZip(slashes), /two files with the same name/);
  assert.throws(() => listZip(zip({ 'caf\u00e9': text('1'), 'cafe\u0301': text('2') })), /two files with the same name/);
});

test('what a Mac adds is left out, and folders are kept', () => {
  const list = listZip(zip({ '__MACOSX/._a.md': text('x'), '.DS_Store': text('x'), 'plugins/PicoSearch/': text(''), 'a.md': text('x') }));
  assert.deepEqual([...list.files.keys()], ['a.md']);
  assert.deepEqual([...list.folders], ['plugins/PicoSearch']);
});

test('links are left out and named', () => {
  const list = listZip(zip({ 'content/link.md': [text('/etc/passwd'), { os: 3, attrs: 0o120777 << 16 }] }));
  assert.deepEqual([...list.files.keys()], []);
  assert.deepEqual(list.links, ['content/link.md']);
});

test('a zip that lies about a size is refused', () => {
  for (const [claimed, why] of [[10, 'less'], [600, 'more'], [0xfffffff0, 'far more']]) {
    const bytes = zip({ 'a.txt': text('a'.repeat(500)) });
    const [view, at] = listEntry(bytes);
    view.setUint32(at + 24, claimed, true);
    assert.throws(() => readAll(bytes), /damaged/, why);
  }
});

test('too much is refused before it is unpacked', () => {
  assert.throws(() => checkSizes([MOST_BYTES, 1]), (error) => /too big/.test(error.what) && /500 MB at most/.test(error.next));
  assert.throws(() => checkSizes(new Array(20001).fill(0)), /too big/);
  checkSizes([MOST_BYTES]);
});

test('damage is noticed', () => {
  const good = zip({ 'a.txt': text('some words that are stored as they are') }, { level: 0 });
  good[40] ^= 1;
  assert.throws(() => readAll(good), /damaged/);
  assert.throws(() => listZip(text('This is not a zip at all, only a line of text.')), /damaged/);
  assert.throws(() => listZip(new Uint8Array(0)), /damaged/);
  const short = zip({ 'a.txt': text('a'), 'b.txt': text('b') });
  assert.throws(() => listZip(short.slice(0, -30)), /damaged/);
  const [view, at] = listEntry(good);
  view.setUint32(at + 42, 0xfffffff0, true);
  assert.throws(() => readAll(good), /damaged/);
});

test('a password and an unknown packing are named', () => {
  const locked = zip({ 'a.txt': text('a') });
  let [view, at] = listEntry(locked);
  view.setUint16(at + 8, 1, true);
  assert.throws(() => readAll(locked), /password/);
  const odd = zip({ 'a.txt': text('a') });
  [view, at] = listEntry(odd);
  view.setUint16(at + 10, 14, true);
  assert.throws(() => readAll(odd), /can’t read/);
});

test('names that are not UTF-8 are read in the usual old alphabet, and noted', () => {
  const bytes = zip({ 'content/cafX.md': text('x'), 'content/plain.md': text('x') });
  for (let at = 0; at < bytes.length - 4; at++) if (bytes[at] === 0x66 && bytes[at + 1] === 0x58 && bytes[at + 2] === 0x2e) bytes[at + 1] = 0x82;
  const { files, guessed } = listZip(bytes);
  assert.deepEqual([...files.keys()], ['content/café.md', 'content/plain.md']);
  assert.deepEqual(guessed, ['content/café.md']);
  assert.deepEqual(listZip(zip({ 'content/café.md': text('x') })).guessed, []);
});
