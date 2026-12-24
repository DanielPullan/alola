import assert from 'node:assert/strict';
import { test } from 'node:test';
import { isHidden, lacksTheme, ownFiles, sayLeftOut, sortNotes } from '../src/notes.js';

const note = (text, kind = 'other', file = '', line = null) => ({ text, kind, file, line });
const page = (what, text, line = null) => ({ what, why: 'error', text, file: `content/${what}.md`, line });

const skipped = [
  page('notes/reef', 'the theme has no template "sketch.twig" or "sketch.html"'),
  page('notes/tides', 'the theme has no template "sketch.twig" or "sketch.html"'),
  page('broken', 'invalid YAML: a quote is not closed on its line', 2),
  page('odd', 'something new went wrong'),
  { ...page('_plan', "content/_plan.md: its name, or that of its folder, starts with `_`, so Pico doesn't show it"), why: 'hidden-name' },
  { ...page('both', "content/both.md: another page or a folder has the address of this page, so visitors can't see it"), why: 'no-address' },
];
const notes = [
  note('unknown setting "motto", kept for themes', 'other', 'config/config.yml'),
  note('a form needs a server that takes what visitors send, unless a script on the page does: page contact', 'form'),
  note('unknown setting "season", kept for themes', 'other', 'config/config.yml'),
  note('invalid YAML: a quote is not closed on its line', 'other', 'content/broken.md', 2),
  note("old.pdf isn't there, but it is linked from about"),
  note('to Pico the date "7 July, 2016" is another day: PHP counts it from the present, so it moves with the clock (hint: write it like 2016-07-07)', 'other', 'content/a.md', 3),
  note("tool.php is left out, but it is linked from about", 'left-out'),
  note("left out, as Alola doesn't follow links on the disk: old, assets/a.png", 'left-out'),
  note("The draft content/_plan.md isn't in the export, but its title may show, with a dead link, on: /", 'left-out'),
  note('a kind that is new', 'surprise'),
];
const groups = sortNotes(skipped, notes);
const group = (heading) => groups.find((group) => group.heading === heading);

test('the most pressing comes first, unknown settings last', () => {
  assert.deepEqual(groups.map(({ heading }) => heading), [
    'Links that lead nowhere', 'Pages that couldn’t be made', 'Pages whose template isn’t there', 'Pages left out', 'Files left out', 'Forms need a server', 'Dates', 'Also', 'Drafts, left out as Pico does', 'Settings that Alola doesn’t know',
  ]);
  assert.ok(groups.at(-1).isFolded);
  assert.match(groups.at(-1).items[0].text, /: motto, season$/);
});

test('private pages that are open now come first of all', () => {
  const [first] = sortNotes(skipped, [...notes, note("nobody has to sign in, as Alola doesn't run PicoAuth. Pages that needed it are open to everybody now", 'plugin')]);
  assert.equal(first.heading, 'Private pages are open now');
  assert.match(first.items[0].text, /^Alola doesn’t run PicoAuth/);
});

test('common notes are in plain words, with the engine’s own as the detail', () => {
  const [draft] = group('Pages whose template isn’t there').items;
  const [broken, odd] = group('Pages that couldn’t be made').items;
  assert.match(draft.text, /^The theme has no template “sketch”, .* Some people hide drafts this way\./);
  assert.deepEqual(draft.files, ['content/notes/reef.md', 'content/notes/tides.md']);
  assert.deepEqual(draft.details, ['the theme has no template "sketch.twig" or "sketch.html"']);
  assert.deepEqual(broken.files, ['content/broken.md, line 2']);
  assert.deepEqual(odd, { text: 'Something new went wrong', files: ['content/odd.md'], details: [] });
  assert.match(group('Dates').items[0].text, /“7 July, 2016” .* Write it like 2016-07-07\.$/);
  assert.match(group('Links that lead nowhere').items[0].text, /^“old\.pdf” doesn’t exist/);
  assert.equal(group('Links that lead nowhere').items[1].text, '“tool.php” isn’t in the zip, but there is a link to it.');
});

test('PHP files that are left out are named, few and many', () => {
  const about = 'PHP files aren\'t in the export, and what they do is lost:';
  for (const names of [' a.php, b.php', '\n    a.php\n    b.php']) {
    const [php] = sortNotes([], [note(about + names, 'php')]);
    assert.equal(php.items[0].text, 'These PHP files aren’t in the zip, and what they do is lost: a.php, b.php');
  }
});

