import { readdirSync, readFileSync } from 'node:fs';
import { join, relative, sep } from 'node:path';

/// The files under a folder as path → bytes.
export function filesUnder(folder) {
  return new Map(
    readdirSync(folder, { recursive: true, withFileTypes: true })
      .filter((entry) => entry.isFile())
      .map((entry) => join(entry.parentPath, entry.name))
      .map((path) => [relative(folder, path).split(sep).join('/').normalize('NFC'), new Uint8Array(readFileSync(path))]),
  );
}

export const text = (string) => new TextEncoder().encode(string);
