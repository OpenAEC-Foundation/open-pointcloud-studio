import { test } from 'node:test';
import assert from 'node:assert/strict';
import { parseXYZ } from '../src/engine/pointcloud/XYZParser.ts';
import { editedXYZBytes } from '../src/supercloud/editedXYZ.ts';

test('edited XYZ documents retain their coordinate system after thinning', async () => {
  const file = new File(['155000 463000 10\n155002 463004 16\n'], 'survey.xyz');
  const data = parseXYZ(await file.arrayBuffer());
  data.positions = data.positions.slice(3);
  data.positions[1] += 2;
  const bytes = await editedXYZBytes(file, data);
  assert.equal(new TextDecoder().decode(bytes), '155002 463004 18\n');
});

test('rejects edited previews, reconstructed faces and unrepresented source fields', async () => {
  const file = new File(['1 2 3\n2 4 6\n'], 'scan.xyz');
  const data = parseXYZ(await file.arrayBuffer());
  await assert.rejects(editedXYZBytes(new File(['1 2 3 255\n2 4 6 22\n'], 'intensity.xyz'), data));
  await assert.rejects(editedXYZBytes(new File(['1 2 3\n2 4 6\n3 5 7\n'], 'sampled.xyz'), data));
  await assert.rejects(editedXYZBytes(new File([file], 'scan.laz'), data));
  data.indices = new Uint32Array([0, 0, 1]);
  await assert.rejects(editedXYZBytes(file, data));
});
