//! Streaming PCD reader, including disk-backed LZF binary-compressed records.

use std::fs::File;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;

use memmap2::MmapOptions;

use super::{quaternion_axes, LoadError, Point, ScanPose};

struct Field {
    name: String,
    size: usize,
    kind: char,
    offset: usize,
    column: usize,
    span: usize,
}

#[derive(Clone, Copy)]
struct Viewpoint {
    translation: [f64; 3],
    rotation: [f64; 4], // w, x, y, z
    orientation_known: bool,
}

impl Default for Viewpoint {
    fn default() -> Self {
        Self {
            translation: [0.0; 3],
            rotation: [1.0, 0.0, 0.0, 0.0],
            orientation_known: false,
        }
    }
}

impl Viewpoint {
    fn parse<'a>(words: impl Iterator<Item = &'a str>) -> Result<Self, LoadError> {
        let values = words
            .take(7)
            .map(|word| {
                word.parse::<f64>()
                    .map_err(|_| invalid("invalid PCD VIEWPOINT"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        if values.len() != 7 || !values.iter().all(|value| value.is_finite()) {
            return Err(invalid("invalid PCD VIEWPOINT"));
        }
        let norm = values[3..]
            .iter()
            .map(|value| value * value)
            .sum::<f64>()
            .sqrt();
        if !norm.is_finite() {
            return Err(invalid("invalid PCD VIEWPOINT quaternion"));
        }
        // Some PCL-produced clouds write a zero quaternion for an unknown
        // sensor orientation. Keep their points in place instead of rejecting
        // the entire scan, but do not invent oriented scanner axes.
        let orientation_known = norm > f64::EPSILON;
        Ok(Self {
            translation: [values[0], values[1], values[2]],
            rotation: if orientation_known {
                std::array::from_fn(|axis| values[axis + 3] / norm)
            } else {
                [1.0, 0.0, 0.0, 0.0]
            },
            orientation_known,
        })
    }

    fn apply(self, xyz: [f64; 3]) -> [f64; 3] {
        let [w, qx, qy, qz] = self.rotation;
        let [x, y, z] = xyz;
        let ix = w * x + qy * z - qz * y;
        let iy = w * y + qz * x - qx * z;
        let iz = w * z + qx * y - qy * x;
        let iw = -qx * x - qy * y - qz * z;
        [
            ix * w - iw * qx - iy * qz + iz * qy + self.translation[0],
            iy * w - iw * qy - iz * qx + ix * qz + self.translation[1],
            iz * w - iw * qz - ix * qy + iy * qx + self.translation[2],
        ]
    }

    /// The station this viewpoint stands for. Writers put the identity
    /// viewpoint at the origin in any file, also in a cloud merged from many
    /// scans, where nothing was measured from there. It is taken for the
    /// scanner only in an organised cloud, which is the grid of one sweep in
    /// the scanner's own frame.
    fn scan_pose(self, present: bool, organised: bool) -> Option<ScanPose> {
        let unset = self.translation == [0.0; 3] && self.rotation[1..] == [0.0; 3];
        (present && self.orientation_known && (organised || !unset)).then(|| ScanPose {
            label: "VIEWPOINT".into(),
            position: self.translation,
            axes: quaternion_axes(self.rotation),
        })
    }
}

fn point_count(width: Option<u64>, height: u64, points: Option<u64>) -> Result<u64, LoadError> {
    let count = if let Some(width) = width {
        let grid = width
            .checked_mul(height)
            .ok_or_else(|| invalid("PCD point count overflow"))?;
        if let Some(points) = points.filter(|points| *points != grid) {
            return Err(LoadError::InvalidData(format!(
                "inconsistent PCD point count: WIDTH {width} x HEIGHT {height} gives {grid}, but POINTS declares {points}"
            )));
        }
        grid
    } else {
        points.unwrap_or(0)
    };
    if count == 0 {
        return Err(invalid("PCD file has no points"));
    }
    Ok(count)
}

pub(crate) struct CachedHeader {
    pub(crate) points: u64,
    pub(crate) poses: Vec<ScanPose>,
    pub(crate) ascii: bool,
}

pub(crate) fn scan_poses(path: &Path) -> Result<Vec<ScanPose>, LoadError> {
    Ok(cached_header(path)?.poses)
}

/// Read the point count, storage mode and scanner pose without decoding any point records.
pub(crate) fn cached_header(path: &Path) -> Result<CachedHeader, LoadError> {
    let mut reader = BufReader::new(File::open(path)?);
    let mut viewpoint = Viewpoint::default();
    let mut has_viewpoint = false;
    let (mut width, mut height, mut points) = (None, 1u64, None);
    let mut header_bytes = 0usize;
    loop {
        let mut line = String::new();
        let bytes = reader.read_line(&mut line)?;
        header_bytes = header_bytes.saturating_add(bytes);
        if bytes == 0 || header_bytes > 1_048_576 {
            return Err(invalid("PCD header has no DATA line within 1 MiB"));
        }
        let mut words = line.split_whitespace();
        match words.next().map(str::to_ascii_uppercase).as_deref() {
            Some("WIDTH") => width = Some(parse_u64(words.next())?),
            Some("POINTS") => points = Some(parse_u64(words.next())?),
            Some("HEIGHT") => height = parse_u64(words.next())?,
            Some("VIEWPOINT") => {
                viewpoint = Viewpoint::parse(words)?;
                has_viewpoint = true;
            }
            Some("DATA") => {
                return Ok(CachedHeader {
                    points: point_count(width, height, points)?,
                    poses: viewpoint
                        .scan_pose(has_viewpoint, height > 1)
                        .into_iter()
                        .collect(),
                    ascii: words
                        .next()
                        .is_some_and(|mode| mode.eq_ignore_ascii_case("ascii")),
                });
            }
            _ => {}
        }
    }
}

pub fn read(
    path: &Path,
    push: &mut impl FnMut(Point) -> Result<(), LoadError>,
    scan_begin: &mut impl FnMut(Option<ScanPose>),
) -> Result<(), LoadError> {
    let mut reader = BufReader::new(File::open(path)?);
    let (mut names, mut sizes, mut kinds, mut counts) = (vec![], vec![], vec![], vec![]);
    let (mut width, mut height, mut points) = (None, 1u64, None);
    let mut viewpoint = Viewpoint::default();
    let mut has_viewpoint = false;
    let mode = loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 {
            return Err(invalid("PCD header has no DATA line"));
        }
        let mut words = line.split_whitespace();
        let Some(key) = words.next() else { continue };
        match key.to_ascii_uppercase().as_str() {
            "FIELDS" => names = words.map(str::to_ascii_lowercase).collect(),
            "SIZE" => sizes = words.map(parse_usize).collect::<Result<_, _>>()?,
            "TYPE" => {
                kinds = words
                    .map(|word| word.chars().next().unwrap_or(' '))
                    .collect()
            }
            "COUNT" => counts = words.map(parse_usize).collect::<Result<_, _>>()?,
            "WIDTH" => width = Some(parse_u64(words.next())?),
            "HEIGHT" => height = parse_u64(words.next())?,
            "POINTS" => points = Some(parse_u64(words.next())?),
            "VIEWPOINT" => {
                viewpoint = Viewpoint::parse(words)?;
                has_viewpoint = true;
            }
            "DATA" => break words.next().unwrap_or("").to_ascii_lowercase(),
            _ => {}
        }
    };
    let points = point_count(width, height, points)?;
    if names.is_empty() {
        return Err(invalid("PCD file has no fields"));
    }
    // The file is one scan, with or without a station.
    scan_begin(viewpoint.scan_pose(has_viewpoint, height > 1));
    let (mut record_size, mut column) = (0usize, 0usize);
    let mut fields = Vec::with_capacity(names.len());
    for (index, name) in names.into_iter().enumerate() {
        let size = *sizes.get(index).unwrap_or(&4);
        let count = *counts.get(index).unwrap_or(&1);
        let kind = *kinds.get(index).unwrap_or(&'F');
        if count == 0 || !matches!((kind, size), ('F', 4 | 8) | ('U' | 'I', 1 | 2 | 4 | 8)) {
            return Err(invalid("unsupported PCD field type"));
        }
        let span = size
            .checked_mul(count)
            .ok_or_else(|| invalid("PCD record overflow"))?;
        fields.push(Field {
            name,
            size,
            kind,
            offset: record_size,
            column,
            span,
        });
        record_size = record_size
            .checked_add(span)
            .ok_or_else(|| invalid("PCD record overflow"))?;
        column += count;
    }
    if !["x", "y", "z"]
        .iter()
        .all(|name| fields.iter().any(|field| field.name == *name))
    {
        return Err(invalid("PCD file is missing x, y or z"));
    }
    if record_size > 1_048_576 {
        return Err(invalid("PCD record is too large"));
    }
    match mode.as_str() {
        "ascii" => {
            let mut line = String::new();
            for point_index in 0..points {
                loop {
                    line.clear();
                    if reader.read_line(&mut line)? == 0 {
                        return Err(invalid("truncated PCD ASCII data"));
                    }
                    if !line.trim().is_empty() {
                        break;
                    }
                }
                let values: Vec<&str> = line.split_whitespace().collect();
                if values.len() < column {
                    return Err(LoadError::InvalidData(format!(
                        "truncated ASCII PCD at point {}: expected {column} values, found {}",
                        point_index + 1,
                        values.len()
                    )));
                }
                let get = |name: &str| -> Result<Option<f64>, LoadError> {
                    let Some(field) = fields.iter().find(|field| field.name == name) else {
                        return Ok(None);
                    };
                    values
                        .get(field.column)
                        .ok_or_else(|| invalid("short PCD ASCII record"))?
                        .parse()
                        .map(Some)
                        .map_err(|_| invalid("invalid PCD number"))
                };
                let rgb = packed_field(&fields)
                    .map(|field| -> Result<[u8; 3], LoadError> {
                        let raw = *values
                            .get(field.column)
                            .ok_or_else(|| invalid("short PCD RGB record"))?;
                        let bits = if field.kind == 'F' {
                            raw.parse::<f32>()
                                .map_err(|_| invalid("invalid PCD RGB"))?
                                .to_bits()
                        } else {
                            raw.parse::<u32>().map_err(|_| invalid("invalid PCD RGB"))?
                        };
                        Ok(unpack_rgb(bits))
                    })
                    .transpose()?
                    .or(separate_rgb(&get)?);
                emit(&get, rgb, viewpoint, push)?;
            }
        }
        "binary" => {
            if let Some(bytes) = super::remaining_file_bytes(&mut reader)? {
                let complete = bytes / record_size as u64;
                if points > complete {
                    return Err(LoadError::InvalidData(format!(
                        "truncated binary PCD: header declares {points} points, but only {complete} complete {record_size}-byte records fit after the header"
                    )));
                }
            }
            let mut record = vec![0u8; record_size];
            for _ in 0..points {
                reader.read_exact(&mut record)?;
                let get = |name: &str| -> Result<Option<f64>, LoadError> {
                    fields
                        .iter()
                        .find(|field| field.name == name)
                        .map(|field| {
                            number(&record[field.offset..field.offset + field.size], field)
                        })
                        .transpose()
                };
                let rgb = packed_field(&fields)
                    .map(|field| -> Result<[u8; 3], LoadError> {
                        if field.size != 4 {
                            return Err(invalid("unsupported PCD RGB size"));
                        }
                        Ok(unpack_rgb(u32::from_le_bytes(
                            record[field.offset..field.offset + 4].try_into().unwrap(),
                        )))
                    })
                    .transpose()?
                    .or(separate_rgb(&get)?);
                emit(&get, rgb, viewpoint, push)?;
            }
        }
        "binary_compressed" => {
            read_compressed(&mut reader, &fields, points, viewpoint, push)?;
        }
        _ => return Err(invalid("unsupported PCD DATA mode")),
    }
    Ok(())
}

fn read_compressed(
    reader: &mut BufReader<File>,
    fields: &[Field],
    points: u64,
    viewpoint: Viewpoint,
    push: &mut impl FnMut(Point) -> Result<(), LoadError>,
) -> Result<(), LoadError> {
    let mut header = [0u8; 8];
    reader.read_exact(&mut header).map_err(|error| {
        if error.kind() == std::io::ErrorKind::UnexpectedEof {
            invalid("truncated binary_compressed PCD: expected an 8-byte size header")
        } else {
            error.into()
        }
    })?;
    let compressed_len = u32::from_le_bytes(header[..4].try_into().unwrap()) as usize;
    let uncompressed_len = u32::from_le_bytes(header[4..].try_into().unwrap()) as usize;
    let points = usize::try_from(points).map_err(|_| invalid("PCD point count overflow"))?;
    let mut planes = Vec::with_capacity(fields.len());
    let mut expected_len = 0usize;
    for field in fields {
        if field.name == "_" {
            planes.push(None);
            continue;
        }
        planes.push(Some(expected_len));
        expected_len = expected_len
            .checked_add(
                field
                    .span
                    .checked_mul(points)
                    .ok_or_else(|| invalid("PCD payload overflow"))?,
            )
            .ok_or_else(|| invalid("PCD payload overflow"))?;
    }
    if uncompressed_len != expected_len || compressed_len == 0 {
        return Err(invalid("PCD compressed payload has an invalid size"));
    }
    if let Some(available) = super::remaining_file_bytes(reader)? {
        if available < compressed_len as u64 {
            return Err(LoadError::InvalidData(format!(
                "truncated binary_compressed PCD: expected {compressed_len} compressed bytes, found {available}"
            )));
        }
    }
    let mut output = tempfile::tempfile()?;
    {
        let mut writer = std::io::BufWriter::new(&mut output);
        decompress_lzf(reader, compressed_len, uncompressed_len, &mut writer)?;
        writer.flush()?;
    }
    // The temporary file remains open and immutable for the lifetime of the mapping.
    let data = unsafe { MmapOptions::new().map(&output)? };
    let field_index = |name: &str| fields.iter().position(|field| field.name == name);
    let xyz = [field_index("x"), field_index("y"), field_index("z")];
    let intensity = field_index("intensity");
    let label = field_index("label");
    let classification = field_index("classification");
    let channels = [field_index("r"), field_index("g"), field_index("b")];
    let packed_color = fields
        .iter()
        .position(|field| field.name == "rgb" || field.name == "rgba");
    for point_index in 0..points {
        let bytes_for = |index: usize| -> Result<&[u8], LoadError> {
            let field = &fields[index];
            let plane = planes[index].ok_or_else(|| invalid("PCD padding field has no payload"))?;
            let start = plane + point_index * field.span;
            Ok(&data[start..start + field.size])
        };
        let get = |name: &str| -> Result<Option<f64>, LoadError> {
            let index = match name {
                "x" => xyz[0],
                "y" => xyz[1],
                "z" => xyz[2],
                "intensity" => intensity,
                "label" => label,
                "classification" => classification,
                "r" => channels[0],
                "g" => channels[1],
                "b" => channels[2],
                _ => field_index(name),
            };
            index
                .map(|index| number(bytes_for(index)?, &fields[index]))
                .transpose()
        };
        let rgb = packed_color
            .map(|index| -> Result<[u8; 3], LoadError> {
                let field = &fields[index];
                if field.size != 4 {
                    return Err(invalid("unsupported PCD RGB size"));
                }
                Ok(unpack_rgb(u32::from_le_bytes(
                    bytes_for(index)?.try_into().unwrap(),
                )))
            })
            .transpose()?
            .or(separate_rgb(&get)?);
        emit(&get, rgb, viewpoint, push)?;
    }
    Ok(())
}

fn read_lzf_byte(reader: &mut impl Read, remaining: &mut usize) -> Result<u8, LoadError> {
    if *remaining == 0 {
        return Err(invalid("truncated PCD LZF stream"));
    }
    let mut byte = [0u8];
    reader.read_exact(&mut byte)?;
    *remaining -= 1;
    Ok(byte[0])
}

fn decompress_lzf(
    reader: &mut impl Read,
    compressed_len: usize,
    uncompressed_len: usize,
    output: &mut impl Write,
) -> Result<(), LoadError> {
    let mut remaining = compressed_len;
    let mut written = 0usize;
    let mut history = [0u8; 8192];
    while remaining > 0 {
        let control = read_lzf_byte(reader, &mut remaining)?;
        if control < 32 {
            let length = control as usize + 1;
            if length > remaining || length > uncompressed_len.saturating_sub(written) {
                return Err(invalid("invalid PCD LZF literal length"));
            }
            let mut bytes = [0u8; 32];
            reader.read_exact(&mut bytes[..length])?;
            remaining -= length;
            output.write_all(&bytes[..length])?;
            for &byte in &bytes[..length] {
                history[written % history.len()] = byte;
                written += 1;
            }
        } else {
            let mut length = (control >> 5) as usize;
            if length == 7 {
                length += read_lzf_byte(reader, &mut remaining)? as usize;
            }
            let distance = (((control & 31) as usize) << 8)
                + read_lzf_byte(reader, &mut remaining)? as usize
                + 1;
            length += 2;
            if distance > written || length > uncompressed_len.saturating_sub(written) {
                return Err(invalid("invalid PCD LZF back-reference"));
            }
            let mut bytes = [0u8; 264];
            for byte in &mut bytes[..length] {
                *byte = history[(written - distance) % history.len()];
                history[written % history.len()] = *byte;
                written += 1;
            }
            output.write_all(&bytes[..length])?;
        }
    }
    if written != uncompressed_len {
        return Err(invalid("PCD LZF output size does not match header"));
    }
    Ok(())
}

fn emit(
    get: &impl Fn(&str) -> Result<Option<f64>, LoadError>,
    rgb: Option<[u8; 3]>,
    viewpoint: Viewpoint,
    push: &mut impl FnMut(Point) -> Result<(), LoadError>,
) -> Result<(), LoadError> {
    let xyz = viewpoint.apply([get("x")?.unwrap(), get("y")?.unwrap(), get("z")?.unwrap()]);
    if !xyz.iter().all(|value| value.is_finite()) {
        return Ok(());
    }
    push(Point {
        xyz,
        rgb,
        intensity: get("intensity")?.map(|value| {
            (if value <= 1.0 { value * 65535.0 } else { value }).clamp(0.0, 65535.0) as u16
        }),
        classification: get("label")?
            .or(get("classification")?)
            .map(|value| value.clamp(0.0, 255.0) as u8),
    })
}

fn packed_field(fields: &[Field]) -> Option<&Field> {
    fields
        .iter()
        .find(|field| field.name == "rgb" || field.name == "rgba")
}

fn separate_rgb(
    get: &impl Fn(&str) -> Result<Option<f64>, LoadError>,
) -> Result<Option<[u8; 3]>, LoadError> {
    let (Some(r), Some(g), Some(b)) = (get("r")?, get("g")?, get("b")?) else {
        return Ok(None);
    };
    Ok(Some([
        r.clamp(0.0, 255.0) as u8,
        g.clamp(0.0, 255.0) as u8,
        b.clamp(0.0, 255.0) as u8,
    ]))
}

fn number(bytes: &[u8], field: &Field) -> Result<f64, LoadError> {
    Ok(match (field.kind, field.size) {
        ('F', 4) => f32::from_le_bytes(bytes.try_into().unwrap()) as f64,
        ('F', 8) => f64::from_le_bytes(bytes.try_into().unwrap()),
        ('U', 1) => bytes[0] as f64,
        ('U', 2) => u16::from_le_bytes(bytes.try_into().unwrap()) as f64,
        ('U', 4) => u32::from_le_bytes(bytes.try_into().unwrap()) as f64,
        ('U', 8) => u64::from_le_bytes(bytes.try_into().unwrap()) as f64,
        ('I', 1) => (bytes[0] as i8) as f64,
        ('I', 2) => i16::from_le_bytes(bytes.try_into().unwrap()) as f64,
        ('I', 4) => i32::from_le_bytes(bytes.try_into().unwrap()) as f64,
        ('I', 8) => i64::from_le_bytes(bytes.try_into().unwrap()) as f64,
        _ => return Err(invalid("unsupported PCD number")),
    })
}

fn unpack_rgb(bits: u32) -> [u8; 3] {
    [(bits >> 16) as u8, (bits >> 8) as u8, bits as u8]
}
fn parse_usize(value: &str) -> Result<usize, LoadError> {
    value.parse().map_err(|_| invalid("invalid PCD header"))
}
fn parse_u64(value: Option<&str>) -> Result<u64, LoadError> {
    value
        .and_then(|value| value.parse().ok())
        .ok_or_else(|| invalid("invalid PCD count"))
}
fn invalid(reason: &str) -> LoadError {
    LoadError::InvalidData(reason.into())
}

#[cfg(test)]
mod tests {
    use crate::ScanRange;

    #[test]
    fn conflicting_dimensions_are_rejected_before_records_or_stations_are_read() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("organised.pcd");
        for mode in ["ascii", "binary", "binary_compressed"] {
            for declared in [0, 3, 5] {
                std::fs::write(&path, format!(
                    "FIELDS x y z\nWIDTH 2\nHEIGHT 2\nVIEWPOINT 0 0 0 1 0 0 0\nPOINTS {declared}\nDATA {mode}\n"
                )).unwrap();
                let error = super::read(&path, &mut |_| panic!("unexpected point"), &mut |_| {
                    panic!("unexpected station")
                })
                .unwrap_err();
                let expected =
                    format!("WIDTH 2 x HEIGHT 2 gives 4, but POINTS declares {declared}");
                assert!(error.to_string().contains(&expected), "{error}");
                assert!(super::scan_poses(&path)
                    .unwrap_err()
                    .to_string()
                    .contains(&expected));
            }
        }
        assert!(super::point_count(Some(u64::MAX), 2, Some(1)).is_err());
    }

    #[test]
    fn ascii_records_require_all_components_of_trailing_fields() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("descriptors.pcd");
        let prefix =
            "FIELDS x y z descriptor\nCOUNT 1 1 1 3\nPOINTS 2\nDATA ascii\n1 2 3 10 11 12\n";

        std::fs::write(&path, format!("{prefix}4 5 6 13 14")).unwrap();
        let err = crate::open(&path, 1).unwrap_err().to_string();
        assert!(
            err.contains("truncated ASCII PCD at point 2: expected 6 values, found 5"),
            "{err}"
        );

        std::fs::write(&path, format!("{prefix}4 5 6 13 14 15")).unwrap();
        let cloud = crate::open(&path, 2).unwrap();
        assert_eq!(
            cloud.points.iter().map(|p| p.xyz).collect::<Vec<_>>(),
            [[1., 2., 3.], [4., 5., 6.]]
        );
    }

    #[test]
    fn the_file_is_one_scan_range_with_its_viewpoint() {
        let dir = tempfile::tempdir().unwrap();
        let fields = "FIELDS x y z\nSIZE 4 4 4\nTYPE F F F\nPOINTS 3\n";
        let data = "DATA ascii\n1 0 0\n2 0 0\n3 0 0\n";

        let posed = dir.path().join("posed.pcd");
        std::fs::write(
            &posed,
            format!("{fields}VIEWPOINT 10 20 30 1 0 0 0\n{data}"),
        )
        .unwrap();
        let cloud = super::super::open(&posed, 3).unwrap();
        assert_eq!(
            cloud.scan_ranges,
            [ScanRange {
                first_ordinal: 0,
                station: Some(0)
            }]
        );
        for ordinal in 0..3 {
            assert_eq!(
                cloud.station_pose(ordinal).unwrap().position,
                [10.0, 20.0, 30.0]
            );
        }
        assert!(cloud.station_pose(3).is_none());

        // Without a viewpoint the file is still one scan, with no station.
        let bare = dir.path().join("bare.pcd");
        std::fs::write(&bare, format!("{fields}{data}")).unwrap();
        let cloud = super::super::open(&bare, 3).unwrap();
        assert!(cloud.scan_poses.is_empty());
        assert_eq!(
            cloud.scan_ranges,
            [ScanRange {
                first_ordinal: 0,
                station: None
            }]
        );
        assert!((0..3).all(|ordinal| cloud.station_of(ordinal).is_none()));
    }

    #[test]
    fn the_default_viewpoint_is_a_station_only_for_an_organised_cloud() {
        let dir = tempfile::tempdir().unwrap();
        let fields = "FIELDS x y z\nSIZE 4 4 4\nTYPE F F F\n";
        let data = "VIEWPOINT 0 0 0 1 0 0 0\nDATA ascii\n1 0 0\n2 0 0\n3 0 0\n4 0 0\n";

        // Writers put this viewpoint in any file, also in a merged cloud.
        let merged = dir.path().join("merged.pcd");
        std::fs::write(
            &merged,
            format!("{fields}WIDTH 4\nHEIGHT 1\nPOINTS 4\n{data}"),
        )
        .unwrap();
        let cloud = super::super::open(&merged, 4).unwrap();
        assert!(cloud.scan_poses.is_empty());
        assert!(super::scan_poses(&merged).unwrap().is_empty());
        assert_eq!(
            cloud.scan_ranges,
            [ScanRange {
                first_ordinal: 0,
                station: None
            }]
        );
        assert!((0..4).all(|ordinal| cloud.station_of(ordinal).is_none()));

        // The grid of one sweep is seen from the origin of its own frame.
        let sweep = dir.path().join("sweep.pcd");
        std::fs::write(
            &sweep,
            format!("{fields}WIDTH 2\nHEIGHT 2\nPOINTS 4\n{data}"),
        )
        .unwrap();
        let cloud = super::super::open(&sweep, 4).unwrap();
        assert_eq!(cloud.scan_poses, super::scan_poses(&sweep).unwrap());
        assert_eq!(cloud.station_pose(3).unwrap().position, [0.0, 0.0, 0.0]);

        // A viewpoint that was set is a station in any cloud.
        for viewpoint in ["0 0 1.5 1 0 0 0", "0 0 0 0 0 0 1"] {
            let placed = dir.path().join("placed.pcd");
            std::fs::write(
                &placed,
                format!("{fields}POINTS 1\nVIEWPOINT {viewpoint}\nDATA ascii\n1 0 0\n"),
            )
            .unwrap();
            let cloud = super::super::open(&placed, 1).unwrap();
            assert_eq!(cloud.scan_poses.len(), 1, "{viewpoint}");
            assert_eq!(cloud.station_of(0), Some(0), "{viewpoint}");
        }
    }

    #[test]
    fn viewpoint_rotates_and_translates_all_storage_modes() {
        let dir = tempfile::tempdir().unwrap();
        let header = "FIELDS x y z\nSIZE 4 4 4\nTYPE F F F\nWIDTH 1\nHEIGHT 1\nPOINTS 1\nVIEWPOINT 10 20 30 0.7071067811865476 0 0 0.7071067811865476\n";
        for mode in ["ascii", "binary", "binary_compressed"] {
            let path = dir.path().join(format!("viewpoint-{mode}.pcd"));
            let mut bytes = format!("{header}DATA {mode}\n").into_bytes();
            let mut record = Vec::new();
            for coordinate in [1.0f32, 0.0, 0.0] {
                record.extend(coordinate.to_le_bytes());
            }
            match mode {
                "ascii" => bytes.extend(b"1 0 0\n"),
                "binary" => bytes.extend(record),
                "binary_compressed" => {
                    bytes.extend(13u32.to_le_bytes());
                    bytes.extend(12u32.to_le_bytes());
                    bytes.push(11); // One LZF literal run of 12 bytes.
                    bytes.extend(record);
                }
                _ => unreachable!(),
            }
            std::fs::write(&path, bytes).unwrap();
            let cloud = super::super::open(&path, 1).unwrap();
            assert_eq!(cloud.scan_poses.len(), 1);
            assert_eq!(cloud.scan_poses[0].position, [10.0, 20.0, 30.0]);
            let axes = cloud.scan_poses[0].axes.unwrap();
            for (actual, expected) in axes[0].into_iter().zip([0.0, 1.0, 0.0]) {
                assert!((actual - expected).abs() < 1e-8, "{mode}: {axes:?}");
            }
            let xyz = cloud.points[0].xyz;
            for (actual, expected) in xyz.into_iter().zip([10.0, 21.0, 30.0]) {
                assert!((actual - expected).abs() < 1e-8, "{mode}: {xyz:?}");
            }
        }

        let unknown = dir.path().join("unknown-viewpoint.pcd");
        std::fs::write(
            &unknown,
            "FIELDS x y z\nSIZE 4 4 4\nTYPE F F F\nPOINTS 1\nVIEWPOINT 10 20 30 0 0 0 0\nDATA ascii\n1 0 0\n",
        )
        .unwrap();
        let cloud = super::super::open(&unknown, 1).unwrap();
        assert_eq!(cloud.points[0].xyz, [11.0, 20.0, 30.0]);
        assert!(cloud.scan_poses.is_empty());

        let invalid = dir.path().join("invalid-viewpoint.pcd");
        std::fs::write(
            &invalid,
            "FIELDS x y z\nSIZE 4 4 4\nTYPE F F F\nPOINTS 1\nVIEWPOINT 0 0 0 NaN 0 0 0\nDATA ascii\n1 0 0\n",
        )
        .unwrap();
        assert!(super::super::open(&invalid, 1).is_err());
    }

    #[test]
    fn reads_ascii_and_binary() {
        let dir = tempfile::tempdir().unwrap();
        let ascii = dir.path().join("ascii.pcd");
        std::fs::write(&ascii, "FIELDS x y z r g b\nSIZE 4 4 4 1 1 1\nTYPE F F F U U U\nWIDTH 1\nHEIGHT 1\nPOINTS 1\nDATA ascii\n1 2 3 10 20 30\n").unwrap();
        let cloud = super::super::open(&ascii, 10).unwrap();
        assert_eq!(cloud.points[0].rgb, Some([10, 20, 30]));
        assert!(cloud.scan_poses.is_empty());
        let binary = dir.path().join("binary.pcd");
        let mut bytes = b"FIELDS x y z rgb\nSIZE 4 4 4 4\nTYPE F F F F\nWIDTH 1\nHEIGHT 1\nPOINTS 1\nDATA binary\n".to_vec();
        for value in [1.0f32, 2.0, 3.0] {
            bytes.extend(value.to_le_bytes());
        }
        bytes.extend(0x00112233u32.to_le_bytes());
        std::fs::write(&binary, bytes).unwrap();
        let cloud = super::super::open(&binary, 10).unwrap();
        assert_eq!(cloud.points[0].rgb, Some([0x11, 0x22, 0x33]));
    }

    #[test]
    fn incomplete_binary_files_report_what_is_missing_before_decoding() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("incomplete.pcd");
        let check = |mode: &str, records: u64, payload: &[u8], expected: &str| {
            let mut bytes =
                format!("FIELDS x y z\nSIZE 4 4 4\nTYPE F F F\nPOINTS {records}\nDATA {mode}\n")
                    .into_bytes();
            bytes.extend_from_slice(payload);
            std::fs::write(&path, bytes).unwrap();
            let error = super::read(
                &path,
                &mut |_| panic!("visited a partial scan"),
                &mut |_| {},
            )
            .unwrap_err();
            assert!(error.to_string().contains(expected), "{error}");
        };
        check(
            "binary",
            500_000_000,
            &[0; 29],
            "500000000 points, but only 2 complete 12-byte records",
        );
        check(
            "binary_compressed",
            1,
            &[0; 5],
            "expected an 8-byte size header",
        );
        // The length check must run before the decoder sees this partial literal run.
        check(
            "binary_compressed",
            1,
            &[13, 0, 0, 0, 12, 0, 0, 0, 11, 0, 0],
            "expected 13 compressed bytes, found 3",
        );
    }

    #[test]
    fn reads_field_major_lzf_and_rejects_bad_reference() {
        let dir = tempfile::tempdir().unwrap();
        let compressed = dir.path().join("compressed.pcd");
        let mut payload = Vec::new();
        for values in [[1.0f32, 4.0], [2.0, 5.0], [3.0, 6.0]] {
            for value in values {
                payload.extend(value.to_le_bytes());
            }
        }
        for rgb in [0x00112233u32, 0x00445566] {
            payload.extend(rgb.to_le_bytes());
        }
        assert_eq!(payload.len(), 32);
        let mut bytes = b"FIELDS x y z rgb\nSIZE 4 4 4 4\nTYPE F F F F\nWIDTH 2\nHEIGHT 1\nPOINTS 2\nVIEWPOINT 0 0 0 0 0 0 0\nDATA binary_compressed\n".to_vec();
        bytes.extend(33u32.to_le_bytes());
        bytes.extend(32u32.to_le_bytes());
        bytes.push(31); // One LZF literal run of 32 bytes.
        bytes.extend(payload);
        std::fs::write(&compressed, bytes).unwrap();
        let cloud = super::super::open(&compressed, 10).unwrap();
        assert_eq!(cloud.total_points, 2);
        assert!(cloud.scan_poses.is_empty());
        assert_eq!(cloud.points[0].xyz, [1.0, 2.0, 3.0]);
        assert_eq!(cloud.points[1].xyz, [4.0, 5.0, 6.0]);
        assert_eq!(cloud.points[1].rgb, Some([0x44, 0x55, 0x66]));

        let mut expanded = Vec::new();
        super::decompress_lzf(&mut &[2, b'A', b'B', b'C', 128, 2][..], 6, 9, &mut expanded)
            .unwrap();
        assert_eq!(expanded, b"ABCABCABC");
        assert!(super::decompress_lzf(&mut &[128, 2][..], 2, 4, &mut Vec::new()).is_err());
    }

    #[test]
    fn compressed_fields_keep_separate_color_intensity_and_classification() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("producer-fields.pcd");
        let mut payload = Vec::new();
        for values in [[1.0f32, 4.0], [2.0, 5.0], [3.0, 6.0]] {
            for value in values {
                payload.extend(value.to_le_bytes());
            }
        }
        for value in [1200u16, 3200] {
            payload.extend(value.to_le_bytes());
        }
        payload.extend([2, 6]); // classification
        payload.extend([10, 40]); // r
        payload.extend([20, 50]); // g
        payload.extend([30, 60]); // b
        for value in [0.5f32, 0.75] {
            payload.extend(value.to_le_bytes()); // producer-specific field
        }
        let mut compressed = Vec::new();
        for chunk in payload.chunks(32) {
            compressed.push((chunk.len() - 1) as u8);
            compressed.extend(chunk);
        }
        let mut bytes = b"FIELDS x y z intensity classification r g b normal_x\nSIZE 4 4 4 2 1 1 1 1 4\nTYPE F F F U U U U U F\nWIDTH 2\nHEIGHT 1\nPOINTS 2\nDATA binary_compressed\n".to_vec();
        bytes.extend((compressed.len() as u32).to_le_bytes());
        bytes.extend((payload.len() as u32).to_le_bytes());
        bytes.extend(compressed);
        std::fs::write(&path, bytes).unwrap();
        let cloud = super::super::open(&path, 2).unwrap();
        assert_eq!(cloud.total_points, 2);
        assert_eq!(cloud.points[0].rgb, Some([10, 20, 30]));
        assert_eq!(cloud.points[1].rgb, Some([40, 50, 60]));
        assert_eq!(cloud.points[0].intensity, Some(1200));
        assert_eq!(cloud.points[1].intensity, Some(3200));
        assert_eq!(cloud.points[0].classification, Some(2));
        assert_eq!(cloud.points[1].classification, Some(6));
    }
}
