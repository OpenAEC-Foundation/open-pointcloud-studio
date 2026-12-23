import { test } from 'node:test';
import assert from 'node:assert/strict';
import { decodeField, numericField } from '../src/engine/pointcloud/e57Numeric.ts';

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
