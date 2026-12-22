import assert from 'node:assert/strict';
import { test } from 'node:test';
import { lacksTheme, ownFiles, sortNotes } from '../src/notes.js';

const note = (text, kind = 'other', file = '', line = null) => ({ text, kind, file, line });
const page = (what, text, line = null) => ({ what, why: 'error', text, file: `content/${what}.md`, line });

const skipped = [
  page('notes/reef', 'the theme has no template "sketch.twig"'),
  page('notes/tides', 'the theme has no template "sketch.twig"'),
  page('broken', 'invalid YAML: a quote is not closed on its line', 2),
  page('odd', 'something new went wrong'),
];
const notes = [
  note('unknown setting "motto", kept for themes', 'other', 'config/config.yml'),
  note('a form needs a server that takes what visitors send, unless a script on the page does: page contact', 'form'),
  note("taken from the site's own folder: images/, robots.txt: check that they may be public", 'left-out'),
  note('unknown setting "season", kept for themes', 'other', 'config/config.yml'),
  note('invalid YAML: a quote is not closed on its line', 'other', 'content/broken.md', 2),
  note("old.pdf isn't there, but it is linked from about"),
  note('to Pico the date "7 July, 2016" is another day: PHP counts it from the present, so it moves with the clock (hint: write it like 2016-07-07)', 'other', 'content/a.md', 3),
  note("The draft content/_plan.md isn't in the export, but its title may show, with a dead link, on: /", 'left-out'),
  note('a kind that is new', 'surprise'),
];
const groups = sortNotes(skipped, notes);
const group = (heading) => groups.find((group) => group.heading === heading);

test('the most pressing comes first, unknown settings last', () => {
  assert.deepEqual(groups.map(({ heading }) => heading), [
    'Links that lead nowhere', 'Check these are meant to be public', 'Pages left out', 'Forms need a server', 'Dates', 'Also', 'Settings that Alola doesn’t know',
  ]);
  assert.ok(groups.at(-1).isFolded);
  assert.match(groups.at(-1).items[0].text, /: motto, season$/);
});

test('common notes are in plain words, with the engine’s own as the detail', () => {
  const [draft, broken, odd] = group('Pages left out').items;
  assert.equal(draft.text, 'Its template, “sketch”, isn’t in the theme. This is often a draft.');
  assert.deepEqual(draft.files, ['content/notes/reef.md', 'content/notes/tides.md']);
  assert.deepEqual(draft.details, ['the theme has no template "sketch.twig"']);
  assert.deepEqual(broken.files, ['content/broken.md, line 2']);
  assert.deepEqual(odd, { text: 'Something new went wrong', files: ['content/odd.md'], details: [] });
  assert.match(group('Dates').items[0].text, /“7 July, 2016” .* Write it like 2016-07-07\.$/);
  assert.match(group('Links that lead nowhere').items[0].text, /^“old\.pdf” doesn’t exist/);
  assert.match(group('Check these are meant to be public').items[0].text, /: images\/, robots\.txt$/);
});

test('the files that the engine names in its text are shown as files', () => {
  const said = 'to Pico the date "7 July, 2016" is another day: PHP counts it from the present, so it moves with the clock (hint: write it like 2016-07-07) (in 2 files: content/a.md, content/b.md)';
  const [{ items }] = sortNotes([], [note(said)]);
  assert.match(items[0].text, /Write it like 2016-07-07\.$/);
  assert.deepEqual(items[0].files, ['content/a.md', 'content/b.md']);
});

test('nothing is told twice, and nothing is lost', () => {
  assert.deepEqual(group('Also').items.map(({ text }) => text), ['A kind that is new']);
  assert.deepEqual(sortNotes([], []), []);
  assert.equal(sortNotes([], [note('assets/a.svg is odd')])[0].items[0].text, 'assets/a.svg is odd');
});

test('missing files of the theme are noticed, and whether Pico lacks them too', () => {
  const note = (text, kind = 'left-out', file = '') => ({ kind, text, file });
  const never = note("themes/t/style.css isn't there, but it is linked from index.md", 'other');
  const lost = note("left out, as they can't be read: assets/a.png, themes/t/style.css");
  assert.match(lacksTheme([lost]), /are missing/);
  assert.match(lacksTheme([never, lost]), /are missing/);
  assert.match(lacksTheme([note('This is a link to another file.', 'left-out', 'themes/t/style.css')]), /are missing/);
  assert.match(lacksTheme([never]), /^Some files that the theme asks for don’t exist/);
  assert.equal(lacksTheme([note("left out, as they can't be read: assets/themes/a.png"), note("assets/a.png isn't there, but it is linked from themes/t/x.twig"), note('x', 'other', 'themes/t/index.twig')]), '');
});

test('files left out from the site’s own folder are listed, the linked ones first', () => {
  const text =
    "left out from the site's own folder, as they may be private or nothing links to them: many/7.sql (linked from /, about); users.csv; many/1.csv, many/2.csv and 2 more in many/; private/, closed by its .htaccess (hint: if a linked file may be public, move it to assets/ under a plain name, and change the link)";
  const [dead, left] = sortNotes([], [{ kind: 'left-out', file: '', line: null, text }]);
  assert.equal(dead.heading, 'Links that lead nowhere');
  assert.deepEqual(dead.items[0].files, ['many/7.sql (linked from /, about)']);
  assert.equal(left.heading, 'Files left out');
  assert.deepEqual(left.items[0].files, ['users.csv', 'many/1.csv, many/2.csv and 2 more in many/', 'private/, closed by its .htaccess']);
});

test('every file from the site’s own folder is named', () => {
  const files = ['index.html', 'themes/t/style.css', 'images/b.png', 'assets/a.png', 'old/index.html', '.well-known/security.txt'];
  assert.deepEqual(ownFiles(files, [{ url: '', file: 'index.html' }]), ['.well-known/security.txt', 'assets/a.png', 'images/b.png', 'old/index.html']);
});
