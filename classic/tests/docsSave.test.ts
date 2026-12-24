import { test } from 'node:test';
import assert from 'node:assert/strict';
import { pointSubset } from '../src/engine/pointcloud/pointSubset.ts';
import { parsePTS } from '../src/engine/pointcloud/PTSParser.ts';
import { parseXYZ } from '../src/engine/pointcloud/XYZParser.ts';
import { editedTextCloudBytes } from '../src/supercloud/editedTextCloud.ts';

test('edited XYZ documents retain their coordinate system after thinning', async () => {
  const file = new File(['155000 463000 10\n155002 463004 16\n'], 'survey.xyz');
  const data = pointSubset(parseXYZ(await file.arrayBuffer()), Uint32Array.of(1));
  data.positions[1] += 2;
  const bytes = await editedTextCloudBytes(file, data);
  assert.equal(new TextDecoder().decode(bytes), '155002 463004 18\n');
});

test('rejects edited previews, reconstructed faces and unrepresented source fields', async () => {
  const file = new File(['1 2 3\n2 4 6\n'], 'scan.xyz');
  const data = parseXYZ(await file.arrayBuffer());
  await assert.rejects(editedTextCloudBytes(new File(['1 2 3 255 3\n2 4 6 22 5\n'], 'unknown.xyz'), data));
  await assert.rejects(editedTextCloudBytes(new File(['1 2 3\n2 4 6\n3 5 7\n'], 'sampled.xyz'), data));
  await assert.rejects(editedTextCloudBytes(new File([file], 'scan.laz'), data));
  data.indices = new Uint32Array([0, 0, 1]);
  await assert.rejects(editedTextCloudBytes(file, data));
});

for (const extension of ['xyz', 'pts']) {
  test(extension + ' keeps the exact source attributes through two point subsets and a translation', async () => {
    const rows = ['0 0 0 -19 44 00 8', '1 1 1 +21.50 001 2 03', '2 2 2 18 2 2 2', '3 3 3 -003 004 5 06'];
    const header = extension === 'pts' ? '4\r\n' : '';
    const file = new File([header + rows.join('\r\n')], 'site.' + extension);
    const parse = extension === 'pts' ? parsePTS : parseXYZ;
    const full = parse(await file.arrayBuffer());
    const first = pointSubset(full, Uint32Array.of(1, 2, 3));
    const second = pointSubset(first, Uint32Array.of(0, 2));
    second.positions[1] += 5;
    const saved = new TextDecoder().decode(await editedTextCloudBytes(file, second));
    const rowsAfter = ['1 1 6 +21.50 001 2 03', '3 3 3 -003 004 5 06', ''];
    assert.equal(saved, extension === 'pts' ? ['2', ...rowsAfter].join('\n') : rowsAfter.join('\r\n'));
  });
}

test('PTS keeps an absent count header and rejects an incorrect declared count', async () => {
  const rows = '1 2 3 -2048\n2 4 6 +002\n';
  const file = new File([rows], 'source.pts');
  const data = parsePTS(await file.arrayBuffer());
  assert.equal(new TextDecoder().decode(await editedTextCloudBytes(file, data)), rows);
  await assert.rejects(editedTextCloudBytes(new File(['3\n' + rows], 'wrong.pts'), data));
});

for (const sep of [',', ';', '\t']) {
  test('XYZ preserves its preamble, separator and attribute tokens when saving ' + JSON.stringify(sep), async () => {
    const preamble = ['# CRS: EPSG:28992', '', '// original survey', ['X','Y','Z','Intensity'].join(sep)];
    const file = new File([[...preamble, ['155000','463000','10','-003'].join(sep),
      ['155002','463004','16','+021.50'].join(sep), ''].join('\r\n')], 'site.xyz');
    const data = pointSubset(parseXYZ(await file.arrayBuffer()), Uint32Array.of(1));
    data.positions[1] += 2;
    const bytes = await editedTextCloudBytes(file, data);
    assert.equal(new TextDecoder().decode(bytes), [...preamble, ['155002','463004','18','+021.50'].join(sep), ''].join('\r\n'));
    const reopened = parseXYZ(Uint8Array.from(bytes).buffer);
    assert.deepEqual(reopened.center, [155002, 463004, 18]);
    assert.equal(reopened.hasIntensity, true);
  });
}

