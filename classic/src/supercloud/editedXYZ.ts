import type { ParsedPointcloud } from '../engine/pointcloud/LASParser';
import { worldCoordinates } from '../engine/pointcloud/coordinates.ts';

/** Only replace an edited original when the full source and every attribute can be represented. */
export async function editedXYZBytes(source: File, parsed?: ParsedPointcloud): Promise<Uint8Array> {
  const unsupported = 'Saving edits to Docs currently supports complete, coordinate-only XYZ scans. Use Export to keep these edits.';
  if (!source.name.toLowerCase().endsWith('.xyz') || !parsed || parsed.indices?.length) throw new Error(unsupported);
  const text = await source.text();
  let count = 0;
  for (const row of text.split(/\r?\n/)) {
    if (!row.trim()) continue;
    const columns = row.trim().split(/\s+/);
    if (columns.length !== 3 || !columns.every(value => Number.isFinite(Number(value)) && Number(value) === parseFloat(value))) {
      throw new Error(unsupported);
    }
    count++;
  }
  if (!count || count !== parsed.header.numberOfPoints) throw new Error(unsupported);

  const lines: string[] = [];
  const p = parsed.positions;
  for (let i = 0; i < p.length; i += 3) {
    const { x, y, z } = worldCoordinates([p[i], p[i + 1], p[i + 2]], parsed.center);
    if (![x, y, z].every(Number.isFinite)) throw new Error('The edited scan contains invalid coordinates.');
    lines.push(`${x} ${y} ${z}\n`);
  }
  return new TextEncoder().encode(lines.join(''));
}
