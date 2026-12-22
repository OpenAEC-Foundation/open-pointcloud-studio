import { test } from 'node:test';
import assert from 'node:assert/strict';
import { parsePLY } from '../src/engine/pointcloud/PLYParser.ts';
import { exportToCSV, exportToPLY, exportToPTS, exportToXYZ } from '../src/engine/pointcloud/PointcloudExporter.ts';

const source = [
  [155000.125, 463000.75, -7.375],
  [155000.126, 463000.752, -7.378],
];

function example() {
  const header = ['ply', 'format ascii 1.0', 'element vertex 2', 'property double x',
    'property double y', 'property double z', 'end_header'];
  return parsePLY(new TextEncoder().encode([...header, ...source.map(point => point.join(' '))].join('\n')).buffer);
}

function checkPoints(points: number[][]) {
  assert.equal(points.length, source.length);
  for (const [i, point] of points.entries()) {
    for (const [axis, expected] of source[i].entries()) {
      assert.ok(Math.abs(point[axis] - expected) < 1e-8, `point ${i} axis ${axis}: ${point[axis]} differs from ${expected}`);
    }
  }
}

test('XYZ, PTS and CSV exports retain file coordinates and millimetre separations', () => {
  const cloud = example();
  for (const [text, header] of [[exportToXYZ(cloud), 0], [exportToPTS(cloud), 1], [exportToCSV(cloud), 1]] as const) {
    checkPoints(text.trim().split('\n').slice(header).map(line => line.split(/[,\s]+/).slice(0, 3).map(Number)));
  }
});

for (const binary of [false, true]) {
  test((binary ? 'binary' : 'ASCII') + ' PLY reopens with the same world coordinates after editing', async () => {
    const cloud = example();
    // Translate the first vertex by +4 on the viewer Y axis, which is file Z.
    cloud.positions[1] += 4;
    const blob = exportToPLY(cloud, binary);
    const reopened = parsePLY(await blob.arrayBuffer());
    const [cx, cy, cz] = reopened.center;
    const points = source.map((_, i) => [
      cx + reopened.positions[3 * i], cy - reopened.positions[3 * i + 2], cz + reopened.positions[3 * i + 1],
    ]);
    points[0][2] -= 4;
    // Recentring the edited cloud on import introduces normal float32 rounding.
    points.forEach((point, i) => point.forEach((v, k) => assert.ok(Math.abs(v - source[i][k]) < 5e-7)));
  });
}
