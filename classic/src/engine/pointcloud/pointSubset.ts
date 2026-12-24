import type { ParsedPointcloud } from './LASParser';

/** Copy points in the requested order, retaining the original text-row index for Docs edits. */
export function pointSubset(cloud: ParsedPointcloud, keep: Uint32Array): ParsedPointcloud {
  const count = keep.length;
  const positions = new Float32Array(count * 3);
  const colors = new Float32Array(count * 3);
  const intensities = new Float32Array(count);
  const classifications = new Float32Array(count);
  const keepSourceRows = ['XYZ', 'PTS', 'PLY', 'PCD'].includes(cloud.header.signature);
  const originalPointIndices = keepSourceRows ? new Uint32Array(count) : undefined;
  for (let dest = 0; dest < count; dest++) {
    const src = keep[dest];
    for (let axis = 0; axis < 3; axis++) {
      positions[dest * 3 + axis] = cloud.positions[src * 3 + axis];
      colors[dest * 3 + axis] = cloud.colors[src * 3 + axis];
    }
    intensities[dest] = cloud.intensities[src];
    classifications[dest] = cloud.classifications[src];
    if (originalPointIndices) originalPointIndices[dest] = cloud.originalPointIndices?.[src] ?? src;
  }
  return { ...cloud, positions, colors, intensities, classifications, originalPointIndices };
}
