// What a browser tab can take. Everything is held in memory, some of it twice.

import { Failure } from './failure.js';

export const MOST_FILES = 20000;
export const MOST_BYTES = 500 * 1024 * 1024;

export function sizeInWords(bytes) {
  if (bytes < 1000) return `${bytes} bytes`;
  if (bytes < 1e6) return `${Math.round(bytes / 1e3)} KB`;
  return `${(bytes / 1e6).toFixed(1).replace(/\.0$/, '')} MB`;
}

/// Refuses more than a tab can take. `sizes` are of the files to be read.
export function checkSizes(sizes) {
  const total = sizes.reduce((sum, size) => sum + size, 0);
  if (sizes.length > MOST_FILES || total > MOST_BYTES) {
    throw new Failure(
      'This site is too big for a browser tab.',
      `The page takes ${MOST_FILES.toLocaleString('en-GB')} files and ${sizeInWords(MOST_BYTES)} at most. Leave out large files such as videos, or run Alola on your computer.`,
      `${sizes.length.toLocaleString('en-GB')} files, ${sizeInWords(total)}`,
    );
  }
}
