// Reads the files that the visitor gave: in the worker, or in the page if it
// was opened from the disk.

import { Failure } from './failure.js';
import { checkSizes } from './limits.js';

/// The bytes of a file, or those that the page has read already.
export async function bytesOf(path, file) {
  if (file instanceof Uint8Array) return file;
  try {
    return new Uint8Array(await file.arrayBuffer());
  } catch (error) {
    throw new Failure(
      'One of the files can’t be read.',
      'Look whether it is still there and whether you may open it, then drop the site again.',
      `${path}: ${error.message}`,
    );
  }
}

export const sizeOf = (file) => (file instanceof Uint8Array ? file.length : file.size);

/// The same job with bytes in place of files. WebKit, the engine of Safari,
/// gives a worker no files if the page was opened from the disk. Before each
/// file it asks whether to go on, and gives null if not.
export async function withBytes({ zip, site }, isWanted) {
  checkSizes((zip ? [zip] : site.files.map(([, file]) => file)).map(sizeOf));
  if (zip) return isWanted() ? { zip: await bytesOf(zip.name, zip) } : null;
  const files = [];
  // One after the other, as the worker does it.
  for (const [path, file] of site.files) {
    if (!isWanted()) return null;
    files.push([path, await bytesOf(path, file)]);
  }
  return { site: { ...site, files } };
}

/// What `postMessage` hands over to the worker instead of copying it.
export const buffersIn = ({ zip, site }) =>
  (zip ? [zip] : site.files.map(([, file]) => file)).filter((file) => file instanceof Uint8Array).map(({ buffer }) => buffer);
