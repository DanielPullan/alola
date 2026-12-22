// Names of files, as they come from a folder or a zip.

import { Failure } from './failure.js';

/// The name as `a/b/c`, or a Failure if it leads outside the folder it is in.
/// Some Windows tools write `\` between folders. Macs may write é as two
/// characters, while links are written with one.
export function cleanName(name) {
  const slashed = name.replaceAll('\\', '/').normalize('NFC');
  const parts = slashed.split('/').filter((part) => part !== '' && part !== '.');
  const outside = slashed.startsWith('/') || /^[A-Za-z]:/.test(slashed) || parts.includes('..');
  if (outside || slashed.includes('\0') || parts.length === 0) {
    throw new Failure(
      'One of the files has a name that leads outside its folder.',
      'This is not something a normal zip has. Unpack it, look at what is in it, and drop the folder instead.',
      name.replaceAll('\0', '\\0'),
    );
  }
  return parts.join('/');
}

/// What a Mac or Windows adds to a folder and no site needs.
export function isClutter(path) {
  return /(^|\/)(__MACOSX|\.DS_Store|Thumbs\.db|desktop\.ini|\._[^/]*)(\/|$)/.test(path);
}
