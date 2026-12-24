import { test } from 'node:test';
import assert from 'node:assert/strict';
import { writeLaserColor } from '../src/engine/pointcloud/LASParser.ts';

test('LAS and LAZ use one color depth per return, including dark channels in 16-bit RGB', () => {
  const colors = new Float32Array(9);
  writeLaserColor(colors, 0, 255, 64, 1);
  writeLaserColor(colors, 3, 255, 65535, 1002);
  writeLaserColor(colors, 6, 256, 257, 65534);
  assert.deepEqual(Array.from(colors, c => Math.round(c * 255)), [255, 64, 1, 0, 255, 3, 0, 1, 254]);
});
