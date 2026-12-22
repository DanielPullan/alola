import assert from 'node:assert/strict';
import { test } from 'node:test';
import { hasPictures, makeDataAddress, readDataAddress, typeOfBytes } from '../src/media.js';
import { text } from './helpers.mjs';

const bytes = (string) => Uint8Array.from(string, (character) => character.charCodeAt(0));
const says = (address) => new TextDecoder().decode(readDataAddress(address).bytes);

test('pictures and fonts are known by their bytes', () => {
  assert.equal(typeOfBytes(bytes('\x89PNG\r\n\x1a\n')), 'image/png');
  assert.equal(typeOfBytes(bytes('RIFF1234WEBPVP8 ')), 'image/webp');
  assert.equal(typeOfBytes(bytes('\0\0\0\x20ftypavif')), 'image/avif');
  assert.equal(typeOfBytes(bytes('wOF2')), 'font/woff2');
  for (const other of ['', '#EXTM3U\n', '<svg xmlns="x"/>', 'RIFF1234WAVE', '\0\0\0\x20ftypisom', 'ID3']) assert.equal(typeOfBytes(bytes(other)), '', other);
});

test('what is in a data address is read, without its part', () => {
  assert.equal(says('data:,a%20b%zz#c'), 'a b%zz');
  assert.equal(says(' DATA:image/svg+xml;charset=utf-8;base64,PHN2Zy8%2B#f'), '<svg/>');
  assert.ok(readDataAddress('data:image/svg+xml;utf8,<svg/>').isSvg);
  assert.ok(!readDataAddress('data:image/svg,x').isSvg);
  assert.equal(readDataAddress('data:nothing'), null);
  assert.equal(readDataAddress('data:;base64,%%%'), null);
  assert.equal(says(makeDataAddress(text('a ü'), 'image/png')), 'a ü');
});

test('fonts with SVG documents in them are found', () => {
  const sfnt = (...tables) => bytes(`\0\x01\0\0\0${String.fromCharCode(tables.length)}\0\0\0\0\0\0${tables.map((name) => name + '\0'.repeat(12)).join('')}`);
  assert.ok(!hasPictures(sfnt('glyf', 'head')));
  assert.ok(hasPictures(sfnt('glyf', 'SVG ')));
  const woff2 = (count, tables) => bytes(`wOF2\0\x01\0\0\0\0\0\0\0${String.fromCharCode(count)}${'\0'.repeat(34)}${tables}`);
  // glyf and loca have two lengths, one of them long; the second table is SVG.
  assert.ok(!hasPictures(woff2(3, '\x0a\x81\x05\x07\x0b\x05\x00\x01\x09')));
  assert.ok(hasPictures(woff2(3, '\x0a\x81\x05\x07\x24\x05\x01\x09')));
  assert.ok(hasPictures(woff2(2, '\x01\x05\x3fSVG \x05')));
  // One that can't be read isn't trusted.
  assert.ok(hasPictures(woff2(9, '\x01\x05')));
});
