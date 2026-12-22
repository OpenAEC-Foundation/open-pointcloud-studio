import { test } from 'node:test';
import assert from 'node:assert/strict';
import { parsePLY } from '../src/engine/pointcloud/PLYParser.ts';
import { exportToPLY } from '../src/engine/pointcloud/PointcloudExporter.ts';

function textCloud(rows: string[], property?: string) {
  const header = ['ply', 'format ascii 1.0', 'element vertex ' + rows.length, 'property float x'];
  if (property) header.push(property);
  header.push('property float y', 'property float z', 'end_header');
  return parsePLY(new TextEncoder().encode([...header, ...rows, ''].join('\n')).buffer);
}

for (const binary of [false, true]) {
  const format = binary ? 'binary' : 'ASCII';
  test(format + ' PLY preserves real classes, including zero and extended codes', async () => {
    const points = textCloud(['0 0 0 10', '1 2 0 11', '2 226 0 12'], 'property uchar class');
    assert.equal(points.hasClassification, true);
    assert.deepEqual([...points.classifications], [0, 2, 226]);
    const saved = await exportToPLY(points, binary).arrayBuffer();
    const loaded = parsePLY(saved);
    assert.equal(loaded.hasClassification, true);
    assert.deepEqual([...loaded.classifications], [0, 2, 226]);
  });

  test(format + ' PLY without a classification attribute remains unclassified on export', async () => {
    const points = textCloud(['0 0 10', '1 0 11', '2 0 12']);
    points.indices = new Uint32Array([0, 1, 2]);
    const saved = await exportToPLY(points, binary).arrayBuffer();
    const header = new TextDecoder().decode(saved).split('end_header\n')[0];
    assert.doesNotMatch(header, /property \w+ classification/);
    const loaded = parsePLY(saved);
    assert.equal(loaded.hasClassification, false);
    assert.equal(loaded.positions.length, 9);
    if (binary) {
      const face = new DataView(saved, saved.byteLength - 13);
      assert.equal(face.getUint8(0), 3);
      assert.deepEqual([1, 5, 9].map(offset => face.getInt32(offset, true)), [0, 1, 2]);
    }
  });
}
