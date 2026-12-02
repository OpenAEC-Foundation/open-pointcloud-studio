//! Binary glTF export for indexed triangle meshes, in metres with Y up.
use crate::local_fit::{cross, difference, dot};
use crate::{LoadError, MeshGeometry};
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::io::Write;

pub(crate) fn write(
    mesh: &MeshGeometry,
    comments: &[&str],
    out: &mut impl Write,
) -> Result<(), LoadError> {
    // Keep survey coordinates in the node transform so nearby vertices retain
    // their separation when consumers upload the local positions as floats.
    // Importers can store the node translation as f32. Put its rounding
    // remainder in the local vertices so it survives that conversion.
    // A loose vertex can be far from the surface. Anchor to a triangle corner.
    let anchor = mesh.triangles[0][0] as usize;
    let [ox, oy, oz] = mesh.vertices[anchor].map(|value| f64::from(value as f32));
    let local = |[x, y, z]: [f64; 3]| [(x - ox) as f32, (z - oz) as f32, (oy - y) as f32];
    let mut min = [f32::INFINITY; 3];
    let mut max = [f32::NEG_INFINITY; 3];
    for point in &mesh.vertices {
        for (axis, value) in local(*point).into_iter().enumerate() {
            if !value.is_finite() {
                return Err(LoadError::InvalidData(
                    "GLB mesh exceeds the float coordinate range".into(),
                ));
            }
            min[axis] = min[axis].min(value);
            max[axis] = max[axis].max(value);
        }
    }
    let n = mesh.vertices.len();
    let mut views = vec![json!({"buffer":0,"byteLength":12*n,"target":34962})];
    let mut accessors = vec![
        json!({"bufferView":0,"componentType":5126,"type":"VEC3","count":n,"min":min,"max":max}),
    ];
    let mut attributes = Map::from_iter([("POSITION".into(), json!(0))]);
    let mut offset = 12 * n;
    let normals = mesh.normals.as_deref().filter(|rows| {
        mesh.triangles
            .iter()
            .flatten()
            .any(|&index| rows[index as usize] != [0.0; 3])
    });
    for (name, present) in [
        ("NORMAL", normals.is_some()),
        ("COLOR_0", mesh.colors.is_some()),
    ] {
        if present {
            let index = views.len();
            views.push(json!({"buffer":0,"byteOffset":offset,"byteLength":12*n,"target":34962}));
            accessors
                .push(json!({"bufferView":index,"componentType":5126,"type":"VEC3","count":n}));
            attributes.insert(name.into(), json!(index));
            offset += 12 * n;
        }
    }
    let indices = views.len();
    let faces = mesh.triangles.len();
    views.push(json!({"buffer":0,"byteOffset":offset,"byteLength":12*faces,"target":34963}));
    accessors
        .push(json!({"bufferView":indices,"componentType":5125,"type":"SCALAR","count":faces*3}));
    let bytes = offset + faces * 12;
    let header = json!({"asset":{"version":"2.0","generator":"Open Pointcloud Studio","extras":{"comments":comments}},
        "scene":0,"scenes":[{"nodes":[0]}],"nodes":[{"mesh":0,"translation":[ox,oz,-oy]}],
        "meshes":[{"primitives":[{"attributes":Value::Object(attributes),"indices":indices}]}],
        "buffers":[{"byteLength":bytes}],"bufferViews":views,"accessors":accessors});
    let mut header = serde_json::to_vec(&header).map_err(std::io::Error::other)?;
    header.resize(header.len().next_multiple_of(4), b' ');
    let size = u32::try_from(28 + header.len() + bytes)
        .map_err(|_| LoadError::InvalidData("GLB exceeds 4 GiB".into()))?;
    out.write_all(b"glTF")?;
    for val in [2, size, header.len() as u32] {
        out.write_all(&val.to_le_bytes())?;
    }
    out.write_all(b"JSON")?;
    out.write_all(&header)?;
    out.write_all(&(bytes as u32).to_le_bytes())?;
    out.write_all(b"BIN\0")?;
    for point in &mesh.vertices {
        write_vec(out, local(*point))?;
    }
    if let Some(normals) = normals {
        let replacements = missing_normals(mesh, normals);
        for (index, &source) in normals.iter().enumerate() {
            let direction = if source == [0.0; 3] {
                // A loose vertex or a collapsed face has no geometric direction.
                replacements
                    .get(&(index as u32))
                    .copied()
                    .unwrap_or([0., 0., 1.])
            } else {
                source.map(f64::from)
            };
            let length = dot(direction, direction).sqrt();
            let [x, y, z] = direction;
            write_vec(out, [x, z, -y].map(|v| (v / length) as f32))?;
        }
    }
    if let Some(colors) = &mesh.colors {
        for color in colors {
            write_vec(
                out,
                color.map(|v| {
                    let s = f32::from(v) / 255.;
                    if s <= 0.04045 {
                        s / 12.92
                    } else {
                        ((s + 0.055) / 1.055).powf(2.4)
                    }
                }),
            )?;
        }
    }
    for face in &mesh.triangles {
        for index in face {
            out.write_all(&index.to_le_bytes())?;
        }
    }
    Ok(())
}

