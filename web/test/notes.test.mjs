import assert from 'node:assert/strict';
import { test } from 'node:test';
import { isHidden, hasUnclearRules, lacksTheme, ownFiles, sayLeftOut, sortNotes } from '../src/notes.js';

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
    'Links that lead nowhere', 'Check these are meant to be public', 'Pages that couldn’t be made', 'Pages whose template isn’t there', 'Pages left out', 'Forms need a server', 'Dates', 'Also', 'Drafts, left out as Pico does', 'Settings that Alola doesn’t know',
  ]);
  assert.ok(groups.at(-1).isFolded);
  assert.match(groups.at(-1).items[0].text, /: motto, season$/);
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
  assert.match(group('Check these are meant to be public').items[0].text, /: images\/, robots\.txt$/);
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

test('files that Alola made itself are not named as the owner’s', () => {
  const files = ['index.html', 'robots.txt', 'sitemap.xml', 'feed/index.html', 'assets/feed/index.html'];
  const pages = [{ url: '', file: 'index.html' }];
  assert.deepEqual(ownFiles(files, pages, ['robots.txt', 'sitemap.xml', 'feed/index.html']), ['assets/feed/index.html']);
  assert.deepEqual(ownFiles(files, pages, ['sitemap.xml', 'feed/index.html']), ['assets/feed/index.html', 'robots.txt']);
});

test('a rule that Alola can’t judge is said in plain words', () => {
  const text =
    "the site's .htaccess may keep something private, and Alola can't tell what: RewriteCond %{REMOTE_ADDR} !^10\\.; RewriteRule ^x/ - [F]. So files of the site's own folder that this could close are only taken if a page links to them. Check that everything in the export may be public";
  const notes = [{ kind: 'left-out', file: '', line: null, text }];
  assert.ok(hasUnclearRules(notes));
  assert.ok(!hasUnclearRules([{ ...notes[0], text: "the site's .htaccess has rules that aren't Pico's" }]));
  const [group] = sortNotes([], notes);
  assert.equal(group.heading, 'Check these are meant to be public');
  assert.match(JSON.stringify(group.items), /can’t tell what: RewriteCond .* - \[F\]\. So files in the site’s own folder/);
});

const doubt = (more = '') =>
  `the site's .htaccess may keep something private, and Alola can't tell what: SomethingNew yes. So files of the site's own folder that this could close are only taken if a page links to them. Files in assets/ and the theme, linked files and all pages that no clear rule closes go along.${more} Check that everything in the export may be public`;

test('the note on unclear rules says what is in the zip all the same, and that a password is gone', () => {
  const say = (text) => sortNotes([], [note(text, 'left-out')])[0].items[0].text;
  assert.match(say(doubt()), /what: SomethingNew yes\. So .* all the same: the files in “assets” and the theme, linked files, and all pages/);
  assert.doesNotMatch(say(doubt()), /password/);
  assert.match(say(doubt(' An export has no password, and lets everybody in, also those that a line here keeps out.')), /what: SomethingNew yes\. So .* The zip has no password/);
  assert.ok(hasUnclearRules([note(doubt())]));
});

test('a page that the .htaccess closes is no fault', () => {
  const closed = (what) => ({ what, why: 'closed', file: `content/${what}.md`, line: null, text: "the site's .htaccess closes this page with RewriteRule ^intern(/|$) - [F]" });
  const both = [closed('intern/index'), closed('intern/deep')];
  const [group] = sortNotes(both, []);
  assert.equal(group.heading, 'Pages that your .htaccess closes');
  assert.equal(group.items.length, 1);
  assert.match(group.items[0].text, /^These aren’t in the zip, as a rule in your \.htaccess closes their addresses\./);
  assert.match(group.items[0].text, /The rule is: RewriteRule \^intern\(\/\|\$\) - \[F\]$/);
  assert.deepEqual(group.items[0].files, ['content/intern/index.md', 'content/intern/deep.md']);
  assert.equal(sayLeftOut(both), '2 pages are left out, as your .htaccess closes them.');
  assert.equal(sayLeftOut([...skipped.slice(3, 4), both[0], ...skipped.slice(5)]), '1 page couldn’t be made. 1 page is left out, as your .htaccess closes it. 1 other page is left out.');
  assert.ok(isHidden(both[0]));
});

