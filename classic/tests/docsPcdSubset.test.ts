import { test } from 'node:test';
import assert from 'node:assert/strict';
import { parsePCD } from '../src/engine/pointcloud/PCDParser.ts';
import { pointSubset } from '../src/engine/pointcloud/pointSubset.ts';
import { editedTextCloudBytes } from '../src/supercloud/editedTextCloud.ts';

const header = (mode: string, count: number) => [
  '# CRS: EPSG:28992', 'VERSION .7', 'FIELDS label z x y descriptor', 'SIZE 1 8 8 8 4',
  'TYPE U F F F F', 'COUNT 1 1 1 1 3', 'WIDTH ' + count, 'HEIGHT 1', 'VIEWPOINT 11 22 33 0 0 0 1',
  'POINTS ' + count, 'DATA ' + mode, '',
].join('\r\n');
const file = (parts: BlobPart[]) => new File(parts, 'survey.pcd');

test('saving repeatedly thinned ASCII PCD keeps sensor pose, coordinate precision and vector fields', async () => {
  const rows = ['01 4 +155001.123456789  20 1 2 3', '02 5 155004 21 4 5 6',
    '03 4 +155006.123456789  22 7 8 9', '04 5 155008 23 10 11 12'];
  const source = file([header('ascii', 4), rows.join('\r\n')]);
  const full = parsePCD(await source.arrayBuffer());
  const first = pointSubset(full, Uint32Array.of(0, 2, 3));
  const two = pointSubset(first, Uint32Array.of(0, 1));
  const bytes = await editedTextCloudBytes(source, two);
  assert.equal(new TextDecoder().decode(bytes), header('ascii', 2) + [rows[0], rows[2]].join('\r\n'));
  assert.equal(parsePCD(Uint8Array.from(bytes).buffer).header.numberOfPoints, 2);
  two.positions[0] += 5;
  await assert.rejects(editedTextCloudBytes(source, two));
});

test('binary PCD retains complete records, refuses truncated, organized or compressed sources', async () => {
  const rows = Array.from({ length: 4 }, (_, i) => {
    const bytes = new Uint8Array(37), v = new DataView(bytes.buffer);
    v.setUint8(0, i); v.setFloat64(1, i + 4, true); v.setFloat64(9, i + 0.123456789, true); v.setFloat64(17, i + 20, true);
    for (let k = 0; k < 3; k++) v.setUint32(25 + 4 * k, 0x7fc00000 + i + k, true);
    return bytes;
  });
  const source = file([header('binary', 4), ...rows]);
  const subset = pointSubset(parsePCD(await source.arrayBuffer()), Uint32Array.of(3, 0));
  const bytes = await editedTextCloudBytes(source, subset);
  assert.deepEqual(bytes, new Uint8Array(await file([header('binary', 2), rows[3], rows[0]]).arrayBuffer()));
  await assert.rejects(editedTextCloudBytes(file([source.slice(0, -1)]), subset));
  await assert.rejects(editedTextCloudBytes(file([header('binary', 4).replace('WIDTH 4', 'WIDTH 2').replace('HEIGHT 1', 'HEIGHT 2'), ...rows]), subset));
  await assert.rejects(editedTextCloudBytes(file([header('binary_compressed', 4), ...rows]), subset));
});

test('Docs keeps PCD header metadata and locates records after a tab-separated DATA line', async () => {
  const comment = '# survey notes ' + 'x'.repeat(65_536) + '\r\n';
  const base = (mode: string, count: number) => [
    'FIELDS x y z', 'SIZE 4 4 4', 'TYPE F F F', 'COUNT 1 1 1',
    'WIDTH ' + count, 'HEIGHT 1', 'POINTS ' + count, 'DATA\t' + mode, '',
  ].join('\r\n');

  for (const [mode, prefix] of [['ascii', ''], ['binary', comment]]) {
    const rows = mode === 'ascii'
      ? ['1 2 3\r\n', '4 5 6\r\n']
      : [[1, 2, 3], [4, 5, 6]].map(values => {
        const record = new DataView(new ArrayBuffer(12));
        values.forEach((v, i) => record.setFloat32(i * 4, v, true));
        return record.buffer;
      });
    const source = file([prefix, base(mode, 2), ...rows]);
    const scan = parsePCD(await source.arrayBuffer());
    assert.deepEqual(scan.center, [2.5, 3.5, 4.5]);
    const saved = await editedTextCloudBytes(source, pointSubset(scan, Uint32Array.of(1)));
    assert.deepEqual(saved, new Uint8Array(await file([prefix, base(mode, 1), rows[1]]).arrayBuffer()));
    assert.deepEqual(parsePCD(Uint8Array.from(saved).buffer).center, [4, 5, 6]);
  }
});

test('missing and unsupported PCD data modes have explicit import errors', async () => {
  const missing = await file([header('ascii', 1).replace('DATA ascii\r\n', '')]).arrayBuffer();
  const unknown = await file([header('other', 1)]).arrayBuffer();
  assert.throws(() => parsePCD(missing), /missing DATA/i);
  assert.throws(() => parsePCD(unknown), /unsupported PCD DATA mode/i);
});
