// The search in an export finds the same pages in the same order as `alola serve`.
// This runs the script itself, with the little of a browser that it needs. It needs
// target/release/alola.

import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { after, before, test } from 'node:test';
import { fileURLToPath } from 'node:url';
import vm from 'node:vm';
import { wait } from './helpers.mjs';

const program = join(dirname(fileURLToPath(import.meta.url)), '../../target/release/alola');
const work = mkdtempSync(join(tmpdir(), 'alola-search-'));
const [site, out] = [join(work, 'site'), join(work, 'out')];
const host = '127.0.0.1:8917';
let server;

const page = (title, text, more = '') => `---\nTitle: ${JSON.stringify(title)}\n${more}---\n${text}\n`;
const files = {
  'config/config.yml':
    'alola_plugins: [PicoSearch, ScheduledPosts, PicoFilePrefixes]\nsearch_excludes: [secret]\nPicoSearch: {low_value_words: [the, UND]}\n',
  'themes/default/index.twig': '<main>{{ content }}</main>',
  'themes/default/search.twig':
    '<main>{% for page in pages|apply_search if not page.hidden %}<a href="{{ page.url }}">{{ page.title }}</a>\n{% endfor %}</main>',
  'content/index.md': page('Home', 'Welcome to the island'),
  'content/search.md': page('Results', '', 'Template: search\n'),
  'content/blog/search.md': page('Results', '', 'Template: search\n'),
  'content/blog.md': page('Blog', 'All about cake'),
  'content/blog/index.md': page('All posts', 'cake und tea'),
  'content/blog/1.cake.md': page('A cake', 'Cake, cake and cakes. The end', 'Tags: baking, Süßes\n'),
  'content/blog/2.tea.md': page('Tea & cake', 'The cup, the pot, the end. node.js and C++'),
  'content/bread.md': page('Bread', 'No pancakes, but café, CAFÉ, Cafe\u0301 and décafé. e-mail snake_case'),
  'content/crème/smörgås.md': page('Smörgås ÅNGSTRÖM', 'Ärter, ärta und ÄRTOR. İstanbul ΟΔΟΣ οδός ΣΑΣ'),
  'content/signs.md': page('100 %', '😀a 😀 a😀 𝒳y 日本語の文章 日本 ½ ² 中文\u3000字 a\u00a0b x\u0085y \ufeffz'),
  'content/pandas.md': page('Pandas', 'and and and and panda pandas the the the'),
  'content/secret.md': page('Cake', 'cake'),
  'content/hidden.md': page('Cake', 'cake', 'Hidden: true\n'),
  'content/_draft.md': page('Cake', 'cake'),
  'content/later.md': page('Cake', 'cake', 'Date: 2999-01-01\n'),
};
// Many pages with the same rank, and the words of some at random.
let seed = 5;
const random = (most) => (seed = (seed * 1103515245 + 12345) % 2147483648) % most;
const some = ['cake', 'Cakes', 'tea', 'the', 'und', 'pancake', 'CAFÉ', 'end.', '(tea)', 'and', 'Ärta', 'x-y', '*cake*'];
const words = (count) => Array.from({ length: count }, () => some[random(some.length)]).join(' ');
for (let n = 10; n < 60; n++) files[`content/notes/${n}.md`] = page(words(2), words(12));

before(async () => {
  for (const [name, text] of Object.entries(files)) {
    mkdirSync(dirname(join(site, name)), { recursive: true });
    writeFileSync(join(site, name), text);
  }
  execFileSync(program, ['build', '--root', site, '--out', out], { stdio: 'pipe' });
  server = spawn(program, ['serve', '--root', site, '--listen', host], { stdio: 'ignore' });
  for (let tries = 0; tries < 100; tries++) {
    if (await fetch(`http://${host}/`).then(() => true, () => false)) return;
    await wait(100);
  }
  throw new Error('alola serve has not started');
});

