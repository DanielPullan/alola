// Writes a style sheet anew, with nothing in it that leads elsewhere.
//
// It is read in pieces by the rules of CSS (css-syntax-3), escapes included, as
// `u\72l(` is `url(` to a browser. What is written is made from those pieces:
// names and strings that had escapes are spelt out, each address is what
// `change` gives for it, and only the at-rules named here stay. A piece that is
// broken becomes a lone `!`, which makes a browser skip the same declaration
// that it would have skipped anyway. Where something is left out a space stays,
// or else its neighbours could grow into one word. At the end the result is read
// once more, and nothing is given if there is an address in it not made here.

/// Those that hold more CSS or describe something, and load nothing.
const AT_RULES = new Set(
  'media supports layer container scope starting-style keyframes -webkit-keyframes -moz-keyframes -o-keyframes font-face page property counter-style position-try'.split(' '),
);
const BROKEN = ' ! ';
/// Brackets in brackets. No real style comes near this, and a browser could take
/// very long over more.
const DEEPEST = 200;
const CLOSES = { '(': ')', '[': ']', '{': '}' };

/// The two ends of one, which CSS skips. Not written out, as this is in a page.
const HTML_COMMENT = /<!-{2}|-->/y;
const SPACE = /[ \t\n]+/y;
const NAME = /[-\w\u0080-\uffff]+/y;
const ESCAPE = /\\(?:([\da-f]{1,6})[ \t\n]?|([^\n])|$)/iy;
const NAME_START = /--|-?(?:[a-z_\u0080-\uffff]|\\(?:[^\n]|$))/iy;
const NUMBER = /[+-]?(?:\d*\.\d+|\d+)(?:e[+-]?\d+)?/iy;
const IN_STRING = { '"': /[^"\\\n]+/y, "'": /[^'\\\n]+/y };
const IN_ADDRESS = /[^"'()\\ \t\n\0-\x08\x0b\x0e-\x1f\x7f]+/y;
const BEFORE_CLOSE = /[^\\)]+/y;

/// Throws if the style can't be made safe.
/// `change(address)` gives the address to write, or null for none.
/// `open(address)` gives `{ css, change, open }` for an `@import`, or null.
export function cleanStyle(css, { change, open }) {
  const pieces = split(css);
  if (depthOf(pieces) > DEEPEST) throw new Error('This style is nested too deep.');
  const out = [];
  const write = (from, to, isTop) => {
    /// What is open here: its closing sign, and the name if it is a function.
    const stack = [];
    let mayImport = isTop;
    let at = from;
    let listEnd = 0;
    while (at < to) {
      const piece = pieces[at];
      const { kind, text } = piece;
      if (kind === 'at') {
        if (piece.name === 'import') {
          const end = endOfRule(pieces, at, to);
          const isBlock = pieces[end - 1]?.kind === 'sign' && pieces[end - 1].text === '}';
          out.push(mayImport && stack.length === 0 && !isBlock ? imported(pieces.slice(at + 1, end), open) : ' ');
          at = end;
        } else if (AT_RULES.has(piece.name)) {
          // An `@import` may only come after a list of layers, not after a block.
          listEnd = piece.name === 'layer' ? endOfList(pieces, at + 1, to) : -1;
          if (listEnd < 0) mayImport = false;
          out.push(`@${piece.name}`);
          at++;
        } else {
          out.push(' ');
          at = endOfRule(pieces, at, to);
        }
        continue;
      }
      if (at >= listEnd && kind !== 'space' && kind !== 'comment') mayImport &&= kind === 'sign' && text === ';';
      const within = stack.at(-1)?.name;
      if (kind === 'address') {
        out.push(address(change(piece.value)));
      } else if (kind === 'function') {
        const end = endOfBlock(pieces, at, to);
        const inside = pieces.slice(at + 1, end).filter((part) => part.kind !== 'space' && part.kind !== 'comment');
        if (piece.name === 'url' || piece.name === 'src') {
          // Only a plain string is an address. A variable could be anything.
          const isPlain = inside[0]?.kind === 'string' && (inside.length === 1 || inside[1].text === ')');
          out.push(address(isPlain ? change(inside[0].value) : null));
          at = end;
          continue;
        }
        if (piece.name === 'attr') {
          // Only its plain form, which gives text and never an address.
          const isPlain = inside[0]?.kind === 'name' && (inside.length === 1 || inside[1].text === ')');
          out.push(isPlain && !isSet(within) ? `attr(${inside[0].text})` : BROKEN);
          at = end;
          continue;
        }
        if (isSet(within) && !/^(type|calc|[a-z-]+-gradient)$/.test(piece.name)) {
          // Such as a variable, which could be a string and so an address.
          out.push(address(null));
          at = end;
          continue;
        }
        out.push(text);
        stack.push({ close: ')', name: piece.name });
      } else if (kind === 'string') {
        out.push(isSet(within) ? address(change(piece.value)) : quoted(piece.value));
      } else if (kind === 'sign' && CLOSES[text]) {
        out.push(text);
        stack.push({ close: CLOSES[text], name: '' });
      } else if (kind === 'sign' && /[)\]}]/.test(text)) {
        if (stack.at(-1)?.close === text) out.push(text) && stack.pop();
        else out.push(BROKEN);
      } else {
        out.push(text);
      }
      at++;
    }
    while (stack.length > 0) out.push(stack.pop().close);
  };
  write(0, pieces.length, true);
  const made = out.join('');
  if (!isSafe(split(made))) throw new Error('This style can’t be made safe.');
  return made;
}