test('pages that Pico shows as an error are named before the rest', () => {
  for (const [names, files] of [['the theme has no template "sketch.twig", so this page is', 'content/later.md'], ['the theme has no template "sketch.twig" or "sketch.html", so these pages are', 'content/a.md, content/b.md']]) {
    const [first] = sortNotes([], [note('old.pdf isn\'t there, but it is linked from index'), note(`${names} shown with index.twig, where Pico shows an error: ${files}`)]);
    assert.equal(first.heading, 'Pages that Pico doesn’t show');
    assert.match(first.items[0].text, /^The theme has no template “sketch”\. .* everybody can read/);
    assert.ok(first.items[0].text.includes(files));
  }
});

test('links on the disk are named', () => {
  assert.match(group('Files left out').items[0].text, /links to other places on the disk.* the zip: old, assets\/a\.png$/);
});

test('drafts are told apart from pages that couldn’t be made', () => {
  assert.deepEqual(group('Drafts, left out as Pico does').items.map(({ files }) => files), [['content/_plan.md']]);
  assert.deepEqual(group('Pages left out').items.map(({ files }) => files), [['content/both.md']]);
  assert.equal(sayLeftOut(skipped), '2 pages couldn’t be made. 2 pages ask for a template that isn’t there, so they are left out. Some people hide drafts this way. 1 other page is left out. 1 draft is left out, as Pico does.');
  assert.equal(sayLeftOut(skipped.slice(4, 5)), '1 draft is left out, as Pico does.');
  assert.equal(sayLeftOut(skipped.slice(5)), '1 page is left out.');
  assert.equal(sayLeftOut([]), '');
});

test('a real fault is never taken for a hidden draft', () => {
  const both = (name) => `the theme has no template "${name}.twig" or "${name}.html"`;
  const real = [
    { ...page('part', 'the theme has no template "part.twig"', 1), file: 'themes/t/post.twig' },
    { ...page('part', both('part'), 1), file: 'themes/t/post.twig' },
    page('usual', both('index')),
    { ...page('/', both('sketch')), file: 'content/index.md' },
    page('why', `${both('sketch')}; a reason of its own`),
    { what: 'index.html', why: 'clash', file: '', line: null, text: 'its file index.html/index.html would have the same name as index.html' },
    { what: 'reef', why: 'clash', file: '', line: null, text: 'this system takes the name of its file for that of another page' },
  ];
  for (const fault of real) {
    assert.equal(sortNotes([fault], [])[0].heading, 'Pages that couldn’t be made', fault.text);
    assert.equal(sayLeftOut([fault]), '1 page couldn’t be made.', fault.text);
    assert.equal(isHidden(fault), false);
  }
  assert.ok(isHidden(skipped[0]) && isHidden(skipped[4]) && !isHidden(skipped[5]));
});

test('a clash is in words, and a file is not called a page', () => {
  const clash = (text) => sortNotes([{ what: 'reef.png', why: 'clash', file: '', line: null, text }], [])[0];
  assert.match(clash('its file index.html/index.html would have the same name as index.html').items[0].text, /^Its file would be “index\.html\/index\.html”, .* another name/);
  const file = 'this system takes its name for that of another file, so it is left out';
  assert.equal(clash(file).heading, 'Files left out');
  assert.match(clash(file).items[0].text, /^Its name is too much like another one\./);
  assert.match(sayLeftOut([{ why: 'clash', text: file }]), /^1 file has a name too much like another/);
});