test('saving rejects missing delimited fields instead of shifting the next value into them', async () => {
  const file = new File(['X,Y,Z,I\n1,2,,3,4\n'], 'incomplete.xyz');
  await assert.rejects(editedTextCloudBytes(file, parseXYZ(await file.arrayBuffer())));
});

for (const ext of ['xyz', 'pts']) {
  test(ext + ' keeps source coordinate precision on untouched axes after thinning and moving a point', async () => {
    const rows = ['0 0 0 001', '+12345678.123456789 9876543.876543210 -000.1250 002', '40000000 40000000 10 003'];
    const prefix = ext === 'pts' ? '3\n' : '';
    const file = new File([prefix + rows.join('\n') + '\n'], 'survey.' + ext);
    const parse = ext === 'xyz' ? parseXYZ : parsePTS;
    const point = pointSubset(parse(await file.arrayBuffer()), Uint32Array.of(1));
    const saved = async () => new TextDecoder().decode(await editedTextCloudBytes(file, point));
    const count = ext === 'pts' ? '1\n' : '';
    assert.equal(await saved(), count + rows[1] + '\n');
    point.positions[1] += 2;
    assert.equal(await saved(), count + '+12345678.123456789 9876543.876543210 1.875 002\n');
  });
}

for (const [extension, separator] of [['CSV', ','], ['asc', ' '], ['txt', '\t']]) {
  test('edited ' + extension + ' scans keep the XYZ layout and reopen with the saved coordinates', async () => {
    const preamble = '# EPSG:28992\r\n' + ['X', 'Y', 'Z', 'I'].join(separator) + '\r\n';
    const rows = [['150000', '460000', '8', '-001'], ['150002.000000123', '460002', '10', '+002']];
    const file = new File([preamble + rows.map(row => row.join(separator)).join('\r\n') + '\r\n'], 'survey.' + extension);
    const data = pointSubset(parseXYZ(await file.arrayBuffer()), Uint32Array.of(1));
    data.positions[1] += 3;
    const bytes = await editedTextCloudBytes(file, data);
    const reopened = parseXYZ(Uint8Array.from(bytes).buffer);
    assert.deepEqual(reopened.center, [150002.000000123, 460002, 13]);
    assert.equal(new TextDecoder().decode(bytes), preamble + ['150002.000000123', '460002', '13', '+002'].join(separator) + '\r\n');
  });
}

test('Classic CSV retains byte colours, raw intensity and classes when reopened and saved in Docs', async () => {
  const csv = 'x,y,z,r,g,b,intensity,classification\n0,2,4,1,128,255,0.25,226\n10,3,5,0,1,2,140,6\n';
  const file = new File([csv], 'survey.csv');
  const scan = parseXYZ(await file.arrayBuffer());
  assert.deepEqual(Array.from(scan.colors, c => Math.round(c * 255)), [1, 128, 255, 0, 1, 2]);
  assert.deepEqual(Array.from(scan.intensities), [0.25, 140]);
  assert.deepEqual(Array.from(scan.classifications), [226, 6]);
  assert.equal(scan.hasClassification, true);
  const bytes = await editedTextCloudBytes(file, pointSubset(scan, Uint32Array.of(1)));
  assert.equal(new TextDecoder().decode(bytes), csv.split('\n')[0] + '\n10,3,5,0,1,2,140,6\n');
});

test('Docs changes only the named coordinate when Classic CSV fields are reordered', async () => {
  const header = 'classification;Y;r;X;g;intensity;b;Z\r\n';
  const file = new File([header + '226;20;1;+155001.123456789;5;0.25;9;10\r\n'], 'survey.csv');
  const scan = parseXYZ(await file.arrayBuffer());
  assert.deepEqual(scan.center, [155001.123456789, 20, 10]);
  scan.positions[1] += 3;
  const bytes = await editedTextCloudBytes(file, scan);
  assert.equal(new TextDecoder().decode(bytes), header + '226;20;1;+155001.123456789;5;0.25;9;13\r\n');
});

test('incomplete or nonnumeric Classic CSV rows are rejected', () => {
  const header = 'x,y,z,r,g,b,intensity,classification\n';
  for (const row of ['1,2,3,4,,6,0.5,2', '1,2,3,4,5,blue,0.5,2', '1,2,3,4,5,6,0.5,', '1,2,3,4,,5,6,0.5,2']) {
    assert.throws(() => parseXYZ(new TextEncoder().encode(header + row).buffer), /numeric column header/);
  }
});
