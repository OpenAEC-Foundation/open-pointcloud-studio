//! Bounded native OBJ face loader for showing reconstructed meshes.

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};

use super::{LoadError, SourceStamp};
use crate::local_fit::{cross, difference};

/// The most vertices and triangles a mesh may hold: what the mesh readers
/// accept, what the mesh writers write and what a mesh job may make.
///
/// The viewer draws every mesh from one vertex buffer and one index buffer
/// with 32-bit indices, and the graphics device takes no buffer above
/// 256 MiB. A vertex is 48 bytes there, so a mesh at this limit takes 192 MB
/// of that buffer and 96 MB of indices: one such mesh always fits. In memory
/// it takes about 250 MB as it is held here (39 bytes per vertex with its
/// colour and normal, 12 per triangle) and about 290 MB more as the copy the
/// viewer keeps for the device. Measured on a grid of 4,000,000 vertices
/// and 7,992,002 triangles: reading it takes at most 0.3 GB from OBJ or PLY
/// and 0.6 GB from STL, and counting its open edges by position 0.9 GB with
/// the mesh.
pub const MAX_VERTICES: usize = 4_000_000;
pub const MAX_TRIANGLES: usize = 8_000_000;
const MAX_MTL_BYTES: u64 = 16 * 1024 * 1024;

#[derive(Debug, Default)]
pub struct MeshGeometry {
    pub vertices: Vec<[f64; 3]>,
    pub triangles: Vec<[u32; 3]>,
    pub colors: Option<Vec<[u8; 3]>>,
    pub normals: Option<Vec<[f32; 3]>>,
}

impl MeshGeometry {
    /// Append a polygon whose vertex indices and triangle budget the reader has checked.
    pub(crate) fn push_polygon(&mut self, indices: &[u32]) -> Result<(), LoadError> {
        triangulate_face(
            indices.len(),
            |corner| self.vertices[indices[corner] as usize],
            |triangle| self.triangles.push(triangle.map(|corner| indices[corner])),
        )
    }
}

/// Atomically write the triangles currently held by the native viewer.
pub fn write_obj_mesh(
    mesh: &MeshGeometry,
    destination: impl AsRef<Path>,
    comments: &[&str],
) -> Result<(), LoadError> {
    if mesh.vertices.is_empty()
        || mesh.triangles.is_empty()
        || mesh.vertices.len() > MAX_VERTICES
        || mesh.triangles.len() > MAX_TRIANGLES
        || mesh
            .vertices
            .iter()
            .any(|vertex| !vertex.iter().all(|value| value.is_finite()))
        || mesh.triangles.iter().any(|face| {
            face.iter()
                .any(|index| *index as usize >= mesh.vertices.len())
        })
        || mesh
            .colors
            .as_ref()
            .is_some_and(|colors| colors.len() != mesh.vertices.len())
        || mesh.normals.as_ref().is_some_and(|normals| {
            normals.len() != mesh.vertices.len()
                || normals
                    .iter()
                    .any(|normal| !normal.iter().all(|value| value.is_finite()))
        })
        || comments
            .iter()
            .any(|comment| comment.contains(['\n', '\r']))
    {
        return Err(LoadError::InvalidData("invalid OBJ mesh export".into()));
    }
    let destination = destination.as_ref();
    let parent = destination
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut temporary = tempfile::NamedTempFile::new_in(parent)?;
    {
        let mut writer = BufWriter::new(temporary.as_file_mut());
        writeln!(writer, "# Mesh exported by Open Pointcloud Studio")?;
        for comment in comments {
            writeln!(writer, "# {comment}")?;
        }
        for (index, [x, y, z]) in mesh.vertices.iter().enumerate() {
            if let Some(rgb) = mesh.colors.as_ref().map(|colors| colors[index]) {
                writeln!(
                    writer,
                    "v {x} {y} {z} {:.6} {:.6} {:.6}",
                    f64::from(rgb[0]) / 255.0,
                    f64::from(rgb[1]) / 255.0,
                    f64::from(rgb[2]) / 255.0,
                )?;
            } else {
                writeln!(writer, "v {x} {y} {z}")?;
            }
        }
        if let Some(normals) = &mesh.normals {
            for [x, y, z] in normals {
                writeln!(writer, "vn {x} {y} {z}")?;
            }
        }
        for [a, b, c] in &mesh.triangles {
            if mesh.normals.is_some() {
                writeln!(
                    writer,
                    "f {}//{} {}//{} {}//{}",
                    a + 1,
                    a + 1,
                    b + 1,
                    b + 1,
                    c + 1,
                    c + 1
                )?;
            } else {
                writeln!(writer, "f {} {} {}", a + 1, b + 1, c + 1)?;
            }
        }
        writer.flush()?;
    }
    temporary.as_file_mut().sync_all()?;
    temporary
        .persist(destination)
        .map_err(|error| LoadError::Io(error.error))?;
    Ok(())
}