function isSafe(pieces) {
  const stack = [];
  return pieces.every(({ kind, name, text, value }, at) => {
    const within = stack.at(-1);
    if (kind === 'function') stack.push(name);
    else if (kind === 'sign' && CLOSES[text]) stack.push('');
    else if (kind === 'sign' && /[)\]}]/.test(text)) stack.pop();
    if (kind === 'at') return AT_RULES.has(name);
    if (kind === 'function' && name === 'url') return pieces[at + 1]?.kind === 'string' && pieces[at + 2]?.text === ')';
    if (kind === 'string' && within === 'url') return /^(#|data:)/.test(value);
    return kind !== 'address' && !(kind === 'function' && name === 'src') && !(kind === 'string' && isSet(within));
  });
}

/// Those in which a string is an address too.
const isSet = (name) => ['image-set', '-webkit-image-set', 'image', 'cross-fade', '-webkit-cross-fade'].includes(name);
const address = (value) => `url(${quoted(value ?? 'data:,')})`;
/// `<` too: nobody reads this as HTML here, but someone may save the page.
const quoted = (value) => `"${value.replace(/["\\<\0-\x1f\x7f]/g, (character) => `\\${character.charCodeAt(0).toString(16)} `)}"`;

/// An `@import` becomes what is in the file, inside the conditions it had.
function imported(pieces, open) {
  const parts = pieces.filter(({ kind, text }, i) => kind !== 'comment' && !(i === pieces.length - 1 && text === ';'));
  const skip = () => {
    while (parts[0]?.kind === 'space') parts.shift();
  };
  const take = () => parts.splice(0, endOfBlock(parts, 0, parts.length));
  /// What is between the brackets, written by the same rules.
  const write = (some) => cleanStyle(some.map((part) => part.raw).join(''), { change: () => null, open: () => null }).trim();
  skip();
  const first = parts[0]?.kind === 'function' && parts[0].name === 'url' ? take().find(({ kind }) => kind === 'string') : parts.shift();
  if (first?.kind !== 'string' && first?.kind !== 'address') return ' ';
  const file = open(first.value);
  if (!file) return ' ';
  let css = cleanStyle(file.css, file);
  skip();
  const around = [];
  if (parts[0]?.name === 'layer') around.push(`@layer ${parts[0].kind === 'function' ? write(take().slice(1, -1)) : (parts.shift(), '')}`);
  skip();
  if (parts[0]?.kind === 'function' && parts[0].name === 'supports') around.push(`@supports (${write(take().slice(1, -1))})`);
  const media = write(parts);
  if (media) around.push(`@media ${media}`);
  for (const rule of around.reverse()) css = `${rule}{${css}}`;
  return ` ${css}\n`;
}

function depthOf(pieces) {
  const stack = [];
  let deepest = 0;
  for (const { kind, text } of pieces) {
    if (kind === 'function') stack.push(')');
    else if (kind === 'sign' && CLOSES[text]) stack.push(CLOSES[text]);
    else if (kind === 'sign' && text === stack.at(-1)) stack.pop();
    deepest = Math.max(deepest, stack.length);
  }
  return deepest;
}

/// The place of the `;` after the names from `at` on, or -1 if something else
/// comes first. It looks no further than needed: many rules in a row would take
/// long otherwise.
function endOfList(pieces, at, to) {
  while (at < to && (/^(space|comment|name)$/.test(pieces[at].kind) || /^[,.]$/.test(pieces[at].text))) at++;
  return at >= to || pieces[at].text === ';' ? at : -1;
}

/// The place after the block that begins at `at`.
function endOfBlock(pieces, at, to) {
  const stack = [];
  for (let i = at; i < to; i++) {
    const { kind, text } = pieces[i];
    if (kind === 'function') stack.push(')');
    else if (kind === 'sign' && CLOSES[text]) stack.push(CLOSES[text]);
    else if (kind === 'sign' && text === stack.at(-1)) stack.pop();
    if (stack.length === 0) return i + 1;
  }
  return to;
}

