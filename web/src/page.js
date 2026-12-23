// The page: takes the site, starts the worker and shows what came of it.
// All that comes from a site goes in as text, never as HTML.

import { Fleet } from './boats.js';
import { drawChart, markOpen } from './chart.js';
import { Failure } from './failure.js';
import { entriesOf, gatherDropped, gatherList } from './gather.js';
import { isHidden, hasUnclearRules, lacksTheme, ownFiles, sayLeftOut, sortNotes } from './notes.js';
import { Preview, PreviewFrame } from './preview.js';
import { buffersIn, withBytes } from './read.js';

/// Then Chrome and WebKit are stricter with the files they give.
const isFromDisk = location.protocol === 'file:';
const $ = (id) => document.getElementById(id);
const count = (number, one, many) => `${number.toLocaleString('en-GB')} ${number === 1 ? one : many}`;

const SHOWN = 8;

let worker = null;
/// Goes up with each start and cancel, so that late answers are dropped.
let turn = 0;
let made = null;
const fleet = new Fleet($('boats'), $('boats-button'));

// The four things the page can be: ready, working, failed, done.

function show(state) {
  $('welcome').hidden = state !== 'ready' && state !== 'working';
  $('failure').hidden = state !== 'failed';
  $('result').hidden = state !== 'done';
  $('drop').hidden = state !== 'ready' && state !== 'failed';
  $('working').hidden = state !== 'working';
  for (const id of ['pages', 'notes']) $(id).hidden = state !== 'done';
  $('limits').hidden = state === 'done';
  $('address').disabled = state === 'working';
  $('chart').classList.toggle('busy', state === 'working');
  $('chart').classList.toggle('charted', state === 'done');
  fleet.rest(state === 'working');
  draw();
}

function stop() {
  turn++;
  worker?.terminate();
  worker = null;
}

function reset() {
  stop();
  if (made) {
    made.frame.close();
    URL.revokeObjectURL(made.zip);
    made = null;
  }
  // Nothing of the last site stays in the page.
  for (const id of ['result-title', 'result-count', 'page-name', 'page-aside', 'page-list', 'note-groups', 'own-count', 'own-list', 'theme-words', 'rules-above-names', 'failure-what', 'failure-next', 'failure-details']) {
    $(id).replaceChildren();
  }
  $('page-aside').removeAttribute('title');
  $('download').removeAttribute('href');
  $('download').removeAttribute('download');
  $('theme-lacks').hidden = true;
  $('rules-lack').hidden = $('rules-unclear').hidden = $('rules-above').hidden = true;
  $('own-files').hidden = true;
  $('own-files').open = false;
}

function step(text) {
  $('step').textContent = `${text}…`;
  $('status').textContent = text;
}

/// `gather` gives the job for the worker: `{ zip }` or `{ site }`.
async function start(gather) {
  const address = readAddress();
  if (address === null) return;
  reset();
  const mine = turn;
  step('Looking for the site');
  show('working');
  $('cancel').focus();
  try {
    let job = await gather();
    if (mine !== turn) return;
    if (isFromDisk) {
      step('Reading your files');
      job = await withBytes(job, () => mine === turn);
      if (mine !== turn) return;
    }
    const source = URL.createObjectURL(new Blob([$('worker').textContent], { type: 'text/javascript' }));
    worker = new Worker(source);
    worker.onmessage = ({ data }) => {
      if (data.kind === 'step') step(data.text);
      else if (data.kind === 'done') finish(data, address);
      else fail(data);
    };
    worker.onerror = (event) => fail(new Failure('The work stopped, and the page doesn’t know why.', 'Load the page again and try once more. An up-to-date browser may help.', event.message));
    worker.postMessage({ ...job, address, engine: $('engine').textContent }, buffersIn(job));
    // Not before the worker has read it.
    worker.addEventListener('message', () => URL.revokeObjectURL(source), { once: true });
  } catch (error) {
    if (mine !== turn) return;
    fail(error instanceof Failure ? error : new Failure('Something went wrong that the page didn’t expect.', 'Load the page again and try once more.', String(error)));
  }
}

