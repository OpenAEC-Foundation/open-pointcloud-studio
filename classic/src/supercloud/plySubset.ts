import type { ParsedPointcloud } from '../engine/pointcloud/LASParser';
import { plyScalarSize, readPlyScalar } from '../engine/pointcloud/PLYParser.ts';

const unsupported = 'Docs can save removed or thinned points from a complete, vertex-only ASCII or little-endian binary PLY. Use Export to keep other PLY edits.';

function verifyPosition(scan: ParsedPointcloud, i: number, x: number, y: number, z: number) {
  const [cx, cy, cz] = scan.center;
  if (![x, y, z].every(Number.isFinite) || Math.fround(x - cx) !== scan.positions[i * 3] ||
      Math.fround(z - cz) !== scan.positions[i * 3 + 1] || Math.fround(-(y - cy)) !== scan.positions[i * 3 + 2]) {
    throw new Error(unsupported);
  }
}

/** Copy the original survey records, including properties the viewer does not render. */
export async function plySubsetBytes(source: File, scan?: ParsedPointcloud): Promise<Uint8Array> {
  const indices = scan?.originalPointIndices;
  if (scan?.header.signature !== 'PLY' || scan.indices?.length || !indices?.length || indices.length * 3 !== scan.positions.length) {
    throw new Error(unsupported);
  }
  const bytes = new Uint8Array(await source.arrayBuffer());
  const decoder = new TextDecoder('utf-8', { fatal: true, ignoreBOM: true });
  const encoder = new TextEncoder();
  const header: string[] = [];
  let body = 0;
  while (body < bytes.length) {
    const lf = bytes.indexOf(10, body);
    if (lf < 0) throw new Error(unsupported);
    const line = decoder.decode(bytes.subarray(body, lf + 1));
    header.push(line);
    body = lf + 1;
    if (line.trim() === 'end_header') break;
  }
  const format = /^format\s+(ascii|binary_little_endian)\s+1\.0$/.exec(header[1]?.trim() ?? '')?.[1];
  if (!format || header[0]?.trim() !== 'ply' || header[header.length - 1].trim() !== 'end_header') throw new Error(unsupported);
  let vertexLine = -1;
  let vertices = 0;
  const properties: { name: string; type: string }[] = [];
  for (let i = 2; i < header.length - 1; i++) {
    const fields = header[i].trim().split(/\s+/);
    if (['', 'comment', 'obj_info'].includes(fields[0])) continue;
    if (fields[0] === 'element' && fields[1] === 'vertex' && fields.length === 3 && /^\d+$/.test(fields[2]) && vertexLine === -1) {
      vertexLine = i;
      vertices = Number(fields[2]);
    } else if (fields[0] === 'property' && vertexLine !== -1 && fields.length === 3 && fields[1] !== 'list') {
      properties.push({ name: fields[2], type: fields[1] });
    } else {
      throw new Error(unsupported);
    }
  }
  const names = properties.map(p => p.name);
  const [xi, yi, zi] = ['x', 'y', 'z'].map(axis => names.indexOf(axis));
  if (vertexLine < 0 || vertices !== scan.header.numberOfPoints || indices.some(i => i >= vertices) ||
      Math.min(xi, yi, zi) < 0 || new Set(names).size !== names.length) throw new Error(unsupported);
  header[vertexLine] = header[vertexLine].replace(/\d+(?=\s*$)/, String(indices.length));
  const headerText = header.join('');

  if (format === 'ascii') {
    const text = decoder.decode(bytes.subarray(body));
    const newline = text.includes('\r\n') || headerText.endsWith('\r\n') ? '\r\n' : '\n';
    const rows = text.split(newline);
    const trailingNewline = rows[rows.length - 1] === '';
    if (rows.length - Number(trailingNewline) !== vertices) throw new Error(unsupported);
    const output: string[] = [];
    for (const [i, row] of indices.entries()) {
      const fields = rows[row].trim().split(/\s+/);
      if (fields.length !== properties.length) throw new Error(unsupported);
      verifyPosition(scan, i, Number(fields[xi]), Number(fields[yi]), Number(fields[zi]));
      output.push(rows[row]);
    }
    if (trailingNewline) output.push('');
    return encoder.encode(headerText + output.join(newline));
  }

  let recordSize = 0;
  const offsets = properties.map(({ type }) => {
    const size = plyScalarSize(type);
    if (!size) throw new Error(unsupported);
    const offset = recordSize;
    recordSize += size;
    return offset;
  });
  if (bytes.length - body !== vertices * recordSize) throw new Error(unsupported);
  const view = new DataView(bytes.buffer, body);
  const headerBytes = encoder.encode(headerText);
  const output = new Uint8Array(headerBytes.length + recordSize * indices.length);
  output.set(headerBytes);
  for (const [i, row] of indices.entries()) {
    const start = row * recordSize;
    verifyPosition(scan, i,
      readPlyScalar(view, start + offsets[xi], properties[xi].type),
      readPlyScalar(view, start + offsets[yi], properties[yi].type),
      readPlyScalar(view, start + offsets[zi], properties[zi].type));
    output.set(bytes.subarray(body + start, body + start + recordSize), headerBytes.length + i * recordSize);
  }
  return output;
}
