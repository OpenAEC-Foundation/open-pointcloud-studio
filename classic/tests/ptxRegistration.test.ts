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

test('empty scanner grid cells do not consume the point budget or determine colour and bounds', () => {
  const count = 1_000_001;
  const header = [String(count), '1', '0 0 0', '1 0 0', '0 1 0', '0 0 1',
    '1 0 0 0', '0 1 0 0', '0 0 1 0', '0 0 0 1'].join('\n');
  const data = '0 0 0 0\n3 5 7 0.5 120 130 140\n' +
    '0 0 0 0\n'.repeat(count - 4) + '13 15 17 0.5 220 230 240\n0 0 0 0\n';
  const scan = parsePTX(buffer(header + '\n' + data));
  assert.equal(scan.header.numberOfPoints, 2);
  assert.deepEqual(scan.center, [8, 10, 12]);
  assert.deepEqual(Array.from(scan.positions), [-5, -5, 5, 5, 5, -5]);
  assert.equal(scan.hasColor, true);
  assert.deepEqual(Array.from(scan.colors, c => Math.round(c * 255)), [120, 130, 140, 220, 230, 240]);
});

test('PTX ignores blank lines between returns and refuses an incomplete grid', () => {
  const twoCells = block(column).replace(/^1\n/, '2\n');
  const scan = parsePTX(buffer(twoCells + '\n  \r\n2 1 5 0.5\n'));
  assert.equal(scan.header.numberOfPoints, 2);
  assert.throws(() => parsePTX(buffer(twoCells + '\n')), /truncated PTX/i);
  assert.throws(() => parsePTX(buffer(block(column, '0 0 0 0'))), /no .*points/i);
});
