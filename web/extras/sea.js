// The chart of the page as a background, with nothing to read.
//
// After `#` in the address: `day` for daylight, `seed=7` for one certain
// island. F or a double click: full screen. Space: the boats rest, or go on.

import { Fleet } from '../src/boats.js';
import { drawChart } from '../src/chart.js';

const HIDE_POINTER_AFTER = 3000;
/// The chart is drawn for a window of about this many pixels, and made larger
/// for a larger one. Else a big screen would have a big island and tiny boats.
const DRAWN_FOR = 1500 * 940;
/// The chart goes this far past the window on each side, as its depth lines are
/// closed along its edge.
const PAST_EDGE = 3;

const view = document.getElementById('view');
const sea = document.getElementById('sea');
const root = document.documentElement;
/// Not on the page: it only holds whether the boats are at anchor.
const anchor = document.createElement('button');
const fleet = new Fleet(document.getElementById('boats'), anchor);
const chance = String(Math.random());

function draw() {
  const wishes = new URLSearchParams(location.hash.slice(1));
  const isDay = wishes.has('day');
  root.classList.toggle('day', isDay);
  // The night colours are in the style for those who like the dark. Here the
  // address chooses, not the system.
  for (const rule of document.styleSheets[0].cssRules) {
    if (!(rule instanceof CSSMediaRule)) continue;
    rule.isNight ??= rule.media.mediaText.includes('prefers-color-scheme');
    if (rule.isNight) rule.media.mediaText = isDay ? 'not all' : 'all';
  }
  // The boats sail by day too.
  fleet.night = { matches: true };

  const scale = Math.max(1, Math.sqrt((innerWidth * innerHeight) / DRAWN_FOR));
  const [width, height] = [innerWidth, innerHeight].map((size) => size / scale + 2 * PAST_EDGE);
  view.style.cssText = `width: ${width}px; height: ${height}px; transform: scale(${scale}) translate(${-PAST_EDGE}px, ${-PAST_EDGE}px)`;
  const seed = `island ${wishes.get('seed') ?? chance}`;
  const isWide = width > height;
  const isOpen = drawChart(sea, {
    width,
    height,
    // Off the middle, and away from the right edge, where a Mac has its icons.
    x: width * (isWide ? 0.37 : 0.56),
    y: height * (isWide ? 0.56 : 0.6),
    radius: Math.min(width * (isWide ? 0.27 : 0.5), height * 0.39),
    pages: places(seed),
    seed,
    onPick: () => {},
  });
  if (!isDay) {
    // On the dark land the lighthouse is bright enough to be smaller.
    for (const part of sea.querySelectorAll('.light, .star')) part.setAttribute('transform', `${part.getAttribute('transform')} scale(0.8)`);
  }
  fleet.launch(width, height, isOpen, Math.max(3, Math.min(10, Math.round((width * height * scale) / 230000))));
}

/// Places without names, which give the island its shape. The front one, with
/// the lighthouse, is in the middle.
function places(seed) {
  const sum = [...seed].reduce((sum, character) => (sum * 31 + character.codePointAt(0)) % 9973, 7);
  return Array.from({ length: 4 + (sum % 12) }, (_, i) => ({ url: i === 0 ? '' : String(i), name: '' }));
}

const toggleFullScreen = () => (document.fullscreenElement ? document.exitFullscreen() : root.requestFullscreen()).catch(() => {});

addEventListener('dblclick', toggleFullScreen);
addEventListener('keydown', (event) => {
  if (event.ctrlKey || event.metaKey || event.altKey || event.repeat) return;
  if (event.key === 'f' || event.key === 'F') toggleFullScreen();
  if (event.key === ' ') {
    event.preventDefault();
    anchor.click();
  }
});

let pointerTimer;
function showPointer() {
  root.classList.remove('idle');
  clearTimeout(pointerTimer);
  pointerTimer = setTimeout(() => root.classList.add('idle'), HIDE_POINTER_AFTER);
}
addEventListener('pointermove', showPointer);
showPointer();

let drawTimer;
addEventListener('resize', () => {
  clearTimeout(drawTimer);
  drawTimer = setTimeout(draw, 150);
});
addEventListener('hashchange', draw);
draw();
