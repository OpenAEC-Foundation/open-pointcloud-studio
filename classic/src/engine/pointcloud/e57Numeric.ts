/** Numeric fields in an E57 CompressedVector prototype, using the default bitPack codec. */
export type NumericField =
  | { name: string; kind: 'float'; bits: 32 | 64; minimum: number; maximum: number }
  | { name: string; kind: 'integer'; bits: number; minimum: bigint; maximum: bigint; scale: number; offset: number };

export function numericField(name: string, attrs: Pick<Element, 'getAttribute'>): NumericField {
  const type = attrs.getAttribute('type')?.toLowerCase();
  if (type === 'float') {
    const precision = attrs.getAttribute('precision') ?? 'double';
    const bits = precision === 'single' || precision === '32' ? 32 :
      precision === 'double' || precision === '64' ? 64 : undefined;
    if (!bits) throw new Error('Unsupported E57 float precision: ' + precision);
    // Without explicit limits Classic treats floating-point colors as unit values.
    const minimum = Number(attrs.getAttribute('minimum') ?? 0);
    const maximum = Number(attrs.getAttribute('maximum') ?? 1);
    return { name, kind: 'float', bits, minimum, maximum };
  }
  if (type !== 'integer' && type !== 'scaledinteger') throw new Error('Unsupported E57 point field: ' + name);
  const minimum = BigInt(attrs.getAttribute('minimum') ?? '-9223372036854775808');
  const maximum = BigInt(attrs.getAttribute('maximum') ?? '9223372036854775807');
  if (minimum > maximum || minimum < -(1n << 63n) || maximum >= 1n << 63n) throw new Error('Invalid E57 integer bounds: ' + name);
  const bits = minimum === maximum ? 0 : (maximum - minimum).toString(2).length;
  const scale = type === 'scaledinteger' ? Number(attrs.getAttribute('scale') ?? '1') : 1;
  const offset = type === 'scaledinteger' ? Number(attrs.getAttribute('offset') ?? '0') : 0;
  return { name, kind: 'integer', bits, minimum, maximum, scale, offset };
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

export function normalizeE57Colors(values: Float64Array, field: NumericField, limits?: readonly [number, number]) {
  const scale = field.kind === 'integer' ? field.scale : 1;
  const offset = field.kind === 'integer' ? field.offset : 0;
  const min = limits?.[0] ?? Number(field.minimum) * scale + offset;
  const max = limits?.[1] ?? Number(field.maximum) * scale + offset;
  if (!Number.isFinite(min) || !Number.isFinite(max) || max < min) {
    throw new Error('Invalid E57 color limits: ' + field.name);
  }
  if (max === min) {
    values.fill(0);
    return;
  }
  // Opposite extreme floating-point limits may have an infinite difference.
  const factor = Number.isFinite(max - min) ? 1 : 0.5;
  const lower = min * factor, span = max * factor - lower;
  for (let i = 0; i < values.length; i++) {
    values[i] = (Math.min(max, Math.max(min, values[i])) * factor - lower) / span;
  }
}
