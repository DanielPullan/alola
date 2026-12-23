// The engine writes its notes for a terminal. Here they are put in order and,
// where they are common, in words for the owner of a site. What the engine
// said itself stays with each as the detail.

const named = (name) => `“${name}”`;

/// Why a page was left out. The first that fits is taken.
const SKIPPED = [
  [/the theme has no template "([^"]+?)(?:\.twig)?"/, (_, name) => `The template ${named(name)} isn’t in the theme.`],
  [/^its file (.+) would have the same name as/, (_, file) => `Its file would be ${named(file)}, but that is the name of another page’s file. Pico shows both. Give this page another name to get it in the zip.`],
  [/^this system takes (?:its name|the name of its file) for that of another/, () => 'Its name is too much like another one. Give it another name to get it in the zip.'],
  [/only the 404 page of the whole site/, () => 'Only the 404 page of the whole site is used, as web hosts know no other.'],
  [/the site has a folder with the address of this page, so visitors see (.+?) there(?:\. Pico also shows the page at (\S+), and that is lost)?$/, (_, file, lost) => `The site has a folder with the same address, so visitors see ${named(file)} there and not this page, as with Pico.${lost ? ` Pico also shows the page at ${named(lost)}, and the zip can’t.` : ''}`],
  [/the site has the folder (.+?) with the address of this page, .* in the export either, as (.*)$/s, (_, folder, why) => `The site has the folder ${named(folder)} with the same address, so visitors don’t see this page in Pico either. The page of that folder isn’t in the zip, as ${why}.`],
  [/another page or a folder has the address/, () => 'Another page or folder has the same address, so visitors don’t see this one in Pico either.'],
  [/invalid YAML/, () => 'There is a mistake in the settings at the top of the page.'],
  [/the (?:tag|filter|function|test) `?"?(\w+)"?`? is not supported/, (_, name) => `The template uses ${named(name)}, which Alola doesn’t know yet.`],
];