fn read_material_library(
    path: &Path,
    materials: &mut HashMap<String, [u8; 3]>,
) -> Result<(), LoadError> {
    if std::fs::metadata(path)?.len() > MAX_MTL_BYTES {
        return Err(LoadError::InvalidData(
            "OBJ material library is too large".into(),
        ));
    }
    let before = SourceStamp::read(path)?;
    let source = BufReader::new(File::open(path)?);
    let mut name = None;
    let mut loaded = HashMap::new();
    for line in source.lines() {
        let line = line?;
        let mut fields = line.split_whitespace();
        match fields.next() {
            Some("newmtl") => {
                let value = fields.collect::<Vec<_>>().join(" ");
                name = (!value.is_empty()).then_some(value);
            }
            Some("Kd") => {
                let Some(name) = &name else { continue };
                let values = fields
                    .take(3)
                    .map(str::parse::<f64>)
                    .collect::<Result<Vec<_>, _>>();
                let Ok(values) = values else { continue };
                if values.len() != 3
                    || values
                        .iter()
                        .any(|value| !value.is_finite() || !(0.0..=255.0).contains(value))
                {
                    continue;
                }
                let scale = if values.iter().all(|value| *value <= 1.0) {
                    255.0
                } else {
                    1.0
                };
                loaded.insert(
                    name.clone(),
                    std::array::from_fn(|axis| (values[axis] * scale).round() as u8),
                );
            }
            _ => {}
        }
    }
    if SourceStamp::read(path)? != before {
        return Err(LoadError::InvalidData(
            "OBJ material library changed while loading".into(),
        ));
    }
    materials.extend(loaded);
    Ok(())
}

fn material_library_paths(parent: &Path, names: Vec<&str>) -> Vec<PathBuf> {
    if names.is_empty() {
        return Vec::new();
    }
    let joined_name = names.join(" ");
    let joined = parent.join(&joined_name);
    if !Path::new(&joined_name).is_absolute() && joined.is_file() {
        return vec![joined];
    }
    names
        .into_iter()
        .map(Path::new)
        .filter(|path| !path.is_absolute())
        .map(|path| parent.join(path))
        .collect()
}

fn obj_index(raw: i64, defined: usize) -> Option<u32> {
    let index = match raw {
        1.. => raw - 1,
        ..0 => defined as i64 + raw,
        0 => return None,
    };
    u32::try_from(index).ok()
}

/// Emit indices into the face so callers can retain per-corner attributes.
fn triangulate_face(
    corner_count: usize,
    position: impl Fn(usize) -> [f64; 3],
    mut emit: impl FnMut([usize; 3]),
) -> Result<(), LoadError> {
    if corner_count == 3 {
        emit([0, 1, 2]);
        return Ok(());
    }

    // Sum the fan's signed areas on all three coordinate planes. Dropping
    // the dominant normal axis works for horizontal, vertical and tilted faces.
    let origin = position(0);
    let relative = |i: usize| difference(position(i), origin);
    let fan_normal = |i| cross(relative(i), relative(i + 1));
    let mut normal = [0.0_f64; 3];
    for i in 1..corner_count - 1 {
        for (sum, value) in normal.iter_mut().zip(fan_normal(i)) {
            *sum += value;
        }
    }
    let axis = (0..3)
        .max_by(|&a, &b| normal[a].abs().total_cmp(&normal[b].abs()))
        .unwrap();
    let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
    let winding = normal[axis].signum();
    if (1..corner_count - 1).all(|i| winding * fan_normal(i)[axis] >= 0.0) {
        for i in 1..corner_count - 1 {
            emit([0, i, i + 1]);
        }
        return Ok(());
    }

    let projected: Vec<_> = (0..corner_count)
        .flat_map(|i| {
            let p = relative(i);
            [p[u], p[v]]
        })
        .collect();
    let indices = earcutr::earcut(&projected, &[], 2)
        .map_err(|e| LoadError::InvalidData(format!("Mesh face triangulation failed: {e}")))?;
    if indices.is_empty() {
        return Err(LoadError::InvalidData(
            "Cannot triangulate mesh face".into(),
        ));
    }
    for &[a, b, c] in indices.as_chunks::<3>().0 {
        // Earcut emits counterclockwise triangles in the projected plane.
        emit(if winding < 0.0 { [a, c, b] } else { [a, b, c] });
    }
    Ok(())
}

