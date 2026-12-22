// Where the addresses in the made pages lead.

/// What an address in the file `from` means: `{ path, fragment }` for a file
/// of the site, `{ outside: true }` for another place, or null for neither,
/// such as `data:` or a file that isn't there. `has` says which files exist.
export function resolveAddress(address, from, has, home = '') {
  let rest = address.trim();
  if (home && (rest === home.slice(0, -1) || rest.startsWith(home))) rest = `/${rest.slice(home.length)}`;
  if (/^(https?:)?[\\/]{2}/i.test(rest)) return { outside: true };
  if (/^[a-z][a-z0-9+.-]*:/i.test(rest)) return null;
  const hash = rest.indexOf('#');
  const fragment = hash < 0 ? '' : decode(rest.slice(hash + 1));
  rest = (hash < 0 ? rest : rest.slice(0, hash)).replace(/\?.*$/s, '');
  if (rest === '') return { path: from, fragment };
  const parts = rest.startsWith('/') ? [] : from.split('/').slice(0, -1);
  for (const part of decode(rest).split('/')) {
    if (part === '..') {
      if (parts.length === 0) return null;
      parts.pop();
    } else if (part !== '' && part !== '.') parts.push(part);
  }
  const path = parts.join('/');
  const candidates = [path, path === '' ? 'index.html' : `${path}/index.html`, `${path}.html`];
  const found = candidates.find((candidate) => candidate !== '' && has(candidate));
  return found ? { path: found, fragment } : null;
}

function decode(text) {
  try {
    return decodeURIComponent(text);
  } catch {
    return text;
  }
}

/// CSS with each address in it changed by `change(address, isStyle)`.
/// Comments and other strings stay as they are.
export function changeStyleAddresses(css, change) {
  const string = String.raw`"(?:[^"\\\n]|\\[\s\S])*"|'(?:[^'\\\n]|\\[\s\S])*'`;
  const url = String.raw`url\(\s*(?:${string}|(?:[^"'()\\\s]|\\[\da-fA-F]{1,6}\s?|\\[\s\S])*)\s*\)`;
  const tokens = new RegExp(String.raw`\/\*[\s\S]*?(?:\*\/|$)|(@import\s+)(${url}|${string})|(${url})|${string}`, 'gi');
  return css.replace(tokens, (all, atImport, imported, plain) => {
    const token = imported ?? plain;
    if (token === undefined) return all;
    const quoted = token.replace(/^url\(\s*([\s\S]*?)\s*\)$/i, '$1');
    const address = quoted.replace(/^(["'])([\s\S]*)\1$/, '$2').replace(/\\(?:([\da-f]{1,6})\s?|\n|([\s\S]))/gi, unescape);
    return `${atImport ?? ''}url("${change(address, imported !== undefined).replace(/["\\\n\r\f]/g, escape)}")`;
  });
}

const unescape = (_, hex, plain = '') => {
  if (!hex) return plain;
  const code = parseInt(hex, 16);
  return code > 0 && code <= 0x10ffff ? String.fromCodePoint(code) : '\ufffd';
};
const escape = (character) => `\\${character.charCodeAt(0).toString(16)} `;
