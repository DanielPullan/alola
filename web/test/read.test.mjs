import assert from 'node:assert/strict';
import { test } from 'node:test';
import { MOST_BYTES } from '../src/limits.js';
import { buffersIn, bytesOf, sizeOf, withBytes } from '../src/read.js';
import { text } from './helpers.mjs';

const site = () => ({ files: [['a.md', new Blob(['tide'])], ['b.md', new Blob([''])]], folders: ['content'], rulesAbove: ['par/.htaccess'] });

test('a job from the disk has bytes in place of files, and is the same otherwise', async () => {
  const job = await withBytes({ site: site() });
  assert.deepEqual(job.site, { ...site(), files: [['a.md', text('tide')], ['b.md', text('')]] });
  assert.equal(buffersIn(job).length, 2);
  const zip = await withBytes({ zip: new File(['PK'], 'site.zip') });
  assert.deepEqual(zip, { zip: text('PK') });
  assert.deepEqual(await bytesOf(undefined, zip.zip), text('PK'));
  assert.equal(sizeOf(zip.zip), 2);
});

test('files themselves are not handed over', () => {
  assert.deepEqual(buffersIn({ site: site() }), []);
  assert.deepEqual(buffersIn({ zip: new Blob(['PK']) }), []);
});

test('too much is refused before a file is read', async () => {
  const file = { size: MOST_BYTES + 1, arrayBuffer: () => assert.fail() };
  await assert.rejects(withBytes({ zip: file }), /too big/);
  await assert.rejects(withBytes({ site: { files: [['a', file]] } }), /too big/);
});

test('a file that can’t be read is named', async () => {
  const file = { size: 1, arrayBuffer: async () => Promise.reject(new Error('gone')) };
  await assert.rejects(withBytes({ site: { files: [['content/a.md', file]] } }), ({ details }) => details === 'content/a.md: gone');
});
