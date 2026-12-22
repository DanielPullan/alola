// Shows a made page inside this one, without giving it any power.
//
// - The frame is sandboxed without `allow-scripts`, so nothing in it runs. It
//   has `allow-same-origin`, which is only dangerous together with scripts.
//   With it, this page can fill the frame and see where a click in it leads.
// - The frame takes over the policy of this page, so it can load nothing but
//   what is written into it as `data:`. A browser may open an SVG that a style
//   uses as a document of its own, to which the policy doesn't apply, so that
//   isn't relied on: what is written into it is made here as well.
// - The policy doesn't stop all that makes a browser connect: hints such as
//   `preconnect`, and links that are followed. So the page isn't put in as it
//   is. It is read once, with DOMParser, which runs and loads nothing, and
//   built anew in the frame, element by element, from what allowed.js names.
//   It is never written out as HTML and read again, as the second reading can
//   find other elements than the first did.
// - No address of another place gets in. Styles are written anew by css.js, and
//   SVG files from the same list. Other pictures and fonts are known by their
//   bytes. All else, such as films, which can be lists of addresses, stays out.
//
// A page can give its fields names like `childNodes`, which then hide the real
// thing, so its elements are only read through the browser's own functions.

import { GONE, HTML, HTML_ATTRIBUTES, SVG, SVG_ATTRIBUTES } from './allowed.js';
import { isCovered } from './covered.js';
import { cleanStyle } from './css.js';
import { hasPictures, makeDataAddress, readDataAddress, typeOfBytes } from './media.js';
import { resolveAddress } from './paths.js';

const LARGEST = 12 * 1024 * 1024;
/// For all the files in one page together.
const LARGEST_PAGE = 40 * 1024 * 1024;
/// Style sheets in style sheets, and pictures in pictures.
const DEEPEST = 5;
const NOTHING = 'data:,';
const LINK = 'alola-page-';
/// At least as strict as that of this page, which holds in the frame as well.
const FRAME_POLICY =
  "default-src 'none'; img-src data:; font-src data:; style-src 'unsafe-inline'; form-action 'none'; base-uri 'none'";
const HTML_SPACE = 'http://www.w3.org/1999/xhtml';
const SVG_SPACE = 'http://www.w3.org/2000/svg';

const getter = (prototype, name) => {
  const { get } = Object.getOwnPropertyDescriptor(prototype, name);
  return (node) => get.call(node);
};
const childrenOf = getter(Node.prototype, 'childNodes');
const typeOf = getter(Node.prototype, 'nodeType');
const textOf = getter(Node.prototype, 'textContent');
const nameOf = getter(Element.prototype, 'localName');
const spaceOf = getter(Element.prototype, 'namespaceURI');
const rootOf = getter(Document.prototype, 'documentElement');
const get = (element, name) => Element.prototype.getAttribute.call(element, name);
const namesOf = (element) => Element.prototype.getAttributeNames.call(element);

/// Makes pages that can be shown. `files` is path → bytes.
export class Preview {
  constructor(files, address) {
    this.files = files;
    this.home = address ? new URL('.', address).href : '';
  }

  /// Builds the page in `into`, the empty document of a frame. Gives the pages
  /// its links lead to, and what was left out: addresses of other places, and
  /// files too large to show.
  build(path, into) {
    const page = { into, path, targets: [], outside: new Set(), large: new Set(), scripts: false, away: false, media: false, unread: 0, ready: new Map(), size: 0 };
    page.whole = page;
    const parsed = new DOMParser().parseFromString(new TextDecoder().decode(this.files.get(path)), 'text/html');
    const [made] = this.element(rootOf(parsed), page);
    // Into the root that is there: under a new one, WebKit may lay nothing out
    // until it next paints.
    const root = rootOf(into);
    for (const name of namesOf(made)) root.setAttribute(name, get(made, name));
    root.replaceChildren(...childrenOf(made));
    return page;
  }

  /// What a node of the page becomes: any number of new nodes.
  node(node, page) {
    if (typeOf(node) === Node.TEXT_NODE) return [page.into.createTextNode(textOf(node))];
    return typeOf(node) === Node.ELEMENT_NODE ? this.element(node, page) : [];
  }

