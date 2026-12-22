import assert from 'node:assert/strict';
import { test } from 'node:test';
import { harbours, lights, LINE, makeWater, sail } from '../src/boats.js';

function randomFrom(state) {
  return () => (state = (state * 48271) % 2147483647) / 2147483647;
}

test('in an hour no boat touches the island, the words or the edge', () => {
  for (const [width, height, count] of [[1400, 900, 6], [390, 1000, 3]]) {
    const isOpen = (x, y) => {
      const isIsland = Math.hypot((x - width * 0.68) / 1.2, y - height * 0.6) < Math.min(width, height) * 0.3;
      const isText = x > 40 && x < width * 0.35 && y > 200 && y < height * 0.7;
      return x > 12 && y > 12 && x < width - 12 && y < height - 12 && !isIsland && !isText;
    };
    const water = makeWater(width, height, isOpen);
    const random = randomFrom(7);
    const boats = harbours(water, count, [], random);
    assert.equal(boats.length, count);
    for (const boat of boats) {
      const start = { ...boat };
      let far = 0;
      let still = 0;
      let over = 0;
      for (let step = 0; step < 36000; step++) {
        const before = { ...boat };
        sail(boat, water, 0.1, random);
        assert.ok(isOpen(boat.x, boat.y), `${boat.x}, ${boat.y}`);
        assert.ok(Math.abs(boat.heading - before.heading) < 0.012, 'it turns gently');
        if (boat.x === before.x && boat.y === before.y) still++;
        else {
          const way = Math.atan2(boat.y - before.y, boat.x - before.x);
          assert.ok(Math.abs(Math.sin(way - boat.heading)) < 1e-6 && Math.cos(way - boat.heading) > 0, 'the line points where it goes');
        }
        if (!isOpen(boat.x + Math.cos(boat.heading) * LINE, boat.y + Math.sin(boat.heading) * LINE)) over++;
        far = Math.max(far, Math.hypot(boat.x - start.x, boat.y - start.y));
      }
      assert.ok(far > 90, `it gets somewhere: ${far}`);
      assert.ok(over < 36000 * 0.03, `the line seldom reaches over land or words: ${over}`);
      assert.ok(still < 36000 * 0.15, `it seldom waits: ${still}`);
    }
  }
});

test('without water there are no boats', () => {
  assert.deepEqual(harbours(makeWater(400, 400, () => false), 3), []);
});

test('the lights are those of a boat seen from below on the chart', () => {
  assert.deepEqual(lights(0), { green: 1, red: 0 });
  assert.deepEqual(lights(Math.PI), { green: 0, red: 1 });
  assert.deepEqual(lights(-Math.PI / 2), { green: 0, red: 0 });
  const towards = lights(Math.PI / 2);
  assert.ok(towards.green > 0.4 && towards.red > 0.4);
});
