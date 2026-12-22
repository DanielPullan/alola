// The background in web/extras: one file that loads nothing and holds no words.

import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { test } from 'node:test';
import { makeSea } from '../extras/build-sea.mjs';

const page = makeSea();

test('the same source gives the same file', () => {
  assert.equal(makeSea(), page);
  assert.doesNotMatch(page, /\{\{\w+\}\}/);
});

test('its policy lets only its own script run and nothing load', () => {
  const [, script] = /<script>([\s\S]*?)<\/script>/.exec(page);
  const hash = createHash('sha256').update(script).digest('base64');
  assert.ok(page.includes(`default-src 'none'; script-src 'sha256-${hash}'; style-src 'unsafe-inline'`));
  assert.doesNotMatch(page, /\b(?:src|href)=|@import|\burl\(|\bfetch\(|XMLHttpRequest|WebSocket|sendBeacon/);
});

test('there is nothing to read or press on it', () => {
  const body = /<body>([\s\S]*)<\/body>/.exec(page)[1].replace(/<script>[\s\S]*<\/script>/, '');
  assert.equal(body.replace(/<[^>]*>/g, '').trim(), '');
  assert.doesNotMatch(body, /<(?:button|a|input)\b/);
});
