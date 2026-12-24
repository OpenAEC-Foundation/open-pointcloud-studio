import type { PointcloudClipBox } from '../../state/slices/pointcloudSlice.ts';

/** Convert centre-relative, Y-up viewer coordinates back to the file's Z-up coordinates. */
export function worldCoordinates(
  [sx, sy, sz]: [number, number, number],
  [cx, cy, cz]: [number, number, number],
) {
  return { x: cx + sx, y: cy - sz, z: cz + sy };
}

/** The point shader compares each layer's scene positions to the same inclusive clip box. */
export function insideClip(box: PointcloudClipBox, x: number, y: number, z: number): boolean {
  // WebGL uploads each bound as a float, while the tool arguments are doubles.
  return x >= Math.fround(box.min[0]) && x <= Math.fround(box.max[0])
    && y >= Math.fround(box.min[1]) && y <= Math.fround(box.max[1])
    && z >= Math.fround(box.min[2]) && z <= Math.fround(box.max[2]);
}
