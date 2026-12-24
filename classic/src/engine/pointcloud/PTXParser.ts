/**
 * Browser-side PTX file parser (structured scan format).
 *
 * PTX files contain one or more scans, each with a header:
 *   columns
 *   rows
 *   scanner_x scanner_y scanner_z
 *   3x3 rotation matrix (3 lines of 3 values)
 *   4x4 transformation matrix (4 lines of 4 values)
 *
 * Followed by rows*columns point lines:
 *   X Y Z intensity [R G B]
 *
 * Invalid points have coordinates 0 0 0 (scanner origin) and are skipped.
 */

import type { ParsedPointcloud, LASHeader } from './LASParser';

interface ScanHeader {
  columns: number;
  rows: number;
  transform: number[]; // row-major, applied to a column vector
}

function parseScanHeader(lines: string[], startIdx: number): { header: ScanHeader; nextLine: number } {
  let i = startIdx;

  const columns = Number(lines[i++]);
  const rows = Number(lines[i++]);
  if (!Number.isSafeInteger(columns) || !Number.isSafeInteger(rows) || columns <= 0 || rows <= 0) {
    throw new Error(`Invalid PTX scan header at record ${startIdx + 1}`);
  }
  // The registration below includes the scanner position and basis.
  i += 4;

  const matrix: number[][] = [];
  for (let r = 0; r < 4; r++) {
    const values = lines[i++]?.trim().split(/\s+/).slice(0, 4).map(Number);
    if (!values || values.length !== 4 || !values.every(Number.isFinite)) {
      throw new Error(`Invalid PTX transform at record ${i}`);
    }
    matrix.push(values);
  }
  return { header: { columns, rows, transform: registration(matrix) }, nextLine: i };
}

/** Normalize both PTX matrix conventions once per scanner block, as the desktop reader does. */
function registration(matrix: number[][]): number[] {
  const axes = matrix.slice(0, 3);
  const last = matrix[3];
  const rowTranslation = last.slice(0, 3).some(value => Math.abs(value) >= 1e-12);
  const columnTranslation = axes.some(axis => Math.abs(axis[3]) >= 1e-12);
  if ((rowTranslation && columnTranslation) || Math.abs(last[3] - 1) >= 1e-12) {
    throw new Error('Non-affine PTX transform');
  }
  // Normalize each direction before testing independence, regardless of the units used.
  const [a, b, c] = axes.map(axis => {
    const direction = axis.slice(0, 3);
    const scale = Math.max(...direction.map(Math.abs));
    if (scale === 0) throw new Error('Singular PTX transform');
    return direction.map(value => value / scale);
  });
  const volume = a[0] * (b[1] * c[2] - b[2] * c[1]) +
    a[1] * (b[2] * c[0] - b[0] * c[2]) + a[2] * (b[0] * c[1] - b[1] * c[0]);
  if (Math.abs(volume) <= 8 * Number.EPSILON) throw new Error('Singular PTX transform');

  // With no translation the reference PTX convention still uses row vectors.
  return columnTranslation ? matrix.flat() : matrix.flatMap((_, col) => matrix.map(row => row[col]));
}

/** Apply 4x4 transform (row-major) to a point */
function transformPoint(t: number[], x: number, y: number, z: number): [number, number, number] {
  return [
    t[0] * x + t[1] * y + t[2] * z + t[3],
    t[4] * x + t[5] * y + t[6] * z + t[7],
    t[8] * x + t[9] * y + t[10] * z + t[11],
  ];
}

/** Check if transform is identity (skip transform for speed) */
function isIdentity(t: number[]): boolean {
  return t[0] === 1 && t[1] === 0 && t[2] === 0 && t[3] === 0 &&
         t[4] === 0 && t[5] === 1 && t[6] === 0 && t[7] === 0 &&
         t[8] === 0 && t[9] === 0 && t[10] === 1 && t[11] === 0 &&
         t[12] === 0 && t[13] === 0 && t[14] === 0 && t[15] === 1;
}

/** Normalize PTS-style intensity: can be 0–1, 0–255, or -2048..2047 */
function normalizeIntensity(raw: number): number {
  if (raw < 0) return (raw + 2048) / 4095;
  if (raw > 1) return raw / 255;
  return raw;
}