/// All other notes: what they look like, their group, and the plain words.
const NOTES = [
  [/^The draft .* its title may show/, 'dead', () => 'A draft isn’t in the zip, but its title may still be in a list, with a link that leads nowhere.'],
  [/^The page .*, as the site's \.htaccess closes it, but its title or description may show/, 'dead', () => 'A page that your .htaccess closes may still be in a list, with a link that leads nowhere. Its title, its description or a part of its text can show there too.'],
  [/^The page .* its title may show/, 'dead', () => 'A page that couldn’t be made may still be in a list, with a link that leads nowhere.'],
  [/^(.+?) isn't there, but (.+?) is, and most web servers tell capitals/, 'dead', (_, link, real) => `There is a link to ${named(link)}, but the name is ${named(real)}. Most web hosts tell capitals from small letters, so change the link.`],
  [/^(.+?) may not be public, but it is linked from .*? address with (.*)\. (\S.*?) goes along all the same/s, 'public', (_, folder, rule, file) => `${named(file)} is in the zip, as there is a link to it. But a rule in your .htaccess may close ${named(folder)}: ${rule}`],
  [/^(.+?) is a folder without a page of its own, but it is linked from .*? doesn't name (.*)$/s, 'dead', (_, folder, file) => `There is a link to the folder ${named(folder)}, but a DirectoryIndex in an .htaccess doesn’t name ${file}, so there is nothing to show.`],
  [/^taken although no page of Pico links to them, as other files of the site do: (.*): check/s, 'public', (_, files) => `These are in the zip, as your own HTML files link to them, step by step: ${files}`],
  [/^(.+?) is a folder without an index\.html, .*\(hint: rename (.+?), as/s, 'dead', (_, folder, file) => `There is a link to the folder ${named(folder)}, but it has no index.html. Rename ${named(file)}, as its name has to be in small letters.`],
  [/^(.+?) is a folder without an index\.html, but it is linked from/, 'dead', (_, folder) => `There is a link to the folder ${named(folder)}, but it has no index.html, so there is nothing to show.`],
  [/^(.+?) is left out, but it is linked from .*? The site's \.htaccess (?:closes|may close) its address with (.*)$/s, 'dead', (_, folder, rule) => `${named(folder)} is left out, but there is a link to it. A rule in your .htaccess closes it, or may do so: ${rule}`],
  [/^(.+?) is left out, as it is PHP\. Links to the folder lead to (.+?): check/, 'php', (_, script, file) => `${named(script)} is left out, as Alola doesn’t run PHP. Links to its folder lead to ${named(file)}. Check that this is what your site shows there now.`],
  [/^(.+?) can't work on a static site, as it is PHP\. So the address has the page (.+?), which/, 'php', (_, script, page) => `${named(script)} is left out, as Alola doesn’t run PHP. Its address shows the page ${named(page)} instead, which your site doesn’t show now.`],
  [/^some web hosts only send an index\.html .*: (.*)$/s, 'other', (_, files) => `Some web hosts only show an index.html when a link leads to its folder, and not these: ${files}. Try those links after you have put the site online.`],
  [/^(.+?) isn't there, but it is linked from/, 'dead', (_, link) => `${named(link)} doesn’t exist, but there is a link to it.`],
  [/^(.+?) is left out, but it is linked from .*content folder/s, 'dead', (_, file) => `${named(file)} is left out, but there is a link to it. Pico keeps files in the content folder private. If it may be public, move it to “assets” and change the link.`],
  [/^(.+?) is left out, but it is linked from/, 'dead', (_, file) => `${named(file)} is left out as private, but there is a link to it. If it may be public, move it to “assets” under another name and change the link.`],
  [/more links to (?:what isn't in the export|folders that show nothing)/, 'dead'],
  [/more links with other capitals/, 'dead'],
  [/^taken from the site's own folder: (.*): check/s, 'public', (_, files) => `These are in the zip, as they are in the site’s own folder: ${files}`],
  [/^left out, as they can't be read: (.*)$/s, 'left-out', (_, files) => `These couldn’t be read, so they aren’t in the zip: ${files}`],
  [/^linked, but left out from the site's own folder/, 'dead', () => 'These are left out as they may be private, but there are links to them. If one may be public, move it to “assets” and change the link.'],
  [/^left out from the site's own folder, as/, 'left-out', () => 'These are in the site’s own folder but not in the zip, as they may be private or nothing links to them.'],
  [/^the front page couldn't be made/, 'skipped', () => 'The front page couldn’t be made, so the zip has no index.html at the top.'],
  [/^the site's \.htaccess may keep something private, and Alola can't tell what: (.*)\. So files of.*?( An export has no password.*)?$/s, 'public', (_, rules, open) => `The site’s .htaccess may keep something private, but Alola can’t tell what: ${rules}. So files in the site’s own folder that it could close are only in the zip if a page links to them. These are in the zip all the same: the files in “assets” and the theme, linked files, and all pages that no clear rule closes.${open ? ' The zip has no password, so everybody can see all of it.' : ''} Check all files in the zip.`],
  [/^the site's \.htaccess closes the front page with (.*), so the export/s, 'closed', (_, rule) => `Your .htaccess closes the front page, so the zip has no index.html at the top. The rule is: ${rule}`],
  [/^the site's \.htaccess has rules/, 'public', () => 'The site’s .htaccess has rules of its own. A static site may not follow them, so check whether they keep something private.'],
  [/^unknown setting "([^"]+)"/, 'settings', (_, name) => name],
  [/^cannot read the date "([^"]*)"/, 'dates', (_, date) => `The date ${named(date)} can’t be read, so the page counts as one without a date.`],
  [/^to Pico the date "([^"]*)" is another day: .*\(hint: write it like (.*)\)/s, 'dates', (_, date, better) => `Pico takes the date ${named(date)} for another day, one that changes with the clock. Write it like ${better}.`],
  [/^search engines, feeds and links for sharing want whole addresses/, 'address', () => 'Search engines, feeds and links for sharing need the whole address of the site. Fill it in at the start and make the zip again, and they get it.'],
  [/^web hosts show 404\.html at any address/, 'address', () => 'Your 404 page can look right at every address, also inside folders. Fill in the address of the site at the start and make the zip again, and this tip goes away.'],
  [/^(.*): left out, as they need whole addresses/s, 'address', (_, files) => `The zip lacks these, as they need the whole address of the site: ${files}. Fill it in at the start and make the zip again, and they are in it.`],
  [/^robots\.txt only counts in the top folder of a host/, 'address', () => 'Search engines only look for robots.txt in the top folder of an address, and your site is in a folder below. If the top folder is yours too, put its rules there.'],
  [/^some rules of robots\.txt start with the site's old folder (.+?), and do nothing .*?\): (.*)/s, 'address', (_, folder, rules) => `Some rules of robots.txt start with ${folder}, where your site was before. They do nothing at the new address, so change them in the settings of PicoRobots: ${rules}`],
  [/^the sitemap leaves out (.*), which the setting "PicoRobots" names/s, 'dead', (_, links) => `The settings of PicoRobots name addresses where visitors get nothing, so the sitemap leaves them out: ${links}`],
  [/^a template looks at what follows a `\?`/, 'query', () => 'A template looks at what comes after a “?” in the address, as for a search or older posts. A static site always shows the page as it is without.'],
  [/^the link .* leads to the page, but the part after/, 'query', () => 'The part of a link after its “?” does nothing on a static site. The link still opens its page.'],
];

/// The group for each reason that isn't a fault. `hidden-name` is a `_` in front.
const NO_FAULT = { closed: 'closed', 'hidden-name': 'drafts', 'error-page': 'unused', 'no-address': 'unused' };

/// The template that a page asks for and the theme lacks, or ''. Only the
/// page's own choice counts, for which the engine names the page and tries two
/// endings. A real fault is a template that lacks a part, a theme without
/// `index`, which pages get without asking, and a site without its front page.
function lackedTemplate({ what, why, text = '', file = '', line = null }) {
  if (why !== 'error' || what === '/' || line !== null || !/^content\//.test(file ?? '')) return '';
  const name = /^the theme has no template "([^"]+)\.twig" or "[^"]+\.html"$/.exec(text)?.[1] ?? '';
  return name === 'index' ? '' : name;
}

/// The group for something that was left out. A clash is a real fault, as Pico
/// shows both. It can be about a file that is no page.
function groupOf(item) {
  if (item.why === 'clash' && /^this system takes its name/.test(item.text)) return 'left-out';
  return NO_FAULT[item.why] ?? (lackedTemplate(item) ? 'no-template' : 'skipped');
}

/// The rule that closes a page, from the engine's words.
function closingRule(text) {
  const rule = /^the site's \.htaccess closes this page with (.*)$/s.exec(text)?.[1];
  return rule ? ` The rule is: ${rule}` : '';
}

const GROUPS = [
  ['dead', 'Links that lead nowhere'],
  ['public', 'Check these are meant to be public'],
  ['skipped', 'Pages that couldn’t be made'],
  ['closed', 'Pages that your .htaccess closes'],
  ['no-template', 'Pages whose template isn’t there'],
  ['unused', 'Pages left out'],
  ['left-out', 'Files left out'],
  ['form', 'Forms need a server'],
  ['query', 'Addresses with a question mark'],
  ['plugin', 'Plugins aren’t run'],
  ['php', 'PHP isn’t run'],
  ['dates', 'Dates'],
  ['markdown', 'Markdown to look at'],
  ['other', 'Also'],
  ['drafts', 'Drafts, left out as Pico does'],
  ['address', 'Tip: fill in the address of your site'],
];

/// `{ heading, items }` for each group that has any, the most pressing first.
/// An item has `text`, the `files` it is about and `details`, the engine's own
/// words where they differ. `isFolded` is for what hardly ever matters.
export function sortNotes(skipped, notes) {
  const found = new Map([...GROUPS, ['settings']].map(([group]) => [group, new Map()]));
  const add = (group, plain, note, own) => {
    const items = found.get(group);
    const text = plain === undefined ? sentence(own) : plain;
    if (!items.has(text)) items.set(text, { text, files: [], details: [] });
    const item = items.get(text);
    for (const file of note.files) if (!item.files.includes(file)) item.files.push(file);
    if (plain !== undefined && !item.details.includes(own)) item.details.push(own);
  };

  const said = new Set();
  for (const page of skipped) {
    const own = page.text || page.why;
    said.add(`${page.file}\n${own}`);
    const group = groupOf(page);
    const plain = {
      closed: () => `These aren’t in the zip, as a rule in your .htaccess closes their addresses.${closingRule(own)}`,
      drafts: () => 'Their names, or those of their folders, start with “_”.',
      'no-template': () => `The theme has no template ${named(lackedTemplate(page))}, so Pico can’t show these either. Some people hide drafts this way. If you don’t, look whether the name is misspelt.`,
    }[group];
    add(group, plain ? plain() : inWords(SKIPPED, own), withFiles({ ...page, text: own, file: page.file || page.what }), own);
  }
  for (const given of notes.flatMap(apart)) {
    // A page's fault can be told twice, once with the page.
    if (said.has(`${given.file}\n${given.text}`)) continue;
    const note = withFiles(given);
    const rule = NOTES.find(([pattern]) => pattern.test(note.text));
    const group = rule?.[1] ?? (found.has(note.kind) ? note.kind : 'other');
    add(group, rule?.[2]?.(...rule[0].exec(note.text)), note, note.text);
  }

  const groups = GROUPS.map(([group, heading]) => ({ heading, items: [...found.get(group).values()] }));
  const settings = [...found.get('settings').values()];
  if (settings.length > 0) {
    groups.push({
      heading: 'Settings that Alola doesn’t know',
      isFolded: true,
      items: [
        {
          text: `They may be for a plugin or the theme, and the theme can still use them: ${settings.map((item) => item.text).join(', ')}`,
          files: [...new Set(settings.flatMap((item) => item.files))],
          details: [],
        },
      ],
    });
  }
  return groups.filter(({ items }) => items.length > 0);
}

/// The note on files left out from the site's own folder has a list in it. The
/// linked ones are more pressing than the rest, so they get a note of their own.
function apart(note) {
  const found = /^left out from the site's own folder, as they may be private or nothing links to them: (.*?)(?: \(hint: [^()]*\))?$/s.exec(note.text);
  if (!found) return [note];
  const entries = found[1].split('; ');
  const isLinked = (entry) => / \(linked from .*\)$/s.test(entry);
  return [
    { ...note, text: "linked, but left out from the site's own folder", files: entries.filter(isLinked) },
    { ...note, text: "left out from the site's own folder, as they may be private or nothing links to them", files: entries.filter((entry) => !isLinked(entry)) },
  ].filter(({ files }) => files.length > 0);
}

/// What to say of what isn't in the zip: real faults first, and apart from
/// what may be left out on purpose.
export function sayLeftOut(skipped) {
  const number = (group) => skipped.filter((item) => groupOf(item) === group).length;
  const [failed, files, closed, lacking, others, drafts] = ['skipped', 'left-out', 'closed', 'no-template', 'unused', 'drafts'].map(number);
  const some = (number) => (number === 1 ? '1 page' : `${number.toLocaleString('en-GB')} pages`);
  return [
    failed > 0 ? `${some(failed)} couldn’t be made.` : '',
    files > 0 ? `${files === 1 ? '1 file has a name' : `${files.toLocaleString('en-GB')} files have names`} too much like another, so ${files === 1 ? 'it is' : 'they are'} left out.` : '',
    closed > 0 ? `${some(closed)} ${closed === 1 ? 'is' : 'are'} left out, as your .htaccess closes ${closed === 1 ? 'it' : 'them'}.` : '',
    lacking > 0 ? `${some(lacking)} ${lacking === 1 ? 'asks' : 'ask'} for a template that isn’t there, so ${lacking === 1 ? 'it is' : 'they are'} left out. Some people hide drafts this way.` : '',
    others > 0 ? `${some(others).replace(' ', failed + closed + lacking > 0 ? ' other ' : ' ')} ${others === 1 ? 'is' : 'are'} left out.` : '',
    drafts > 0 ? `${drafts === 1 ? '1 draft is' : `${drafts.toLocaleString('en-GB')} drafts are`} left out, as Pico does.` : '',
  ].filter(Boolean).join(' ');
}

/// Whether a page may be left out on purpose, by its name, its template or a rule.
export const isHidden = (page) => ['closed', 'drafts', 'no-template'].includes(groupOf(page));

/// The files in the zip that are no page and no part of a theme: they come from
/// the site's own folder, and their owner may not know of each. `others` are
/// those that Alola made itself, such as a sitemap.
export function ownFiles(files, pages, others = []) {
  const made = new Set([...pages.map((page) => page.file), ...others]);
  return files.filter((file) => !made.has(file) && !file.startsWith('themes/')).sort((a, b) => a.localeCompare(b));
}

/// Whether the site's own rules may close something that Alola can't name.
export const hasUnclearRules = (notes) => notes.some(({ text }) => /^the site's \.htaccess may keep something private/.test(text));

/// What to say if files of the theme are missing, as all pages may look wrong,
/// or ''. If they never were there, Pico lacks them too.
export function lacksTheme(notes) {
  const isLost = ({ kind, text, file }) =>
    /^left out, as they can't be read: (?:.*, )?themes\//s.test(text) || /^themes\/.* is left out, but it is linked from/s.test(text) || (kind === 'left-out' && file.startsWith('themes/'));
  if (notes.some(isLost)) return 'Some files of the theme are missing, so the pages may look wrong.';
  if (notes.some(({ text }) => /^themes\/.* isn't there, but it is linked from/s.test(text))) return 'Some files that the theme asks for don’t exist. Pico lacks them too.';
  return '';
}

/// The files that a note is about: its own, or those at its end, which the
/// engine writes as `(in 2 files: a.md, b.md)`.
function withFiles(note) {
  if (note.files) return note;
  const list = /\s*\(in \d+ files: (.*)\)$/s.exec(note.text);
  if (list) return { ...note, text: note.text.slice(0, list.index), files: list[1].split(', ') };
  const files = note.file ? [note.line ? `${note.file}, line ${note.line}` : note.file] : [];
  return { ...note, files };
}

function inWords(rules, text) {
  const rule = rules.find(([pattern]) => pattern.test(text));
  return rule && rule[1](...rule[0].exec(text));
}

/// With a capital, unless it starts with the name of a file.
function sentence(text) {
  const [first] = text.split(/\s/, 1);
  return /^[a-z][a-z']*,?$/.test(first) ? text[0].toUpperCase() + text.slice(1) : text;
}
