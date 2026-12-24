import { test } from 'node:test';
import assert from 'node:assert/strict';
import { compactE57Points } from '../src/engine/pointcloud/e57Points.ts';

function columns(input: Record<string, number[]>) {
  return new Map(Object.entries(input).map(([name, values]) => [name, Float64Array.from(values)]));
}

test('E57 retains valid Cartesian returns and uses valid spherical positions as fallback', () => {
  const scan = compactE57Points(columns({
    cartesianX: [0, 0, 900, 4], cartesianY: [0, 1, 900, 5], cartesianZ: [0, 0, 900, 6],
    cartesianInvalidState: [0, 1, 2, 0], sphericalRange: [8, 1, 12, 42],
    sphericalAzimuth: [0, 0, 0, 0], sphericalElevation: [0, 0, 0, 0], sphericalInvalidState: [0, 1, 0, 2],
    colorRed: [2, 3, 4, 5], intensity: [2, 3, 4, 5],
  }), 4)!;
  assert.equal(scan.count, 3);
  for (const [actual, expected] of [[scan.xs, [0, 12, 4]], [scan.ys, [0, 0, 5]], [scan.zs, [0, 0, 6]],
    [scan.rs!, [2, 4, 5]], [scan.ints!, [2, 4, 5]]] as const) {
    assert.deepEqual(Array.from(actual.subarray(0, scan.count)), expected);
  }
});

test('E57 spherical-only scans default to measured returns when the validity field is absent', () => {
  const data = columns({ sphericalRange: [4, 5], sphericalAzimuth: [0, 0], sphericalElevation: [0, 0] });
  assert.deepEqual(Array.from(compactE57Points(data, 2)!.xs), [4, 5]);
  data.set('sphericalInvalidState', Float64Array.of(1, 2));
  assert.equal(compactE57Points(data, 2)!.count, 0);
});