export function parsePTX(buffer: ArrayBuffer): ParsedPointcloud {
  const text = new TextDecoder().decode(buffer);
  const lines = text.split(/\r?\n/).filter(line => line.trim() !== '');
  const scans: { start: number; end: number; transform: number[] }[] = [];
  let next = 0;
  while (next < lines.length) {
    const { header, nextLine: start } = parseScanHeader(lines, next);
    const count = header.columns * header.rows;
    if (count > lines.length - start) {
      throw new Error(`Truncated PTX point data in scan ${scans.length + 1}: expected ${count} grid cells, found ${lines.length - start}`);
    }
    next = start + count;
    scans.push({ start, end: next, transform: header.transform });
  }

  function forEachReturn(visit: (x: number, y: number, z: number, fields: string[]) => void) {
    for (const { start, end, transform } of scans) {
      const identity = isIdentity(transform);
      for (let i = start; i < end; i++) {
        const fields = lines[i].trim().split(/\s+/);
        let x = parseFloat(fields[0]), y = parseFloat(fields[1]), z = parseFloat(fields[2]);
        if (!Number.isFinite(x) || !Number.isFinite(y) || !Number.isFinite(z)) continue;
        if (x === 0 && y === 0 && z === 0) continue;
        if (!identity) [x, y, z] = transformPoint(transform, x, y, z);
        visit(x, y, z, fields);
      }
    }
  }

  let returns = 0;
  let minX = Infinity, minY = Infinity, minZ = Infinity;
  let maxX = -Infinity, maxY = -Infinity, maxZ = -Infinity;
  forEachReturn((x, y, z) => {
    returns++;
    minX = Math.min(minX, x); maxX = Math.max(maxX, x);
    minY = Math.min(minY, y); maxY = Math.max(maxY, y);
    minZ = Math.min(minZ, z); maxZ = Math.max(maxZ, z);
  });
  if (returns === 0) throw new Error('PTX file has no measured points');
  const cx = (minX + maxX) / 2, cy = (minY + maxY) / 2, cz = (minZ + maxZ) / 2;
  const stride = Math.ceil(returns / 1_000_000);
  const count = Math.ceil(returns / stride);
  const positions = new Float32Array(count * 3);
  const colors = new Float32Array(count * 3);
  const intensities = new Float32Array(count);
  const classifications = new Float32Array(count);
  let anyColor = false, anyIntensity = false;
  let ordinal = 0, outIdx = 0;
  forEachReturn((x, y, z, fields) => {
    if (ordinal++ % stride !== 0) return;
    positions[outIdx * 3] = x - cx;
    positions[outIdx * 3 + 1] = z - cz;
    positions[outIdx * 3 + 2] = -(y - cy);
    if (fields.length >= 4) {
      const rawI = parseFloat(fields[3]);
      if (!isNaN(rawI)) {
        intensities[outIdx] = normalizeIntensity(rawI);
        anyIntensity = true;
      }
    }
    if (fields.length >= 7) {
      for (let channel = 0; channel < 3; channel++) {
        const value = parseFloat(fields[4 + channel]);
        colors[outIdx * 3 + channel] = value > 1 ? value / 255 : value;
      }
      anyColor = true;
    } else {
      colors.fill(0.8, outIdx * 3, outIdx * 3 + 3);
    }
    outIdx++;
  });

  const header: LASHeader = {
    signature: 'PTX',
    versionMajor: 0, versionMinor: 0,
    headerSize: 0, offsetToPointData: 0,
    pointDataFormat: 0, pointDataRecordLength: 0,
    numberOfPoints: outIdx,
    scaleX: 1, scaleY: 1, scaleZ: 1,
    offsetX: 0, offsetY: 0, offsetZ: 0,
    minX, minY, minZ, maxX, maxY, maxZ,
  };

  return {
    header,
    positions,
    colors,
    intensities,
    classifications,
    center: [cx, cy, cz],
    hasColor: anyColor,
    hasIntensity: anyIntensity,
    hasClassification: false,
  };
}
