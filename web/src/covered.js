// Tells whether a page is likely to show nothing until its script runs: under a
// cover that turns a ring, or with all of its text hidden. It is only a guess, for
// a sentence below the preview, and says no if in doubt.

const MOST = 60;
const COVERS = 0.95;
/// Such a cover says no more than "Loading, please wait".
const FEW_WORDS = 40;

const all = (node, selector) => [...Document.prototype.querySelectorAll.call(node, selector)];
const parentOf = Object.getOwnPropertyDescriptor(Node.prototype, 'parentElement').get;
const textOf = Object.getOwnPropertyDescriptor(Node.prototype, 'textContent').get;
const childrenOf = Object.getOwnPropertyDescriptor(Node.prototype, 'childNodes').get;
const boxOf = (element) => Element.prototype.getBoundingClientRect.call(element);
const isIn = (inner, outer) => Node.prototype.contains.call(outer, inner);
const wordsIn = (node) => textOf.call(node).trim();
const seen = { opacityProperty: true, visibilityProperty: true };

export function isCovered(frame) {
  const page = frame.contentDocument;
  const { innerWidth: width, innerHeight: height } = frame.contentWindow;
  if (!width || !height) return false;
  const written = all(page, 'body *').filter((element) => !/^(style|title|option)$/i.test(element.tagName + '') && [...childrenOf.call(element)].some((node) => node.nodeType === Node.TEXT_NODE && wordsIn(node)));
  if (written.length === 0) return false;

  const shown = written.filter((element) => Element.prototype.checkVisibility?.call(element, seen) ?? true);
  // Text in a movement that begins with nothing comes by itself.
  if (shown.length === 0) return !written.some(isMoving) && !all(page, 'img, svg').some((picture) => Element.prototype.checkVisibility?.call(picture, seen) ?? true);

  // A heading that is there but can't be seen, and no text round it.
  const isHere = (element) => {
    const { left, right, top, bottom, width: wide, height: high } = boxOf(element);
    return wide > 1 && high > 1 && right > 0 && bottom > 0 && left < width && top < height;
  };
  const here = shown.filter(isHere);
  const isHeading = (element) => all(page, 'h1, h2').some((heading) => isIn(element, heading));
  if (here.length === 0) return written.some((element) => isHere(element) && isHeading(element) && !isMoving(element));

  // What lies over the middle of each piece of text that one should see now?
  let cover = null;
  let looked = 0;
  for (const element of here) {
    const box = boxOf(element);
    const [x, y] = [box.x + box.width / 2, box.y + box.height / 2];
    if (box.width < 1 || box.height < 1 || x < 0 || y < 0 || x >= width || y >= height) continue;
    if (cover && isIn(element, cover)) continue;
    const top = Document.prototype.elementFromPoint.call(page, x, y);
    if (!top || isIn(top, element) || isIn(element, top)) {
      // Text of the cover itself is looked at below.
      if (top && coverOf(top, width, height)) continue;
      return false;
    }
    const found = coverOf(top, width, height);
    if (!found || isIn(element, found) || (cover && found !== cover)) return false;
    cover = found;
    if (++looked >= MOST) break;
  }
  return cover !== null && wordsIn(cover).length <= FEW_WORDS && !isMoving(cover);
}

/// The element round `element` that hides the whole window, or null.
function coverOf(element, width, height) {
  for (let one = element; one; one = parentOf.call(one)) {
    const style = getComputedStyle(one);
    if (style.position !== 'fixed' && style.position !== 'absolute') continue;
    const box = boxOf(one);
    const across = Math.min(box.right, width) - Math.max(box.left, 0);
    const down = Math.min(box.bottom, height) - Math.max(box.top, 0);
    if (across < width * COVERS || down < height * COVERS) continue;
    return isSolid(style.backgroundColor) && isOpaque(one) ? one : null;
  }
  return null;
}

/// `rgb(1, 2, 3)`, or with a fourth number near 1. Other kinds count as not.
function isSolid(colour) {
  const [, , , , alpha = '1'] = /^rgba?\(([\d.]+), ([\d.]+), ([\d.]+)(?:, ([\d.]+))?\)$/.exec(colour) ?? [0, 0, 0, 0, '0'];
  return Number(alpha) > 0.9;
}

function isOpaque(element) {
  let opacity = 1;
  for (let one = element; one; one = parentOf.call(one)) opacity *= Number(getComputedStyle(one).opacity);
  return opacity > 0.9;
}

/// Whether it, or what it is in, moves by its style alone, and so may go away.
function isMoving(element) {
  for (let one = element; one; one = parentOf.call(one)) if (Element.prototype.getAnimations.call(one).length > 0) return true;
  return false;
}