struct IndexedNormals<'a> {
    faces: &'a [[u32; 3]],
    values: &'a [[f32; 3]],
}

// The common OBJ written by Studio uses the position index for its normal.
// Only allocate a second triangle table when a face actually uses separate indices.
enum NormalFaces {
    Aligned,
    Indexed(Vec<[u32; 3]>),
    Incomplete,
}

impl NormalFaces {
    fn record(&mut self, previous: &[[u32; 3]], positions: [u32; 3], normals: [Option<u32>; 3]) {
        if matches!(self, Self::Incomplete) {
            return;
        }
        let [Some(a), Some(b), Some(c)] = normals else {
            *self = Self::Incomplete;
            return;
        };
        let indices = [a, b, c];
        if matches!(self, Self::Aligned) && indices != positions {
            *self = Self::Indexed(previous.to_vec());
        }
        if let Self::Indexed(faces) = self {
            faces.push(indices);
        }
    }
}

fn apply_face_attributes(
    mesh: &mut MeshGeometry,
    explicit_colors: &[bool],
    face_colors: &[Option<[u8; 3]>],
    indexed_normals: Option<IndexedNormals<'_>>,
) -> Result<(), LoadError> {
    let mut assigned = vec![None; mesh.vertices.len()];
    let mut duplicates = HashMap::new();
    for (face_number, (face, material)) in mesh.triangles.iter_mut().zip(face_colors).enumerate() {
        for (corner, index) in face.iter_mut().enumerate() {
            let original = *index as usize;
            let color = match &mesh.colors {
                Some(colors) if explicit_colors[original] => colors[original],
                _ => material.unwrap_or([255; 3]),
            };
            let normal = indexed_normals.as_ref().map(|source| {
                let i = source.faces[face_number][corner];
                (i, source.values[i as usize])
            });
            let desired = (color, normal.map_or(*index, |(i, _)| i));
            if assigned[original].is_none() {
                assigned[original] = Some(desired);
                if let Some(colors) = &mut mesh.colors {
                    colors[original] = color;
                }
                if let (Some(rows), Some((_, value))) = (&mut mesh.normals, normal) {
                    rows[original] = value;
                }
                continue;
            }
            if assigned[original] == Some(desired) {
                continue;
            }
            let key = (*index, desired);
            if let Some(&duplicate) = duplicates.get(&key) {
                *index = duplicate;
                continue;
            }
            if mesh.vertices.len() >= MAX_VERTICES {
                return Err(LoadError::InvalidData(
                    "OBJ vertex limit exceeded while splitting face attributes".into(),
                ));
            }
            let duplicate = mesh.vertices.len() as u32;
            mesh.vertices.push(mesh.vertices[original]);
            if let Some(colors) = &mut mesh.colors {
                colors.push(color);
            }
            if let Some(normals) = &mut mesh.normals {
                normals.push(normal.map_or(normals[original], |(_, value)| value));
            }
            duplicates.insert(key, duplicate);
            *index = duplicate;
        }
    }
    Ok(())
}

/// Read one OBJ statement and return its number of physical lines, or zero at EOF.
pub(super) fn read_obj_statement(
    reader: &mut impl BufRead,
    line: &mut String,
) -> std::io::Result<usize> {
    line.clear();
    let mut count = 0;
    loop {
        let start = line.len();
        if reader.read_line(line)? == 0 {
            if start == 0 {
                return Ok(0);
            }
            return Err(std::io::Error::new(
                std::io::ErrorKind::UnexpectedEof,
                "incomplete OBJ line continuation",
            ));
        }
        count += 1;
        if start == 0 && line.trim_start().starts_with('#') {
            return Ok(count);
        }
        let Some(prefix) = line[start..].trim_end().strip_suffix('\\') else {
            return Ok(count);
        };
        line.truncate(start + prefix.len());
        line.push(' ');
    }
}