test('what an address would mend is a tip, not a fault', () => {
  const [tip] = sortNotes([], [note('web hosts show 404.html at any address, so its links need whole addresses')]);
  assert.match(tip.heading, /^Tip: /);
  assert.match(tip.items[0].text, /this tip goes away\.$/);
  assert.doesNotMatch(tip.items[0].text, /fail|plain/);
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

test('every file from the site’s own folder is named', () => {
  const files = ['index.html', 'themes/t/style.css', 'images/b.png', 'assets/a.png', 'old/index.html', '.well-known/security.txt'];
  assert.deepEqual(ownFiles(files, [{ url: '', file: 'index.html' }]), ['.well-known/security.txt', 'assets/a.png', 'images/b.png', 'old/index.html']);
});

test('files that Alola made itself are not named as the owner’s', () => {
  const files = ['index.html', 'robots.txt', 'sitemap.xml', 'feed/index.html', 'assets/feed/index.html'];
  const pages = [{ url: '', file: 'index.html' }];
  assert.deepEqual(ownFiles(files, pages, ['robots.txt', 'sitemap.xml', 'feed/index.html']), ['assets/feed/index.html']);
  assert.deepEqual(ownFiles(files, pages, ['sitemap.xml', 'feed/index.html']), ['assets/feed/index.html', 'robots.txt']);
});

test('notes on sitemaps and feeds are in plain words, without the options of the command', () => {
  const groups = sortNotes([], [
    note("robots.txt, sitemap.xml: left out, as they need whole addresses, and the address of the new site isn't known (hint: give it with --address)"),
    note("robots.txt only counts in the top folder of a host, and the address of the new site is a folder below. Search engines don't look for it there"),
    note('the sitemap has no pages, as each page asks to be left out or can\'t be shown. Search engines may take an empty sitemap for a fault'),
    note('some rules of robots.txt start with the site\'s old folder /my pico/, and do nothing at the new address (hint: change them in the setting "PicoRobots"): /pico/a, /pico/b'),
    note('the sitemap leaves out %base_url%/x, which the setting "PicoRobots" names, as visitors can\'t get it here'),
  ]);
  const texts = groups.flatMap(({ items }) => items.map(({ text }) => text));
  assert.deepEqual(groups.map(({ heading }) => heading), ['Links that lead nowhere', 'Also', 'Tip: fill in the address of your site']);
  assert.match(texts[0], /leaves them out: %base_url%\/x$/);
  assert.match(texts[1], /^The sitemap has no pages/);
  assert.match(texts[2], /whole address of the site: robots\.txt, sitemap\.xml\. Fill it in at the start/);
  assert.match(texts[3], /only look for robots\.txt in the top folder/);
  assert.match(texts[4], /start with \/my pico\/, where your site was before.*: \/pico\/a, \/pico\/b$/);
  assert.ok(texts.every((text) => !text.includes('--')));
});

test('folders with a page of their own have plain words', () => {
  const shadowed = { ...page('cv', 'content/cv.md: the site has a file or folder with the address of this page, so visitors see cv/index.html there'), why: 'no-address' };
  const from = 'it is linked from /';
  const groups = sortNotes([shadowed], [
    note(`photos is a folder without an index.html, but ${from}. A web server has nothing to show there, and Alola doesn't make a list of its files`, 'left-out'),
    note("both/index.php is left out, as it is PHP. Links to the folder lead to both/index.html: check that Pico's web server sends that one too", 'php'),
    note("tool/index.php can't work on a static site, as it is PHP. So the address has the page content/tool.md, which Pico's web server doesn't show", 'php'),
    note('some web hosts only send an index.html for the address of a folder, and not these: talks/index.htm'),
  ]);
  const texts = (heading) => groups.find((group) => group.heading === heading).items.map((item) => item.text);
  assert.match(texts('Pages left out')[0], /visitors see “cv\/index\.html” there and not this page/);
  const [photos] = texts('Links that lead nowhere');
  assert.match(photos, /the folder “photos”, but it has no index\.html/);
  const [both, tool] = texts('PHP isn’t run');
  assert.match(both, /^“both\/index\.php” is left out, .* lead to “both\/index\.html”/);
  assert.match(tool, /shows the page “content\/tool\.md” instead/);
  assert.match(texts('Also')[0], /not these: talks\/index\.htm\./);
});

test('what a link to a folder can lead to has plain words', () => {
  const page = (text) => ({ what: 'cv', why: 'no-address', text, file: 'content/cv.md', line: null });
  const from = 'it is linked from /';
  const groups = sortNotes([
    page('the site has a file or folder with the address of this page, so visitors see cv/index.html there. Pico also shows the page at ?cv, and that is lost'),
  ], [
    note('CV isn\'t there, but cv is, and most web servers tell capitals from small letters. It is linked from / (hint: change the link)'),
    note(`shop is a folder without an index.html, but ${from}. A web server has nothing to show there, and Alola doesn't make a list of its files (hint: rename shop/Index.HTML, as its name has to be in small letters)`, 'left-out'),
  ]);
  const texts = (heading) => groups.find((group) => group.heading === heading).items.map((item) => item.text);
  const [lost] = texts('Pages left out');
  assert.match(lost, /at “\?cv”, and the zip can’t\.$/);
  const [capital, shop] = texts('Links that lead nowhere');
  assert.match(capital, /link to “CV”, but the name is “cv”/);
  assert.match(shop, /Rename “shop\/Index\.HTML”/);
});

test('a large list for the search has plain words', () => {
  const [group] = sortNotes([], [note("the list for the search, search/alola-search.json, has 2.1 MB. A visitor's browser loads it for the first search.")]);
  assert.equal(group.heading, 'Also');
  assert.match(group.items[0].text, /“search\/alola-search\.json”, .* It has 2\.1 MB/);
});

test('what the page never reads isn’t said to be missing', () => {
  const [{ items }] = sortNotes([], [note("lib/a.js isn't there, but it is linked from about")]);
  assert.match(items[0].text, /doesn’t read the folder “lib”/);
});
