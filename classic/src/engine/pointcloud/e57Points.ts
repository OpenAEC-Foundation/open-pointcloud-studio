// The decoded columns belong to this scan. Compact them together so point
// attributes stay paired with the measured position when a return is missing.
export function compactE57Points(fields: Map<string, Float64Array>, recordCount: number) {
  const x = fields.get('cartesianX'), y = fields.get('cartesianY'), z = fields.get('cartesianZ');
  const range = fields.get('sphericalRange'), azimuth = fields.get('sphericalAzimuth'), elevation = fields.get('sphericalElevation');
  const cartesian = x && y && z;
  const spherical = range && azimuth && elevation;
  if (!cartesian && !spherical) return;

  const xs = x ?? new Float64Array(recordCount);
  const ys = y ?? new Float64Array(recordCount);
  const zs = z ?? new Float64Array(recordCount);
  const cartesianState = fields.get('cartesianInvalidState');
  const sphericalState = fields.get('sphericalInvalidState');
  const rs = fields.get('colorRed'), gs = fields.get('colorGreen'), bs = fields.get('colorBlue');
  const ints = fields.get('intensity');
  let count = 0;
  for (let i = 0; i < recordCount; i++) {
    let px: number, py: number, pz: number;
    if (cartesian && (!cartesianState || cartesianState[i] === 0)) {
      px = x[i]; py = y[i]; pz = z[i];
    } else if (spherical && (!sphericalState || sphericalState[i] === 0)) {
      const horizontal = range[i] * Math.cos(elevation[i]);
      px = horizontal * Math.cos(azimuth[i]);
      py = horizontal * Math.sin(azimuth[i]);
      pz = range[i] * Math.sin(elevation[i]);
    } else {
      continue;
    }
    if (!Number.isFinite(px) || !Number.isFinite(py) || !Number.isFinite(pz)) continue;
    xs[count] = px; ys[count] = py; zs[count] = pz;
    if (count !== i) {
      if (rs) rs[count] = rs[i];
      if (gs) gs[count] = gs[i];
      if (bs) bs[count] = bs[i];
      if (ints) ints[count] = ints[i];
    }
    count++;
  }
  return { xs, ys, zs, rs, gs, bs, ints, count };
}