function fail({ what, next, details }) {
  stop();
  $('failure-what').textContent = what;
  $('failure-next').textContent = next;
  $('failure-details').textContent = details;
  $('failure-details').hidden = !details;
  $('status').textContent = '';
  show('failed');
  $('failure-what').focus();
}

function finish({ report, files, zip, size, links, guessed, hasRules, rulesAbove }, address) {
  stop();
  const pages = report.pages
    .map((page) => ({ ...page, name: nameOf(page, report) }))
    .sort((a, b) => (a.url !== '') - (b.url !== '') || a.url.localeCompare(b.url));
  made = {
    pages,
    // Rocks on the chart. What may be hidden on purpose is none.
    skipped: report.skipped.filter((item) => !isHidden(item)).map((item) => item.what || item.file || 'a page'),
    seed: report.title + pages.length,
    zip: URL.createObjectURL(zip),
    frame: new PreviewFrame($('frame'), new Preview(files, address), opened, unshown),
  };
  $('result-title').textContent = report.title ? `${report.title} is ready` : 'Your site is ready';
  const left = sayLeftOut(report.skipped);
  $('result-count').textContent =
    `${count(pages.length, 'page', 'pages')}${report.assets > 0 ? ` and ${count(report.assets, 'other file', 'other files')}` : ''}, ${size} unpacked.` +
    (left ? ` ${left}` : '');
  $('download').href = made.zip;
  $('download').download = `${zipName(report.title)}.zip`;
  $('status').textContent = '';
  const own = ownFiles([...files.keys()], report.pages, report.made);
  $('own-count').textContent = `${count(own.length, 'file', 'files')} from your site’s folder`;
  $('own-list').replaceChildren(...own.map((file) => make('li', file)));
  $('own-files').hidden = own.length === 0;

  $('page-list').replaceChildren(
    ...pages.map((page, index) => {
      const button = make('button', page.name);
      button.type = 'button';
      button.addEventListener('click', () => made.frame.open(pages[index].file));
      return make('li', button);
    }),
  );
  const notes = [
    ...report.notes,
    ...links.map((file) => ({ kind: 'left-out', text: 'This is a link to another file. The zip doesn’t hold the file itself.', file })),
    ...guessed.map((file) => ({ kind: 'other', text: 'Your zip doesn’t say in which alphabet this name is written. If a letter in it is wrong, drop the folder instead.', file })),
  ];
  const groups = sortNotes(report.skipped, notes);
  $('theme-words').textContent = lacksTheme(notes);
  $('theme-lacks').hidden = $('theme-words').textContent === '';
  $('rules-lack').hidden = hasRules;
  $('rules-unclear').hidden = !hasUnclearRules(notes);
  $('rules-above-names').textContent = rulesAbove.join(', ');
  $('rules-above').hidden = rulesAbove.length === 0;
  showNotes(groups);
  show('done');
  $('notes').hidden = $('to-notes').hidden = groups.length === 0;
  const front = pages.find((page) => page.url === '') ?? pages[0];
  made.frame.open(front.file);
  scrollTo(0, 0);
  $('result-title').focus();
}

const nameOf = (page, report) => page.url || report.title || 'Front page';

const zipName = (title) =>
  title.normalize('NFD').toLowerCase().replace(/\p{M}/gu, '').replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '').slice(0, 60) || 'static-site';

/// Called by the preview for each page it shows.
function opened(file, { outside, large, scripts, away, media, unread, isCovered }) {
  showName(file);
  const words = [];
  if (isCovered) words.push('It looks as if this page stays covered or hidden until its script runs, and scripts don’t run here. To see it, open it from the zip.');
  if (outside.size > 0) words.push(`${count(outside.size, 'thing from another place isn’t', 'things from other places aren’t')} shown, as nothing is loaded here.`);
  if (away) words.push('Links to other places don’t open here, but they work in the zip.');
  if (scripts && !isCovered) words.push('The page’s scripts don’t run here, so parts of it may look different or not show at all. They are in the zip.');
  if (media) words.push('Films and sound aren’t played here, but they are in the zip.');
  if (unread > 0) words.push(`${count(unread, 'style', 'styles')} couldn’t be read, so the page may look different here.`);
  if (large.size > 0) words.push(`${count(large.size, 'file is', 'files are')} too large for the preview, but in the zip.`);
  sayAside(words, [...outside]);
}

