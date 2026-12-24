import type { ParsedPointcloud } from '../engine/pointcloud/LASParser';
import { pcdSubsetBytes } from './pcdSubset.ts';
import { plySubsetBytes } from './plySubset.ts';
import { xyzLayout } from '../engine/pointcloud/xyzLayout.ts';
import { worldCoordinates } from '../engine/pointcloud/coordinates.ts';

/** Replace XYZ coordinates while keeping the original intensity and colour fields for each retained point. */
export async function editedTextCloudBytes(source: File, parsed?: ParsedPointcloud): Promise<Uint8Array> {
  const unsupported = 'Saving these edits to Docs requires a complete XYZ, ASC, TXT, CSV or PTS scan with coordinates and optional intensity or RGB. Use Export to keep other edits.';
  const extension = source.name.match(/\.([^.]+)$/)?.[1].toUpperCase();
  if (extension === 'PCD') return pcdSubsetBytes(source, parsed);
  if (extension === 'PLY') return plySubsetBytes(source, parsed);
  const isXYZ = ['XYZ', 'ASC', 'TXT', 'CSV'].includes(extension ?? '');
  if (!parsed || (!isXYZ && extension !== 'PTS') || parsed.header.signature !== (isXYZ ? 'XYZ' : 'PTS') || parsed.indices?.length) {
    throw new Error(unsupported);
  }
  const text = await source.text();
  const layout = isXYZ ? xyzLayout(text) : undefined;
  const rows = layout?.rows ?? text.split(/\r?\n/).filter(row => row.trim() !== '');
  const separator = layout?.separator ?? ' ';
  // Preserve empty comma- or semicolon-separated fields for validation.
  const splitFields = (row: string) => separator === ',' || separator === ';'
    ? row.trim().split(separator).map(field => field.trim())
    : row.trim().split(/\s+/);
  const hasCount = extension === 'PTS' && /^\d+$/.test(rows[0]?.trim() ?? '');
  const start = hasCount ? 1 : 0;
  const sourceCount = rows.length - start;
  if (!sourceCount || sourceCount !== parsed.header.numberOfPoints || (hasCount && Number(rows[0]) !== sourceCount)) {
    throw new Error(unsupported);
  }

  const width = layout?.width ?? splitFields(rows[start]).length;
  const columns = layout?.classicCsv ?? { x: 0, y: 1, z: 2 };
  if (!layout?.classicCsv && ![3, 4, 6, 7].includes(width)) throw new Error(unsupported);
  for (let i = start; i < rows.length; i++) {
    const fields = splitFields(rows[i]);
    if (fields.length !== width || !fields.every(field => Number.isFinite(Number(field)) && Number(field) === parseFloat(field))) {
      throw new Error(unsupported);
    }
  }

  const points = parsed.positions;
  const count = points.length / 3;
  const original = parsed.originalPointIndices;
  if (original ? original.length !== count : count !== sourceCount) throw new Error(unsupported);
  const lines = layout?.preamble ?? (hasCount ? [String(count)] : []);
  for (let i = 0; i < count; i++) {
    const row = original?.[i] ?? i;
    if (row >= sourceCount) throw new Error(unsupported);
    const offset = i * 3;
    const { x, y, z } = worldCoordinates([points[offset], points[offset + 1], points[offset + 2]], parsed.center);
    if (![x, y, z].every(Number.isFinite)) throw new Error('The edited scan contains invalid coordinates.');
    const fields = splitFields(rows[start + row]);
    const [cx, cy, cz] = parsed.center;
    // The parsers centre and round each axis to float32 for rendering. Preserve the source
    // token unless the corresponding viewer coordinate actually changed.
    if (points[offset] !== Math.fround(Number(fields[columns.x]) - cx)) fields[columns.x] = String(x);
    if (points[offset + 2] !== Math.fround(-(Number(fields[columns.y]) - cy))) fields[columns.y] = String(y);
    if (points[offset + 1] !== Math.fround(Number(fields[columns.z]) - cz)) fields[columns.z] = String(z);
    lines.push(fields.join(separator));
  }
  const newline = layout && text.includes('\r\n') ? '\r\n' : '\n';
  return new TextEncoder().encode(lines.join(newline) + newline);
}
