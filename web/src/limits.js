// What a browser tab can take. Everything is held in memory, some of it twice.

export const MOST_FILES = 20000;
export const MOST_BYTES = 500 * 1024 * 1024;

export function sizeInWords(bytes) {
  if (bytes < 1000) return `${bytes} bytes`;
  if (bytes < 1e6) return `${Math.round(bytes / 1e3)} KB`;
  return `${(bytes / 1e6).toFixed(1).replace(/\.0$/, '')} MB`;
}