/// Called for a page that can't be shown.
function unshown(file) {
  showName(file);
  sayAside(['The preview can’t show this page. It is in the zip, so look at it there.'], []);
}

function showName(file) {
  const index = made.pages.findIndex((page) => page.file === file);
  $('page-name').textContent = file;
  [...$('page-list').children].forEach((item, i) => {
    if (i === index) item.firstChild.setAttribute('aria-current', 'page');
    else item.firstChild.removeAttribute('aria-current');
  });
  markOpen($('sea'), index);
}

function sayAside(words, outside) {
  $('page-aside').textContent = words.join(' ');
  $('page-aside').title = outside.join('\n');
  $('page-aside').hidden = words.length === 0;
}

function showNotes(groups) {
  $('note-groups').replaceChildren(
    ...groups.map(({ heading, items, isFolded }) => {
      const list = [make('ul', ...items.slice(0, SHOWN).map(noteItem))];
      if (items.length > SHOWN) list.push(fold(`${items.length - SHOWN} more`, make('ul', ...items.slice(SHOWN).map(noteItem))));
      return make('div', make('h3', heading), ...(isFolded ? [fold('Show them', ...list)] : list));
    }),
  );
}

function noteItem({ text, files, details }) {
  const item = make('li', text, ...files.slice(0, SHOWN).map((file) => make('small', file)));
  if (files.length > SHOWN) item.append(fold(`${files.length - SHOWN} more files`, ...files.slice(SHOWN).map((file) => make('small', file))));
  if (details.length > 0) item.append(fold('Details', ...details.map((detail) => make('small', detail))));
  return item;
}

const fold = (words, ...children) => make('details', make('summary', words), ...children);

function make(name, ...children) {
  const element = document.createElement(name);
  element.append(...children);
  return element;
}

