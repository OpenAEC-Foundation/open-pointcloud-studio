/** Read the optional leading comments and column names before the XYZ point records. */
export function xyzLayout(text: string) {
  const lines = text.split(/\r?\n/);
  const first = lines.findIndex(line => {
    const value = line.trim();
    return value !== '' && !value.startsWith('#') && !value.startsWith('//');
  });
  if (first < 0) throw new Error('XYZ file has no point records');
  const sample = lines[first].trim();
  const separator = sample.includes(',') ? ',' : sample.includes(';') ? ';' : sample.includes('\t') ? '\t' : ' ';
  const delimiter = separator === ',' ? /[,\s]+/ : separator === ';' ? /[;\s]+/ : /\s+/;
  const fields = sample.split(delimiter);
  const start = Number.isNaN(parseFloat(fields[0])) ? first + 1 : first;
  const rows = lines.slice(start).filter(line => line.trim() !== '');
  if (rows.length === 0) throw new Error('XYZ file has no point records');
  return { rows, preamble: lines.slice(0, start), width: fields.length, separator, delimiter };
}
