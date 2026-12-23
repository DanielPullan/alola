import assert from 'node:assert/strict';
import { test } from 'node:test';
import { findSite, foldersInUse, isSettings, isWanted } from '../src/find-site.js';

test('the site is found at the top, or one or two folders down', () => {
  assert.equal(findSite(['content/index.md', 'config/config.yml']), '');
  assert.equal(findSite(['site/content/index.md']), 'site/');
  assert.equal(findSite(['site/config/config.yml', 'site/readme.md']), 'site/');
  assert.equal(findSite(['www/site/content/index.md']), 'www/site/');
  assert.equal(findSite(['site/content/']), 'site/');
});

test('without one, the words say what to look for', () => {
  for (const paths of [[], ['a.txt'], ['content'], ['site/content']]) {
    assert.throws(() => findSite(paths), /no Pico site/, paths.join());
  }
});

test('a site too far down is named, but no program', () => {
  assert.throws(() => findSite(['x.txt', 'a/b/c/content/index.md']), ({ what, details }) => /too far down/.test(what) && details === 'a/b/c');
  assert.throws(() => findSite(['a/node_modules/c/content/index.md']), /no Pico site/);
});

test('a folder called content inside the site is not another site', () => {
  assert.equal(findSite(['site/content/index.md', 'site/themes/content/a.css', 'site/config/a.yml']), 'site/');
});

test('programs and clutter are not looked into', () => {
  assert.equal(findSite(['vendor/content/a.md', '__MACOSX/content/a.md', 'site/content/index.md']), 'site/');
  assert.throws(() => findSite(['node_modules/config/a.js', '.git/config/x']), /no Pico site/);
});

test('of two folders the one with both parts is taken, and two whole sites are not guessed at', () => {
  assert.equal(findSite(['old/content/index.md', 'new/content/index.md', 'new/config/config.yml']), 'new/');
  assert.throws(() => findSite(['a/content/index.md', 'b/content/index.md']), (error) => {
    assert.match(error.what, /more than one site/);
    assert.equal(error.details, 'a\nb');
    return true;
  });
});

test('settings files are those that Pico reads', () => {
  assert.ok(isSettings('site/config/config.yml', 'site/'));
  for (const path of ['site/config/a/b.yml', 'site/config/.x.yml', 'site/config/config.php', 'config/config.yml']) {
    assert.ok(!isSettings(path, 'site/'), path);
  }
});

test('folders of programs are left out unless the settings use them', () => {
  assert.deepEqual([...foldersInUse(['content_dir: lib/pages/\n# assets_dir: vendor/x\ntitle: lib\n'])], ['lib']);
  assert.deepEqual([...foldersInUse(['"assets_dir" : "./vendor"  # node_modules'])], ['vendor']);
  assert.deepEqual([...foldersInUse(['content_dir: library/', 'assets_dir: .git/x'])], []);
  const none = new Set();
  assert.ok(!isWanted('site/lib/Pico.php', 'site/', none));
  assert.ok(isWanted('site/lib/Pico.php', 'site/', new Set(['lib'])));
  // Composer's list of plugins, as Alola does the work of some.
  assert.ok(isWanted('site/vendor/pico-plugin.php', 'site/', none));
  for (const path of ['site/vendor', 'site/vendor/autoload.php', 'site/vendor/a/pico-plugin.php', 'site/lib/pico-plugin.php', 'site/node_modules', 'site/node_modules/a/b.js']) assert.ok(!isWanted(path, 'site/', none), path);
  assert.ok(isWanted('site/themes/story/vendor/a.css', 'site/', none));
  assert.ok(!isWanted('other/content/a.md', 'site/', none));
  assert.ok(isWanted('site/plugins/PicoSearch', 'site/', none));
});

test('all else in the site’s folder is taken, but nothing hidden', () => {
  const none = new Set();
  for (const path of ['backup.zip', 'old/users.sql', 'content/notes.txt', 'js/node_modules/a.js', 'assets/lib/a.js', 'a.b/c.d']) assert.ok(isWanted(path, '', none), path);
  for (const path of ['.htaccess', '.env', '.git', '.git/HEAD', 'assets/.htaccess', 'themes/story/.git/HEAD', 'a/.b/c.txt']) assert.ok(!isWanted(path, '', none), path);
  assert.ok(isWanted('.www/content/index.md', '.www/', none));
});