  element(element, page) {
    const name = nameOf(element);
    const space = spaceOf(element);
    const isSvg = space === SVG_SPACE;
    if (name === 'script') page.scripts = true;
    if (name === 'style') return this.styleElement(textOf(element), get(element, 'media'), get(element, 'type'), page);
    if (name === 'link' && !isSvg) return this.styleLink(element, page);
    if (isSvg && (name === 'title' || name === 'desc')) return [];
    if (GONE.has(name)) {
      const address = get(element, 'src') ?? get(element, 'data');
      if (address && name !== 'script') this.place(address, page.path, page);
      return [];
    }
    if (page.isPicture && !isSvg) return [];
    if (!isSvg && (name === 'video' || name === 'audio')) return this.mediaBox(element, name, page);
    if (space !== HTML_SPACE && !isSvg) return [page.into.createTextNode(textOf(element))];

    const children = [];
    for (const child of childrenOf(element)) children.push(...this.node(child, page));
    if (!(isSvg ? SVG : HTML).has(name)) return children;
    const made = page.into.createElementNS(space, name);
    for (const attribute of namesOf(element)) this.attribute(element, made, attribute, isSvg, page);
    for (const child of children) made.appendChild(child);
    return [made];
  }

  /// Films and sound aren't taken in. Some browsers let such a file be a list
  /// of addresses to load.
  mediaBox(element, name, page) {
    page.media = true;
    const box = page.into.createElement('span');
    const size = ['width', 'height'].map((side) => [side, parseInt(get(element, side), 10)]).filter(([, value]) => value > 0);
    box.setAttribute('style', `${size.map(([side, value]) => `${side}:${value}px;`).join('')}display:inline-block;box-sizing:border-box;max-width:100%;padding:1em 2em;border:1px solid;font:1rem sans-serif;opacity:.7`);
    box.textContent = name === 'video' ? 'video' : 'sound';
    return [box];
  }

