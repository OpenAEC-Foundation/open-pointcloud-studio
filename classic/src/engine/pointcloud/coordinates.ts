/** Convert centre-relative, Y-up viewer coordinates back to the file's Z-up coordinates. */
export function worldCoordinates(
  [sx, sy, sz]: [number, number, number],
  [cx, cy, cz]: [number, number, number],
) {
  return { x: cx + sx, y: cy - sz, z: cz + sy };
}