/// The place after the at-rule at `at`: after its `;` or its block, or before
/// the end of the block that it is in.
function endOfRule(pieces, at, to) {
  for (let i = at + 1; i < to; ) {
    const { kind, text } = pieces[i];
    if (kind === 'sign' && text === ';') return i + 1;
    if (kind === 'sign' && text === '}') return i;
    const end = endOfBlock(pieces, i, to);
    if (kind === 'sign' && text === '{') return end;
    i = end;
  }
  return to;
}

/// The pieces of a style sheet, all of it. `text` is how to write a piece,
/// `raw` how it was written, `name` and `value` what it means.
function split(source) {
  const css = source.replace(/\r\n?|\f/g, '\n').replaceAll('\0', '\ufffd');
  const pieces = [];
  let at = 0;
  const match = (pattern) => {
    pattern.lastIndex = at;
    const found = pattern.exec(css);
    if (found) at = pattern.lastIndex;
    return found;
  };
  const isNext = (pattern) => {
    pattern.lastIndex = at;
    return pattern.test(css);
  };
  /// Text of `plain` pieces and escapes, as what it means.
  const read = (plain) => {
    let value = '';
    let found;
    let isSpelt = true;
    for (;;) {
      if ((found = match(plain))) value += found[0];
      else if (css[at] === '\\' && (found = match(ESCAPE))) {
        value += letter(found);
        isSpelt = false;
      } else return { value, isSpelt };
    }
  };
  while (at < css.length) {
    const start = at;
    const add = (kind, text, more) => pieces.push({ kind, text: text ?? css.slice(start, at), raw: css.slice(start, at), ...more });
    const sign = css[at];
    if (match(SPACE)) {
      add('space');
    } else if (css.startsWith('/*', at)) {
      const end = css.indexOf('*/', at + 2);
      at = end < 0 ? css.length : end + 2;
      add('comment', '/**/');
    } else if (sign === '"' || sign === "'") {
      at++;
      let { value } = read(IN_STRING[sign]);
      // A line that ends in a backslash goes on in the next one.
      while (css.startsWith('\\\n', at)) {
        at += 2;
        value += read(IN_STRING[sign]).value;
      }
      if (css[at] === '\n') {
        add('broken', BROKEN);
      } else {
        at++;
        add('string', undefined, { value });
      }
    } else if (match(HTML_COMMENT)) {
      add('comment', '/**/');
    } else if (match(NUMBER)) {
      const number = css.slice(start, at);
      const unit = isNext(NAME_START) ? read(NAME) : null;
      add('number', unit ? number + spell(unit) : undefined);
    } else if (isNext(NAME_START)) {
      const name = read(NAME);
      const plain = name.value.toLowerCase();
      if (css[at] !== '(') {
        add('name', spell(name), { name: plain });
        continue;
      }
      at++;
      const inside = at;
      match(SPACE);
      if (plain !== 'url' || css[at] === '"' || css[at] === "'") {
        at = inside;
        add('function', `${spell(name)}(`, { name: plain });
        continue;
      }
      const { value } = read(IN_ADDRESS);
      match(SPACE);
      if (at >= css.length || css[at] === ')') {
        at++;
        add('address', undefined, { value });
      } else {
        while (at < css.length && css[at] !== ')') if (!match(BEFORE_CLOSE)) at += 2;
        at++;
        add('broken', BROKEN);
      }
    } else if (sign === '@' && (at++, isNext(NAME_START))) {
      add('at', '', { name: read(NAME).value.toLowerCase() });
    } else if (sign === '#' && (at++, isNext(NAME) || isNext(ESCAPE))) {
      const name = read(NAME);
      add('hash', `#${spell(name)}`);
    } else {
      at = start + 1;
      // Never `</`, for the same reason as in `quoted`.
      add('sign', sign === '<' && /[/!]/.test(css[at] ?? '') ? '< ' : sign === '\\' ? BROKEN : sign);
    }
  }
  return pieces;
}

function letter([, hex, plain]) {
  if (hex === undefined) return plain ?? '\ufffd';
  const code = parseInt(hex, 16);
  return code === 0 || code > 0x10ffff || (code >= 0xd800 && code < 0xe000) ? '\ufffd' : String.fromCodePoint(code);
}

/// A name as it was, or, if it had escapes, with only those that it needs.
function spell({ value, isSpelt }) {
  if (isSpelt) return value;
  return value.replace(/[\0-,./0-9:-@[-^`{-\x7f]|^-/g, (character) => `\\${character.charCodeAt(0).toString(16)} `);
}
