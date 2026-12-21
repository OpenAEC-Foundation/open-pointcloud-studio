import { parseLAS } from './LASParser';
import { parsePTS } from './PTSParser';
import { parsePLY } from './PLYParser';
import { parseXYZ } from './XYZParser';
import { parseOBJ } from './OBJParser';
import { parsePCD } from './PCDParser';
import { parsePTX } from './PTXParser';
import { parseOFF } from './OFFParser';
import { parseSTL } from './STLParser';
import { parseDXF } from './DXFParser';

// Shared by the parser worker and embedded frames that cannot load that worker.
export async function parsePointcloudBuffer(extension: string, buffer: ArrayBuffer) {
  switch (extension) {
    case '.las':
      return parseLAS(buffer);
    case '.laz': {
      const { parseLAZ } = await import('./LAZParser');
      return parseLAZ(buffer);
    }
    case '.pts':
      return parsePTS(buffer);
    case '.ply':
      return parsePLY(buffer);
    case '.xyz':
    case '.asc':
    case '.txt':
    case '.csv':
      return parseXYZ(buffer);
    case '.obj':
      return parseOBJ(buffer);
    case '.pcd':
      return parsePCD(buffer);
    case '.ptx':
      return parsePTX(buffer);
    case '.off':
      return parseOFF(buffer);
    case '.stl':
      return parseSTL(buffer);
    case '.dxf':
      return parseDXF(buffer);
    default:
      throw new Error(`Unsupported file format: ${extension}`);
  }
}