test('links to a closed page and a closed front page are in plain words', () => {
  const [dead] = sortNotes([], [note("The page content/intern/deep.md isn't in the export, as the site's .htaccess closes it, but its title or description may show, with a dead link, on: /", 'left-out')]);
  assert.equal(dead.heading, 'Links that lead nowhere');
  assert.match(dead.items[0].text, /^A page that your \.htaccess closes may still be in a list, .*its description/);
  const [front] = sortNotes([], [note("the site's .htaccess closes the front page with RewriteRule ^$ - [F], so the export has no index.html at the top", 'left-out')]);
  assert.equal(front.heading, 'Pages that your .htaccess closes');
  assert.match(front.items[0].text, /The rule is: RewriteRule \^\$ - \[F\]$/);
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
  const shadowed = { ...page('cv', 'content/cv.md: the site has a folder with the address of this page, so visitors see cv/index.html there'), why: 'no-address' };
  const from = 'it is linked from /';
  const rule = 'RewriteRule ^club/?$ - [F]';
  const groups = sortNotes([shadowed], [
    note(`photos is a folder without an index.html, but ${from}. A web server has nothing to show there, and Alola doesn't make a list of its files`, 'left-out'),
    note(`club/ is left out, but ${from}. The site's .htaccess closes its address with ${rule}`, 'left-out'),
    note("both/index.php is left out, as it is PHP. Links to the folder lead to both/index.html: check that Pico's web server sends that one too", 'php'),
    note("tool/index.php can't work on a static site, as it is PHP. So the address has the page content/tool.md, which Pico's web server doesn't show", 'php'),
    note('some web hosts only send an index.html for the address of a folder, and not these: talks/index.htm'),
  ]);
  const texts = (heading) => groups.find((group) => group.heading === heading).items.map((item) => item.text);
  assert.match(texts('Pages left out')[0], /visitors see “cv\/index\.html” there and not this page/);
  const [photos, club] = texts('Links that lead nowhere');
  assert.match(photos, /the folder “photos”, but it has no index\.html/);
  assert.ok(club.startsWith('“club/” is left out') && club.endsWith(rule), club);
  const [both, tool] = texts('PHP isn’t run');
  assert.match(both, /^“both\/index\.php” is left out, .* lead to “both\/index\.html”/);
  assert.match(tool, /shows the page “content\/tool\.md” instead/);
  assert.match(texts('Also')[0], /not these: talks\/index\.htm\./);
});

test('what a link to a folder can lead to has plain words', () => {
  const page = (text) => ({ what: 'cv', why: 'no-address', text, file: 'content/cv.md', line: null });
  const from = 'it is linked from /';
  const groups = sortNotes([
    page('the site has a folder with the address of this page, so visitors see cv/index.html there. Pico also shows the page at ?cv, and that is lost'),
    page("the site has the folder cv/ with the address of this page, so visitors don't get the page. The folder's own page isn't in the export either, as the site's .htaccess may close its address with SomethingNew yes"),
  ], [
    note('CV isn\'t there, but cv is, and most web servers tell capitals from small letters. It is linked from / (hint: change the link)'),
    note(`cv/ may not be public, but ${from}. The site's .htaccess may close its address with RewriteRule ^cv/?$ - [F]. cv/index.html goes along all the same, as something links to it by its name, and web hosts send it for the folder too`, 'left-out'),
    note(`old is a folder without a page of its own, but ${from}. A DirectoryIndex in an .htaccess doesn't name old/index.html`, 'left-out'),
    note(`shop is a folder without an index.html, but ${from}. A web server has nothing to show there, and Alola doesn't make a list of its files (hint: rename shop/Index.HTML, as its name has to be in small letters)`, 'left-out'),
    note('taken although no page of Pico links to them, as other files of the site do: cv/a.pdf (linked from cv/index.html): check that they may be public', 'left-out'),
  ]);
  const texts = (heading) => groups.find((group) => group.heading === heading).items.map((item) => item.text);
  const [lost, neither] = texts('Pages left out');
  assert.match(lost, /at “\?cv”, and the zip can’t\.$/);
  assert.match(neither, /“cv\/” with the same address.* may close its address with SomethingNew yes\.$/);
  const [capital, old, shop] = texts('Links that lead nowhere');
  assert.match(capital, /link to “CV”, but the name is “cv”/);
  assert.match(old, /doesn’t name old\/index\.html/);
  assert.match(shop, /Rename “shop\/Index\.HTML”/);
  const [doubt, through] = texts('Check these are meant to be public');
  assert.match(doubt, /^“cv\/index\.html” is in the zip.* may close “cv\/”: RewriteRule \^cv\/\?\$ - \[F\]$/);
  assert.match(through, /step by step: cv\/a\.pdf \(linked from cv\/index\.html\)$/);
});
