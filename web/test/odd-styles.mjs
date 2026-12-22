// Styles made by chance, with an address that must not be asked for. A seed gives
// the same styles each time. After a test by the reviewer of css.js.

const JUNK = ['/**/', '/*', '*/', '<!--', '-->', '\\', '\\\n', '\n', '\r', '\f', '\0', '"',"'",'(', ')', '[', ']', '{', '}', ';', ':', ',', '!', '@', '#', '\\"',"\\'",'\\)', '\\(', '\ud800', '\ufeff', '\u00a0', 'url(', 'u', 'rl(', 'url', 'src(', '-', '--', '+', '1', '1e', '.5', 'e3', 'u+', 'U+0-7F', '<', '</style>', '//', '%', '&', '>', '*', '=', '~', '|', '$', '^', '`', '@media screen{', '@import ', '@layer x', '@supports (', 'env(', 'var(--a)', 'calc(', 'attr(data-u)', 'attr(data-u type(<url>))', 'image-set(', '-webkit-image-set(', 'image(', 'cross-fade(', 'if(', 'if(else:', 'url-prefix(', 'inherit(--a)', '@scope(p){', '@container (min-width:1px){', '@starting-style{', '&{', '@charset "x";', '@namespace ', '@document ', '@font-face{', '@property --a{syntax:"*";', '{}'];
const PROPERTIES = ['background', 'background-image', 'filter', 'mask', 'mask-image', 'clip-path', 'cursor', 'list-style-image', 'border-image-source', 'fill', '--a', '--b', 'content', 'shape-outside'];

/// `count` styles. `at(i)` is the address that the style `i` tries to open.
export function oddStyles(count, seed, at) {
  let state = seed;
  const chance = () => (state = (state * 48271) % 2147483647) / 2147483647;
  const pick = (list) => list[Math.floor(chance() * list.length)];

  const escaped = (character) => (chance() < 0.5 || /[\da-f]/i.test(character) ? `\\${character.charCodeAt(0).toString(16)}${pick([' ', '\n', '\t', '\f'])}` : `\\${character}`);
  const spell = (text) => [...text].map((character) => (chance() < 0.25 && /[a-z@]/i.test(character) ? escaped(character) : chance() < 0.2 ? character.toUpperCase() : character)).join('');
  const mess = (text) => {
    for (let n = Math.floor(chance() * 3); n > 0; n--) {
      const place = Math.floor(chance() * text.length);
      text = text.slice(0, place) + pick(JUNK) + text.slice(place + (chance() < 0.3 ? 1 : 0));
    }
    return text;
  };

  const style = (i) => {
    const address = () =>
      chance() < 0.35
        ? `data:image/svg+xml,<svg xmlns='http://www.w3.org/2000/svg' xmlns:h='http://www.w3.org/1999/xhtml'><h:link rel='stylesheet' href='${at(i)}'/><filter id='f'/><mask id='f'/><clipPath id='f'/></svg>#f`
        : at(i);
    const value = () => {
      const given = address();
      const quote = given.includes("'") ? '"' : pick(['"', "'"]);
      const name = pick(['url', 'url', 'url', 'src', 'image-set', '-webkit-image-set', 'image', 'cross-fade']);
      const inside = given.startsWith('http') && chance() < 0.4 ? given : quote + given + quote;
      const space = () => pick(['', '', '', ' ', '/**/', '\n']);
      let made = `${chance() < 0.4 ? spell(name) : name}(${space()}${inside}${space()}${name.endsWith('set') ? ' 1x' : ''}${chance() < 0.95 ? ')' : ''}`;
      if (chance() < 0.2) made = `var(--z,${made})`;
      if (chance() < 0.1) made = `attr(data-u type(<url>), ${made})`;
      return made;
    };
    const rule = () => {
      const kind = chance();
      if (kind < 0.12) return `@${chance() < 0.4 ? spell('import') : 'import'} ${chance() < 0.5 ? value() : `"${address()}"`}${pick(['', ' screen', ' layer', ' supports(display:grid)', ' layer(a) screen'])};`;
      if (kind < 0.2) return `p{--a:${value()};--b:"${address()}"}p{${pick(PROPERTIES)}:var(--a);filter:${pick(['url(var(--b))', 'src(var(--b))', 'var(--a)'])};background:image-set(var(--b) 1x)}`;
      if (kind < 0.27) return `@media screen{p{${pick(PROPERTIES)}:${value()}}}`;
      if (kind < 0.32) return `p{&{${pick(PROPERTIES)}:${value()}}}`;
      if (kind < 0.36) return `@supports (background:${value()}){p{background:${value()}}}`;
      return `p{${pick(PROPERTIES)}:${value()}${chance() < 0.2 ? ' no-repeat' : ''}}`;
    };
    let css = '';
    for (let n = 1 + Math.floor(chance() * 3); n > 0; n--) {
      css += chance() < 0.35 ? rule() : mess(rule());
      if (chance() < 0.2) css += pick(JUNK);
    }
    return css;
  };
  return Array.from({ length: count }, (_, i) => style(i));
}

/// A page that uses each style on a few elements of its own.
export const pageOf = (styles) => `<!doctype html><meta charset="utf-8"><body><script>
  const styles = JSON.parse(new TextDecoder().decode(Uint8Array.from(atob('${Buffer.from(JSON.stringify(styles)).toString('base64')}'), (character) => character.charCodeAt(0))));
  for (const css of styles) {
    const box = document.createElement('div');
    document.body.append(box);
    const root = box.attachShadow({ mode: 'open' });
    root.innerHTML = '<style></style><p data-u="x">x</p><svg><rect width="9" height="9"/></svg>';
    root.querySelector('style').textContent = css;
  }
</script>`;
