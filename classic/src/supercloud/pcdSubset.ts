import type { ParsedPointcloud } from '../engine/pointcloud/LASParser';
import { applyViewpoint, parsePCDHeader, readPCDField } from '../engine/pointcloud/PCDParser.ts';

const unsupported = 'Docs can save removed or thinned points from a complete, unorganized ASCII or binary PCD. Use Export to keep other PCD edits.';

export async function pcdSubsetBytes(source: File, scan?: ParsedPointcloud): Promise<Uint8Array> {
  const indices = scan?.originalPointIndices;
  if (scan?.header.signature !== 'PCD' || !indices?.length || indices.length * 3 !== scan.positions.length) throw new Error(unsupported);
  const buffer = await source.arrayBuffer();
  const header = parsePCDHeader(buffer);
  const { fields, points, width, height, data, headerLength, viewpoint } = header;
  if (!headerLength || height !== 1 || width !== points || points !== scan.header.numberOfPoints ||
      indices.some(i => i >= points) || (data !== 'ascii' && data !== 'binary')) throw new Error(unsupported);
  const axes = ['x', 'y', 'z'].map(name => fields.findIndex(f => f.name === name));
  if (new Set(fields.map(f => f.name)).size !== fields.length || axes.some(i => i < 0 || fields[i].count !== 1)) throw new Error(unsupported);
  const [xi, yi, zi] = axes;
  const { center: [cx, cy, cz], positions } = scan;
  function verify(i: number, x: number, y: number, z: number) {
    const [wx, wy, wz] = applyViewpoint(viewpoint, x, y, z);
    if (![wx, wy, wz].every(Number.isFinite) || Math.fround(wx - cx) !== positions[i * 3] ||
        Math.fround(wz - cz) !== positions[i * 3 + 1] || Math.fround(-(wy - cy)) !== positions[i * 3 + 2]) {
      throw new Error(unsupported);
    }
  }

  const encoder = new TextEncoder();
  const decoder = new TextDecoder('utf-8', { fatal: true, ignoreBOM: true });
  const original = decoder.decode(new Uint8Array(buffer, 0, headerLength));
  const updated = original.replace(/^([ \t]*(?:WIDTH|POINTS)\b)([^\r\n]*)/gm, (_, name: string, value: string) => {
    if (!/^[ \t]+\d+[ \t]*$/.test(value) || Number(value) !== points) throw new Error(unsupported);
    return name + value.replace(/\d+/, String(indices.length));
  });
  const body = new Uint8Array(buffer, headerLength);
  if (data === 'ascii') {
    const text = decoder.decode(body);
    const newline = text.includes('\r\n') ? '\r\n' : '\n';
    const rows = text.split(newline);
    const trailingNewline = rows[rows.length - 1] === '';
    if (rows.length - Number(trailingNewline) !== points) throw new Error(unsupported);
    let columns = 0;
    const offsets = fields.map(field => {
      const col = columns;
      columns += field.count;
      return col;
    });
    const output: string[] = [];
    for (const [i, row] of indices.entries()) {
      const values = rows[row].trim().split(/\s+/);
      if (values.length !== columns) throw new Error(unsupported);
      verify(i, Number(values[offsets[xi]]), Number(values[offsets[yi]]), Number(values[offsets[zi]]));
      output.push(rows[row]);
    }
    if (trailingNewline) output.push('');
    return encoder.encode(updated + output.join(newline));
  }

  const recordSize = fields.reduce((sum, f) => sum + f.size * f.count, 0);
  if (recordSize * points !== body.length) throw new Error(unsupported);
  const view = new DataView(buffer, headerLength);
  const prefix = encoder.encode(updated);
  const output = new Uint8Array(prefix.length + recordSize * indices.length);
  output.set(prefix);
  for (const [i, row] of indices.entries()) {
    const start = recordSize * row;
    const coordinate = (field: number) => readPCDField(view, start + fields[field].offset, fields[field]);
    verify(i, coordinate(xi), coordinate(yi), coordinate(zi));
    output.set(body.subarray(start, start + recordSize), prefix.length + i * recordSize);
  }
  return output;
}
