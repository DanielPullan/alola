// Pictures and fonts, known by how their bytes begin. What a file or an address
// calls itself doesn't count, as browsers don't all go by that either.

const text = (bytes, from, to) => String.fromCharCode(...bytes.subarray(from, to));

const SVG_TABLE = 0x53564720;

/// The type of a raster picture or a font, or '' for all else.
export function typeOfBytes(bytes) {
  const start = text(bytes, 0, 4);
  if (start === '\x89PNG') return 'image/png';
  if (start.startsWith('\xff\xd8\xff')) return 'image/jpeg';
  if (start === 'GIF8') return 'image/gif';
  if (start === 'RIFF' && text(bytes, 8, 12) === 'WEBP') return 'image/webp';
  if (/^ftypavi[fs]$/.test(text(bytes, 4, 12))) return 'image/avif';
  if (start === '\0\0\x01\0') return 'image/x-icon';
  if (start.startsWith('BM')) return 'image/bmp';
  if (start === 'wOF2') return 'font/woff2';
  if (start === 'wOFF') return 'font/woff';
  if (start === 'OTTO') return 'font/otf';
  if (start === '\0\x01\0\0' || start === 'true') return 'font/ttf';
  return '';
}

/// Whether a font holds SVG documents, which a browser may open as such, or
/// can't be read here.
export function hasPictures(bytes) {
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const type = typeOfBytes(bytes);
  try {
    if (type !== 'font/woff2') {
      const [count, first, step] = type === 'font/woff' ? [view.getUint16(12), 44, 20] : [view.getUint16(4), 12, 16];
      for (let i = 0; i < count; i++) if (view.getUint32(first + i * step) === SVG_TABLE) return true;
      return false;
    }
    if (text(bytes, 4, 8) === 'ttcf') return true;
    // Here the common names are numbers, and the lengths take 1 to 5 bytes.
    let at = 48;
    const skipLength = () => {
      while (view.getUint8(at++) & 0x80);
    };
    for (let i = view.getUint16(12); i > 0; i--) {
      const flags = view.getUint8(at++);
      const [known, version] = [flags & 63, flags >> 6];
      let name = 0;
      if (known === 63) {
        name = view.getUint32(at);
        at += 4;
      }
      if (known === 36 || name === SVG_TABLE) return true;
      skipLength();
      const isOutline = known === 10 || known === 11;
      if (isOutline ? version !== 3 : version !== 0) skipLength();
    }
    return false;
  } catch {
    return true;
  }
}

/// The bytes in a `data:` address, and whether it says that they are an SVG.
export function readDataAddress(address) {
  const [, about, body] = /^\s*data:([^,#]*),([^#]*)/is.exec(address) ?? [];
  if (body === undefined) return null;
  const isSvg = /^\s*image\/svg\+xml\s*(;|$)/i.test(about);
  const plain = new TextEncoder().encode(body);
  const bytes = new Uint8Array(plain.length);
  let length = 0;
  for (let at = 0; at < plain.length; at++) {
    const hex = plain[at] === 0x25 ? /^[\da-f]{2}$/i.exec(text(plain, at + 1, at + 3)) : null;
    bytes[length++] = hex ? parseInt(hex[0], 16) : plain[at];
    if (hex) at += 2;
  }
  const read = bytes.subarray(0, length);
  if (!/;\s*base64\s*$/i.test(about)) return { bytes: read, isSvg };
  try {
    return { bytes: Uint8Array.from(atob(new TextDecoder('latin1').decode(read)), (character) => character.charCodeAt(0)), isSvg };
  } catch {
    return null;
  }
}

export function makeDataAddress(bytes, type) {
  let binary = '';
  for (let at = 0; at < bytes.length; at += 0x8000) binary += String.fromCharCode(...bytes.subarray(at, at + 0x8000));
  return `data:${type};base64,${btoa(binary)}`;
}