after(() => {
  server?.kill();
  rmSync(work, { recursive: true, force: true });
});

class Element {
  children = [];
  attributes = {};
  textContent = '';
  value = '';
  setAttribute(name, value) { this.attributes[name] = value; }
  querySelector() { return null; }
  append(child) { this.children.push(child); }
  replaceChildren(...children) { this.children = children; }
}

/// Runs the script on the page at `url`, with the files of the export below `top`.
async function run(url, { top = 'http://x.example/', data = {}, src = `${top}alola-search.js`, isBroken = false } = {}) {
  const [box, field] = [new Element(), new Element()];
  const asked = [];
  const errors = [];
  const location = new URL(url);
  let to;
  let answered = Promise.resolve();
  vm.runInNewContext(readFileSync(join(out, 'alola-search.js'), 'utf8'), {
    URL,
    URLSearchParams,
    console: { error: (error) => errors.push(error) },
    document: {
      currentScript: { src, dataset: data },
      getElementById: (id) => (id === 'alola-search' ? box : null),
      querySelectorAll: () => [field],
      createElement: () => new Element(),
    },
    location: { href: location.href, protocol: location.protocol, search: location.search, pathname: location.pathname, replace: (url) => (to = url) },
    fetch: (list) => {
      asked.push(list.href);
      answered = wait(5);
      if (isBroken) return Promise.resolve({ ok: false, status: 404 });
      const text = readFileSync(join(out, decodeURIComponent(list.href.slice(top.length))), 'utf8');
      return Promise.resolve({ ok: true, json: async () => JSON.parse(text) });
    },
  });
  await answered;
  const [status, list] = box.children;
  const found = (list?.children ?? []).map((item) => item.children[0]);
  return { asked, errors, field: field.value, to, status: status?.textContent, found: found.map((link) => [link.href, link.textContent]) };
}

const unescaped = (text) => text.replaceAll('&lt;', '<').replaceAll('&amp;', '&');

/// What `alola serve` finds, with addresses as an export has them.
async function served(folder, words) {
  const answer = await fetch(`http://${host}/${folder}?q=${encodeURIComponent(words)}`);
  assert.equal(answer.status, 200);
  const links = [...(await answer.text()).matchAll(/<a href="http:\/\/[^/]+\/([^"]*)">(.*)<\/a>/g)];
  return links.map(([, path, title]) => [`http://x.example/${path}${path === '' || path.endsWith('/') ? '' : '/'}`, unescaped(title)]);
}

const zz = (count) => Array.from({ length: count }, (_, n) => `zz${n}`).join(' ');
const SEARCHES = [
  'cake', 'CAKE', 'Cakes', 'a cake', 'cak', 'ake', 'the', 'the pot', 'The Tea', 'und the', 'und cake', 'tea cake end', 'cake cake',
  'café', 'CAFÉ', 'cafe\u0301', 'caf', 'fé', 'smörgås', 'SMÖRGÅS', 'ångström', 'ärt', 'ÄRTA', 'istanbul', 'İstanbul', 'οδος', 'ΟΔΟΣ', 'οδός', 'σας',
  'node.js', 'node', 'c++', '+', '.', 'e-mail', 'mail', 'snake', 'snake_case', '_', '100 %', '%', '&', 'tea & cake', '<', '*cake*', '(tea)', 'x-y', 'x',
  '😀', '😀a', 'a', 'y', '𝒳y', '日本', '日本語', '文', '中文', '字', '½', '²', 'a\u00a0b', 'x\u0085y', '\ufeffz', '  cake  ', 'cake\ttea', 'cake  tea',
  'baking', 'süßes', 'SÜSSES', 'panda', 'and', 'an', 'title', 'nothing-has-this', '\\', '.*', '[', '$&',
  // Each word counts once, and only the first 10 words and 200 letters do.
  'cup cup CUP tea', 'end cake end cake end the', `${zz(9)} pot`, `${zz(10)} pot`, `the the ${zz(9)} pot`, `the ${zz(10)} pot`,
  `und the ${zz(8)} cake`, `${'z'.repeat(196)} pot`, `${'z'.repeat(197)} pot`, `${'😀'.repeat(196)} pot`, `${'z'.repeat(199)} pot`, `${'İ'.repeat(196)} pot`,
];

