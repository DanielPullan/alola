import assert from 'node:assert/strict';
import { test } from 'node:test';
import { entriesOf, gatherDropped, gatherList } from '../src/gather.js';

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

test('hidden files stay behind, and a hidden folder isn’t opened', async () => {
  const names = ['par/.htaccess', 'par/pico/.htaccess', 'par/pico/old/copy.zip', 'par/pico/content/index.md'];
  const chosen = await gatherList(names.map((path) => ({ webkitRelativePath: path, name: path })));
  assert.deepEqual(chosen.files.map(([path]) => path), ['old/copy.zip', 'content/index.md']);
  const file = (name) => ({ name, isFile: true, file: (done) => done({ name }) });
  const shut = (name) => ({ name, createReader: () => assert.fail(`${name} was opened`) });
  const folder = (name, ...children) => ({ name, createReader: () => ({ readEntries: (done) => done(children.splice(0)) }) });
  const dropped = await gatherDropped([folder('par', shut('node_modules'), folder('pico', file('.htaccess'), shut('.git'), folder('node_modules', file('a.js')), folder('content', file('index.md'))))]);
  assert.deepEqual(dropped.files.map(([path]) => path), ['content/index.md', 'node_modules/a.js']);
});

test('of the programs only Composer’s list of plugins is opened', async () => {
  const file = (name) => ({ name, isFile: true, file: (done) => done({ name }) });
  const shut = (name) => ({ name, createReader: () => assert.fail(`${name} was opened`) });
  const folder = (name, ...children) => ({ name, createReader: () => ({ readEntries: (done) => done(children.splice(0)) }) });
  const site = folder('site', folder('content', file('index.md')), folder('vendor', shut('picocms'), file('autoload.php'), file('pico-plugin.php')), shut('lib'));
  const { files, folders } = await gatherDropped([site]);
  assert.deepEqual(files.map(([path]) => path), ['content/index.md', 'vendor/pico-plugin.php']);
  assert.deepEqual(folders, ['content']);
});
