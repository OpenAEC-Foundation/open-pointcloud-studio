//! Open static triangle surfaces from the default scene of a binary glTF file.
use crate::obj_mesh::{MAX_TRIANGLES, MAX_VERTICES};
use crate::{LoadError, MeshGeometry};
use glam::{DMat3, DMat4, DVec3};
use gltf::accessor::{DataType, Dimensions};
use gltf::mesh::{Mode, Semantic};
use std::path::Path;

fn invalid(reason: impl std::fmt::Display) -> LoadError {
    LoadError::InvalidData(format!("GLB: {reason}"))
}

pub(crate) fn read(path: &Path) -> Result<MeshGeometry, LoadError> {
    use std::io::Read;
    let mut file = std::fs::File::open(path)?;
    let mut header = [0; 12];
    file.read_exact(&mut header)?;
    let length = u32::from_le_bytes(header[8..].try_into().unwrap()) as usize;
    if &header[..4] != b"glTF" || length < header.len() || file.metadata()?.len() != length as u64 {
        return Err(invalid("invalid binary glTF header or container length"));
    }
    let mut bytes = Vec::new();
    bytes.try_reserve_exact(length).map_err(invalid)?;
    bytes.extend_from_slice(&header);
    file.take((length - header.len()) as u64)
        .read_to_end(&mut bytes)?;
    if bytes.len() != length {
        return Err(invalid("incomplete container"));
    }
    let container = gltf::binary::Glb::from_slice(&bytes).map_err(invalid)?;
    let document = gltf::Gltf::from_slice(&container.json)
        .map_err(invalid)?
        .document;
    let bin = container
        .bin
        .as_deref()
        .ok_or_else(|| invalid("missing embedded geometry"))?;
    let scene = document
        .default_scene()
        .or_else(|| document.scenes().next())
        .ok_or_else(|| invalid("no scene"))?;
    let mut mesh = MeshGeometry::default();
    let mut pending: Vec<_> = scene.nodes().map(|node| (node, DMat4::IDENTITY)).collect();
    pending.reverse();
    let mut seen = vec![false; document.nodes().len()];
    while let Some((node, parent)) = pending.pop() {
        if std::mem::replace(&mut seen[node.index()], true) {
            return Err(invalid("a node occurs twice in the scene"));
        }
        let local = node.transform().matrix().map(|col| col.map(f64::from));
        let world = parent * DMat4::from_cols_array_2d(&local);
        if !world.is_finite() {
            return Err(invalid("non-finite node transform"));
        }
        if let Some(source) = node.mesh() {
            if node.skin().is_some() {
                return Err(invalid("skinned meshes are unsupported"));
            }
            for primitive in source.primitives() {
                append(&mut mesh, primitive, world, bin)?;
            }
        }
        let first_child = pending.len();
        pending.extend(node.children().map(|child| (child, world)));
        pending[first_child..].reverse();
    }
    if mesh.triangles.is_empty() {
        return Err(invalid("the scene has no triangle surfaces"));
    }
    Ok(mesh)
}

// Check the range before constructing the typed iterator, including the last
// item in an interleaved buffer. The viewer reads only embedded geometry.
fn check_view(
    view: gltf::buffer::View<'_>,
    offset: usize,
    count: usize,
    size: usize,
    bin: &[u8],
) -> Result<(), LoadError> {
    let stride = view.stride().unwrap_or(size);
    let end = count
        .checked_sub(1)
        .and_then(|n| n.checked_mul(stride))
        .and_then(|n| n.checked_add(offset))
        .and_then(|n| n.checked_add(size));
    let buffer = view.buffer();
    if !matches!(buffer.source(), gltf::buffer::Source::Bin)
        || buffer.index() != 0
        || buffer.length() > bin.len()
        || stride < size
        || view
            .offset()
            .checked_add(view.length())
            .is_none_or(|end| end > buffer.length())
        || end.is_none_or(|end| end > view.length())
    {
        return Err(invalid("geometry is outside the embedded buffer"));
    }
    Ok(())
}

fn check_accessor(a: &gltf::Accessor<'_>, bin: &[u8]) -> Result<(), LoadError> {
    if let Some(view) = a.view() {
        check_view(view, a.offset(), a.count(), a.size(), bin)?;
    }
    if let Some(sparse) = a.sparse() {
        if sparse.count() > a.count() {
            return Err(invalid("invalid sparse accessor count"));
        }
        let indices = sparse.indices();
        let values = sparse.values();
        check_view(
            indices.view(),
            indices.offset(),
            sparse.count(),
            indices.index_type().size(),
            bin,
        )?;
        check_view(
            values.view(),
            values.offset(),
            sparse.count(),
            a.size(),
            bin,
        )?;
    } else if a.view().is_none() {
        return Err(invalid("missing geometry buffer view"));
    }
    Ok(())
}

