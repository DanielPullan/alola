import assert from 'node:assert/strict';
import { test } from 'node:test';
import { build, readReport } from '../src/engine.js';
import { filesIn, makeFileSystem } from '../src/file-system.js';
import { text } from './helpers.mjs';

// The smallest programs that end in the ways that matter, by hand.
const leb = (n) => (n < 128 ? [n] : [(n & 127) | 128, ...leb(n >> 7)]);
const section = (id, body) => [id, ...leb(body.length), ...body];
const name = (string) => [string.length, ...text(string)];
const program = (code) =>
  new WebAssembly.Module(
    new Uint8Array([
      0, 0x61, 0x73, 0x6d, 1, 0, 0, 0,
      ...section(1, [2, 0x60, 0, 0, 0x60, 1, 0x7f, 0]),
      ...section(2, [1, ...name('wasi_snapshot_preview1'), ...name('proc_exit'), 0, 1]),
      ...section(3, [1, 0]),
      ...section(5, [1, 0, 1]),
      ...section(7, [2, ...name('memory'), 2, 0, ...name('_start'), 0, 1]),
      ...section(10, [1, code.length + 2, 0, ...code, 0x0b]),
    ]),
  );

test('a trap is a failure', async () => {
  await assert.rejects(build(program([0x00]), { files: new Map() }), /stopped in the middle/);
});

test('a stack that runs over is a failure', async () => {
  await assert.rejects(build(program([0x10, 1]), { files: new Map() }), /stopped in the middle/);
});

test('a picture that stops the program is left out the next time', async () => {
  // It writes `a` into the new file /trying and stops. If the file is there, it ends.
  const code = [
    0x41, 3, 0x41, 0, 0x41, 8, 0x41, 6, 0x41, 5, 0x42, 0x7f, 0x42, 0, 0x41, 0, 0x41, 32, 0x10, 0,
    0x04, 0x40, 0x0f, 0x0b,
    0x41, 32, 0x28, 2, 0, 0x41, 16, 0x41, 1, 0x41, 36, 0x10, 1, 0x1a, 0x00, 0x0b,
  ];
  const module = new WebAssembly.Module(
    new Uint8Array([
      0, 0x61, 0x73, 0x6d, 1, 0, 0, 0,
      ...section(1, [
        3, 0x60, 0, 0,
        0x60, 9, 0x7f, 0x7f, 0x7f, 0x7f, 0x7f, 0x7e, 0x7e, 0x7f, 0x7f, 1, 0x7f,
        0x60, 4, 0x7f, 0x7f, 0x7f, 0x7f, 1, 0x7f,
      ]),
      ...section(2, [
        2,
        ...name('wasi_snapshot_preview1'), ...name('path_open'), 0, 1,
        ...name('wasi_snapshot_preview1'), ...name('fd_write'), 0, 2,
      ]),
      ...section(3, [1, 0]),
      ...section(5, [1, 0, 1]),
      ...section(7, [2, ...name('memory'), 2, 0, ...name('_start'), 0, 2]),
      ...section(10, [1, code.length + 1, 0, ...code]),
      ...section(11, [1, 0, 0x41, 8, 0x0b, 18, ...text('trying'), 0, 0, 24, 0, 0, 0, 2, 0, 0, 0, ...text('a'), 0]),
    ]),
  );
  await assert.rejects(build(module, { files: new Map() }), /without its report/);
});

test('an exit code is a failure', async () => {
  await assert.rejects(build(program([0x41, 1, 0x10, 0]), { files: new Map() }), (error) => {
    assert.match(error.what, /couldn’t make the site/);
    assert.match(error.details, /code 1/);
    return true;
  });
});

test('no report is a failure', async () => {
  await assert.rejects(build(program([]), { files: new Map() }), /without its report/);
  await assert.rejects(build(program([0x41, 0, 0x10, 0]), { files: new Map() }), /without its report/);
});

test('the report names what Alola made itself', () => {
  const { root } = makeFileSystem(new Map());
  const read = (report) => {
    root.contents.set('report.json', { data: text(JSON.stringify(report)) });
    return readReport(root);
  };
  assert.deepEqual(read({ pages: [], made: ['robots.txt', 'sitemap.xml'] }).made, ['robots.txt', 'sitemap.xml']);
  assert.deepEqual(read({ pages: [] }).made, []);
});

const rights = 0xffffffffn;

test('the site can be read and not changed', () => {
  const { root, top } = makeFileSystem(new Map([['content/index.md', text('hello')]]), ['plugins/PicoSearch']);
  const opened = top.path_open(0, 'site/content/index.md', 0, 2n, 0n, 0);
  assert.equal(opened.ret, 0);
  assert.equal(new TextDecoder().decode(opened.fd_obj.fd_read(100).data), 'hello');
  assert.notEqual(opened.fd_obj.fd_write(text('x')).ret, 0);
  assert.notEqual(top.path_open(0, 'site/content/index.md', 8, rights, 0n, 0).ret, 0);
  assert.notEqual(top.path_open(0, 'site/content/new.md', 1, rights, 0n, 0).ret, 0);
  assert.notEqual(top.path_create_directory('site/new'), 0);
  assert.equal(top.path_filestat_get(0, 'site/plugins/PicoSearch').ret, 0);
  assert.equal(root.contents.get('site').contents.size, 2);
});

test('a file written in many pieces is whole', () => {
  const { root, top } = makeFileSystem(new Map());
  assert.equal(top.path_create_directory('out/a'), 0);
  const { fd_obj: file } = top.path_open(0, 'out/a/big.bin', 1, rights, 0n, 0);
  const piece = new Uint8Array(1000).map((_, i) => i);
  for (let i = 0; i < 300; i++) assert.equal(file.fd_write(piece).nwritten, 1000);
  const made = filesIn(root.contents.get('out')).get('a/big.bin');
  assert.equal(made.length, 300000);
  assert.deepEqual(made.slice(299000), piece);
  const again = top.path_open(0, 'out/a/big.bin', 0, rights, 0n, 1).fd_obj;
  again.fd_write(text('end'));
  assert.equal(new TextDecoder().decode(filesIn(root.contents.get('out')).get('a/big.bin').slice(300000)), 'end');
});

test('what is told about a file has no bytes left over', () => {
  const { top } = makeFileSystem(new Map([['a', text('four')]]));
  for (const path of ['site/a', 'site', 'out']) {
    const view = new DataView(new Uint8Array(64).fill(0xff).buffer);
    top.path_filestat_get(0, path).filestat.write_bytes(view, 0);
    assert.equal(view.getBigUint64(32, true), path === 'site/a' ? 4n : 0n);
    for (const time of [40, 48, 56]) assert.equal(view.getBigUint64(time, true), 0n, `${path} at ${time}`);
  }
});

test('a folder lists all it holds', () => {
  const { top } = makeFileSystem(new Map([['a', text('')], ['b/c', text('')]]));
  const folder = top.path_open(0, 'site', 2, 0n, 0n, 0).fd_obj;
  const names = [];
  for (let cookie = 0n; ; cookie++) {
    const { dirent } = folder.fd_readdir_single(cookie);
    if (!dirent) break;
    names.push(new TextDecoder().decode(dirent.dir_name));
  }
  assert.deepEqual(names, ['.', '..', 'a', 'b']);
});

test('a file and a folder with one name are refused', () => {
  assert.throws(() => makeFileSystem(new Map([['a', text('')], ['a/b', text('')]])), /same name/);
  assert.throws(() => makeFileSystem(new Map([['a/b', text('')], ['a', text('')]])), /same name/);
});
