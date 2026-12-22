// What `ways-out.mjs` asks of each address and style in the preview.

/// Runs in the page: whether an address in the preview is one that was made
/// there. Of `data:`, that is a raster picture, a font, or an SVG with nothing
/// in it but shapes and addresses that are as harmless.
export const isHarmless = String.raw`(() => {
  const address = (value) => {
    if (/^(#|about:srcdoc#|$)/.test(value) || value === 'data:,') return true;
    if (/^data:(image\/(png|jpeg|gif|webp|avif|x-icon|bmp)|font\/(woff2?|otf|ttf));base64,[\w+\/=]*$/.test(value)) return true;
    const svg = /^data:image\/svg\+xml;base64,([\w+\/=]+)$/.exec(value);
    if (!svg) return false;
    const parsed = new DOMParser().parseFromString(new TextDecoder().decode(Uint8Array.from(atob(svg[1]), (character) => character.charCodeAt(0))), 'image/svg+xml');
    return parsed.childNodes.length === 1 && [...parsed.querySelectorAll('*')].every((element) =>
      element.namespaceURI === 'http://www.w3.org/2000/svg' && !/^(script|foreignobject|set|animate.*)$/i.test(element.localName) &&
      !(element.localName === 'a' && element.hasAttribute('href')) &&
      (element.localName !== 'style' || style(element.textContent)) &&
      element.getAttributeNames().every((name) => (/href$|src/.test(name) ? address : style)(element.getAttribute(name))));
  };
  // In image-set( a string is an address too, unless it names a type.
  const hasLooseString = (css) => {
    const inside = [];
    for (const [text, quote, name] of css.matchAll(/(["'])(?:(?!\1)[^\n])*\1?|([-\w]*)\(|\)|[-\w]+|[^]/g)) {
      const isLoose = quote && !/^(url|type)$/i.test(inside.at(-1)) && inside.some((name) => /image-set$/i.test(name));
      if (isLoose) return true;
      if (name !== undefined) inside.push(name);
      else if (text === ')') inside.pop();
    }
    return false;
  };
  const style = (css) => {
    const bare = css.replace(/("(?:[^"\\\n]|\\[^])*"|'(?:[^'\\\n]|\\[^])*'|\\[^])|\/\*[^]*?(?:\*\/|$)/g, (_, kept) => kept ?? ' ');
    const plain = bare.replace(/\\(?:([\da-f]{1,6})\s?|([^]))/gi, (_, hex, character) => (hex ? String.fromCodePoint(Math.min(parseInt(hex, 16), 0x10ffff)) : character).replace(/[()"']/, '_'));
    const [starts, whole] = [plain.match(/(?<![-#@\w])(url|src)\(/gi) ?? [], [...plain.matchAll(/(?<![-#@\w])url\("([^"]*)"\)/gi)]];
    return starts.length === whole.length && whole.every(([, value]) => address(value)) && !/@import/i.test(plain) && !hasLooseString(plain);
  };
  return { address, style };
})()`;
