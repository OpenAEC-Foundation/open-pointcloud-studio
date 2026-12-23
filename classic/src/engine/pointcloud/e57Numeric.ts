/** Numeric fields in an E57 CompressedVector prototype, using the default bitPack codec. */
export type NumericField =
  | { name: string; kind: 'float'; bits: 32 | 64 }
  | { name: string; kind: 'integer'; bits: number; minimum: bigint; scale: number; offset: number };

export function numericField(name: string, attrs: Pick<Element, 'getAttribute'>): NumericField {
  const type = attrs.getAttribute('type')?.toLowerCase();
  if (type === 'float') {
    const precision = attrs.getAttribute('precision') ?? 'double';
    if (precision === 'single' || precision === '32') return { name, kind: 'float', bits: 32 };
    if (precision === 'double' || precision === '64') return { name, kind: 'float', bits: 64 };
    throw new Error('Unsupported E57 float precision: ' + precision);
  }
  if (type !== 'integer' && type !== 'scaledinteger') throw new Error('Unsupported E57 point field: ' + name);
  const minimum = BigInt(attrs.getAttribute('minimum') ?? '-9223372036854775808');
  const maximum = BigInt(attrs.getAttribute('maximum') ?? '9223372036854775807');
  if (minimum > maximum || minimum < -(1n << 63n) || maximum >= 1n << 63n) throw new Error('Invalid E57 integer bounds: ' + name);
  const bits = minimum === maximum ? 0 : (maximum - minimum).toString(2).length;
  const scale = type === 'scaledinteger' ? Number(attrs.getAttribute('scale') ?? '1') : 1;
  const offset = type === 'scaledinteger' ? Number(attrs.getAttribute('offset') ?? '0') : 0;
  return { name, kind: 'integer', bits, minimum, scale, offset };
}

export function decodeField(field: NumericField, bytes: Uint8Array, count: number): Float64Array {
  if (bytes.length < Math.ceil(count * field.bits / 8)) throw new Error('Incomplete E57 point field: ' + field.name);
  const values = new Float64Array(count);
  if (field.kind === 'float') {
    const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
    for (let i = 0; i < count; i++) {
      values[i] = field.bits === 32 ? view.getFloat32(i * 4, true) : view.getFloat64(i * 8, true);
    }
    return values;
  }
  const minimum = Number(field.minimum);
  if (field.bits === 0) return values.fill(minimum * field.scale + field.offset);
  const wide = field.bits > 53 || !Number.isSafeInteger(minimum);
  let cursor = 0;
  for (let i = 0; i < count; i++) {
    let code = 0, wideCode = 0n;
    for (let shift = 0; shift < field.bits;) {
      const withinByte = cursor % 8;
      const take = Math.min(8 - withinByte, field.bits - shift);
      const part = (bytes[Math.floor(cursor / 8)] >> withinByte) & ((1 << take) - 1);
      if (wide) wideCode |= BigInt(part) << BigInt(shift);
      else code += part * 2 ** shift;
      shift += take;
      cursor += take;
    }
    const integer = wide ? Number(field.minimum + wideCode) : minimum + code;
    values[i] = integer * field.scale + field.offset;
  }
  return values;
}
