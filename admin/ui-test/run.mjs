// The tests of the page: node admin/ui-test/run.mjs [part of a name]. With SHOTS=folder it also takes pictures.
import fs from 'node:fs';
import assert from 'node:assert/strict';
import { chrome, wait } from './chrome.mjs';
import { start } from './server.mjs';
import { GREEDY, focusStays } from './focus.mjs';

const UI = new URL('../ui/', import.meta.url), only = process.argv[2] || '', tests = [], CMD = process.platform === 'darwin' ? 4 : 2;
const test = (name, f, given) => tests.push({ name, f, given });
const src = f => fs.readFileSync(new URL(f, UI), 'utf8'), scripts = fs.readdirSync(UI).filter(f => f.endsWith('.js'));

/* ---------- Without a browser ---------- */
const quick = {
  'nothing turns a string into HTML or code, and nothing comes from elsewhere'() {
    for (const f of scripts) assert.doesNotMatch(src(f), /innerHTML|outerHTML|insertAdjacentHTML|document\.write|\beval\(|new Function|srcdoc|setAttribute\('style'|DOMParser|createContextualFragment/, f);
    const html = src('index.html'); assert.doesNotMatch(html, /<style|style=|\son\w+=|<script(?![^>]*src=)/); assert.doesNotMatch(html + src('app.css'), /https?:\/\/(?!www\.w3\.org)/);
  },
  async 'a number of one has words of its own'() {
    const { W } = await import(new URL('words.js', UI)), said = [], ask = (o, at) => { for (const [k, v] of Object.entries(o || {})) { if (typeof v === 'function') said.push([at + k, String(v(1, 1))]); else if (typeof v === 'object') ask(v, at + k + '.'); } }; ask(W, '');
    assert.ok(said.length > 15); for (const [k, t] of said) assert.doesNotMatch(t, /\b(1|one) more that fill\b|\b1 (\w+ )?(files|things|pictures|matches|notes|pages|changes)\b|\bAll 1\b/i, `${k}: ${t}`);
  },
  async 'every text is used, and every text that is used is there'() {
    const { W } = await import(new URL('words.js', UI)), all = scripts.filter(f => f !== 'words.js').map(src).join('\n'), have = new Set(), missing = [];
    const text = (o, at) => { for (const [k, v] of Object.entries(o)) { if (typeof v === 'string') { assert.doesNotMatch(v, /!(?!\[)/, `${at}.${k} has an exclamation mark`); assert.doesNotMatch(v, /'/, `${at}.${k} has a straight apostrophe`); } have.add(k); if (v && typeof v === 'object' && !Array.isArray(v)) text(v, `${at}.${k}`); } }; text(W, 'W');
    for (const m of all.matchAll(/\bW\.(\w+)\.(\w+)/g)) if (!W[m[1]] || !(m[2] in W[m[1]])) missing.push(m[0]);
    assert.deepEqual(missing, []);
    for (const f of scripts) { const top = /const (?:w|x|m|d|s|l|k|b|c) = W\.(\w+)/g; for (const m of src(f).matchAll(top)) assert.ok(W[m[1]], `${f}: W.${m[1]}`); }
    const unused = []; for (const [a, o] of Object.entries(W)) for (const k of Object.keys(o)) if (!new RegExp(`(?:\\.|\\[')${k}\\b`).test(all) && !['tools', 'bar', 'folders', 'state', 'offers'].includes(a)) unused.push(a + '.' + k); assert.deepEqual(unused, []);
  },
  'the colours have enough contrast, in light and in dark'() {
    const css = src('app.css'), read = s => Object.fromEntries([...s.matchAll(/--([\w-]+):(#[0-9a-f]{3,6})/gi)].map(m => [m[1], m[2].length === 4 ? '#' + [...m[2].slice(1)].map(c => c + c).join('') : m[2]]));
    const lum = c => [1, 3, 5].map(i => parseInt(c.slice(i, i + 2), 16) / 255).map(v => v <= .03928 ? v / 12.92 : ((v + .055) / 1.055) ** 2.4).reduce((s, v, i) => s + v * [.2126, .7152, .0722][i], 0), ratio = (a, b) => { const [x, y] = [lum(a), lum(b)].sort((p, q) => q - p); return (x + .05) / (y + .05); };
    const light = read(css.slice(0, css.indexOf(':root[data-mode=dark]'))), dark = { ...light, ...read(css.slice(css.indexOf(':root[data-mode=dark]'), css.indexOf('*{box-sizing'))) };
    for (const [n, c] of [['light', light], ['dark', dark]]) for (const [a, ...on] of [['ink', 'shore', 'water', 'raise', 'tint', 'warn-bg', 'add', 'del'], ['soft', 'shore', 'water', 'raise', 'tint'], ['mark', 'shore', 'water', 'raise'], ['deep', 'shore', 'water'], ['warn', 'shore', 'warn-bg', 'raise'], ['on-mark', 'mark'], ['shore', 'ink', 'deep']]) for (const b of on) assert.ok(ratio(c[a], c[b]) >= 4.5, `${n}: ${a} on ${b} is ${ratio(c[a], c[b]).toFixed(2)}`);
  },
};

/* ---------- In Chrome ---------- */
const FOG = 'blog/_three-days-of-fog.md', body = "document.querySelector('#txt').value", h1 = "document.querySelector('h1')?.textContent", text = "document.querySelector('#app').innerText";
const nav = (p, to) => p.eval(`void (location.hash = '#/${to}')`);
const openFog = async p => { await nav(p, 'write/' + FOG); await p.until("document.querySelector('#txt') && document.querySelector('#where').textContent"); };
const typeAtEnd = async (p, t) => { await p.eval("(() => { const t = document.querySelector('#txt'); t.focus(); t.setSelectionRange(t.value.length, t.value.length); })()"); await p.type(t); };

test('list: states, tags, search in texts, bin and undo', async (p, T) => {
  await p.until(`${h1} === 'Three days of fog'`); assert.equal(await p.eval('location.hash'), '#/writing', 'the secret has left the address');
  const t = await p.eval(text); for (const x of ['Publish 2 changes', 'Saved here, goes out when you publish', 'Saved here. Online is still the older one', 'Archived (1)', 'Bin (0)', 'whether', 'Carry on writing']) assert.ok(t.includes(x), x);
  await p.set('#q', 'apology'); await p.until(`${text}.includes('5 matches')`); assert.equal(await p.eval("document.querySelectorAll('#res mark').length"), 5); await p.click('text=Show everything again');
  await p.eval("[...document.querySelectorAll('.icon[aria-label=\"More for Late summer\"]')][0].click()"); await p.click('text=Move to the bin'); await p.until("document.querySelector('#toast').textContent.includes('is in the bin')");
  assert.ok(!T.files.has('blog/late-summer.md')); await p.click('text=Undo'); await p.until(`${text}.includes('Late summer')`); assert.ok(T.files.has('blog/late-summer.md'));
});
test('writing: typing, safety copy, save with the keyboard, state and address', async (p, T) => {
  await openFog(p); assert.equal(await p.eval("document.activeElement.id"), 'txt'); await typeAtEnd(p, ' we had seen it.');
  assert.match(await p.eval("document.querySelector('#where').textContent"), /not saved yet/); for (let i = 0; !T.safety.has(FOG); i++) { assert.ok(i < 250); await wait(30); }
  assert.ok(T.safety.get(FOG).text.endsWith('we had seen it.')); assert.ok(!T.files.get(FOG).text.includes('seen it'), 'the file is as it was');
  await p.key('s', { mod: CMD }); await p.until("document.querySelector('#where').textContent.startsWith('Saved today')"); assert.ok(T.files.get(FOG).text.endsWith('we had seen it.')); assert.ok(!T.safety.has(FOG)); assert.ok(T.files.get(FOG).text.includes('Tide: 1.2\nShadow: kettle'), 'other lines stay');
  await p.set('#ttl', 'Four days: "of" fog'); await p.click('#stb'); await p.click('text=Ready for readers'); await p.key('Escape'); await p.click('#detb'); await p.set('#fa', 'Four Days'); await p.click('#svb');
  await p.until("location.hash.endsWith('blog/four-days.md')"); const f = T.files.get('blog/four-days.md'); assert.ok(f.text.includes('Title: "Four days: \\"of\\" fog"') || f.text.includes('Title: Four days: "of" fog') || /Title: ".*fog/.test(f.text), f.text.slice(0, 80)); assert.ok(!T.files.has(FOG));
  await p.until("document.querySelector('#where').textContent.includes('Not online')");
});
test('writing: a new post makes a file with the first words, and takes its name from the title', async (p, T) => {
  const n = T.files.size; await p.click('text=New post'); await p.until("document.querySelector('#ttl')"); await wait(1200); assert.equal(T.files.size, n, 'nothing is made before a word is written');
  await p.type('Bo'); await p.click('#detb'); await p.set('#ft', 'boats, wood'); await p.eval("document.querySelector('#ttl').focus()"); await wait(1300); await p.type('ats'); await p.click('#txt'); await p.type('They float.'); await p.key('s', { mod: CMD }); await p.until("location.hash.endsWith('blog/_boats.md') && document.querySelector('#where').textContent.startsWith('Saved')"); assert.equal(T.files.get('blog/_boats.md').text, `---\nTitle: Boats\nDate: ${T.day()}\nTemplate: post\nTags: boats, wood\n---\n\nThey float.`); assert.equal(T.files.size, n + 1);
});
test('writing: the button says Saved until something changes again', async (p, T) => {
  const says = t => p.until(`document.querySelector('#svb').textContent === '${t}'`);
  await openFog(p); await says('Saved'); await typeAtEnd(p, ' ONE'); await says('Save'); await p.click('#svb'); await says('Saved'); assert.ok(T.files.get(FOG).text.endsWith(' ONE'));
  await p.set('#ttl', 'Another title'); await says('Save'); await p.key('s', { mod: CMD }); await says('Saved');
  await p.click('#stb'); await p.click('text=Ready for readers'); await p.key('Escape'); await says('Save'); await p.click('#svb'); await says('Saved');
  await nav(p, 'writing'); await p.until("document.querySelector('.lead')"); await p.click('text=New post'); await p.until("document.querySelector('#svb')"); await says('Save');
});
test('writing: leaving with unsaved text asks, keeps a copy, and offers it', async (p, T) => {
  await openFog(p); await typeAtEnd(p, ' EXTRA'); await p.click('.back'); await p.until("document.querySelector('dialog').open"); await p.click('text=Stay here'); assert.ok((await p.eval(body)).endsWith('EXTRA'));
  await p.click('.back'); await p.click('text=Leave without saving'); await p.until("document.querySelector('.lead')"); assert.ok(T.safety.get(FOG).text.endsWith('EXTRA')); assert.ok((await p.eval(text)).includes('weren’t saved'));
  await openFog(p); await p.until("document.querySelector('#band').textContent.includes('weren’t saved')"); assert.ok(!(await p.eval(body)).endsWith('EXTRA')); await p.click('text=See what is different'); await p.until("document.querySelector('.lines .add')"); await p.key('Escape');
  await p.click('text=Bring them back'); await p.until(`${body}.endsWith('EXTRA')`); await p.key('s', { mod: CMD }); await p.until("document.querySelector('#where').textContent.startsWith('Saved')"); assert.ok(T.files.get(FOG).text.endsWith('EXTRA'));
});
test('writing: typing over an offered copy puts that copy into the bin first', async (p, T) => {
  T.safety.set(FOG, { text: T.files.get(FOG).text + ' OLDER', seen: 'x', at: Date.now() / 1000 }); await openFog(p); await typeAtEnd(p, ' NEWER');
  for (let i = 0; !T.safety.get(FOG)?.text.endsWith('NEWER'); i++) { assert.ok(i < 250); await wait(30); } assert.ok(T.bin.some(b => b.text.endsWith('OLDER')));
});
for (const [how, button] of [['mine', 'Keep the one here'], ['file', 'Take the one in the file'], ['both', 'Keep both, as two drafts']]) test(`writing: the file changed elsewhere, ${how}`, async (p, T) => {
  await openFog(p); await typeAtEnd(p, ' MINE'); T.files.set(FOG, { text: T.files.get(FOG).text + ' THEIRS', modified: Date.now() / 1000 }); await p.key('s', { mod: CMD });
  await p.until("document.querySelector('#band').textContent.includes('Another program changed')"); assert.ok((await p.eval(body)).endsWith('MINE')); assert.ok(T.files.get(FOG).text.endsWith('THEIRS')); await p.click('text=Compare the two'); await p.until("document.querySelector('.diff')");
  await p.click('text=' + button); await p.until("!document.querySelector('dialog').open && !document.querySelector('#band').textContent"); await p.until("document.querySelector('#where').textContent.startsWith('Saved')");
  assert.ok(T.files.get(FOG).text.endsWith(how === 'file' ? 'THEIRS' : 'MINE')); const other = how === 'file' ? 'MINE' : 'THEIRS'; if (how === 'both') assert.ok([...T.files.values()].some(f => f.text.endsWith(other))); else assert.ok(T.bin.some(b => b.text.endsWith(other)));
});
test('writing: a save that fails, a stopped program and a file that is gone lose nothing', async (p, T) => {
  await openFog(p); await typeAtEnd(p, ' ONE'); T.failNext = ['PUT page', 507, 'The disk is full.', 'Make some room.']; await p.key('s', { mod: CMD }); await p.until("document.querySelector('#band').textContent.includes('The disk is full. Make some room.')"); assert.ok((await p.eval(body)).endsWith('ONE'));
  await p.click('text=Try again'); await p.until("document.querySelector('#where').textContent.startsWith('Saved')"); T.files.delete(FOG); await typeAtEnd(p, ' TWO'); await p.key('s', { mod: CMD }); await p.until("document.querySelector('#band').textContent.includes('isn’t there any more')"); await p.click('text=Make the file again');
  for (let i = 0; ![...T.files.values()].some(f => f.text.endsWith('ONE TWO')); i++) { assert.ok(i < 250); await wait(30); } await p.until("document.querySelector('#where').textContent.startsWith('Saved')");
  await typeAtEnd(p, ' THREE'); T.close(); await p.key('s', { mod: CMD }); await p.until("document.querySelector('#stopped').textContent.includes('isn’t running any more')"); assert.ok((await p.eval(body)).endsWith('THREE')); assert.ok(await p.eval("[...document.querySelectorAll('#stopped button')].some(b => b.textContent === 'Copy the text')"));
});
test('writing: focus mode, signs by keyboard, lists, links and pictures', async (p, T) => {
  await openFog(p); await p.click('text=Focus mode'); assert.equal(await p.eval("getComputedStyle(document.querySelector('.tools')).display"), 'none'); await p.key('Escape'); assert.notEqual(await p.eval("getComputedStyle(document.querySelector('.tools')).display"), 'none');
  await typeAtEnd(p, '\n\n- one'); await p.key('Enter', { vk: 13 }); await p.type('two'); await p.until(`${body}.endsWith('- one\\n- two')`); await p.key('b', { mod: CMD }); assert.ok((await p.eval(body)).endsWith('two**bold words**'));
  await typeAtEnd(p, '\n\n'); await p.key('k', { mod: CMD }); await p.set('#lw', 'here'); await p.set('#la', 'example.org/a (b)'); await p.click('text=Put it in'); assert.ok((await p.eval(body)).endsWith('[here](https://example.org/a%20%28b%29)'));
  await p.click('text=Picture'); await p.until("document.querySelector('.picgrid')"); await p.set('#alt', 'A [boat]'); await p.click('text=Put it in'); await p.until(`${body}.includes('![A boat](%assets_url%/')`); assert.ok(await p.eval("document.querySelector('#ghost').textContent.trimEnd() === document.querySelector('#txt').value.trimEnd()"), 'the text behind is the same');
  await p.eval(`(() => { const d = new DataTransfer(); d.items.add(new File(['x'], 'My Boat (1).PNG', { type: 'image/png' })); document.querySelector('#txt').dispatchEvent(new DragEvent('drop', { bubbles: true, cancelable: true, dataTransfer: d })); })()`); await p.until("document.querySelector('dialog').textContent.includes('Your own file stays as it is.')"); assert.ok(T.pictures.has('my-boat-1.png'));
});
test('theme options: a slider, a choice, kept ones, and a table by keyboard', async (p, T) => {
  await openFog(p); await p.click('#bitb'); await p.until("document.querySelector('#o-headertide')"); await p.set('#o-headertide', '4.3'); assert.match(await p.eval("document.querySelector('.offers').textContent"), /Height of the water: 4.3/); assert.match(await p.eval("document.querySelector('.unused').textContent"), /Shadow: kettle \(Lampblack\)/);
  await p.set('#o-headerwind', 'North: "strong"'); await p.key('s', { mod: CMD }); await p.until("document.querySelector('#where').textContent.startsWith('Saved')"); assert.match(T.files.get(FOG).text, /\nTide: 4.3\nShadow: kettle\nWind: "North: \\"strong\\""\n---/);
  assert.equal(await p.eval("[...document.querySelectorAll('.offers .lab')].filter(l => l.textContent === 'Picture').length"), 0, 'the picture is only in the details');
  T.theme = 'databook'; await p.eval('location.reload()'); await wait(300); await p.until("document.querySelector('.offers')"); await p.eval("document.querySelector('.offers').hidden && document.querySelector('#bitb').click()"); await p.until("document.querySelector('#o-headerlimits')"); await p.eval("document.querySelectorAll('.offers details').forEach(d => d.open = true)");
  await p.click('#o-headerlimits'); await p.type('Voltage'); await p.set('#o-headerlimits-0-1', '1'); await p.set('#o-headerlimits-0-3', 'V'); await p.click('#o-headerlimits'); await p.type('Current'); await p.click('#o-headerlimits-u1'); await p.key('s', { mod: CMD }); await p.until("document.querySelector('#where').textContent.startsWith('Saved')");
  assert.match(T.files.get(FOG).text, /Limits: \[\["Current","","",""\],\["Voltage","1","","V"\]\]/);
});
test('lists keep what they don’t know, in all four ways of writing them', async p => {
  const r = await p.eval(`import('/offers.js').then(({ toRows, fromRows, withDot }) => { const f = (...n) => n.map(name => ({ name })), trip = (s, fields, v) => fromRows(s, fields, toRows(s, fields, v));
    return [trip('rows', f('name', 'a.b'), [{ name: 'x', a: { b: 1, c: 2 }, own: [1] }]), trip('map', f('icon', 'link'), { github: 'u', x: { link: 'v', more: 1 } }), trip('map', f('k', 'a', 'b'), { one: { a: 1, z: 2 } }), trip('values', f('v'), ['a', 'b']), trip('values', f('v'), 'a'), trip('table', f('a', 'b'), [['1', '2', '3']]), withDot({ a: { b: 1 } }, 'a.b', null)]; })`);
  assert.deepEqual(r, [[{ name: 'x', a: { b: 1, c: 2 }, own: [1] }], { github: 'u', x: { link: 'v', more: 1 } }, { one: { a: 1, z: 2 } }, ['a', 'b'], ['a'], [['1', '2', '3']], {}]);
});
test('look: options of the site, many of them in groups, trying and using a theme', async (p, T) => {
  await nav(p, 'look'); await p.until("document.querySelector('.mini iframe') && document.querySelector('#offers .offer')"); await p.set("[id='o-theme_configauthor']", 'Me'); for (let i = 0; T.settings.theme_config.author !== 'Me'; i++) { assert.ok(i < 250); await wait(30); }
  await p.click('text=Show 8 themes'); await p.click('text=Try NotePaper'); await p.until(`${h1} === 'Trying NotePaper'`); await p.until("document.querySelector('.paper iframe')"); assert.equal(await p.eval("document.querySelector('.paper iframe').getAttribute('sandbox')"), 'allow-scripts allow-same-origin allow-forms allow-popups'); await p.click('text=Use NotePaper');
  await p.until("document.querySelector('.now-look h2')?.textContent === 'NotePaper'"); await p.until("document.querySelectorAll('#offers details').length > 3"); assert.ok(await p.eval("[...document.querySelectorAll('#offers details')].every(d => !d.open)")); await p.eval("document.querySelectorAll('#offers details').forEach(d => d.open = true)");
  await p.set("[id='o-configNotePaper_front_page_limit']", '7'); for (let i = 0; T.settings.config.NotePaper?.front_page?.limit !== 7; i++) { assert.ok(i < 250); await wait(30); } await p.until("document.querySelector('#pubb').textContent.includes('Publish 4 changes')"); await p.click('text=Undo'); await p.until("document.querySelector('.now-look h2')?.textContent === 'Silt'"); assert.equal(T.theme, 'silt');
});
test('look: a theme with options in the header of another file, and one that only offers guesses', async (p, T) => {
  T.theme = 'share-fccn-theme'; T.settings.header = { '_meta.md': { Darkmode: true, footer: { name: 'Us' } } }; await nav(p, 'look'); await p.until("document.querySelector('#offers .offer')"); await p.eval("document.querySelectorAll('#offers details').forEach(d => d.open = true)"); assert.equal(await p.eval("document.querySelector('[id=\"o-_metamdfooter_name\"]').value"), 'Us'); await p.click("[id='o-_metamddarkmode']");
  await p.set("[id='o-_metamdfooter_email']", 'a@example.org'); for (let i = 0; T.settings.header['_meta.md'].footer.email !== 'a@example.org'; i++) { assert.ok(i < 250); await wait(30); } assert.equal(T.settings.header['_meta.md'].Darkmode, undefined);
  T.offers = { silt: { guessed: true, options: [{ name: 'mood', label: 'mood', help: '', kind: 'text', store: 'theme_config', places: ['site'], also: [], templates: [] }] } }; T.theme = 'silt'; await p.eval('location.reload()'); await p.until("document.querySelector('.guess')?.textContent === 'Alola found these names in Silt, and can’t say what they do.'");
});
test('look: a list in a list, and what the page doesn’t know stays', async (p, T) => {
  T.theme = 'pico-one-theme'; T.settings.header = { 'index.md': { services: { categories: [{ title: 'Old', own: 1, items: ['a'] }] } } }; await nav(p, 'look'); await p.until("document.querySelector('#offers details')"); await p.eval("document.querySelectorAll('#offers details').forEach(d => d.open = true)");
  const group = await p.eval("[...document.querySelectorAll('#offers button.b.small')].map(b => b.id).filter(i => /services_categories/.test(i))"); assert.equal(group.length, 2); const inner = group.find(i => /-0-\d+$/.test(i)); await p.click(`[id="${inner}"]`); await p.type('second'); for (let i = 0; JSON.stringify(T.settings.header['index.md'].services.categories) !== '[{"title":"Old","own":1,"items":["a","second"]}]'; i++) { assert.ok(i < 100, JSON.stringify(T.settings.header)); await wait(30); }
});
test('settings: title, dates, menu, plugins, and a change from elsewhere', async (p, T) => {
  await nav(p, 'settings'); await p.set('#s1', 'New <b>name</b>'); await p.set('#s3', '%Y-%m-%d'); await p.click('#mu1'); await p.click('#madd'); await p.click('#x-ReadingTime'); await p.click('text=More, mostly for older themes'); await p.click('#x-TableOfContents');
  for (let i = 0; T.plugins.find(x => x.name === 'TableOfContents').on; i++) { assert.ok(i < 250); await wait(30); } assert.ok(T.plugins.find(x => x.name === 'ReadingTime').on); assert.equal(T.settings.title, 'New <b>name</b>'); assert.equal(T.settings.date_format, '%Y-%m-%d'); assert.equal(T.settings.menu[0].page, 'projects'); assert.equal(T.settings.menu.length, 6);
  const t = await p.eval(text); for (const x of ['Not run by Alola', 'PicoAuth', 'New <b>name</b>']) assert.ok(t.includes(x), x); await p.click('#x-RelatedPosts'); await p.until(`${text}.includes('Your theme doesn’t use this.')`);
  T.settings.title = 'Elsewhere'; await p.set('#s1', 'Mine'); await p.until("document.querySelector('#s1')?.value === 'Elsewhere'"); assert.equal(T.settings.title, 'Elsewhere');
});
const FOLDER = "document.querySelector('dialog .soft')?.textContent", toFolder = async p => { await p.click('text=Into a folder'); await p.click('text=Choose a folder'); await p.click('text=Documents'); await p.until(`${FOLDER} === 'Documents'`); await p.click('text=letters'); await p.until(`${FOLDER} === 'Documents/letters'`); await p.click('text=Use this folder'); await p.until("document.querySelector('.where-out')?.textContent === 'Documents/letters'"); };
const tested = (p, t) => p.until(`document.querySelector('#tested').textContent.includes(${JSON.stringify(t)}) && !document.querySelector('#testb').disabled`);
test('where it goes: a new server, a failing test, then a good one; a folder and Git', async (p, T) => {
  T.known = ''; T.shown = 'SHA256:abc'; T.testFail = 'sign_in'; await nav(p, 'where'); await p.click('#testb'); await tested(p, 'SHA256:abc'); assert.equal(T.known, ''); await p.click('text=It is the right one'); await tested(p, 'The server doesn’t know your key'); assert.deepEqual(T.accepted, { fingerprint: 'SHA256:abc' });
  T.testFail = 'no_folder'; await p.click('#testb'); await tested(p, 'Alola can’t write to the folder'); T.testFail = ''; await p.set('#w-folder', 'www'); await p.click('#testb'); await tested(p, 'It works'); assert.equal(T.way.folder, 'www');
  await toFolder(p); await p.click('#testb'); await tested(p, 'It works'); assert.deepEqual([T.way.way, T.way.folder], ['folder', '/Users/me/Documents/letters']); await p.click('text=To my own server'); await p.until("document.querySelector('#w-folder')?.value === 'www'");
  await p.click('text=To GitHub'); await p.click('text=Also make the site again'); await p.click('text=Add the file'); await p.until(`${text}.includes('The file is there.')`); assert.deepEqual(T.pagesFile, { daily: true }); await p.click('text=Add the file'); await p.until(`${text}.includes('is there already, and stays')`); assert.equal(T.way.way, 'git'); assert.equal(T.way.remote, null);
});
test('publishing: a server with another key takes more than one careless click', async (p, T) => {
  T.shown = 'SHA256:other/key+123456='; await nav(p, 'publish'); await p.until(`${text}.includes('This is not the server that you know')`); assert.ok((await p.eval(text)).includes('Somebody could be in between')); const go = "[...document.querySelectorAll('button')].find(b => b.textContent === 'Trust the new key')"; assert.equal(await p.eval(`${go}.checkVisibility()`), false); assert.equal(await p.eval(`${go}.disabled`), true);
  await p.click('text=I asked, and'); await p.click('text=I compared it'); assert.equal(await p.eval(`${go}.disabled`), true); await p.set('#fp', '123456'); assert.equal(T.known, 'SHA256:known'); await p.click('text=Trust the new key'); await p.until(`${h1} === 'Nearly ready'`); assert.deepEqual(T.accepted, { fingerprint: T.shown, changed: true });
});
test('publishing: looking takes long and can be left, an old plan is made again, and Git', async (p, T) => {
  T.planWait = 60000; await nav(p, 'publish'); await p.until(`${text}.includes('This can take a minute.')`); await p.click('text=Stop waiting'); await p.until("document.querySelector('.lead')"); assert.equal(await p.eval("document.querySelector('#stopped').textContent"), ''); T.planWait = 0; T.notes = ['One file doesn’t go along.']; T.waiting = 2; T.way = { way: 'git', address: T.way.address, remote: null, branch: null, message: null };
  await nav(p, 'publish'); await p.until(`${h1} === 'Nearly ready'`); assert.ok((await p.eval(text)).includes('2 earlier commits go out too.')); assert.ok((await p.eval(text)).includes('One file doesn’t go along.')); T.planId = 'other'; await p.click('text=Publish anyway'); await p.until(`${text}.includes('Something changed since you looked.')`); await p.click('text=Publish anyway'); await p.until(`${h1} === 'It’s out.'`); assert.equal(T.hand, 'stop');
});
test('publishing: one file is one, and what waits says that it needs another go', async (p, T) => {
  await nav(p, 'publish'); await p.until(`${text}.includes('Publish again then, as finished pages')`); T.way = { ...T.way, what: 'site' }; await p.eval('location.reload()'); await p.until(`${text}.includes('Until 1 January 2099') && !${text}.includes('Publish again then')`);
}, T => { T.files.set('blog/later-on.md', { text: '---\nTitle: Later on\nDate: 2099-01-01\n---\n\nText.\n', modified: 1.79e9 }); });
test('publishing: into a folder, nothing is said to be out', async (p, T) => {
  T.way = { way: 'folder', folder: '/Users/me/Documents/letters' }; await nav(p, 'publish'); await p.click('text=Make the files anyway'); await p.until("document.querySelector('.done .in-water .chg')"); const said = await p.eval("document.querySelector('.done').innerText"); assert.ok(!/\bout\b/i.test(said), said); assert.match(said, /New\s+A new lamp for the pier/);
});
test('a message goes with its page, also in a low window, and Undo comes along to the next', async p => {
  await openFog(p); await p.size(1100, 420); await p.click('.end .icon'); await p.click('text=Move to the bin'); await p.until("location.hash === '#/writing' && document.querySelector('.lead') && document.querySelector('#toast').textContent.includes('Undo')"); await wait(300); assert.ok(await p.eval("document.querySelector('#toast').textContent.includes('Undo')"));
  await p.eval("scrollTo(0, 1e6)"); await wait(100); assert.ok(await p.eval("[...document.querySelectorAll('main a, main button, main summary')].filter(e => e.checkVisibility()).at(-1).getBoundingClientRect().bottom < document.querySelector('.toast').getBoundingClientRect().top"));
  await nav(p, 'where'); await p.until("document.querySelector('#testb')"); assert.equal(await p.eval("document.querySelector('#toast').textContent"), '');
});
test('publishing: a problem put right, then out', async (p, T) => {
  await nav(p, 'publish'); await p.until(`${h1} === 'Nearly ready'`); assert.ok((await p.eval(text)).includes('Publish anyway')); await p.click('text=Show what'); await p.until("document.querySelector('.chg .add')"); await p.click('text=Choose another picture'); await p.until("document.querySelector('.picgrid')"); await p.click('text=Put it in'); await p.until(`${h1} === 'Ready to publish'`); assert.match(T.files.get('blog/a-new-lamp-for-the-pier.md').text, /!\[The new lamp at the end of the pier\]\(%assets_url%\/from-my-phone.jpg\)/);
  await p.click('text=Take it along'); await p.until(`${text}.includes('It was a draft until now.')`); await p.click('.acts .b.go.big'); await p.until(`${h1} === 'Publishing'`); await p.until(`${h1} === 'It’s out.'`); assert.ok((await p.eval(text)).includes('Out now')); await p.click('text=Back to writing'); await p.until("document.querySelector('#pubb')?.textContent === 'Everything is published'"); await nav(p, 'publish'); await p.until(`${h1} === 'Your site is up to date'`);
});
for (const [hand, name] of [['keep', 'Leave what is there alone'], ['replace', 'Put mine there']]) test(`publishing: changed by hand needs a choice of its own, ${hand}; a broken connection goes on`, async (p, T) => {
  T.by_hand = [{ file: 'about/index.html', would: 'replace', strange: false }, { file: 'old.html', would: 'remove', strange: false }]; T.failAt = 8; await nav(p, 'publish'); await p.click('text=Publish anyway'); await p.until(`${h1} === '2 files on the server aren’t as Alola left them'`); assert.equal(T.run.state, 'idle', 'nothing is sent before the choice'); assert.equal(await p.eval("document.activeElement.tagName"), 'H1', 'nothing is chosen');
  await p.click('text=' + name); await p.until(`${h1} === 'Publishing stopped half way'`); assert.equal(T.hand, hand); assert.ok((await p.eval(text)).includes('8 of 24')); await p.click('text=Try again'); await p.click('text=Publish anyway'); await p.click('text=' + name); await p.until(`${h1} === 'It’s out.'`); assert.equal((await p.eval(text)).includes('was left alone'), hand === 'keep');
});
test('publishing: files from before the app are told apart', async (p, T) => {
  const old = { file: 'old.html', would: 'remove', strange: true, adopted: true }; T.by_hand = [old]; await nav(p, 'publish'); await p.click('text=Publish anyway'); await p.until(`${h1} === 'A file is there from before the app'`); let t = await p.eval(text); assert.ok(t.includes('It was there before the app.') && t.includes('doesn’t ask about it again') && !t.includes('asks again next time') && !t.includes('by hand, perhaps'));
  await p.click('text=Stop, and look'); T.by_hand = [old, { file: 'about/index.html', would: 'replace', strange: false }]; await nav(p, 'publish'); await p.click('text=Publish anyway'); await p.until(`${h1} === '2 files on the server aren’t as Alola left them'`); t = await p.eval(text); assert.ok(t.includes('It was there before the app.') && t.includes('but not about what was there before the app'));
});
test('publishing: stop, and going on elsewhere meanwhile', async (p, T) => {
  T.step = 600; await nav(p, 'publish'); await p.click('text=Publish anyway'); await p.until(`${h1} === 'Publishing'`); await p.click('text=Stop'); await p.until("document.querySelector('#toast').textContent.includes('Stopped.')"); await p.until(`${h1} === 'Nearly ready'`); T.step = 20; await p.click('text=Publish anyway'); await p.until(`${h1} === 'Publishing'`); await nav(p, 'writing'); await p.until("document.querySelector('#toast').textContent.includes('Your site is out.')");
});
test('publishing: a press on Stop counts, also when the next step begins before the button is let go', async (p, T) => {
  T.step = 600; await nav(p, 'publish'); await p.click('text=Publish anyway'); await p.until(`${h1} === 'Publishing'`); T.run.step = 'making'; await wait(500);
  const [x, y] = await p.eval("(() => { const r = [...document.querySelectorAll('button')].find(b => b.textContent === 'Stop').getBoundingClientRect(); return [r.x + 20, r.y + r.height / 2]; })()"), mouse = type => p.call('Input.dispatchMouseEvent', { type, x, y, button: 'left', clickCount: 1 }), step = "document.querySelector('.steps .on').textContent", was = await p.eval(step);
  await mouse('mousePressed'); T.run.step = 'sending'; await p.until(`${step} !== ${JSON.stringify(was)}`); await mouse('mouseReleased'); await p.until("document.querySelector('#toast').textContent.includes('Stopped.')"); assert.equal(T.run.state, 'stopped');
});
test('publishing: what the program says after the swap is read before the next look', async (p, T) => {
  T.step = 60; T.failAt = 6; T.failWith = { error: 'The new files are online, but not all old ones are gone. a.html has changed there just now.', hint: 'Look at the changes once more, then publish.', code: 'old_plan' };
  await nav(p, 'publish'); await p.click('text=Publish anyway'); await p.until("document.querySelector('#toast').textContent.includes('The new files are online')"); await p.until(`${h1} === 'Nearly ready'`);
  /* Somebody who writes meanwhile stays there */
  T.step = 600; await p.eval("document.querySelector('#toast').replaceChildren()"); await p.click('text=Publish anyway'); await p.until(`${h1} === 'Publishing'`); await nav(p, 'writing'); T.step = 20; T.failAt = 1; /* only now, as the message goes with its page */ await p.until("document.querySelector('#toast').textContent.includes('The new files are online')"); assert.equal(await p.eval('location.hash'), '#/writing');
});
test('first start: a new blog, and a folder with a site', async (p, T) => {
  await p.until(`${h1}.startsWith('Write here.')`); await p.set('#nn', 'My Boats'); assert.equal(await p.eval("document.querySelector('#nf').textContent"), 'Documents/my-boats'); await p.click('text=Choose a folder'); await p.click('text=Documents'); await p.click('text=the-slipway'); await p.until("document.querySelector('dialog').textContent.includes('11 posts and 9 pages, with the theme Silt.')"); await p.key('Escape');
  await p.set('#nn', 'taken'); await p.click('text=Make the blog'); await p.until("document.querySelector('form').textContent.includes('Choose another name.')"); await p.set('#nn', 'My Boats'); await p.click('text=Make the blog'); await p.until(`${h1} === 'No posts yet.'`); assert.deepEqual(T.made, [{ folder: '/Users/me/Documents/my-boats', title: 'My Boats' }]);
}, T => { T.open = false; T.never = true; });
test('a phone’s picture that has more bytes as a JPEG isn’t called smaller, and dates that nothing is set for', async (p, T) => {
  T.converted = true; await nav(p, 'write/blog/a-new-lamp-for-the-pier.md'); await p.until("document.querySelector('#txt')"); await p.eval(`(() => { const d = new DataTransfer(); d.items.add(new File(['x'], 'IMG.png', { type: 'image/png' })); document.querySelector('#txt').dispatchEvent(new DragEvent('drop', { bubbles: true, cancelable: true, dataTransfer: d })); })()`);
  await p.until("document.querySelector('dialog').textContent.includes('It is a JPEG now')"); const t = await p.eval("document.querySelector('dialog').textContent"); assert.ok(t.includes('298 KB') && t.includes('468 KB') && t.includes('fewer pixels') && !t.includes('smaller')); if (process.env.SHOTS) await p.shot(process.env.SHOTS + '/heic.png'); await p.key('Escape');
  T.settings.date_format = null; await nav(p, 'settings'); await p.until("document.querySelector('#s3')"); assert.equal(await p.eval("document.querySelector('#s3').selectedOptions[0].textContent"), 'As the theme does it'); assert.ok((await p.eval("document.querySelector('#dhint').textContent")).includes('12/24/26 09:00:00') || T.theme === 'silt');
});
for (const [name, posts, pages, beside] of [['four posts, twelve pages', 4, 12, true], ['one post, twelve pages', 1, 12, true], ['no posts', 0, 12, false], ['posts and no pages', 9, 0, false], ['a few of both', 2, 3, true]]) test(`list: no gap above the line, ${name}`, async p => {
  const at = await p.eval("(() => { const r = s => document.querySelector(s)?.getBoundingClientRect(), a = r('#hr'), b = r('#hp'), up = r('#up'), row = [...document.querySelectorAll('#up .pages .row, #up .posts .row')].map(e => e.getBoundingClientRect().right); return { posts: a && [a.top, a.left], pages: b && [b.top, b.left], right: Math.max(...row), up: up.right }; })()");
  assert.ok(Math.abs(at.right - at.up) < 2, 'the width is used'); if (beside) { assert.equal(at.posts[0], at.pages[0]); assert.ok(at.pages[1] > at.posts[1] + 300); } else if (at.pages && at.posts) { assert.ok(at.pages[0] > at.posts[0]); assert.equal(at.pages[1], at.posts[1]); }
  const left = await p.eval("(() => { const a = document.querySelector('#up .two > .posts'), b = document.querySelector('#up .two > .pages'); return a && b ? b.lastElementChild.getBoundingClientRect().bottom - a.lastElementChild.getBoundingClientRect().bottom : 0; })()"); assert.ok(left < 130, 'a gap of ' + left + ' under the posts'); const t = await p.eval(text); assert.ok(!t.includes('Nothing is written yet')); assert.equal(t.includes('No posts yet.\n'), !posts);
  if (posts === 4) assert.ok(await p.eval("[...document.querySelectorAll('#up .row .t')].every((e, i, l) => !i || e.getBoundingClientRect().top >= l[i - 1].getBoundingClientRect().top || e.closest('.pages') !== l[i - 1].closest('.pages'))"), 'the order is what is seen');
  await p.size(390, 844); assert.equal(await p.eval("document.documentElement.scrollWidth <= innerWidth"), true); const [a, b] = await p.eval("['#hr', '#hp'].map(s => document.querySelector(s)?.getBoundingClientRect().left)"); if (a && b) assert.equal(a, b);
}, T => { T.never = true; T.files.clear(); const add = (f, t) => T.files.set(f, { text: `---\nTitle: ${t}\n---\n\nText.\n`, modified: 1.79e9 }); for (let i = 0; i < posts; i++) add(`blog/p${i}.md`, 'Post ' + i); for (let i = 0; i < pages; i++) add(i < 3 ? `a${i}.md` : `projects/a${i}.md`, 'Page ' + i); });
const FRAME = { file: 'content/about.md', line: 5, kind: 'frames', what: 'the frame from www.video.example', hint: 'allow it with `frames: www.video.example`, or link to it instead', allow: { frames: 'www.video.example' }, pages: ['/about'] };
const GOOGLE = { file: 'themes/silt/layout.twig', line: 9, kind: 'styles', what: 'the style sheet from fonts.googleapis.com', hint: 'x', allow: { styles: 'fonts.googleapis.com', fonts: 'fonts.gstatic.com' }, pages: ['/', '/about'] }, INLINE = { file: 'themes/silt/layout.twig', line: 12, kind: 'scripts', what: 'the script in the page itself that starts with "<img src=x>"', hint: 'put it into a file, and name that with <script src>', allow: {}, pages: ['/', '/about'] };
const until = async (f, what) => { for (let i = 0; !f(); i++) { assert.ok(i < 250, what); await wait(30); } }, part = "document.querySelector('#stops').textContent", on = "document.querySelector('#strict').checked";
test('security: nothing found, so it is on, and off again', async (p, T) => {
  await nav(p, 'settings'); await p.until("document.querySelector('#strict')"); assert.equal(await p.eval(on), false); await p.click('#strict'); await p.until(`${part}.includes('all goes on working')`); await until(() => T.settings.security?.strict === true, 'on'); assert.deepEqual(T.lookedAt, { security: { strict: true } }); assert.equal(await p.eval(on), true);
  await p.click('#strict'); await until(() => !('strict' in T.settings.security), 'off'); assert.equal(await p.eval(on), false);
});
test('security: what would stop is shown first, allowed or not, and names can be taken out', async (p, T) => {
  T.blocked = [INLINE, FRAME, { ...FRAME, file: 'content/projects/tide-clock.md', line: 7 }, GOOGLE]; await nav(p, 'settings'); await p.until("document.querySelector('#strict')"); await p.click('#strict'); await p.until(`${part}.includes('3 things would stop working')`); const t = await p.eval(part);
  for (const x of ['A video, a map or another page from www.video.example', 'About', 'Tide clock', 'line 7', 'In the theme: ', 'Its fonts come from fonts.gstatic.com', 'This can’t be allowed.', '<img src=x>', 'Put it into a file']) assert.ok(t.includes(x), x); assert.ok(!t.includes('`')); assert.equal(T.settings.security, undefined, 'nothing is written yet'); assert.equal(await p.eval(on), false); assert.equal(await p.eval("document.querySelectorAll('.stop').length + '/' + document.querySelectorAll('.stop button').length"), '3/2'); assert.equal(await p.eval("document.activeElement.tagName"), 'H3');
  await p.click('text=Leave it off'); assert.equal(await p.eval(part), ''); assert.equal(T.settings.security, undefined); await p.click('#strict'); await p.until(`${part}.includes('3 things')`);
  await p.eval("document.querySelectorAll('.stop button')[0].click()"); await p.until(`${part}.includes('2 things would') && ${part}.includes('Goes on working')`); await p.eval("document.querySelectorAll('.stop button')[1].click()"); await p.until(`${part}.includes('One thing would')`); assert.equal(T.settings.security, undefined);
  await p.click('text=Turn it on anyway'); await until(() => T.settings.security?.strict, 'on'); assert.deepEqual(T.settings.security, { strict: true, frames: ['www.video.example'], styles: ['fonts.googleapis.com'], fonts: ['fonts.gstatic.com'] });
  await p.until("document.querySelectorAll('#allowed li').length === 3"); await p.eval("document.querySelector('#allowed button').click()"); await until(() => !T.settings.security.frames, 'out'); assert.ok(T.settings.security.styles); await p.click('text=Undo'); await until(() => T.settings.security.frames?.[0] === 'www.video.example', 'back'); await p.until("document.querySelectorAll('#allowed li').length === 3");
  await p.eval("document.querySelector('#allowed button').click()"); await until(() => !T.settings.security.frames, 'out again'); await p.click('#looksec'); await p.until(`${part}.includes('2 things are stopped')`); await p.eval("document.querySelector('.stop button').click()"); await until(() => T.settings.security.frames, 'at once'); assert.ok(T.settings.security.strict);
});
test('security: who sends the basic rules, and a change from elsewhere', async (p, T) => {
  await nav(p, 'settings'); await p.until(`${text}.includes('Only your web host can send those')`); T.way.what = 'site'; await nav(p, 'writing'); await p.until("document.querySelector('#down')"); await nav(p, 'settings'); await p.until(`${text}.includes('Alola sends them from your server')`);
  T.settings.title = 'Elsewhere'; await p.click('#strict'); await p.until("document.querySelector('#s1')?.value === 'Elsewhere'"); assert.equal(await p.eval(on), false);
});
for (const [theme, own] of [['silt', false], ['clean-blog', true]]) test(`dates: ${theme} ${own ? 'says that it writes its own' : 'follows the setting'}`, async p => { await nav(p, 'settings'); await p.until("document.querySelector('#dhint')?.textContent"); assert.equal((await p.eval("document.querySelector('#dhint').textContent")).includes('its own way'), own); }, T => { T.theme = theme; });
test('list: the bin comes last, and a site in a folder isn’t called online', async (p, T) => {
  assert.ok(await p.eval("(() => { const y = s => document.querySelector(s).getBoundingClientRect(); return y('#down .more').top >= y('#down .pages').bottom && [...document.querySelectorAll('#down .pages')].every(e => e.compareDocumentPosition(document.querySelector('#down .more')) & 4); })()")); assert.ok((await p.eval(text)).includes('What readers see.')); assert.ok(await p.eval("!!document.querySelector('#down .place a')"));
  await nav(p, 'settings'); await p.until("document.querySelector('#strict')"); T.way = { way: 'folder', folder: '/Users/me/Documents/letters' }; await nav(p, 'where'); await p.until("document.querySelector('#testb')"); await nav(p, 'writing'); await p.until(`${text}.includes('It is online once what is in there is on your web host.')`); assert.equal(await p.eval("document.querySelector('#hs').textContent"), 'In the folder'); assert.ok(!await p.eval("!!document.querySelector('#down .place a')")); assert.ok(!(await p.eval(text)).includes('Online is still'));
});
test('bin: a text that wasn’t saved is told from a page that was deleted', async (p, T) => {
  const x = { when: Date.now() / 1000, text: '---\nTitle: Kept\n---\n\nx' }; T.bin.push({ ...x, id: 'unsaved-1', file: 'blog/kept.md', title: 'Kept', unsaved: true }); await nav(p, 'bin'); await p.until(`${text}.includes('Not deleted: this is text from')`); let t = await p.eval(text); assert.ok(!t.includes('In the bin since') && !t.includes('What you deleted is in the folder'));
  T.bin.push({ ...x, id: 'b', file: 'blog/gone.md', title: 'Gone' }); await nav(p, 'writing'); await p.until("document.querySelector('#down')"); await nav(p, 'bin'); await p.until(`${text}.includes('In the bin since')`); t = await p.eval(text); assert.ok(t.includes('What you deleted is in the folder')); await p.click('text=Make the page again'); await p.until("document.querySelector('#toast').textContent.includes('is a page again')"); assert.ok(T.files.has('blog/kept.md'));
});
test('bin and pictures', async (p, T) => {
  await nav(p, 'pictures'); await p.click('text=Clean 1 picture'); await p.until(`${text}.includes('All your pictures are fine.')`); assert.equal(T.pictures.get('from-my-phone.jpg').place, false); T.bin.push({ id: 'a1', file: 'blog/x.md', title: 'Gone', when: Date.now() / 1000, text: '---\nTitle: Gone\n---\n\nx' }); await nav(p, 'bin'); await p.click('text=Put back'); await p.until(`${text}.includes('The bin is empty.')`); assert.ok(T.files.has('blog/x.md'));
});
test('a post on a date switches its extra on, and an archived one leaves the lists', async (p, T) => {
  await openFog(p); await p.click('#stb'); await p.click('text=On a date'); await p.until("document.querySelector('#sd')"); await p.set('#sd', T.day(5)); await p.key('Escape'); await p.key('s', { mod: CMD }); await p.until("location.hash.endsWith('blog/three-days-of-fog.md')"); assert.ok(T.plugins.find(x => x.name === 'ScheduledPosts').on); assert.ok(T.files.get('blog/three-days-of-fog.md').text.includes('Date: ' + T.day(5)));
  await nav(p, 'write/blog/late-summer.md'); await p.until("document.querySelector('#ttl')?.value === 'Late summer'"); await p.click('#stb'); await p.click('text=Archived'); await p.key('Escape'); await p.key('s', { mod: CMD }); await p.until("document.querySelector('#where').textContent.startsWith('Saved')"); assert.ok(T.files.get('blog/late-summer.md').text.includes('Hidden: true'));
  await p.click('#detb'); await p.eval("document.querySelector('#stb').scrollIntoView()"); await p.set('#fa', 'end-of-summer'); await p.key('s', { mod: CMD }); await p.until("location.hash.endsWith('end-of-summer.md')"); assert.ok(T.files.get('blog/end-of-summer.md').text.includes('Aliases: blog/late-summer')); assert.ok(T.plugins.find(x => x.name === 'Redirects').on);
}, T => { T.plugins.find(x => x.name === 'ScheduledPosts').on = false; T.files.delete('blog/the-petrel-goes-back-in-the-water.md'); });

/* ---------- Hostile names, and all screens at three widths ---------- */
const EVIL = '<img src=x onerror="window.hurt=1"><script>window.hurt=1</script>', LONG = 'Verylongwordwithoutanyspaceinit'.repeat(9);
const evil = T => {
  const now = Date.now() / 1000, put = (f, h, b = EVIL) => T.files.set(f, { text: `---\n${Object.entries(h).map(([k, v]) => `${k}: ${JSON.stringify(v)}\n`).join('')}---\n\n${b}`, modified: now + 5 });
  put('blog/_evil.md', { Title: EVIL, Date: T.settings ? '2026-01-01' : '', Tags: EVIL.replaceAll(',', ''), Description: EVIL, Tide: 2, Shadow: EVIL, Image: EVIL }); put('blog/long.md', { Title: LONG, Date: '2026-02-01', Tags: LONG }, LONG); put('blog/evil2.md', { Title: EVIL, Date: '2026-02-02' }, `![${EVIL}](%assets_url%/${encodeURIComponent('<img onerror=1>')}.png)`); put(`projects/${LONG.slice(0, 120)}.md`, { Title: LONG });
  T.settings.title = EVIL + LONG; T.settings.menu.push({ page: EVIL, name: EVIL }, { url: 'javascript:window.hurt=1', name: LONG }); T.settings.theme_config.footer = EVIL; T.pictures.set(EVIL + '.png', { name: EVIL + '.png', type: 'text/html', data: Buffer.from(EVIL), place: true, bytes: 3 }); T.warnings = [EVIL];
  T.plugins.push({ name: EVIL, on: false, known: false }); T.plugins[7].needs = EVIL; T.recent = [{ folder: '/Users/me/' + EVIL, title: EVIL }]; T.by_hand = [{ file: EVIL, would: 'replace', strange: true }, { file: LONG, would: 'remove', strange: false }]; T.bin.push({ id: 'z', file: 'blog/z.md', title: EVIL, when: now, text: EVIL }); T.way.host = 'ssh.example';
};
const SCREENS = [['writing', "document.querySelector('.lead')"], ['write/' + FOG, "document.querySelector('.see iframe')"], ['look', "document.querySelector('.mini iframe') && document.querySelector('#offers .offer')"], ['try/moonlight', "document.querySelector('.paper iframe')"], ['settings', "document.querySelector('#menu .mrow')"], ['where', "document.querySelector('#testb')"], ['publish', "document.querySelector('.prob')"], ['bin', "document.querySelector('.rows')"], ['pictures', "document.querySelector('.shotrow, .pubgrid')"], ['start', "document.querySelector('.first')"]];
/* What a person with a keyboard or a screen reader needs, and no scrolling to the side */
const AUDIT = `(() => { const out = [], seen = e => e.checkVisibility({ visibilityProperty: true }), ids = {}; for (const e of document.querySelectorAll('[id]')) if (ids[e.id]) out.push('twice: #' + e.id); else ids[e.id] = 1;
  const name = e => (e.getAttribute('aria-label') || (e.getAttribute('aria-labelledby') || '').split(' ').map(i => document.getElementById(i)?.textContent || '').join('') || [...(e.labels || [])].map(l => l.textContent).join('') || e.title || (/BUTTON|A|SUMMARY/.test(e.tagName) ? e.textContent : '')).trim();
  for (const e of document.querySelectorAll('button,a[href],input,select,textarea,iframe,summary')) if (seen(e) && !e.closest('[inert]') && e.type !== 'file' && !name(e)) out.push('no name: ' + e.outerHTML.slice(0, 90));
  for (const e of document.querySelectorAll('[aria-controls],[aria-describedby]')) for (const i of (e.getAttribute('aria-controls') || e.getAttribute('aria-describedby')).split(' ')) if (!document.getElementById(i)) out.push('nothing has the id ' + i);
  for (const e of document.querySelectorAll('[tabindex]')) if (e.tabIndex > 0) out.push('tabindex ' + e.id); if (document.documentElement.scrollWidth > innerWidth) { const w = [...document.querySelectorAll('#app *')].filter(e => e.getBoundingClientRect().right > innerWidth + 1 && !e.closest('.lines,.skip,.mini,.vh')).slice(-1)[0]; out.push('wider than the window: ' + (w?.className || w?.tagName)); }
  for (const s of ['.write', 'dialog', '#pop', '.folders', '#offers']) for (const e of document.querySelectorAll(s)) if (e.scrollWidth > e.clientWidth + 1) out.push('wider than its box: ' + s); if (!document.querySelector('h1,.ttl')) out.push('no heading'); return out; })()`;
for (const hostile of [false, true]) test(`all screens at 390, 1100 and 1440${hostile ? ', with hostile and very long names' : ''}`, async (p, T) => {
  const found = []; const dir = process.env.SHOTS;
  for (const dark of [false, true]) { await p.dark(dark); for (const w of [1440, 1100, 390]) { if (hostile && dark) continue; await p.size(w);
    for (const [to, ready] of SCREENS) {
      if (dark && !dir) { if (w !== 1440 || to !== 'writing') continue; } await nav(p, hostile && to.startsWith('write/') ? 'write/blog/_evil.md' : to);
      if (to.startsWith('write/')) { await p.until("document.querySelector('#txt')"); if (await p.eval("document.querySelector('.ed').dataset.prev === 'off'")) { if (w === 390) { const a = await p.eval(AUDIT); found.push(...a.map(x => `${to} ${w}: ${x}`)); if (dir) await p.shot(`${dir}/${hostile ? 'evil-' : ''}text-${w}-${dark ? 'dark' : 'light'}.png`); } await p.click('#pvb'); } if (w !== 390) { await p.eval("(() => { if (document.querySelector('#details').hidden) document.querySelector('#detb').click(); if (document.querySelector('#bitb')?.getAttribute('aria-expanded') === 'false') document.querySelector('#bitb').click(); })()"); } }
      await p.until(ready, `${to} at ${w}`); if (dir) await wait(350); const a = await p.eval(AUDIT); found.push(...a.map(x => `${to} ${w}: ${x}`)); if (dir) await p.shot(`${dir}/${hostile ? 'evil-' : ''}${to.replace(/\/.*/, '')}-${w}-${dark ? 'dark' : 'light'}.png`, !/^(write|try)/.test(to));
    } } }
  assert.deepEqual([...new Set(found)], []); assert.equal(await p.eval('window.hurt'), undefined); assert.equal(await p.eval("document.title.includes('broken in')"), false);
}, T => { if (hostile) evil(T); });
test('by keyboard alone: menus, dialogs and the way back of the focus', async p => {
  await p.until("document.querySelector('.site')"); await p.key('Tab', { vk: 9 }); assert.equal(await p.eval('document.activeElement.id'), 'skip'); await p.eval("document.querySelector('.site').focus()"); await p.key('Enter', { vk: 13 }); await p.call('Input.dispatchKeyEvent', { type: 'char', text: '\r' }); await p.until("document.querySelector('#pop').matches(':popover-open')"); await p.key('ArrowDown', { vk: 40 }); assert.equal(await p.eval('document.activeElement.textContent'), 'Open another site'); await p.key('Escape', { vk: 27 }); assert.ok(await p.eval("document.activeElement.matches('.site')"));
  await p.key('/', { vk: 191 }); assert.equal(await p.eval('document.activeElement.id'), 'q'); await p.click('.site'); await p.until("document.querySelector('#pop').matches(':popover-open')"); await p.click('.site'); await wait(80); assert.ok(!await p.eval("document.querySelector('#pop').matches(':popover-open')"), 'a second press closes it');
});
test('without the secret, or with an old one, the page says so', async (p, T) => {
  await p.eval('sessionStorage.clear()'); await p.goto(T.origin + '/?x'); await p.until(`${h1} === 'Open Alola from your computer'`); await p.goto(T.origin + '/?y#wrong'); await p.until(`${h1} === 'Open Alola from your computer'`); p.errors.length = 0;
});

test('ending the program: from the menu, and while a site is being published', async (p, T) => {
  const menu = async () => { await p.click('.site'); await p.click('text=Quit Alola'); };
  T.step = 600; await nav(p, 'publish'); await p.click('text=Publish anyway'); await p.until(`${h1} === 'Publishing'`); await nav(p, 'writing'); await menu(); await p.until("document.querySelector('dialog').textContent.includes('is being published')"); await p.click('text=Go on publishing'); assert.equal(T.run.state, 'running'); assert.ok(!T.ended);
  T.run.step = 'swapping'; await menu(); await p.click('text=Stop publishing and quit'); await p.until("document.querySelector('#toast').textContent.includes('too late to stop')"); assert.ok(!T.ended);
  T.run.step = 'sending'; await menu(); await p.click('text=Stop publishing and quit'); await p.until(`${h1} === 'Alola has ended'`); assert.ok(T.ended); assert.equal(T.run.state, 'stopped');
  await wait(700); await p.eval("void (dispatchEvent(new Event('focus')), location.hash = '#/settings')"); await wait(300); assert.equal(await p.eval(h1), 'Alola has ended'); assert.equal(await p.eval("document.querySelector('#stopped').textContent"), '');
});
test('a newer version: a quiet line, what stops it, and the page comes back with its text', async (p, T) => {
  const news = "document.querySelector('#news')?.textContent", focus = "void dispatchEvent(new Event('focus'))"; assert.equal(await p.eval(news), '');
  await nav(p, 'settings'); await p.until("document.querySelector('#looks')?.checked"); await p.click('text=Look for a new version now'); await p.until(`${text}.includes('You have the newest version.')`); await p.click('#looks'); for (let i = 0; T.update.looks; i++) { assert.ok(i < 100); await wait(30); }
  T.update.newest = '0.4.9'; T.update.notes = 'https://example.org/notes'; await p.eval(focus); await p.until(`${news}?.startsWith('Alola Admin 0.4.9 is out.')`); assert.equal(await p.eval("document.querySelector('#news a').href"), 'https://example.org/notes'); assert.ok(!await p.eval("document.querySelector('dialog').open"));
  T.cannot = true; await p.click('#upb'); await p.until(`${news}.includes('Drag it into Applications')`); assert.ok(await p.eval(news + ".includes('Get it yourself')")); T.cannot = false;
  T.run = { state: 'running', step: 'sending', done: 0, of: 9 }; await p.click('#upb'); await p.until(`${news}.includes('being published')`); assert.equal(T.version, '0.4.0'); T.run = null;
  T.noStart = true; await p.click('#upb'); await p.until(`${h1} === 'Alola is starting again'`); await p.until(`${news}?.includes('still have the old one')`); assert.equal(await p.eval(h1), 'Settings'); T.noStart = false; T.update.failed = null;
  /* The text that isn't saved is kept, also if somebody goes on writing while the new one is on its way */
  await p.eval(focus); await p.until(`${news}.includes('is out')`); T.getWait = 1500; await p.click('#upb'); await p.until(`${news}.includes('Getting Alola Admin 0.4.9')`); await openFog(p); await typeAtEnd(p, ' WHILE IT CAME');
  await p.until(`${h1} === 'Alola is starting again'`); assert.ok(!T.files.get(FOG).text.includes('WHILE')); await p.click('text=Bring'); await p.until(`${body}.endsWith(' WHILE IT CAME')`); assert.equal(T.version, '0.4.9'); assert.equal(await p.eval('location.hash'), '#/write/' + FOG); assert.equal(p.dialogs, 0);
  await nav(p, 'writing'); await p.click('text=Leave without saving'); await p.until("document.querySelector('.lead')"); assert.equal(await p.eval(news), '');
});
test('nothing can be typed once the text is kept for an update, and all of it goes on if that is refused', async (p, T) => {
  const news = "document.querySelector('#news')?.textContent"; T.update.newest = '0.4.9'; T.goWait = 1500; T.run = { state: 'running', step: 'sending', done: 0, of: 9 };
  await p.eval("void dispatchEvent(new Event('focus'))"); await p.until(`${news}?.includes('is out')`); T.getWait = 1000; await p.click('#upb'); await openFog(p); await typeAtEnd(p, ' KEPT'); await wait(1300);
  await p.type(' LOST'); assert.ok((await p.eval(body)).endsWith(' KEPT')); await p.until("document.querySelector('#toast').textContent.includes('being published')"); await p.type(' MORE'); await p.until(`${body}.endsWith(' KEPT MORE')`);
  await p.key('s', { mod: CMD }); await p.until("document.querySelector('#where').textContent.startsWith('Saved')"); assert.ok(T.files.get(FOG).text.endsWith(' KEPT MORE')); p.errors.length = 0;
});
test('a window that was open during an update takes the page of the new version, but never while a text isn’t saved', async (p, T) => {
  await p.eval('window.old = 1'); T.version = '0.4.9'; await p.eval("void dispatchEvent(new Event('focus'))"); await p.until('!window.old'); await p.until("document.querySelector('.lead')");
  await openFog(p); await p.eval('window.old = 1'); await typeAtEnd(p, ' MORE'); T.version = '0.5.0'; T.away = true; await wait(1300); await p.until("document.querySelector('#stopped').textContent.includes('running any more')"); T.away = false; await p.click('text=Try again'); await wait(600);
  assert.equal(await p.eval('window.old'), 1); assert.ok((await p.eval(body)).endsWith(' MORE')); await p.key('s', { mod: CMD }); await p.until("document.querySelector('#where').textContent.startsWith('Saved')"); p.errors.length = 0;
});
test('the code in the address works once', async (p, T) => {
  T.code = 'abc'; await p.eval('sessionStorage.clear()'); await p.goto(T.origin + '/?a#once-abc'); await p.until(`${text}.includes('Carry on writing')`); assert.ok(!(await p.eval('location.href')).includes('once')); assert.equal(T.code, '');
  await p.eval('sessionStorage.clear()'); await p.goto(T.origin + '/?b#once-abc'); await p.until(`${h1} === 'Open Alola from your computer'`); p.errors.length = 0;
});
test('whoever listens there after the program has ended gets no text and no secret', async (p, T) => {
  await openFog(p); await wait(600); T.wrongProof = true; T.calls.length = 0; await typeAtEnd(p, ' MY WORDS'); await p.until("document.querySelector('#stopped').textContent.includes('older') || document.querySelector('#stopped').textContent.includes('again')"); assert.deepEqual(T.calls, []);
  T.wrongProof = false; await p.key('s', { mod: CMD }); await p.until("document.querySelector('#where').textContent.startsWith('Saved')"); assert.ok(T.files.get(FOG).text.endsWith('MY WORDS')); assert.equal(await p.eval("document.querySelector('#stopped').textContent"), '');
});
test('writing: a name that is taken is no change by another program', async (p, T) => {
  await openFog(p); T.failNext = ['POST page/state', 409, 'There is a page or folder three-days-of-fog.md already.', 'Choose another name.']; await p.click('#stb'); await p.click('text=Ready for readers'); await p.key('Escape'); await p.key('s', { mod: CMD });
  await p.until("document.querySelector('#band').textContent.includes('already')"); assert.ok(!(await p.eval("document.querySelector('#band').textContent")).includes('Another program'));
});
test('the preview: a theme that wants the focus reads nothing of what is written', async (p, T) => { T.greedy = GREEDY; await openFog(p); await focusStays(p, { done: process.env.EACH && (x => console.log('     ' + x)) }); });
test('bin: what was not saved goes along and comes back with Undo', async (p, T) => {
  await openFog(p); await typeAtEnd(p, ' HALF \ud83d'); await p.click('.end .icon'); await p.click('text=Move to the bin'); await p.until("document.querySelector('#toast').textContent.includes('is in the bin')"); assert.ok(!T.files.has(FOG)); await p.click('text=Undo');
  await p.until("document.querySelector('#band')?.textContent.includes('weren’t saved')"); assert.ok(T.safety.get(FOG).text.includes(' HALF')); assert.ok(T.safety.get(FOG).text.isWellFormed());
});

/* ---------- Run ---------- */
let bad = 0, count = 0; const began = Date.now();
for (const [name, f] of Object.entries(quick)) { if (!name.includes(only)) continue; count++; try { await f(); console.log('ok   ' + name); } catch (e) { bad++; console.log('FAIL ' + name + '\n' + e.message); } }
const chosen = tests.filter(t => t.name.includes(only)); if (process.env.SHOTS) fs.mkdirSync(process.env.SHOTS, { recursive: true });
if (chosen.length) {
  const alone = chosen.filter(t => t.name.startsWith('the preview')), together = chosen.filter(t => !alone.includes(t)); // the pointer of one page can stand still while others are drawn
  const c = await chrome(), end = async why => { console.log(why); await c.close(); process.exit(1); }; // nothing may be left behind
  for (const sig of ['SIGINT', 'SIGTERM']) process.once(sig, () => end('Stopped')); setTimeout(() => end('Took longer than ten minutes'), 600000).unref();
  try {
    const next = async (list = together) => { for (let t; (t = list.shift());) {
      count++; const T = await start({ site: t.given }), p = await c.page(), at = Date.now();
      try { await p.size(1440); await p.dark(false); await p.goto(T.url); await p.until("document.querySelector('h1,.hero')"); await t.f(p, T); assert.deepEqual(p.errors.filter(e => !/ERR_CONNECTION_REFUSED|Failed to load resource/.test(e)), []); const out = p.asked.filter(u => !u.startsWith(T.origin) && !u.startsWith(`http://127.0.0.1:${T.pPort}/`) && !/^(data|blob|about):/.test(u)); assert.deepEqual(out, [], 'asked elsewhere'); console.log(`ok   ${t.name} (${((Date.now() - at) / 1000).toFixed(1)} s)`); }
      catch (e) { bad++; console.log(`FAIL ${t.name}\n${e.message}\n${(e.stack || '').split('\n').filter(l => l.includes('run.mjs'))[0] || ''}\n${p.errors.join('\n')}`); if (process.env.FAILSHOT) await p.shot(`${process.env.FAILSHOT}/fail-${count}.png`).catch(() => {}); } finally { T.close(); await p.close().catch(() => {}); }
    } };
    await Promise.all([next(), next(), next(), next()]); await next(alone);
  } finally { await c.close(); }
}
console.log(`${count - bad} of ${count} passed in ${((Date.now() - began) / 1000).toFixed(0)} s`); process.exit(bad ? 1 : 0);
