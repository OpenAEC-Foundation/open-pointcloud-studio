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

test('PCD bounds include points between preview samples in all three encodings', () => {
  const count = 20_000;
  const rows = Array<string>(count).fill('1 2 3');
  rows[1] = '-80 200 -7';
  rows[count - 1] = '120 -100 93';
  const scans = [ascii('x y z', 'F F F', '1 1 1', rows)];

  for (const mode of ['binary', 'binary_compressed']) {
    const header = Buffer.from([
      'VERSION 0.7', 'FIELDS x y z', 'SIZE 4 4 4', 'TYPE F F F',
      'COUNT 1 1 1', 'WIDTH ' + count, 'HEIGHT 1', 'POINTS ' + count, 'DATA ' + mode, '',
    ].join('\n'));
    const bytes = Buffer.alloc(count * 12);
    rows.forEach((row, i) => row.split(' ').forEach((value, axis) => {
      const index = mode === 'binary' ? i * 3 + axis : axis * count + i;
      bytes.writeFloatLE(Number(value), index * 4);
    }));
    let body = bytes;
    if (mode === 'binary_compressed') {
      // Each LZF literal run contains up to 32 bytes.
      const runs: Buffer[] = [];
      for (let i = 0; i < bytes.length; i += 32) {
        const run = bytes.subarray(i, i + 32);
        runs.push(Buffer.from([run.length - 1]), run);
      }
      const compressed = Buffer.concat(runs);
      const sizes = Buffer.alloc(8);
      sizes.writeUInt32LE(compressed.length, 0);
      sizes.writeUInt32LE(bytes.length, 4);
      body = Buffer.concat([sizes, compressed]);
    }
    scans.push(parsePCD(Uint8Array.from(Buffer.concat([header, body])).buffer));
  }

  for (const scan of scans) {
    const h = scan.header;
    assert.equal(h.numberOfPoints, count);
    assert.deepEqual([h.minX, h.minY, h.minZ, h.maxX, h.maxY, h.maxZ], [-80, -100, -7, 120, 200, 93]);
    assert.deepEqual(scan.center, [20, 50, 43]);
  }
});
