import assert from 'node:assert/strict';
import { test } from 'node:test';
import { resolveAddress } from '../src/paths.js';

const files = new Set(['index.html', '404.html', 'notes/tides/index.html', 'assets/a b.png', 'themes/t/style.css']);
const has = (path) => files.has(path);
const at = (address, from = 'notes/tides/index.html', home) => resolveAddress(address, from, has, home);

test('addresses lead to files of the site', () => {
  assert.equal(at('../../').path, 'index.html');
  assert.equal(at('../../404.html').path, '404.html');
  assert.equal(at('../../404').path, '404.html');
  assert.equal(at('../../assets/a%20b.png?v=2').path, 'assets/a b.png');
  assert.equal(at('/themes/t/style.css').path, 'themes/t/style.css');
  assert.equal(at('./', 'index.html').path, 'index.html');
  assert.deepEqual(at('notes/tides/#top', 'index.html'), { path: 'notes/tides/index.html', fragment: 'top' });
  assert.deepEqual(at('#top'), { path: 'notes/tides/index.html', fragment: 'top' });
  assert.equal(at('https://example.com/notes/tides/', 'index.html', 'https://example.com/').path, 'notes/tides/index.html');
});

test('other places are known as such, and the rest leads nowhere', () => {
  for (const address of ['https://example.com/', '//example.com/a.css', 'HTTP://example.com', '\\\\example.com\\a']) {
    assert.deepEqual(at(address), { outside: true }, address);
  }
  for (const address of ['mailto:a@example.com', 'javascript:alert(1)', '../../../x', 'missing.png', 'data:,x']) {
    assert.equal(at(address), null, address);
  }
});