test('it finds the same as the server, in the same order', async () => {
  let count = 0;
  for (const folder of ['search', 'blog/search']) {
    for (const words of SEARCHES) {
      const { found, errors, status, field } = await run(`http://x.example/${folder}/?q=${encodeURIComponent(words)}`);
      // The line `Template: search` of the search pages is not in the list.
      const others = (pages) => pages.filter(([, title]) => title !== 'Results');
      const wanted = others(await served(folder, words));
      assert.deepEqual(errors, []);
      assert.deepEqual(others(found), wanted, `${folder}: ${words}`);
      const number = { 0: 'No pages', 1: '1 page' }[found.length] ?? `${found.length} pages`;
      assert.ok(status.startsWith(`${number} found for “`), status);
      assert.equal(field, words.replace(/^\p{White_Space}+|\p{White_Space}+$/gu, ''));
      count += wanted.length;
    }
  }
  assert.ok(count > 1000, `only ${count}`);
});

test('a long question is cut as on the server', async () => {
  const find = async (words) => (await run(`http://x.example/search/?q=${encodeURIComponent(words)}`)).found.length;
  assert.deepEqual([await find(`${zz(9)} pot`), await find(`${zz(10)} pot`)], [1, 0]);
  assert.deepEqual([await find(`${'z'.repeat(196)} pot`), await find(`${'z'.repeat(199)} pot`)], [1, 0]);
});

test('words that only other headers have are not found', async () => {
  assert.equal((await served('search', 'template')).length, 2);
  assert.deepEqual((await run('http://x.example/search/?q=template')).found, []);
  // The list has the values of a header, without the quotation marks around them.
  assert.ok((await served('search', '"')).length > 0);
  assert.deepEqual((await run('http://x.example/search/?q=%22')).found, []);
});

test('the list is loaded only for a search, in any folder', async () => {
  for (const query of ['', '?q=', '?q=+', '?other=1']) {
    const { asked, status } = await run(`http://x.example/search/${query}`);
    assert.deepEqual([asked, status], [[], undefined]);
  }
  const { asked, found } = await run('http://x.example/a/b/blog/search/index.html?q=pot', { top: 'http://x.example/a/b/' });
  assert.deepEqual(asked, ['http://x.example/a/b/blog/search/alola-search.json']);
  assert.deepEqual(found, [['http://x.example/a/b/blog/tea/', 'Tea & cake']]);
});

test('it says why it finds nothing without a server or without its list', async () => {
  const opened = await run('file:///home/me/out/search/index.html?q=cake');
  assert.match(opened.status, /needs a web server/);
  assert.deepEqual(opened.asked, []);
  const broken = await run('http://x.example/search/?q=cake', { isBroken: true });
  assert.match(broken.status, /can’t be loaded/);
  assert.equal(broken.errors.length, 1);
});

test('the page for what is not there leads old addresses on', async () => {
  const lead = async (path) => {
    const data = { search: 'search blog/search' };
    return (await run(`http://x.example${path}`, { top: 'http://x.example/a/', data })).to;
  };
  assert.equal(await lead('/a/search/caf%C3%A9+tea&b'), '/a/search/?q=caf%C3%A9+tea%26b');
  assert.equal(await lead('/a/blog/search/cake/page/2'), '/a/blog/search/?q=cake');
  assert.equal(await lead('/a/search/search/'), '/a/search/?q=search');
  for (const path of ['/a/search', '/a/bread/search/x', '/a/none', '/b/search/x', '/a/']) assert.equal(await lead(path), undefined, path);
});
