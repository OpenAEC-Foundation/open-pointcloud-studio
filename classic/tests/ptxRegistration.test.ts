import { test } from 'node:test';
import assert from 'node:assert/strict';
import { parsePTX } from '../src/engine/pointcloud/PTXParser.ts';
import { exportToXYZ } from '../src/engine/pointcloud/PointcloudExporter.ts';

function block(matrix: string[], point = '1 2 3 0.5') {
  return ['1', '1', '0 0 0', '1 0 0', '0 1 0', '0 0 1', ...matrix, point].join('\n');
}

const row = ['0 1 0 0', '-1 0 0 0', '0 0 1 0', '100 200 30 1'];
const column = ['0 -1 0 100', '1 0 0 200', '0 0 1 30', '0 0 0 1'];
const buffer = (text: string) => new TextEncoder().encode(text).buffer;

test('PTX uses the registration of each scan for file coordinates and bounds', () => {
  const pureRotation = [...row.slice(0, 3), '0 0 0 1'];
  const scan = parsePTX(buffer([block(row), block(column), block(pureRotation)].join('\n')));
  const points = exportToXYZ(scan).trim().split('\n').map(line => line.split(/\s+/).slice(0, 3).map(Number));
  assert.deepEqual(points, [[98, 201, 33], [98, 201, 33], [-2, 1, 3]]);
  assert.deepEqual(scan.center, [48, 101, 18]);
});

test('Classic refuses ambiguous, nonfinite and collapsed PTX registration matrices', () => {
  for (const bad of [
    [...column.slice(0, 3), '10 0 0 1'],
    [...row.slice(0, 3), '100 200 30 0'],
    ['NaN 1 0 0', ...row.slice(1)],
    ['0 1 0 0', '0 2 0 0', ...row.slice(2)],
  ]) {
    assert.throws(() => parsePTX(buffer(block(bad))), /PTX.*transform/i);
  }
});