fn z_up(v: DVec3) -> [f64; 3] {
    [v.x, -v.z, v.y]
}

fn srgb(value: f32) -> u8 {
    let s = if value <= 0.0031308 {
        12.92 * value
    } else {
        1.055 * value.powf(1.0 / 2.4) - 0.055
    };
    (s.clamp(0.0, 1.0) * 255.0).round() as u8
}

fn append(
    mesh: &mut MeshGeometry,
    primitive: gltf::Primitive<'_>,
    world: DMat4,
    bin: &[u8],
) -> Result<(), LoadError> {
    let mode = primitive.mode();
    let positions = primitive
        .get(&Semantic::Positions)
        .ok_or_else(|| invalid("missing positions"))?;
    let count = positions.count();
    let base = mesh.vertices.len();
    let n = primitive.indices().map_or(count, |a| a.count());
    let faces = match mode {
        Mode::Triangles if n.is_multiple_of(3) => n / 3,
        Mode::TriangleStrip | Mode::TriangleFan if n >= 3 => n - 2,
        _ => return Err(invalid("expected a triangle list, strip or fan")),
    };
    if count == 0
        || count > MAX_VERTICES - base
        || faces == 0
        || faces > MAX_TRIANGLES - mesh.triangles.len()
    {
        return Err(invalid(
            "invalid geometry count or resident mesh limit exceeded",
        ));
    }
    if positions.dimensions() != Dimensions::Vec3 || positions.data_type() != DataType::F32 {
        return Err(invalid("positions must be float triples"));
    }
    if primitive.morph_targets().next().is_some() {
        return Err(invalid("morph targets are unsupported"));
    }
    check_accessor(&positions, bin)?;
    let reader = primitive.reader(|_| Some(bin));
    for xyz in reader
        .read_positions()
        .ok_or_else(|| invalid("unreadable positions"))?
    {
        let v = world.transform_point3(DVec3::from_array(xyz.map(f64::from)));
        if !v.is_finite() {
            return Err(invalid("non-finite vertex"));
        }
        mesh.vertices.push(z_up(v));
    }

    let linear = DMat3::from_mat4(world);
    if let Some(a) = primitive.get(&Semantic::Normals) {
        if a.count() != count
            || a.dimensions() != Dimensions::Vec3
            || a.data_type() != DataType::F32
        {
            return Err(invalid("invalid normal attribute"));
        }
        check_accessor(&a, bin)?;
        let rows = mesh.normals.get_or_insert_with(|| vec![[0.0; 3]; base]);
        let normal_matrix = if linear.determinant() == 0.0 {
            DMat3::ZERO
        } else {
            linear.inverse().transpose()
        };
        for normal in reader
            .read_normals()
            .ok_or_else(|| invalid("unreadable normals"))?
        {
            let v = normal_matrix * DVec3::from_array(normal.map(f64::from));
            if !v.is_finite() {
                return Err(invalid("non-finite normal"));
            }
            rows.push(z_up(v.normalize_or_zero()).map(|x| x as f32));
        }
    } else if let Some(rows) = &mut mesh.normals {
        rows.resize(base + count, [0.0; 3]);
    }

    let [r, g, b, _] = primitive
        .material()
        .pbr_metallic_roughness()
        .base_color_factor();
    let factor = [r, g, b];
    if let Some(a) = primitive.get(&Semantic::Colors(0)) {
        if a.count() != count
            || !matches!(a.dimensions(), Dimensions::Vec3 | Dimensions::Vec4)
            || !(a.data_type() == DataType::F32
                || (a.normalized() && matches!(a.data_type(), DataType::U8 | DataType::U16)))
        {
            return Err(invalid("invalid vertex colour attribute"));
        }
        check_accessor(&a, bin)?;
        let rows = mesh.colors.get_or_insert_with(|| vec![[255; 3]; base]);
        for rgb in reader
            .read_colors(0)
            .ok_or_else(|| invalid("unreadable vertex colours"))?
            .into_rgb_f32()
        {
            if !rgb.iter().all(|v| v.is_finite()) {
                return Err(invalid("non-finite vertex colour"));
            }
            rows.push(std::array::from_fn(|i| srgb(rgb[i] * factor[i])));
        }
    } else if mesh.colors.is_some() || factor != [1.0; 3] {
        mesh.colors
            .get_or_insert_with(|| vec![[255; 3]; base])
            .resize(base + count, factor.map(srgb));
    }

    let indices: Vec<u32> = if let Some(a) = primitive.indices() {
        if a.dimensions() != Dimensions::Scalar
            || !matches!(a.data_type(), DataType::U8 | DataType::U16 | DataType::U32)
        {
            return Err(invalid("invalid index attribute"));
        }
        check_accessor(&a, bin)?;
        reader
            .read_indices()
            .ok_or_else(|| invalid("unreadable triangle indices"))?
            .into_u32()
            .collect()
    } else {
        (0..count as u32).collect()
    };
    if indices.iter().any(|&i| i as usize >= count) {
        return Err(invalid("triangle index outside primitive"));
    }
    let reflected = linear.determinant() < 0.0;
    for face in 0..faces {
        let corners = match mode {
            Mode::Triangles => [3 * face, 3 * face + 1, 3 * face + 2],
            Mode::TriangleStrip if face % 2 == 1 => [face + 1, face, face + 2],
            Mode::TriangleStrip => [face, face + 1, face + 2],
            Mode::TriangleFan => [0, face + 1, face + 2],
            _ => unreachable!(),
        };
        let mut tri = corners.map(|i| base as u32 + indices[i]);
        if reflected {
            tri.swap(1, 2);
        }
        mesh.triangles.push(tri);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::{read_mesh_geometry, visit_points, write_mesh, MeshFormat, MeshGeometry};
    use serde_json::json;

    #[test]
    fn studio_glb_reopens_at_survey_coordinates_with_its_colours_and_normals() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("survey.GLB");
        let mesh = MeshGeometry {
            vertices: vec![
                [207000.1259765625, 474000.2509765625, 4.5],
                [207000.6259765625, 474000.2509765625, 4.5],
                [207000.1259765625, 474001.2509765625, 4.5],
            ],
            triangles: vec![[0, 1, 2]],
            normals: Some(vec![[0., 0., 1.]; 3]),
            colors: Some(vec![[0, 1, 255], [128, 40, 9], [255, 200, 99]]),
        };
        write_mesh(&mesh, &path, MeshFormat::Glb, &[]).unwrap();
        let loaded = read_mesh_geometry(&path).unwrap().unwrap();
        assert_eq!(loaded.vertices, mesh.vertices);
        assert_eq!(loaded.normals, mesh.normals);
        assert_eq!(loaded.colors, mesh.colors);
        assert_eq!(loaded.triangles, mesh.triangles);
        let mut points = Vec::new();
        visit_points(&path, &mut |point| {
            points.push((point.xyz, point.rgb));
            Ok(())
        })
        .unwrap();
        for (i, (xyz, rgb)) in points.iter().enumerate() {
            assert_eq!(xyz, &mesh.vertices[i]);
            assert_eq!(*rgb, Some(mesh.colors.as_ref().unwrap()[i]));
        }
        assert_eq!(points.len(), 3);
    }

    #[test]
    fn nested_and_mirrored_instances_of_an_unindexed_strip_use_the_selected_scene() {
        use std::borrow::Cow;
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("instances.glb");
        let positions = [[0f32, 0., 0.], [1., 0., 0.], [0., 1., 0.], [1., 1., 0.]];
        let mut bin = Vec::new();
        for p in positions {
            for coord in p {
                bin.extend(coord.to_le_bytes());
            }
            bin.extend([1, 2, 3, 0]); // Four padding bytes between vertices.
        }
        let doc = json!({
            "asset":{"version":"2.0"},"scene":1,"scenes":[{"nodes":[0]},{"nodes":[1]}],
            "nodes":[{"mesh":0}, {"translation":[10,20,30],"children":[2,3]}, {"mesh":0},
                     {"mesh":0,"translation":[5,0,0],"scale":[-1,2,1]}],
            "meshes":[{"primitives":[{"attributes":{"POSITION":0},"mode":5}]}],
            "buffers":[{"byteLength":bin.len()}],
            "bufferViews":[{"buffer":0,"byteLength":bin.len(),"byteStride":16}],
            "accessors":[{"bufferView":0,"componentType":5126,"count":4,"type":"VEC3","min":[0,0,0],"max":[1,1,0]}]
        });
        let file = gltf::binary::Glb {
            header: gltf::binary::Header {
                magic: *b"glTF",
                version: 2,
                length: 0,
            },
            json: Cow::Owned(serde_json::to_vec(&doc).unwrap()),
            bin: Some(Cow::Owned(bin)),
        };
        file.to_writer(std::fs::File::create(&path).unwrap())
            .unwrap();
        let mesh = read_mesh_geometry(path).unwrap().unwrap();
        assert_eq!(mesh.vertices.len(), 8);
        assert_eq!(mesh.triangles.len(), 4);
        assert!(mesh.vertices.contains(&[15., -30., 20.]));
        assert!(mesh.vertices.contains(&[14., -30., 22.]));
        assert!(mesh.vertices.contains(&[11., -30., 21.]));
        for tri in &mesh.triangles {
            let [a, b, c] = tri.map(|i| glam::DVec3::from_array(mesh.vertices[i as usize]));
            assert!((b - a).cross(c - a).y < 0.);
        }
    }
}
