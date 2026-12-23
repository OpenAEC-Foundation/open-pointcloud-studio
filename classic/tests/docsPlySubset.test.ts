import { test } from 'node:test';
import assert from 'node:assert/strict';
import { parsePLY } from '../src/engine/pointcloud/PLYParser.ts';
import { pointSubset } from '../src/engine/pointcloud/pointSubset.ts';
import { editedTextCloudBytes } from '../src/supercloud/editedTextCloud.ts';

const header = ['ply', 'format ascii 1.0', 'comment CRS EPSG:28992', 'element vertex 4',
  'property uchar label', 'property double z', 'property double x', 'property double y', 'property float confidence', 'end_header'];
const records = ['2 3 6 9 +0.200', '004 6.00  +12345678.123456789 10 0.2500', '9 7 11 12 0.5', '022 8  14 16 +0.9990'];
const source = (lines: string[]) => new File([lines.join('\r\n')], 'survey.ply');

test('saving a twice-thinned PLY keeps its source metadata, precision and custom vertex fields', async () => {
  const file = source([...header, ...records]);
  const first = pointSubset(parsePLY(await file.arrayBuffer()), Uint32Array.of(1, 2, 3));
  const two = pointSubset(first, Uint32Array.of(0, 2));
  const output = await editedTextCloudBytes(file, two);
  const expectedHeader = header.map(line => line.replace('vertex 4', 'vertex 2'));
  assert.equal(new TextDecoder().decode(output), [...expectedHeader, records[1], records[3]].join('\r\n'));
  assert.equal(parsePLY(Uint8Array.from(output).buffer).header.numberOfPoints, 2);
});

test('Docs refuses PLY copies that would discard geometric edits, topology or unsampled points', async () => {
  const file = source([...header, ...records]);
  const subset = pointSubset(parsePLY(await file.arrayBuffer()), Uint32Array.of(1, 3));
  subset.positions[0] += 8;
  await assert.rejects(editedTextCloudBytes(file, subset));
  const faces = source([...header.slice(0, -1), 'element face 1', 'property list uchar int vertex_indices', 'end_header', ...records, '3 0 1 2']);
  await assert.rejects(editedTextCloudBytes(faces, pointSubset(parsePLY(await faces.arrayBuffer()), Uint32Array.of(0, 1))));
  const incomplete = pointSubset(parsePLY(await file.arrayBuffer()), Uint32Array.of(0, 1));
  incomplete.header.numberOfPoints = 2;
  await assert.rejects(editedTextCloudBytes(file, incomplete));
});
