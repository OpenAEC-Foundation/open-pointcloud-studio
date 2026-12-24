import { test } from 'node:test';
import assert from 'node:assert/strict';
import { decodeField, numericField, normalizeE57Colors } from '../src/engine/pointcloud/e57Numeric.ts';

const field = (attributes: Record<string, string>) => numericField('x', { getAttribute: name => attributes[name] ?? null });

test('E57 Float prototype accepts double by default and explicit single precision', () => {
  const bytes = new Uint8Array(8);
  const view = new DataView(bytes.buffer);
  view.setFloat64(0, 155000.125, true);
  assert.equal(decodeField(field({ type: 'Float' }), bytes, 1)[0], 155000.125);
  view.setFloat32(0, -0.75, true);
  assert.equal(decodeField(field({ type: 'Float', precision: 'single' }), bytes, 1)[0], -0.75);
});

test('E57 integer prototypes retain packed, scaled, constant and full-width values', () => {
  const scaled = field({ type: 'ScaledInteger', minimum: '-2', maximum: '3', scale: '0.5', offset: '7' });
  assert.deepEqual(Array.from(decodeField(scaled, Uint8Array.of(0x88, 0), 3)), [6, 6.5, 7]);
  const constant = field({ type: 'Integer', minimum: '12', maximum: '12' });
  assert.deepEqual(Array.from(decodeField(constant, new Uint8Array(), 3)), [12, 12, 12]);
  const all = field({ type: 'Integer' });
  assert.equal(decodeField(all, Uint8Array.of(1,0,0,0,0,0,0,128), 1)[0], 1);
  assert.throws(() => decodeField(all, Uint8Array.of(0), 1), /Incomplete E57/);
});

test('E57 colors use channel limits and preserve dark byte and 16-bit colors', () => {
  const values = Float64Array.of(0, 1, 128, 255);
  normalizeE57Colors(values, field({ type: 'Integer', minimum: '0', maximum: '255' }));
  assert.deepEqual(Array.from(values), [0, 1 / 255, 128 / 255, 1]);
  const wide = Float64Array.of(1, 255);
  const channel = field({ type: 'Integer', minimum: '0', maximum: '65535' });
  normalizeE57Colors(wide, channel);
  assert.deepEqual(Array.from(wide), [1 / 65535, 255 / 65535]);
  const narrow = Float64Array.of(0, 150, 300, 400);
  normalizeE57Colors(narrow, channel, [100, 300]);
  assert.deepEqual(Array.from(narrow), [0, 0.25, 1, 1]);
});

test('E57 uses physical limits for scaled channels and respects float and constant ranges', () => {
  const values = Float64Array.of(7, 8, 9);
  normalizeE57Colors(values, field({ type: 'ScaledInteger', minimum: '-2', maximum: '2', scale: '0.5', offset: '8' }));
  assert.deepEqual(Array.from(values), [0, 0.5, 1]);
  const floating = Float64Array.of(-1, 0, 1);
  normalizeE57Colors(floating, field({ type: 'Float', minimum: '-1', maximum: '1' }));
  assert.deepEqual(Array.from(floating), [0, 0.5, 1]);
  normalizeE57Colors(floating, field({ type: 'Integer', minimum: '8', maximum: '8' }));
  assert.deepEqual(Array.from(floating), [0, 0, 0]);
});