/// The address as typed, '' for none, or null if it can't be one.
function readAddress() {
  const field = $('address');
  let text = field.value.trim();
  if (text && !/^[a-z][a-z0-9+.-]*:/i.test(text)) text = `https://${text}`;
  let address = '';
  if (text && !/[\s?#]/.test(text)) {
    try {
      const url = new URL(text);
      if (/^https?:$/.test(url.protocol) && !url.username) address = url.href;
    } catch {
      // Said below.
    }
  }
  const isWrong = Boolean(text) && !address;
  field.setAttribute('aria-invalid', String(isWrong));
  $('address-help').textContent = isWrong
    ? 'This doesn’t look like an address of a site. Write it as https://example.com/ or leave it empty.'
    : 'Some places need the whole address, such as links for search engines and social media.';
  if (!isWrong) return address;
  if ($('welcome').hidden) show('ready');
  field.focus();
  return null;
}

// Ways in: two buttons and a drop anywhere on the page.

/// Safari, and every browser on an iPhone or iPad, has WebKit as its engine,
/// which leaves hidden files out of a folder. So these are asked for a zip.
if (navigator.vendor.startsWith('Apple')) {
  $('zip-first').hidden = false;
  $('zip-words').hidden = $('both-words').hidden = true;
  for (const id of ['choose-folder', 'choose-zip']) $(id).setAttribute('aria-describedby', 'zip-first');
  $('what-to-drop').textContent = 'Drop a zip of the site’s folder on the island.';
  $('choose-folder').parentElement.before($('choose-zip').parentElement);
}
/// Where the keyboard goes on after a cancel or for another site.
const firstButton = document.querySelector('#drop button');

const isZip = (file) => /\.zip$/i.test(file.name) || /zip/.test(file.type);

$('choose-folder').addEventListener('click', () => $('folder').click());
$('choose-zip').addEventListener('click', () => $('zip').click());
$('folder').addEventListener('change', ({ target }) => {
  const list = [...target.files];
  target.value = '';
  if (list.length > 0) start(async () => ({ site: await gatherList(list) }));
});
$('zip').addEventListener('change', ({ target }) => {
  const [file] = target.files;
  target.value = '';
  if (file) start(async () => ({ zip: file }));
});

let over = 0;
const hasFiles = (event) => event.dataTransfer?.types.includes('Files');
const setOver = (value) => {
  over = value;
  $('chart').classList.toggle('over', over > 0);
  // The frame would keep what is dragged over it to itself.
  $('frame').classList.toggle('passed', over > 0);
  $('drop-words').textContent = over > 0 ? 'Let go' : 'Drop your site here';
};
addEventListener('dragenter', (event) => {
  if (hasFiles(event)) setOver(over + 1);
});
addEventListener('dragleave', (event) => {
  if (hasFiles(event)) setOver(Math.max(0, over - 1));
});
addEventListener('dragover', (event) => {
  // Without this the browser would open the file in place of the page.
  if (hasFiles(event)) event.preventDefault();
});
addEventListener('drop', (event) => {
  if (!hasFiles(event)) return;
  event.preventDefault();
  setOver(0);
  // Both lists are empty once this function has ended.
  const files = [...event.dataTransfer.files];
  const isFolder = [...event.dataTransfer.items].some((item) => item.webkitGetAsEntry?.()?.isDirectory);
  const entries = entriesOf(event.dataTransfer.items, isFromDisk);
  if (worker) return;
  if (files.length === 1 && isZip(files[0]) && !isFolder) start(async () => ({ zip: files[0] }));
  else start(async () => ({ site: await gatherDropped(await entries) }));
});

$('cancel').addEventListener('click', () => {
  reset();
  $('status').textContent = 'Cancelled';
  show('ready');
  firstButton.focus();
});
for (const button of document.querySelectorAll('[data-again]')) {
  button.addEventListener('click', () => {
    reset();
    show('ready');
    firstButton.focus();
  });
}

$('open-licences').addEventListener('click', () => $('licences').showModal());
$('close-licences').addEventListener('click', () => $('licences').close());

const sayOffline = () => ($('offline').textContent = navigator.onLine ? '' : 'You are offline now. Go ahead and drop your site.');
addEventListener('offline', sayOffline);
addEventListener('online', sayOffline);
sayOffline();

// The chart is drawn for the size it has, and again when that changes.

/// The boxes of the lines and buttons on the island, which has to be under them.
function wordsAshore() {
  const range = document.createRange();
  return [...$('landing').querySelectorAll('p:not(.actions), button')].flatMap((part) => {
    range.selectNodeContents(part);
    const boxes = part.localName === 'button' ? [part.getBoundingClientRect()] : [...range.getClientRects()];
    return boxes.filter((box) => box.width > 0);
  });
}

function draw() {
  const sea = $('sea');
  const whole = sea.getBoundingClientRect();
  if (whole.width === 0) return;
  const within = (box) => ({ left: box.left - whole.left, right: box.right - whole.left, top: box.top - whole.top, bottom: box.bottom - whole.top });
  const land = within($('landing').getBoundingClientRect());
  const texts = [...document.querySelectorAll('.title-block > :not([hidden])')].map((part) => within(part.getBoundingClientRect()));
  const [wide, high] = [land.right - land.left, land.bottom - land.top];
  const button = $('boats-button').getBoundingClientRect();
  if (button.width > 0) texts.push(within(button));
  const isOpen = drawChart(sea, {
    width: whole.width,
    height: whole.height,
    x: (land.left + land.right) / 2,
    y: (land.top + land.bottom) / 2,
    radius: Math.min(wide * 0.46, high * 0.5, 330),
    pages: made?.pages ?? null,
    skipped: made?.skipped,
    seed: made?.seed,
    avoid: made ? texts : [...texts, ...[...$('landing').children].map((part) => within(part.getBoundingClientRect()))],
    ashore: made ? [] : wordsAshore().map(within),
    onPick: (index) => made.frame.open(made.pages[index].file),
  });
  fleet.launch(whole.width, whole.height, isOpen);
}

let drawnFor = '';
new ResizeObserver(() => {
  const { width, height } = $('chart').getBoundingClientRect();
  if (`${width}x${height}` === drawnFor) return;
  drawnFor = `${width}x${height}`;
  draw();
}).observe($('chart'));

show('ready');