  attribute(element, made, name, isSvg, page) {
    const value = get(element, name);
    const put = (as, text) => made.setAttribute(as, text);
    const tag = nameOf(element);
    if (name === 'style') {
      put(name, this.style(value, page.path, page));
    } else if (/^(aria|data)-[a-z0-9_.-]+$/.test(name)) {
      put(name, value);
    } else if (name === 'href' || name === 'xlink:href') {
      this.link(made, tag, value, isSvg, page);
    } else if (isSvg) {
      // Some of these are read as CSS, which may hold an address.
      if (SVG_ATTRIBUTES.has(name)) put(name, /[\\(]/.test(value) ? this.style(value, page.path, page) : value);
    } else if (name === 'src' || name === 'background') {
      put(name, this.data(value, page.path, page));
    } else if (name === 'srcset') {
      // One picture is enough here: the first that is in the site.
      const local = value.split(/,\s+|\s+/).filter((part) => part && !/^[\d.]+[wxh],?$/.test(part));
      const found = local.map((part) => this.data(part, page.path, page)).find((data) => data !== NOTHING);
      if (found) put(name, found);
    } else if (HTML_ATTRIBUTES.has(name) && !(name === 'title' && made.hasAttribute('title'))) {
      put(name, value);
    }
  }

  link(made, tag, value, isSvg, page) {
    if (tag !== 'a' && tag !== 'area') {
      // Inside an SVG: a part of the same picture, or a picture.
      if (value.startsWith('#')) made.setAttribute('href', value);
      else if (isSvg && (tag === 'image' || tag === 'feImage')) made.setAttribute('href', this.data(value, page.path, page));
      return;
    }
    if (page.isPicture) return;
    const place = this.place(value, page.path, null);
    if (place?.path === page.path) {
      made.setAttribute('href', `about:srcdoc#${encodeURIComponent(place.fragment)}`);
    } else if (place && /\.html?$/i.test(place.path)) {
      page.targets.push(place);
      made.setAttribute('href', `about:srcdoc#${LINK}${page.targets.length - 1}`);
    } else {
      // Not a page of the site. It gets no address, only words that say it.
      made.setAttribute('title', value);
      if (/^\s*(https?:|[\\/]{2})/i.test(value)) page.away = true;
    }
  }

  styleLink(link, page) {
    const kinds = (get(link, 'rel') ?? '').toLowerCase().split(/\s+/);
    const isStyle = kinds.includes('stylesheet') && !kinds.includes('alternate');
    const place = this.place(get(link, 'href') ?? '', page.path, isStyle ? page : null);
    if (!isStyle || !place) return [];
    return this.styleElement(null, get(link, 'media'), null, page, place.path);
  }

  /// All styles go in as text of a new <style>, from a file or from the page.
  styleElement(css, media, type, page, file) {
    if (type && type.trim().toLowerCase() !== 'text/css') return [];
    const style = page.into.createElementNS(page.isPicture ? SVG_SPACE : HTML_SPACE, 'style');
    if (media) style.setAttribute('media', media);
    style.textContent = file ? this.style(this.text(file), file, page) : this.style(css, page.path, page);
    return [style];
  }

  text(path) {
    return new TextDecoder().decode(this.files.get(path));
  }

  /// The file of the site that an address means, or null. Other places that
  /// the page would load something from are noted, if `page` is given.
  place(address, from, page) {
    const place = resolveAddress(address, from, (path) => this.files.has(path), this.home);
    if (!place?.outside) return place;
    page?.outside.add(address.trim());
    return null;
  }

  /// A picture or a font as a `data:` address made here, or NOTHING. It never
  /// has a `#` part: with one, a browser may look for more in it than a picture.
  data(address, from, page) {
    const isData = /^\s*data:/i.test(address);
    const place = isData ? null : this.place(address, from, page);
    if (!isData && !place) return NOTHING;
    const key = isData ? address : place.path;
    const { ready } = page;
    if (!ready.has(key)) {
      // A picture that holds itself ends here.
      ready.set(key, NOTHING);
      ready.set(key, this.newData(isData ? readDataAddress(address) : this.file(place.path), place?.path ?? from, page, isData ? 'a picture in the page' : place.path));
    }
    return ready.get(key);
  }

  file(path) {
    return { bytes: this.files.get(path), isSvg: /\.svg$/i.test(path) };
  }

  newData(found, path, page, name) {
    if (!found) return NOTHING;
    let { bytes } = found;
    let type = typeOfBytes(bytes);
    if (type.startsWith('font/') && hasPictures(bytes)) return NOTHING;
    if (!type && !found.isSvg) return NOTHING;
    if (bytes.length <= LARGEST && !type) {
      bytes = this.svg(new TextDecoder().decode(bytes), path, page);
      type = 'image/svg+xml';
      if (!bytes) return NOTHING;
    }
    if (bytes.length > LARGEST || !this.fits(bytes.length, page)) {
      page.large.add(name);
      return NOTHING;
    }
    return makeDataAddress(bytes, type);
  }

  /// An SVG file built anew like a page, from its shapes alone. It is read as
  /// XML and written as XML, which has one reading only.
  svg(text, path, page) {
    const depth = (page.depth ?? 0) + 1;
    if (depth > DEEPEST) return null;
    const parsed = new DOMParser().parseFromString(text, 'image/svg+xml');
    const root = rootOf(parsed);
    if (nameOf(root) !== 'svg' || spaceOf(root) !== SVG_SPACE) return null;
    const into = document.implementation.createDocument(SVG_SPACE, 'svg');
    const [made] = this.element(root, { ...page, into, path, depth, isPicture: true });
    return new TextEncoder().encode(new XMLSerializer().serializeToString(made));
  }

  /// Counts what goes into the page, and says whether there is room for it.
  fits(size, { whole }) {
    if (whole.size + size > LARGEST_PAGE) return false;
    whole.size += size;
    return true;
  }

  /// The style without anything that leads elsewhere.
  style(css, from, page) {
    try {
      return cleanStyle(css, this.rules(css, from, page, 0));
    } catch {
      page.whole.unread++;
      return '';
    }
  }

  /// What css.js asks about the addresses in a style from the file `from`.
  rules(css, from, page, depth) {
    return {
      css,
      change: (address) => {
        if (/^\s*#/.test(address)) return address.trim();
        const data = this.data(address, from, page);
        // Here it is one more copy, as it becomes a part of the text.
        if (data.length < 10000 || this.fits(data.length, page)) return data;
        page.large.add(this.place(address, from, null)?.path ?? 'a picture in a style');
        return NOTHING;
      },
      open: (address) => {
        const isData = /^\s*data:/i.test(address);
        const place = isData ? null : this.place(address, from, page);
        if (depth >= DEEPEST || (!isData && !place)) return null;
        const bytes = isData ? readDataAddress(address)?.bytes : this.files.get(place.path);
        if (!bytes || !this.fits(bytes.length, page)) return null;
        return this.rules(new TextDecoder().decode(bytes), place?.path ?? from, page, depth + 1);
      },
    };
  }
}

/// Shows pages in `holder`. `onOpen` is called with each page shown, and
/// `onFail` with one that can't be.
export class PreviewFrame {
  constructor(holder, preview, onOpen, onFail) {
    this.holder = holder;
    this.preview = preview;
    this.onOpen = onOpen;
    this.onFail = onFail;
  }

  open(path, fragment = '', isFollowed = false) {
    this.close();
    // A new frame each time, so that no old page stays in the history.
    const frame = document.createElement('iframe');
    frame.setAttribute('sandbox', 'allow-same-origin');
    frame.setAttribute('referrerpolicy', 'no-referrer');
    frame.title = 'Preview of the page';
    // The frame begins with these rules and nothing else, and this is all that
    // is ever read as HTML. They hold for what is built in it afterwards.
    frame.srcdoc = `<!doctype html><meta http-equiv="Content-Security-Policy" content="${FRAME_POLICY}"><meta http-equiv="x-dns-prefetch-control" content="off">`;
    frame.addEventListener('load', () => this.fill(frame, path, fragment, isFollowed), { once: true });
    this.holder.replaceChildren(frame);
    this.frame = frame;
  }

  fill(frame, path, fragment, isFollowed) {
    if (this.frame !== frame) return;
    let page;
    try {
      page = this.preview.build(path, frame.contentDocument);
    } catch {
      // Such as a page too large for the memory. Said below.
    }
    if (!page || childrenOf(rootOf(frame.contentDocument)).length === 0) {
      this.close();
      this.onFail(path);
      return;
    }
    page.isCovered = page.scripts && isCovered(frame);
    // Who follows a link with the keyboard goes on in the new page.
    if (isFollowed) frame.focus();
    if (fragment) this.scrollTo(frame, fragment);
    // A click in the frame changes only the part after `#`. Some browsers
    // send no events out of a frame without scripts, so it is looked at.
    this.timer = setInterval(() => {
      const chosen = new RegExp(`^#${LINK}(\\d+)$`).exec(frame.contentWindow?.location.hash ?? '');
      const target = chosen && page.targets[Number(chosen[1])];
      if (target) this.open(target.path, target.fragment, true);
    }, 150);
    this.onOpen(path, page);
  }

  /// Again once the pictures are there, as they move what is below them.
  scrollTo(frame, fragment) {
    const inner = frame.contentDocument;
    const target = Document.prototype.getElementById.call(inner, fragment);
    if (!target) return;
    Element.prototype.scrollIntoView.call(target);
    const at = frame.contentWindow.scrollY;
    const pictures = [...Document.prototype.querySelectorAll.call(inner, 'img')].filter((picture) => !picture.complete);
    const loaded = pictures.map((picture) => new Promise((done) => (picture.onload = picture.onerror = done)));
    Promise.all(loaded).then(() => {
      if (this.frame === frame && frame.contentWindow.scrollY === at) Element.prototype.scrollIntoView.call(target);
    });
  }

  close() {
    clearInterval(this.timer);
    this.frame = null;
    this.holder.replaceChildren();
  }
}