/// Read OBJ vertex positions and triangulate polygon faces for GPU display.
pub fn read_obj_mesh(path: impl AsRef<Path>) -> Result<MeshGeometry, LoadError> {
    let path = path.as_ref();
    let before = SourceStamp::read(path)?;
    let mut source = BufReader::new(File::open(path)?);
    let parent = path.parent().unwrap_or(Path::new("."));
    let mut mesh = MeshGeometry::default();
    let mut colors = Vec::<[u8; 3]>::new();
    let mut explicit_colors = Vec::<bool>::new();
    let mut has_color = false;
    let mut normals = Vec::<[f32; 3]>::new();
    let mut normal_faces = NormalFaces::Aligned;
    let mut materials = HashMap::<String, [u8; 3]>::new();
    let mut active_material = None;
    let mut face_colors = Vec::<Option<[u8; 3]>>::new();
    let mut line = String::new();
    while read_obj_statement(&mut source, &mut line)? != 0 {
        let mut fields = line.split_whitespace();
        match fields.next() {
            Some("mtllib") => {
                for library in material_library_paths(parent, fields.collect()) {
                    let _ = read_material_library(&library, &mut materials);
                }
            }
            Some("usemtl") => {
                active_material = materials
                    .get(&fields.collect::<Vec<_>>().join(" "))
                    .copied();
            }
            Some("v") => {
                let mut xyz = [0.0_f64; 3];
                for value in &mut xyz {
                    *value = fields
                        .next()
                        .ok_or_else(|| LoadError::InvalidData("incomplete OBJ vertex".into()))?
                        .parse()
                        .map_err(|_| LoadError::InvalidData("invalid OBJ vertex".into()))?;
                }
                if !xyz.iter().all(|value| value.is_finite()) {
                    return Err(LoadError::InvalidData("non-finite OBJ vertex".into()));
                }
                if mesh.vertices.len() >= MAX_VERTICES {
                    return Err(LoadError::InvalidData("OBJ vertex limit exceeded".into()));
                }
                let extras: Vec<_> = fields.collect();
                let explicit_color = matches!(extras.len(), 3 | 4);
                let rgb = if explicit_color {
                    let values = extras[extras.len() - 3..]
                        .iter()
                        .map(|field| field.parse::<f64>())
                        .collect::<Result<Vec<_>, _>>()
                        .map_err(|_| LoadError::InvalidData("invalid OBJ vertex color".into()))?;
                    if values
                        .iter()
                        .any(|value| !value.is_finite() || !(0.0..=255.0).contains(value))
                    {
                        return Err(LoadError::InvalidData("invalid OBJ vertex color".into()));
                    }
                    has_color = true;
                    let unit_scale = values.iter().all(|value| *value <= 1.0);
                    values
                        .into_iter()
                        .map(|value| (if unit_scale { value * 255.0 } else { value }).round() as u8)
                        .collect::<Vec<_>>()
                        .try_into()
                        .unwrap()
                } else {
                    [255; 3]
                };
                colors.push(rgb);
                explicit_colors.push(explicit_color);
                mesh.vertices.push(xyz);
            }
            Some("vn") => {
                let values = fields
                    .take(3)
                    .map(str::parse::<f32>)
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|_| LoadError::InvalidData("invalid OBJ normal".into()))?;
                if values.len() != 3 || values.iter().any(|value| !value.is_finite()) {
                    return Err(LoadError::InvalidData("invalid OBJ normal".into()));
                }
                normals.push(values.try_into().unwrap());
            }
            Some("f") => {
                let indices: Result<Vec<_>, LoadError> = fields
                    .map(|field| {
                        let mut components = field.split('/');
                        let raw: i64 =
                            components.next().unwrap_or_default().parse().map_err(|_| {
                                LoadError::InvalidData("invalid OBJ face index".into())
                            })?;
                        let index = obj_index(raw, mesh.vertices.len())
                            .filter(|&i| (i as usize) < mesh.vertices.len())
                            .ok_or_else(|| {
                                LoadError::InvalidData("OBJ face index out of range".into())
                            })?;
                        let normal = components
                            .nth(1)
                            .and_then(|field| field.parse().ok())
                            .and_then(|raw| obj_index(raw, normals.len()));
                        Ok((index, normal))
                    })
                    .collect();
                let indices = indices?;
                if indices.len() < 3 {
                    return Err(LoadError::InvalidData(
                        "OBJ face has fewer than 3 vertices".into(),
                    ));
                }
                if indices.len() - 2 > MAX_TRIANGLES - mesh.triangles.len() {
                    return Err(LoadError::InvalidData("OBJ triangle limit exceeded".into()));
                }
                triangulate_face(
                    indices.len(),
                    |i| mesh.vertices[indices[i].0 as usize],
                    |triangle| {
                        let corners = triangle.map(|index| indices[index]);
                        let positions = corners.map(|(vertex, _)| vertex);
                        normal_faces.record(
                            &mesh.triangles,
                            positions,
                            corners.map(|(_, normal)| normal),
                        );
                        mesh.triangles.push(positions);
                        face_colors.push(active_material);
                    },
                )?;
            }
            _ => {}
        }
    }
    if mesh.triangles.is_empty() || SourceStamp::read(path)? != before {
        return Err(LoadError::InvalidData(
            "OBJ has no faces or changed while loading".into(),
        ));
    }
    let has_material = face_colors.iter().any(Option::is_some);
    if has_color || has_material {
        mesh.colors = Some(colors);
    }
    let normal_count = normals.len();
    let all_defined =
        |faces: &[[u32; 3]]| faces.iter().flatten().all(|&i| (i as usize) < normal_count);
    let indexed_normals = match &normal_faces {
        NormalFaces::Aligned
            if normal_count >= mesh.vertices.len() || all_defined(&mesh.triangles) =>
        {
            normals.resize(mesh.vertices.len(), [0., 0., 1.]);
            mesh.normals = Some(normals);
            None
        }
        NormalFaces::Indexed(faces) if all_defined(faces) => {
            mesh.normals = Some(vec![normals[0]; mesh.vertices.len()]);
            Some(IndexedNormals {
                faces,
                values: &normals,
            })
        }
        _ => None,
    };
    if has_material || indexed_normals.is_some() {
        apply_face_attributes(&mut mesh, &explicit_colors, &face_colors, indexed_normals)?;
    }
    Ok(mesh)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn triangulates_quad_and_negative_indices() {
        let mut file = tempfile::NamedTempFile::new().unwrap();
        use std::io::Write;
        writeln!(file, "v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nf -4 -3 -2 -1").unwrap();
        let mesh = read_obj_mesh(file.path()).unwrap();
        assert_eq!(mesh.vertices.len(), 4);
        assert_eq!(mesh.triangles, vec![[0, 1, 2], [0, 2, 3]]);
    }

    #[test]
    fn concave_obj_faces_keep_the_notch_winding_and_corner_normals() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("notch.obj");
        let outline = [
            (0, 0),
            (4, 0),
            (4, 4),
            (3, 4),
            (3, 1),
            (1, 1),
            (1, 4),
            (0, 4),
        ];
        for axis in 0..3 {
            let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
            for reverse in [false, true] {
                let mut source = String::new();
                let mut corners = Vec::new();
                for (i, (x, y)) in outline.iter().enumerate() {
                    let mut vertex = [500_000; 3];
                    vertex[u] += x;
                    vertex[v] += y;
                    vertex[axis] += x; // Tilt the plane about its v axis.
                    let [x, y, z] = vertex;
                    source.push_str(&format!("v {x} {y} {z}\nvn {} 1 0\n", i + 1));
                    corners.push(format!("{}//{}", i + 1, outline.len() - i));
                }
                if reverse {
                    corners.reverse();
                }
                source.push_str(&format!("f {}\n", corners.join(" ")));
                std::fs::write(&path, source).unwrap();
                let mesh = read_obj_mesh(&path).unwrap();
                assert_eq!(mesh.triangles.len(), 6);
                let mut twice_area = 0.0;
                for tri in mesh.triangles {
                    let [a, b, c] = tri.map(|i| mesh.vertices[i as usize]);
                    let cross = (b[u] - a[u]) * (c[v] - a[v]) - (c[u] - a[u]) * (b[v] - a[v]);
                    assert!(if reverse { cross < 0.0 } else { cross > 0.0 });
                    twice_area += cross.abs();
                }
                assert_eq!(twice_area, 20.0);
                for (i, normal) in mesh.normals.unwrap().iter().enumerate() {
                    assert_eq!(*normal, [(outline.len() - i) as f32, 1., 0.]);
                }
            }
        }
    }

    #[test]
    fn continued_obj_statements_preserve_triangle_corners_and_attributes() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("wrapped.obj");
        let lines = [
            "# A comment ending in a backslash is still a comment. \\",
            "v 0 0 0 1 0 0",
            "v 1 0 0 0 1 0",
            "v 1 1 0 0 0 1",
            "v 0 1 \\",
            "0 1 1 0",
            "vn 0 0 1",
            "vn 0 1 0",
            "f -4//2 -3//1\\",
            "  -2//2 \\",
            "-1//1",
        ];
        for newline in ["\n", "\r\n"] {
            std::fs::write(&path, lines.join(newline)).unwrap();
            let mesh = read_obj_mesh(&path).unwrap();
            assert_eq!(mesh.triangles, [[0, 1, 2], [0, 2, 3]]);
            assert_eq!(mesh.vertices[3], [0., 1., 0.]);
            let cloud = crate::open(&path, 4).unwrap();
            assert_eq!(cloud.total_points, 4);
            assert_eq!(cloud.points[3].xyz, mesh.vertices[3]);
            assert_eq!(cloud.points[3].rgb, Some([255, 255, 0]));
            assert_eq!(mesh.colors.unwrap()[3], [255, 255, 0]);
            assert_eq!(
                mesh.normals.unwrap(),
                [[0., 1., 0.], [0., 0., 1.], [0., 1., 0.], [0., 0., 1.]]
            );
        }
        std::fs::write(&path, format!("{}\nf 1 2 3 \\", lines.join("\n"))).unwrap();
        assert!(read_obj_mesh(&path)
            .unwrap_err()
            .to_string()
            .contains("incomplete OBJ line continuation"));
    }

    #[test]
    fn writes_resident_mesh_with_precise_coordinates_and_rejects_invalid_faces() {
        let directory = tempfile::tempdir().unwrap();
        let destination = directory.path().join("surface.obj");
        let mesh = MeshGeometry {
            vertices: vec![
                [301_336.231_998_1, 5_042_597.236_764_2, 15.466_498],
                [301_337.0, 5_042_597.0, 15.0],
                [301_336.0, 5_042_598.0, 16.0],
            ],
            triangles: vec![[0, 1, 2]],
            ..MeshGeometry::default()
        };
        write_obj_mesh(&mesh, &destination, &["Source attribution"]).unwrap();
        let saved = std::fs::read_to_string(&destination).unwrap();
        assert!(saved.contains("# Source attribution"));
        let reopened = read_obj_mesh(&destination).unwrap();
        assert_eq!(reopened.vertices, mesh.vertices);
        assert_eq!(reopened.triangles, mesh.triangles);

        let invalid = MeshGeometry {
            vertices: mesh.vertices,
            triangles: vec![[0, 1, 3]],
            ..MeshGeometry::default()
        };
        assert!(write_obj_mesh(&invalid, &destination, &[]).is_err());
        assert_eq!(std::fs::read_to_string(destination).unwrap(), saved);
    }

    #[test]
    fn preserves_obj_vertex_colors_and_aligned_normals() {
        let directory = tempfile::tempdir().unwrap();
        let destination = directory.path().join("colored.obj");
        let mesh = MeshGeometry {
            vertices: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
            triangles: vec![[0, 1, 2]],
            colors: Some(vec![[255, 0, 0], [0, 128, 0], [0, 0, 255]]),
            normals: Some(vec![[0.0, 0.0, 1.0]; 3]),
        };
        write_obj_mesh(&mesh, &destination, &[]).unwrap();
        let saved = std::fs::read_to_string(&destination).unwrap();
        assert!(saved.contains("f 1//1 2//2 3//3"));
        let reopened = read_obj_mesh(&destination).unwrap();
        assert_eq!(reopened.colors, mesh.colors);
        assert_eq!(reopened.normals, mesh.normals);

        let raw_color = directory.path().join("raw-color.obj");
        std::fs::write(
            &raw_color,
            "v 0 0 0 255 0 128\nv 1 0 0 0 255 0\nv 0 1 0 0 0 255\nf 1 2 3\n",
        )
        .unwrap();
        let raw = read_obj_mesh(raw_color).unwrap();
        assert_eq!(raw.colors.unwrap()[0], [255, 0, 128]);

        let invalid = MeshGeometry {
            colors: Some(vec![[255, 0, 0]]),
            ..mesh
        };
        assert!(write_obj_mesh(&invalid, &destination, &[]).is_err());
        assert_eq!(std::fs::read_to_string(destination).unwrap(), saved);
    }

    #[test]
    fn separate_corner_normals_share_and_split_vertices_with_their_colors() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("fold.obj");
        std::fs::write(directory.path().join("fold.mtl"), "newmtl red\nKd 1 0 0\n").unwrap();
        std::fs::write(
            &path,
            "mtllib fold.mtl\nv 0 0 0 0 0 1\nv 1 0 0\nv 1 1 0\nv 0 1 0\n\
            vn 0 0 1\nvn 0 1 0\nusemtl red\nf 1//1 2//1 3//1 4//1\n\
            f -4/1/-1 -2/1/-1 -1/1/-1\nv 0 0 1\nvn 1 0 0\nf 1//2 4//2 5//3\n",
        )
        .unwrap();
        let mesh = read_obj_mesh(path).unwrap();
        assert_eq!(mesh.vertices.len(), 8);
        assert_eq!(mesh.triangles, [[0, 1, 2], [0, 2, 3], [5, 6, 7], [5, 7, 4]]);
        let normals = mesh.normals.unwrap();
        assert_eq!(
            normals,
            [
                [0., 0., 1.],
                [0., 0., 1.],
                [0., 0., 1.],
                [0., 0., 1.],
                [1., 0., 0.],
                [0., 1., 0.],
                [0., 1., 0.],
                [0., 1., 0.]
            ]
        );
        let colors = mesh.colors.unwrap();
        for (i, color) in colors.iter().enumerate() {
            assert_eq!(
                *color,
                if i == 0 || i == 5 {
                    [0, 0, 255]
                } else {
                    [255, 0, 0]
                }
            );
        }
    }

    #[test]
    fn keeps_earlier_aligned_faces_when_later_corners_use_a_separate_normal() {
        let file = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(
            file.path(),
            "v 0 0 0\nv 1 0 0\nv 0 1 0\n\
            f 1//1 2//2 3//3\nvn 1 0 0\nvn 0 1 0\nvn 0 0 1\nf 1//-1 3//3 2//2\n",
        )
        .unwrap();
        let mesh = read_obj_mesh(file.path()).unwrap();
        assert_eq!(mesh.triangles, [[0, 1, 2], [3, 2, 1]]);
        assert_eq!(mesh.vertices[0], mesh.vertices[3]);
        assert_eq!(
            mesh.normals.unwrap(),
            [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.], [0., 0., 1.]]
        );
        assert!(mesh.colors.is_none());
    }

    #[test]
    fn incomplete_normal_references_keep_unsplit_geometry() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("mixed.obj");
        for corner in ["3", "3//0", "3//-3", "3//5"] {
            std::fs::write(&path, format!("v 0 0 0\nv 1 0 0\nv 0 1 0\nvn 0 0 1\nvn 0 1 0\nf 1//1 2//1 3//1\nf 1//2 2//2 {corner}\n")).unwrap();
            let mesh = read_obj_mesh(&path).unwrap();
            assert!(mesh.normals.is_none());
            assert!(mesh.colors.is_none());
            assert_eq!(mesh.vertices.len(), 3);
            assert_eq!(mesh.triangles, [[0, 1, 2]; 2]);
        }
    }

    #[test]
    fn material_diffuse_colors_split_shared_vertices_and_survive_export() {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("materials.obj");
        let library = directory.path().join("materials.mtl");
        let exported = directory.path().join("exported.obj");
        std::fs::write(&library, "newmtl red\nKd 1 0 0\nnewmtl blue\nKd 0 0 1\n").unwrap();
        std::fs::write(
            &source,
            "mtllib materials.mtl\nv 0 0 0\nv 1 0 0\nv 0 1 0\nv 0 0 1\nusemtl red\nf 1 2 3\nusemtl blue\nf 1 3 4\n",
        )
        .unwrap();
        let mesh = read_obj_mesh(&source).unwrap();
        assert_eq!(mesh.triangles.len(), 2);
        assert_eq!(mesh.vertices.len(), 6);
        let colors = mesh.colors.as_ref().unwrap();
        for index in mesh.triangles[0] {
            assert_eq!(colors[index as usize], [255, 0, 0]);
        }
        for index in mesh.triangles[1] {
            assert_eq!(colors[index as usize], [0, 0, 255]);
        }
        write_obj_mesh(&mesh, &exported, &[]).unwrap();
        let reopened = read_obj_mesh(exported).unwrap();
        assert_eq!(reopened.colors, mesh.colors);
        assert_eq!(reopened.triangles, mesh.triangles);
    }
}
