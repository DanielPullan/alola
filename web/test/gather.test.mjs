import assert from 'node:assert/strict';
import { test } from 'node:test';
import { entriesOf } from '../src/gather.js';

const entry = { name: 'site', isDirectory: true };
const item = (handle, own = entry) => ({ webkitGetAsEntry: () => own, getAsFileSystemHandle: handle });
const handle = { kind: 'directory', name: 'site' };

test('what is dropped from the disk may have parts without a handle', async () => {
  const found = await entriesOf([item(async () => null, null), item(async () => handle), item(() => null, null)], true);
  assert.deepEqual(found.map(({ name, isFile }) => [name, isFile]), [['site', false]]);
});

test('a file without a handle keeps its entry, so that it is not lost without a word', async () => {
  const refuse = async () => {
    throw new Error('no');
  };
  assert.deepEqual(await entriesOf([item(async () => null), item(refuse), item(undefined)], true), [entry, entry, entry]);
});

test('from a server, only the entries are asked for', async () => {
  assert.deepEqual(await entriesOf([item(() => assert.fail()), item(() => assert.fail(), null)], false), [entry]);
});

test('everything is asked for at once, as the list is soon empty', () => {
  let asked = 0;
  const count = async () => {
    asked++;
    return handle;
  };
  entriesOf([item(count), item(count)], true);
  assert.equal(asked, 2);
});
