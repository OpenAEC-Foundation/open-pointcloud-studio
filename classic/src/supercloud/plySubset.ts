import type { ParsedPointcloud } from '../engine/pointcloud/LASParser';

const unsupported = 'Docs can save removed or thinned points from a complete, vertex-only ASCII PLY. Use Export to keep other PLY edits.';

/** Keep the original survey records, including properties the viewer does not render. */
export async function plySubsetBytes(source: File, scan?: ParsedPointcloud): Promise<Uint8Array> {
  const indices = scan?.originalPointIndices;
  if (scan?.header.signature !== 'PLY' || scan.indices?.length || !indices?.length || indices.length * 3 !== scan.positions.length) {
    throw new Error(unsupported);
  }
  const bytes = new Uint8Array(await source.arrayBuffer());
  const decoder = new TextDecoder('utf-8', { fatal: true, ignoreBOM: true });
  const firstLine = bytes.indexOf(10);
  const secondLine = bytes.indexOf(10, firstLine + 1);
  if (firstLine < 0 || secondLine < 0 || !/^format\s+ascii\s+1\.0$/.test(decoder.decode(bytes.subarray(firstLine + 1, secondLine)).trim())) {
    throw new Error(unsupported);
  }
  const text = decoder.decode(bytes);
  const newline = text.includes('\r\n') ? '\r\n' : '\n';
  const lines = text.split(newline);
  const end = lines.findIndex(line => line.trim() === 'end_header');
  if (lines[0].trim() !== 'ply' || end < 0) throw new Error(unsupported);

  let vertexLine = -1;
  let vertices = 0;
  const properties: string[] = [];
  for (let i = 2; i < end; i++) {
    const fields = lines[i].trim().split(/\s+/);
    if (['', 'comment', 'obj_info'].includes(fields[0])) continue;
    if (fields[0] === 'element' && fields[1] === 'vertex' && fields.length === 3 && /^\d+$/.test(fields[2]) && vertexLine === -1) {
      vertexLine = i;
      vertices = Number(fields[2]);
    } else if (fields[0] === 'property' && vertexLine !== -1 && fields.length === 3 && fields[1] !== 'list') {
      properties.push(fields[2]);
    } else {
      throw new Error(unsupported);
    }
  }
  const trailingNewline = lines[lines.length - 1] === '';
  const rowCount = lines.length - end - 1 - Number(trailingNewline);
  if (vertexLine < 0 || vertices !== rowCount || vertices !== scan.header.numberOfPoints) throw new Error(unsupported);
  const axes = ['x', 'y', 'z'].map(axis => properties.indexOf(axis));
  if (axes.includes(-1) || new Set(properties).size !== properties.length) throw new Error(unsupported);
  const output = lines.slice(0, end + 1);
  output[vertexLine] = output[vertexLine].replace(/\d+(?=\s*$)/, String(indices.length));
  const [cx, cy, cz] = scan.center;
  for (const [i, row] of indices.entries()) {
    if (row >= vertices) throw new Error(unsupported);
    const record = lines[end + 1 + row];
    const fields = record.trim().split(/\s+/);
    if (fields.length !== properties.length) throw new Error(unsupported);
    const [x, y, z] = axes.map(axis => Number(fields[axis]));
    if (![x, y, z].every(Number.isFinite) || Math.fround(x - cx) !== scan.positions[i * 3] ||
        Math.fround(z - cz) !== scan.positions[i * 3 + 1] || Math.fround(-(y - cy)) !== scan.positions[i * 3 + 2]) {
      throw new Error(unsupported);
    }
    output.push(record);
  }
  if (trailingNewline) output.push('');
  return new TextEncoder().encode(output.join(newline));
}