/// Use the largest adjacent triangle for an unset normal. Oppositely wound
/// faces may cancel if averaged. Keep every authored direction as supplied.
fn missing_normals(mesh: &MeshGeometry, normals: &[[f32; 3]]) -> HashMap<u32, [f64; 3]> {
    let mut replacements = HashMap::new();
    if !normals.contains(&[0.; 3]) {
        return replacements;
    }
    for face in &mesh.triangles {
        if face.iter().all(|&i| normals[i as usize] != [0.; 3]) {
            continue;
        }
        let [a, b, c] = face.map(|i| mesh.vertices[i as usize]);
        let direction = cross(difference(b, a), difference(c, a));
        let area_squared = dot(direction, direction);
        if area_squared > 0. {
            for &index in face.iter().filter(|&&i| normals[i as usize] == [0.; 3]) {
                let best = replacements.entry(index).or_insert(direction);
                if area_squared > dot(*best, *best) {
                    *best = direction;
                }
            }
        }
    }
    replacements
}

fn write_vec(out: &mut impl Write, values: [f32; 3]) -> std::io::Result<()> {
    for value in values {
        out.write_all(&value.to_le_bytes())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_loose_vertex_with_no_normal_keeps_the_surface_normals() {
        let mut mesh = MeshGeometry {
            vertices: vec![[0., 0., 0.], [1., 0., 0.], [0., 1., 0.], [1., 1., 0.]],
            triangles: vec![[0, 1, 2]],
            normals: Some(vec![[1., 0., 0.], [0., 2., 0.], [0., 0., 3.], [0.; 3]]),
            colors: None,
        };
        let export = |mesh: &MeshGeometry| {
            let mut glb = Vec::new();
            write(mesh, &[], &mut glb).unwrap();
            let len = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
            let header: Value = serde_json::from_slice(&glb[20..20 + len]).unwrap();
            (header, glb.split_off(28 + len))
        };
        let (header, bytes) = export(&mesh);
        let primitive = &header["meshes"][0]["primitives"][0];
        let accessor = primitive["attributes"]["NORMAL"].as_u64().unwrap() as usize;
        let view = header["accessors"][accessor]["bufferView"]
            .as_u64()
            .unwrap() as usize;
        let offset = header["bufferViews"][view]["byteOffset"].as_u64().unwrap() as usize;
        let normals: Vec<_> = bytes[offset..offset + 48]
            .as_chunks::<4>()
            .0
            .iter()
            .copied()
            .map(f32::from_le_bytes)
            .collect();
        assert_eq!(normals, [1., 0., 0., 0., 0., -1., 0., 1., 0., 0., 1., 0.]);

        mesh.triangles.push([1, 2, 3]);
        let (header, bytes) = export(&mesh);
        assert!(header["meshes"][0]["primitives"][0]["attributes"]["NORMAL"].is_number());
        // The second triangle faces -Z in source coordinates, or -Y in glTF.
        let last = &bytes[offset + 36..offset + 48];
        let decoded: Vec<_> = last
            .as_chunks::<4>()
            .0
            .iter()
            .copied()
            .map(f32::from_le_bytes)
            .collect();
        assert_eq!(decoded, [0., -1., 0.]);

        mesh.normals.as_mut().unwrap().fill([0.; 3]);
        let (header, _) = export(&mesh);
        assert!(header["meshes"][0]["primitives"][0]["attributes"]
            .get("NORMAL")
            .is_none());
    }

    #[test]
    fn unused_leading_vertex_preserves_millimetre_survey_edges() {
        let mesh = MeshGeometry {
            vertices: vec![
                [0.; 3],
                [600000.007, 500000.009, 12.],
                [600000.008, 500000.009, 12.],
                [600000.007, 500001.009, 12.],
            ],
            triangles: vec![[1, 2, 3]],
            colors: None,
            normals: None,
        };
        let mut glb = Vec::new();
        write(&mesh, &[], &mut glb).unwrap();
        let json_len = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
        let positions = &glb[28 + json_len..];
        let local_x = |index: usize| {
            let offset = index * 12;
            f32::from_le_bytes(positions[offset..offset + 4].try_into().unwrap())
        };
        assert!((local_x(2) - local_x(1) - 0.001).abs() < 1e-8);
    }

    #[test]
    fn missing_normal_uses_the_largest_adjacent_face_in_either_order() {
        let mut mesh = MeshGeometry {
            vertices: vec![[0.; 3], [1., 0., 0.], [0., 1., 0.], [0., 0., 2.]],
            triangles: vec![[0, 1, 2], [0, 1, 3], [0, 0, 0]],
            colors: None,
            normals: Some(vec![[0.; 3], [1., 0., 0.], [0., 1., 0.], [0., 0., 1.]]),
        };
        for _ in 0..2 {
            let filled = missing_normals(&mesh, mesh.normals.as_deref().unwrap());
            assert_eq!(filled.len(), 1);
            assert_eq!(filled[&0], [0., -2., 0.]);
            mesh.triangles.reverse();
        }
    }

    #[test]
    fn survey_mesh_has_local_positions_and_aligned_gltf_attributes() {
        let mesh = MeshGeometry {
            vertices: vec![
                [600000.007, 500000.009, 12.],
                [600000.008, 500000.009, 12.],
                [600000.007, 500001.009, 12.],
            ],
            triangles: vec![[0, 1, 2]],
            colors: Some(vec![[128, 0, 255]; 3]),
            normals: Some(vec![[0., 0., 2.]; 3]),
        };
        let mut glb = Vec::new();
        write(&mesh, &["Survey"], &mut glb).unwrap();
        let word = |at: usize| u32::from_le_bytes(glb[at..at + 4].try_into().unwrap());
        assert_eq!(&glb[..4], b"glTF");
        assert_eq!(word(4), 2);
        assert_eq!(word(8) as usize, glb.len());
        let end = 20 + word(12) as usize;
        let doc: Value = serde_json::from_slice(&glb[20..end]).unwrap();
        assert_eq!(
            doc["nodes"][0]["translation"],
            json!([600000., 12., -500000.])
        );
        assert_eq!(
            doc["meshes"][0]["primitives"][0]["attributes"],
            json!({"POSITION":0,"NORMAL":1,"COLOR_0":2})
        );
        assert_eq!(&glb[end + 4..end + 8], b"BIN\0");
        assert_eq!(word(end) as usize, glb.len() - end - 8);
        let base = end + 8;
        let float = |offset| f32::from_bits(word(base + offset));
        assert!((float(0) - 0.007).abs() < 1e-8);
        assert!((float(12) - float(0) - 0.001).abs() < 1e-8);
        assert!((float(32) + 1.009).abs() < 1e-7);
        assert_eq!(float(40), 1.);
        assert!((float(72) - 0.21586).abs() < 0.00001);
        assert_eq!(word(base + 116), 2);
    }
}
