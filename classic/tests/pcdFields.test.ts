import { test } from 'node:test';
import assert from 'node:assert/strict';
import { parsePCD } from '../src/engine/pointcloud/PCDParser.ts';

function ascii(fields: string, types: string, counts: string, rows: string[]) {
  const size = fields.split(' ').map(() => 4).join(' ');
  return parsePCD(new TextEncoder().encode([
    'VERSION 0.7', 'FIELDS ' + fields, 'SIZE ' + size, 'TYPE ' + types,
    'COUNT ' + counts, 'WIDTH ' + rows.length, 'HEIGHT 1', 'POINTS ' + rows.length,
    'DATA ascii', ...rows, '',
  ].join('\n')).buffer);
}

test('multivalue PCD fields occupy all their columns before coordinates and scan attributes', () => {
  const scan = ascii('x descriptor y z label intensity r g b', 'F F F F U F U U U', '1 3 1 1 1 1 1 1 1', [
    '10 90 91 92 20 30 2 15 1 2 3',
    '14 80 81 82 24 38 226 31 200 150 100',
  ]);
  assert.deepEqual(scan.center, [12, 22, 34]);
  assert.deepEqual(Array.from(scan.positions), [-2, -4, 2, 2, 4, -2]);
  assert.deepEqual(Array.from(scan.classifications), [2, 226]);
  assert.deepEqual(Array.from(scan.intensities), [15, 31]);
  assert.deepEqual(Array.from(scan.colors, c => Math.round(c * 255)), [1, 2, 3, 200, 150, 100]);
});

test('ASCII PCD reads packed integer and floating-point colour with the declared type', () => {
  const word = 0x00123456;
  const asFloat = new Float32Array(Uint32Array.of(word).buffer)[0];
  for (const [field, type, value] of [['rgba', 'U', word], ['rgb', 'F', asFloat]]) {
    const scan = ascii('x y z ' + field, 'F F F ' + type, '1 1 1 1', ['1 2 3 ' + value]);
    assert.deepEqual(Array.from(scan.colors, c => Math.round(c * 255)), [18, 52, 86]);
  }
});
