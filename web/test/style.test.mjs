// Whether the colours can be told apart, by the measure of the WCAG.

import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';

const css = readFileSync(new URL('../src/style.css', import.meta.url), 'utf8');
const [day, night] = [...css.matchAll(/:root \{([^}]*)\}/g)].map(([, rules]) => Object.fromEntries([...rules.matchAll(/--([\w-]+): (#[\da-f]{6});/g)].map(([, name, value]) => [name, value])));

function light(colour) {
  const [r, g, b] = [1, 3, 5].map((at) => parseInt(colour.slice(at, at + 2), 16) / 255).map((part) => (part <= 0.04045 ? part / 12.92 : ((part + 0.055) / 1.055) ** 2.4));
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}
const contrast = (a, b) => (Math.max(light(a), light(b)) + 0.05) / (Math.min(light(a), light(b)) + 0.05);

const GROUND = ['land', 'hill', 'top', 'shore', 'shoal', 'shallow', 'shelf', 'deep'];
/// What is written, or drawn as a sign, and on what.
const TEXT = [['ink', [...GROUND, 'sheet']], ['soft', ['deep', 'sheet', 'shoal', 'land']], ['over', ['deep', 'sheet', 'shallow']], ['on-over', ['over']]];
const MARKS = [['ink', GROUND], ['over', [...GROUND, 'sheet']]];

for (const [name, colours] of Object.entries({ day, night: { ...day, ...night } })) {
  test(`by ${name}, words and marks stand out from what is under them`, () => {
    for (const [least, pairs] of [[4.5, TEXT], [3, MARKS]]) {
      for (const [front, grounds] of pairs) {
        for (const ground of grounds) {
          const found = contrast(colours[front], colours[ground]);
          assert.ok(found >= least, `${front} on ${ground}: ${found.toFixed(2)}`);
        }
      }
    }
  });
}
