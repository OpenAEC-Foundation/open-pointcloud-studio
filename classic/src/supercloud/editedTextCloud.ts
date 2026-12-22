import type { ParsedPointcloud } from '../engine/pointcloud/LASParser';
import { worldCoordinates } from '../engine/pointcloud/coordinates.ts';

/** Replace XYZ coordinates while keeping the original intensity and colour fields for each retained point. */
export async function editedTextCloudBytes(source: File, parsed?: ParsedPointcloud): Promise<Uint8Array> {
  const unsupported = 'Saving these edits to Docs requires a complete XYZ or PTS scan with whitespace-separated coordinates and optional intensity or RGB. Use Export to keep other edits.';
  const extension = source.name.split('.').pop()?.toUpperCase();
  if (!parsed || (extension !== 'XYZ' && extension !== 'PTS') || parsed.header.signature !== extension || parsed.indices?.length) {
    throw new Error(unsupported);
  }
  const text = await source.text();
  const rows = text.split(/\r?\n/).map(line => line.trim()).filter(Boolean);
  const hasCount = extension === 'PTS' && /^\d+$/.test(rows[0] ?? '');
  const start = hasCount ? 1 : 0;
  const sourceCount = rows.length - start;
  if (!sourceCount || sourceCount !== parsed.header.numberOfPoints || (hasCount && Number(rows[0]) !== sourceCount)) {
    throw new Error(unsupported);
  }

  const width = rows[start].split(/\s+/).length;
  if (![3, 4, 6, 7].includes(width)) throw new Error(unsupported);
  for (let i = start; i < rows.length; i++) {
    const fields = rows[i].split(/\s+/);
    if (fields.length !== width || !fields.every(field => Number.isFinite(Number(field)) && Number(field) === parseFloat(field))) {
      throw new Error(unsupported);
    }
    // A PTS intensity may be signed. Keep the original attribute tokens rather than re-encoding display values.
    rows[i] = fields.slice(3).join(' ');
  }

  const points = parsed.positions;
  const count = points.length / 3;
  const original = parsed.originalPointIndices;
  if (original ? original.length !== count : count !== sourceCount) throw new Error(unsupported);
  const lines: string[] = hasCount ? [String(count)] : [];
  for (let i = 0; i < count; i++) {
    const row = original?.[i] ?? i;
    if (row >= sourceCount) throw new Error(unsupported);
    const offset = i * 3;
    const { x, y, z } = worldCoordinates([points[offset], points[offset + 1], points[offset + 2]], parsed.center);
    if (![x, y, z].every(Number.isFinite)) throw new Error('The edited scan contains invalid coordinates.');
    const attributes = rows[start + row];
    lines.push(attributes ? `${x} ${y} ${z} ${attributes}` : `${x} ${y} ${z}`);
  }
  return new TextEncoder().encode(lines.join('\n') + '\n');
}
